use std::sync::Arc;

use aws_auth::AwsAuthContext;
use aws_auth::AwsAuthError;
use aws_auth::AwsRequestToSign;
use transport_client::Request;
use transport_client::RequestBody;
use transport_client::RequestCompression;
use http::HeaderMap;
use model_service_api::AuthError;
use model_service_api::AuthProvider;
use model_service_api::AuthProviderFuture;
use model_service_api::ModelProviderAwsAuthInfo;
use model_service_api::SharedAuthProvider;
use protocol::error::ProtocolErr;
use protocol::error::ProtocolResult as Result;

use crate::BearerAuthProvider;

use super::mantle::aws_auth_config;
use super::mantle::region_from_config;

const AWS_BEARER_TOKEN_BEDROCK_ENV_VAR: &str = "AWS_BEARER_TOKEN_BEDROCK";

pub(super) enum BedrockAuthMethod {
    EnvBearerToken { token: String, region: String },
    AwsSdkAuth { context: AwsAuthContext },
}

/// Resolve Bedrock auth, caching the loaded AWS SDK context for the lifetime of
/// the provider.
///
/// Loading the AWS SDK config reads profile files and may probe the
/// environment/metadata chain, so it is done once per provider instead of once
/// per `request_setup`/`api_provider`/`api_auth`/`runtime_base_url` call.
/// Failures are not cached: a later call retries the load.
pub(super) async fn resolve_auth_method(
    aws: &ModelProviderAwsAuthInfo,
    cached_context: &tokio::sync::OnceCell<AwsAuthContext>,
) -> Result<BedrockAuthMethod> {
    if let Some(token) = bearer_token_from_env() {
        let region = bearer_token_region_from_config(aws)?;
        return Ok(BedrockAuthMethod::EnvBearerToken { token, region });
    }

    let context = cached_context
        .get_or_try_init(|| async {
            let config = aws_auth_config(aws);
            AwsAuthContext::load(config)
                .await
                .map_err(aws_auth_error_to_codex_error)
        })
        .await?
        .clone();
    Ok(BedrockAuthMethod::AwsSdkAuth { context })
}

pub(super) async fn resolve_provider_auth(
    aws: &ModelProviderAwsAuthInfo,
    cached_context: &tokio::sync::OnceCell<AwsAuthContext>,
) -> Result<SharedAuthProvider> {
    match resolve_auth_method(aws, cached_context).await? {
        BedrockAuthMethod::EnvBearerToken { token, .. } => Ok(Arc::new(BearerAuthProvider {
            token: Some(token),
            account_id: None,
            is_fedramp_account: false,
        })),
        BedrockAuthMethod::AwsSdkAuth { context } => {
            Ok(Arc::new(BedrockMantleSigV4AuthProvider::new(context)))
        }
    }
}

fn bearer_token_from_env() -> Option<String> {
    std::env::var(AWS_BEARER_TOKEN_BEDROCK_ENV_VAR)
        .ok()
        .map(|token| token.trim().to_string())
        .filter(|token| !token.is_empty())
}

fn bearer_token_region_from_config(aws: &ModelProviderAwsAuthInfo) -> Result<String> {
    region_from_config(aws).ok_or_else(|| {
        ProtocolErr::Fatal(
            "Amazon Bedrock bearer token auth requires \
`model_providers.amazon-bedrock.aws.region`"
                .to_string(),
        )
    })
}

fn aws_auth_error_to_codex_error(error: AwsAuthError) -> ProtocolErr {
    ProtocolErr::Fatal(format!("failed to resolve Amazon Bedrock auth: {error}"))
}

fn aws_auth_error_to_auth_error(error: AwsAuthError) -> AuthError {
    if error.is_retryable() {
        AuthError::Transient(error.to_string())
    } else {
        AuthError::Build(error.to_string())
    }
}

fn remove_headers_not_preserved_by_bedrock_mantle(headers: &mut HeaderMap) {
    // The Bedrock Mantle front door does not preserve legacy OpenAI
    // compatibility headers that use snake_case, such as `session_id` and
    // `thread_id`, before SigV4 verification. Signing that header class makes
    // richer Codex agent requests fail even though raw Responses requests work.
    let headers_to_remove = headers
        .keys()
        .filter(|name| name.as_str().contains('_'))
        .cloned()
        .collect::<Vec<_>>();
    for name in headers_to_remove {
        headers.remove(name);
    }
}

