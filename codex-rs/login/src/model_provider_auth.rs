use std::sync::Arc;

use model_service_api::ModelProviderAuthFuture;
use model_service_api::ModelProviderAuthManager;
use model_service_api::ModelProviderAuthRecoveryError;
use model_service_api::ModelProviderUnauthorizedRecovery;
use model_service_api::ModelProviderUnauthorizedRecoveryStepResult;
use model_service_api::ProviderAccountError;
use model_service_api::SharedModelProviderAuthManager;
use protocol::account::ProviderAccount;

use crate::auth::AuthManager;
use crate::auth::CodexAuth;
use crate::auth::RefreshTokenError;
use crate::auth::UnauthorizedRecovery;

/// Adapts the login runtime auth manager to the model-provider auth boundary.
///
/// This keeps `CodexAuth` matching and refresh recovery ownership inside
/// `codex-login`; callers should pass the returned trait object to provider
/// factories instead of reimplementing this adapter in session/runtime code.
pub fn model_provider_auth_manager(
    auth_manager: Option<Arc<AuthManager>>,
) -> Option<SharedModelProviderAuthManager> {
    auth_manager.map(|auth_manager| {
        Arc::new(LoginModelProviderAuthManager { auth_manager }) as SharedModelProviderAuthManager
    })
}

#[derive(Debug)]
struct LoginModelProviderAuthManager {
    auth_manager: Arc<AuthManager>,
}

impl ModelProviderAuthManager for LoginModelProviderAuthManager {
    fn auth(&self) -> ModelProviderAuthFuture<'_, Option<codex_auth_types::RequestAuthSnapshot>> {
        Box::pin(async move {
            self.auth_manager
                .auth()
                .await
                .as_ref()
                .map(CodexAuth::request_auth_snapshot)
        })
    }

    fn auth_cached(&self) -> Option<codex_auth_types::RequestAuthSnapshot> {
        self.auth_manager
            .auth_cached()
            .as_ref()
            .map(CodexAuth::request_auth_snapshot)
    }

    fn account(&self) -> Result<Option<ProviderAccount>, ProviderAccountError> {
        let Some(auth) = self.auth_manager.auth_cached() else {
            return Ok(None);
        };
        if self.auth_manager.refresh_failure_for_auth(&auth).is_some() {
            return Ok(None);
        }
        provider_account_from_auth(&auth)
    }

    fn codex_api_key_env_enabled(&self) -> bool {
        self.auth_manager.codex_api_key_env_enabled()
    }

    fn current_auth_uses_codex_backend(&self) -> bool {
        self.auth_manager.current_auth_uses_codex_backend()
    }

    fn unauthorized_recovery(&self) -> Option<Box<dyn ModelProviderUnauthorizedRecovery>> {
        Some(Box::new(LoginModelProviderUnauthorizedRecovery {
            recovery: self.auth_manager.unauthorized_recovery(),
        }))
    }
}

struct LoginModelProviderUnauthorizedRecovery {
    recovery: UnauthorizedRecovery,
}

impl ModelProviderUnauthorizedRecovery for LoginModelProviderUnauthorizedRecovery {
    fn has_next(&self) -> bool {
        self.recovery.has_next()
    }

    fn unavailable_reason(&self) -> &'static str {
        self.recovery.unavailable_reason()
    }

    fn mode_name(&self) -> &'static str {
        self.recovery.mode_name()
    }

    fn step_name(&self) -> &'static str {
        self.recovery.step_name()
    }

    fn next(
        &mut self,
    ) -> ModelProviderAuthFuture<
        '_,
        Result<ModelProviderUnauthorizedRecoveryStepResult, ModelProviderAuthRecoveryError>,
    > {
        Box::pin(async move {
            self.recovery
                .next()
                .await
                .map(|result| {
                    ModelProviderUnauthorizedRecoveryStepResult::new(result.auth_state_changed())
                })
                .map_err(map_recovery_error)
        })
    }
}

fn map_recovery_error(error: RefreshTokenError) -> ModelProviderAuthRecoveryError {
    match error {
        RefreshTokenError::Permanent(error) => ModelProviderAuthRecoveryError::Permanent(error),
        RefreshTokenError::Transient(error) => ModelProviderAuthRecoveryError::Transient(error),
    }
}

