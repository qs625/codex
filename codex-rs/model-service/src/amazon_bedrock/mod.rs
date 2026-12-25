mod auth;
mod catalog;
mod mantle;

use std::path::PathBuf;
use std::sync::Arc;

use crate::manager::StaticModelsManager;
use model_service_api::AMAZON_BEDROCK_GPT_5_4_MODEL_ID;
use model_service_api::HostedWebSearchCapability;
use model_service_api::ModelProvider;
use model_service_api::ModelProviderAwsAuthInfo;
use model_service_api::ModelProviderFuture;
use model_service_api::ModelProviderInfo;
use model_service_api::ModelProviderRequestSetup;
use model_service_api::Provider;
use model_service_api::ProviderAccountResult;
use model_service_api::ProviderAccountState;
use model_service_api::ProviderCapabilities;
use model_service_api::SharedAuthProvider;
use model_service_api::SharedModelProviderAuthManager;
use model_service_api::SharedModelsManager;
use model_service_api::WebSearchContentCapability;
use protocol::account::ProviderAccount;
use protocol::error::ProtocolResult as Result;
use protocol::openai_models::ModelsResponse;

use crate::provider_runtime::model_provider_info_to_api_provider;
use auth::resolve_provider_auth;
pub(crate) use catalog::static_model_catalog;
use mantle::runtime_base_url;

/// Runtime provider for Amazon Bedrock's OpenAI-compatible Mantle endpoint.
#[derive(Clone, Debug)]
pub(crate) struct AmazonBedrockModelProvider {
    pub(crate) info: ModelProviderInfo,
    pub(crate) aws: ModelProviderAwsAuthInfo,
    /// Loaded AWS SDK auth context, shared by every request path so each
    /// provider loads the AWS config/credential chain once.
    auth_context: Arc<tokio::sync::OnceCell<aws_auth::AwsAuthContext>>,
}

impl AmazonBedrockModelProvider {
    pub(crate) fn new(provider_info: ModelProviderInfo) -> Self {
        let aws = provider_info
            .aws
            .clone()
            .unwrap_or(ModelProviderAwsAuthInfo {
                profile: None,
                region: None,
            });
        Self {
            info: provider_info,
            aws,
            auth_context: Arc::new(tokio::sync::OnceCell::new()),
        }
    }
}

impl ModelProvider for AmazonBedrockModelProvider {
    fn info(&self) -> &ModelProviderInfo {
        &self.info
    }

    fn capabilities(&self) -> ProviderCapabilities {
        ProviderCapabilities {
            namespace_tools: false,
            freeform_exec_tool: true,
            replay_reasoning_content: false,
            requires_full_history: false,
            image_generation: false,
            standalone_image_generation: false,
            hosted_web_search: HostedWebSearchCapability::Unavailable,
            web_search_content: WebSearchContentCapability::Disabled,
        }
    }

    fn approval_review_preferred_model(&self) -> &'static str {
        AMAZON_BEDROCK_GPT_5_4_MODEL_ID
    }

    fn auth_manager(&self) -> Option<SharedModelProviderAuthManager> {
        None
    }

    fn auth(&self) -> ModelProviderFuture<'_, Option<auth_types::RequestAuthSnapshot>> {
        Box::pin(async { None })
    }

    fn account_state(&self) -> ProviderAccountResult {
        Ok(ProviderAccountState {
            account: Some(ProviderAccount::AmazonBedrock),
            requires_openai_auth: false,
        })
    }

    fn request_setup(&self) -> ModelProviderFuture<'_, Result<ModelProviderRequestSetup>> {
        Box::pin(async move {
            let mut api_provider_info = self.info.clone();
            api_provider_info.base_url =
                Some(runtime_base_url(&self.aws, &self.auth_context).await?);
            let api_provider =
                model_provider_info_to_api_provider(&api_provider_info, /*auth_mode*/ None)?;
            let api_auth = resolve_provider_auth(&self.aws, &self.auth_context).await?;
            Ok(ModelProviderRequestSetup {
                auth: None,
                auth_source: model_service_api::ModelProviderRequestAuthSource::ProviderConfigured,
                api_provider,
                api_auth,
            })
        })
    }

    fn api_provider(&self) -> ModelProviderFuture<'_, Result<Provider>> {
        Box::pin(async move {
            let mut api_provider_info = self.info.clone();
            api_provider_info.base_url =
                Some(runtime_base_url(&self.aws, &self.auth_context).await?);
            model_provider_info_to_api_provider(&api_provider_info, /*auth_mode*/ None)
        })
    }

    fn runtime_base_url(&self) -> ModelProviderFuture<'_, Result<Option<String>>> {
        Box::pin(async move {
            Ok(Some(runtime_base_url(&self.aws, &self.auth_context).await?))
        })
    }

    fn api_auth(&self) -> ModelProviderFuture<'_, Result<SharedAuthProvider>> {
        Box::pin(async move { resolve_provider_auth(&self.aws, &self.auth_context).await })
    }

    fn models_manager(
        &self,
        _provider_id: &str,
        _codex_home: PathBuf,
        config_model_catalog: Option<ModelsResponse>,
        _model_metadata_overrides: &[model_service_api::ModelMetadataOverride],
    ) -> SharedModelsManager {
        Arc::new(StaticModelsManager::new(
            /*auth_manager*/ None,
            config_model_catalog.unwrap_or_else(static_model_catalog),
        ))
    }
}

#[cfg(test)]
mod tests {
    use pretty_assertions::assert_eq;

    use super::*;

    #[test]
    fn api_provider_for_bedrock_bearer_token_uses_configured_region_endpoint() {
        let region = "eu-central-1";
        let mut api_provider_info =
            ModelProviderInfo::create_amazon_bedrock_provider(/*aws*/ None);
        api_provider_info.base_url = Some(mantle::base_url(region).expect("supported region"));
        let api_provider =
            model_provider_info_to_api_provider(&api_provider_info, /*auth_mode*/ None)
                .expect("api provider should build");

        assert_eq!(
            api_provider.base_url,
            "https://bedrock-mantle.eu-central-1.api.aws/openai/v1"
        );
    }

    #[test]
    fn capabilities_disable_unsupported_launch_features() {
        let provider = AmazonBedrockModelProvider::new(
            ModelProviderInfo::create_amazon_bedrock_provider(/*aws*/ None),
        );

        assert_eq!(
            provider.capabilities(),
            ProviderCapabilities {
                namespace_tools: false,
                freeform_exec_tool: true,
                replay_reasoning_content: false,
                requires_full_history: false,
                image_generation: false,
                standalone_image_generation: false,
                hosted_web_search: HostedWebSearchCapability::Unavailable,
                web_search_content: WebSearchContentCapability::Disabled,
            }
        );
    }

    #[test]
    fn approval_review_preferred_model_uses_bedrock_gpt_5_4() {
        let provider = AmazonBedrockModelProvider::new(
            ModelProviderInfo::create_amazon_bedrock_provider(/*aws*/ None),
        );

        assert_eq!(
            provider.approval_review_preferred_model(),
            AMAZON_BEDROCK_GPT_5_4_MODEL_ID
        );
    }
}