/// AWS SigV4 auth provider for Bedrock Mantle OpenAI-compatible requests.
#[derive(Debug)]
struct BedrockMantleSigV4AuthProvider {
    context: AwsAuthContext,
}

impl BedrockMantleSigV4AuthProvider {
    fn new(context: AwsAuthContext) -> Self {
        Self { context }
    }
}

impl AuthProvider for BedrockMantleSigV4AuthProvider {
    fn add_auth_headers(&self, _headers: &mut HeaderMap) {}

    fn apply_auth(
        &self,
        request: Request,
    ) -> AuthProviderFuture<'_, std::result::Result<Request, AuthError>> {
        Box::pin(async move {
            let mut request = request;
            remove_headers_not_preserved_by_bedrock_mantle(&mut request.headers);
            let prepared = request.prepare_body_for_send().map_err(AuthError::Build)?;
            let signed = self
                .context
                .sign(AwsRequestToSign {
                    method: request.method.clone(),
                    url: request.url.clone(),
                    headers: prepared.headers.clone(),
                    body: prepared.body_bytes(),
                })
                .await
                .map_err(aws_auth_error_to_auth_error)?;

            request.url = signed.url;
            request.headers = signed.headers;
            request.body = prepared.body.map(RequestBody::Raw);
            request.compression = RequestCompression::None;
            Ok(request)
        })
    }
}

#[cfg(test)]
mod tests {
    use http::HeaderValue;
    use pretty_assertions::assert_eq;

    use super::*;

    #[test]
    fn bedrock_bearer_auth_uses_configured_region_and_header() {
        let token = "bedrock-api-key-test".to_string();
        let region = bearer_token_region_from_config(&ModelProviderAwsAuthInfo {
            profile: None,
            region: Some(" us-west-2 ".to_string()),
        })
        .expect("configured region should resolve");
        let provider = BearerAuthProvider {
            token: Some(token),
            account_id: None,
            is_fedramp_account: false,
        };
        let mut headers = http::HeaderMap::new();

        provider.add_auth_headers(&mut headers);

        assert_eq!(region, "us-west-2");
        assert!(
            headers
                .get(http::header::AUTHORIZATION)
                .and_then(|value| value.to_str().ok())
                .is_some_and(|value| value.starts_with("Bearer bedrock-api-key-"))
        );
    }

    #[test]
    fn bedrock_bearer_auth_rejects_missing_configured_region() {
        let err = bearer_token_region_from_config(&ModelProviderAwsAuthInfo {
            profile: None,
            region: None,
        })
        .expect_err("missing region should fail");

        assert_eq!(
            err.to_string(),
            "Fatal error: Amazon Bedrock bearer token auth requires \
`model_providers.amazon-bedrock.aws.region`"
        );
    }

    #[test]
    fn bedrock_mantle_sigv4_strips_headers_not_preserved_by_mantle() {
        let mut headers = HeaderMap::new();
        headers.insert(
            "session_id",
            HeaderValue::from_static("019dae79-15c3-70c3-8736-3219b8602b37"),
        );
        headers.insert(
            "thread_id",
            HeaderValue::from_static("019dae79-15c3-70c3-8736-3219b8602b37"),
        );
        headers.insert(
            "future_identity_header",
            HeaderValue::from_static("019dae79-15c3-70c3-8736-3219b8602b37"),
        );
        headers.insert(
            "x-client-request-id",
            HeaderValue::from_static("request-id"),
        );

        remove_headers_not_preserved_by_bedrock_mantle(&mut headers);

        assert!(!headers.contains_key("session_id"));
        assert!(!headers.contains_key("thread_id"));
        assert!(!headers.contains_key("future_identity_header"));
        assert_eq!(
            headers
                .get("x-client-request-id")
                .and_then(|value| value.to_str().ok()),
            Some("request-id")
        );
    }
}