fn provider_account_from_auth(
    auth: &CodexAuth,
) -> Result<Option<ProviderAccount>, ProviderAccountError> {
    match auth {
        CodexAuth::ApiKey(_) => Ok(Some(ProviderAccount::ApiKey)),
        CodexAuth::Chatgpt(_) | CodexAuth::ChatgptAuthTokens(_) | CodexAuth::AgentIdentity(_) => {
            let email = auth.get_account_email();
            let plan_type = auth.account_plan_type();

            match (email, plan_type) {
                (Some(email), Some(plan_type)) => {
                    Ok(Some(ProviderAccount::Chatgpt { email, plan_type }))
                }
                _ => Err(ProviderAccountError::MissingChatgptAccountDetails),
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use base64::Engine;
    use codex_auth_types::AuthMode;
    use pretty_assertions::assert_eq;

    use super::*;

    #[tokio::test]
    async fn account_projection_uses_stored_chatgpt_metadata() {
        for mode in ["chatgpt", "chatgptAuthTokens"] {
            for (email, plan) in [
                (Some("person@example.com"), Some("plus")),
                (Some("person@example.com"), None),
                (None, Some("plus")),
            ] {
                let home = tempfile::tempdir().expect("auth home");
                let claims = serde_json::json!({
                    "email": email,
                    "https://api.openai.com/auth": { "chatgpt_plan_type": plan }
                });
                let payload = base64::engine::general_purpose::URL_SAFE_NO_PAD
                    .encode(serde_json::to_vec(&claims).expect("claims"));
                std::fs::write(
                    home.path().join("auth.json"),
                    serde_json::to_vec(&serde_json::json!({
                        "auth_mode": mode,
                        "tokens": {
                            "id_token": format!("header.{payload}.signature"),
                            "access_token": "access",
                            "refresh_token": "refresh",
                            "account_id": "account"
                        }
                    }))
                    .expect("auth json"),
                )
                .expect("write auth");
                let auth = CodexAuth::from_auth_storage(
                    home.path(),
                    crate::AuthCredentialsStoreMode::File,
                    None,
                )
                .await
                .expect("read auth")
                .expect("stored auth");
                assert_eq!(
                    auth.is_external_chatgpt_tokens(),
                    mode == "chatgptAuthTokens"
                );
                let expected = match email {
                    Some(email) => Ok(Some(ProviderAccount::Chatgpt {
                        email: email.to_string(),
                        plan_type: if plan.is_some() {
                            protocol::account::PlanType::Plus
                        } else {
                            protocol::account::PlanType::Unknown
                        },
                    })),
                    None => Err(ProviderAccountError::MissingChatgptAccountDetails),
                };
                let manager =
                    model_provider_auth_manager(Some(AuthManager::from_auth_for_testing(auth)))
                        .expect("adapter");
                assert_eq!(manager.account(), expected);
            }
        }
    }

    #[test]
    fn model_provider_auth_manager_preserves_absence_and_missing_account_details() {
        assert!(model_provider_auth_manager(None).is_none());
        let auth = CodexAuth::create_dummy_chatgpt_auth_for_testing();
        assert_eq!(
            provider_account_from_auth(&auth),
            Err(ProviderAccountError::MissingChatgptAccountDetails)
        );
        let manager = model_provider_auth_manager(Some(AuthManager::from_auth_for_testing(auth)))
            .expect("auth manager should adapt");
        assert_eq!(
            manager.account(),
            Err(ProviderAccountError::MissingChatgptAccountDetails)
        );
        assert!(manager.current_auth_uses_codex_backend());
        let recovery = manager.unauthorized_recovery().expect("recovery adapter");
        assert!(!recovery.mode_name().is_empty());
    }

    #[test]
    fn recovery_error_projection_preserves_classification_and_payload() {
        let permanent = crate::auth::RefreshTokenFailedError::new(
            crate::auth::RefreshTokenFailedReason::Revoked,
            "revoked detail",
        );
        match map_recovery_error(RefreshTokenError::Permanent(permanent.clone())) {
            ModelProviderAuthRecoveryError::Permanent(actual) => assert_eq!(actual, permanent),
            other => panic!("unexpected classification: {other:?}"),
        }
        match map_recovery_error(RefreshTokenError::Transient(std::io::Error::new(
            std::io::ErrorKind::TimedOut,
            "temporary detail",
        ))) {
            ModelProviderAuthRecoveryError::Transient(actual) => {
                assert_eq!(actual.kind(), std::io::ErrorKind::TimedOut);
                assert_eq!(actual.to_string(), "temporary detail");
            }
            other => panic!("unexpected classification: {other:?}"),
        }
    }

    #[test]
    fn model_provider_auth_manager_adapts_api_key_auth() {
        let auth_manager = AuthManager::from_auth_for_testing(CodexAuth::from_api_key("sk-test"));
        let provider_auth =
            model_provider_auth_manager(Some(auth_manager)).expect("auth manager should adapt");

        assert_eq!(
            provider_auth.account().unwrap(),
            Some(ProviderAccount::ApiKey)
        );
        assert_eq!(
            provider_auth.auth_cached().unwrap().auth_mode(),
            AuthMode::ApiKey
        );
        assert!(!provider_auth.current_auth_uses_codex_backend());
    }
}
