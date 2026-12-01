use std::fmt;
use std::future::Future;
use std::path::PathBuf;
use std::pin::Pin;
use std::sync::Arc;

use crate::BearerAuthProvider;
use crate::ModelMetadataOverride;
use crate::ModelProviderInfo;
use crate::ModelServiceError;
use crate::Provider;
use crate::SharedAuthProvider;
use crate::SharedModelProviderAuthManager;
use crate::SharedModelsManager;
use crate::auth_provider_from_auth_snapshot;
use crate::model_provider_info_to_api_provider;
use crate::unauthenticated_auth_provider;
use auth_types::RequestAuthSnapshot;
use protocol::account::ProviderAccount;
use protocol::error::ProtocolResult;
use protocol::openai_models::ModelsResponse;
use protocol::openai_models::WebSearchToolType;

/// Boxed future returned by object-safe model provider APIs.
pub type ModelProviderFuture<'a, T> = Pin<Box<dyn Future<Output = T> + Send + 'a>>;

/// Optional provider-backed features that Codex may expose at runtime.
///
/// These capabilities are a provider-owned upper bound. Callers can disable
/// more functionality through normal config, but should not expose a feature
/// that the active provider marks unsupported here.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ProviderCapabilities {
    pub namespace_tools: bool,
    /// Whether the provider accepts the grammar-backed free-form `exec` tool.
    pub freeform_exec_tool: bool,
    /// Whether Responses requests must replay model-emitted plaintext reasoning content.
    pub replay_reasoning_content: bool,
    /// Whether Responses WebSocket requests must send the complete model-visible history.
    pub requires_full_history: bool,
    /// Whether the provider route supports the hosted Responses API
    /// `image_generation` authorization and metering contract.
    pub image_generation: bool,
    /// Whether the provider can use the standalone Images API.
    pub standalone_image_generation: bool,
    pub hosted_web_search: HostedWebSearchCapability,
    pub web_search_content: WebSearchContentCapability,
}

impl Default for ProviderCapabilities {
    fn default() -> Self {
        Self {
            namespace_tools: true,
            freeform_exec_tool: true,
            replay_reasoning_content: false,
            requires_full_history: false,
            image_generation: true,
            standalone_image_generation: false,
            hosted_web_search: HostedWebSearchCapability::Available,
            web_search_content: WebSearchContentCapability::TextAndImage,
        }
    }
}

/// Provider-owned availability for the hosted Responses API web-search tool.
///
/// This is separate from [`WebSearchContentCapability`]: a transport can
/// understand text-only search content while still lacking the authorization
/// and metering required to execute the hosted tool.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum HostedWebSearchCapability {
    Unavailable,
    #[default]
    Available,
}

impl HostedWebSearchCapability {
    pub fn is_available(self) -> bool {
        matches!(self, Self::Available)
    }
}

/// Provider-owned upper bound for hosted web-search content.
///
/// Model catalog metadata expresses the model's preferred search shape. The
/// effective tool shape is the intersection of that preference and this
/// provider capability.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum WebSearchContentCapability {
    Disabled,
    Text,
    #[default]
    TextAndImage,
}

impl WebSearchContentCapability {
    pub fn negotiate(self, model_preference: WebSearchToolType) -> Option<WebSearchToolType> {
        match (self, model_preference) {
            (Self::Disabled, _) => None,
            (Self::Text, _) | (Self::TextAndImage, WebSearchToolType::Text) => {
                Some(WebSearchToolType::Text)
            }
            (Self::TextAndImage, WebSearchToolType::TextAndImage) => {
                Some(WebSearchToolType::TextAndImage)
            }
        }
    }

    pub fn is_enabled(self) -> bool {
        !matches!(self, Self::Disabled)
    }
}

/// Current app-visible account state for a model provider.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ProviderAccountState {
    pub account: Option<ProviderAccount>,
    pub requires_openai_auth: bool,
}

/// Request-scoped provider configuration derived from one coherent auth snapshot.
#[derive(Clone)]
pub struct ModelProviderRequestSetup {
    pub auth: Option<RequestAuthSnapshot>,
    pub auth_source: ModelProviderRequestAuthSource,
    pub api_provider: Provider,
    pub api_auth: SharedAuthProvider,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ModelProviderRequestAuthSource {
    Snapshot,
    ProviderConfigured,
    Unauthenticated,
}

impl fmt::Debug for ModelProviderRequestSetup {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("ModelProviderRequestSetup")
            .field(
                "auth",
                &self.auth.as_ref().map(RequestAuthSnapshot::auth_mode),
            )
            .field("auth_source", &self.auth_source)
            .field("api_provider", &"<redacted>")
            .field("api_auth", &"<redacted>")
            .finish()
    }
}

/// A provider request prepared once for a turn.
///
/// The setup result and its capabilities must travel together so tool planning
/// and outbound transport cannot observe different auth resolutions. A failed
/// setup is replayed as the first-request failure rather than resolved again.
#[derive(Clone, Debug)]
pub struct PreparedModelProviderRequest {
    pub setup: Result<ModelProviderRequestSetup, ModelServiceError>,
    pub capabilities: ProviderCapabilities,
}

/// Error returned when a provider cannot construct its app-visible account state.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ProviderAccountError {
    MissingChatgptAccountDetails,
}

impl fmt::Display for ProviderAccountError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::MissingChatgptAccountDetails => {
                write!(
                    f,
                    "email and plan type are required for chatgpt authentication"
                )
            }
        }
    }
}

impl std::error::Error for ProviderAccountError {}

pub type ProviderAccountResult = std::result::Result<ProviderAccountState, ProviderAccountError>;

/// Default model used for automatic approval review when a provider does not
/// require a backend-specific model ID.
pub const DEFAULT_APPROVAL_REVIEW_PREFERRED_MODEL: &str = "codex-auto-review";

/// Runtime provider abstraction used by model execution.
///
/// Implementations own provider-specific behavior for a model backend. The
/// `ModelProviderInfo` returned by `info` is the serialized/configured provider
/// metadata used by the default OpenAI-compatible implementation.
pub trait ModelProvider: fmt::Debug + Send + Sync {
    /// Returns the configured provider metadata.
    fn info(&self) -> &ModelProviderInfo;

    /// Returns the provider-owned capability upper bounds.
    fn capabilities(&self) -> ProviderCapabilities {
        ProviderCapabilities::default()
    }

    /// Returns capability upper bounds for one already-resolved request setup.
    ///
    /// Providers whose routing depends on auth should override this pure
    /// projection instead of resolving auth independently from request setup.
    fn capabilities_for_request_setup(
        &self,
        _setup: &ModelProviderRequestSetup,
    ) -> ProviderCapabilities {
        self.capabilities()
    }

    /// Returns the preferred model used for automatic approval review.
    ///
    /// Providers that require backend-specific model IDs should override this.
    fn approval_review_preferred_model(&self) -> &'static str {
        DEFAULT_APPROVAL_REVIEW_PREFERRED_MODEL
    }

    /// Returns whether requests made through this provider should include attestation.
    fn supports_attestation(&self) -> bool {
        false
    }

    /// Returns the provider-scoped auth manager, when this provider uses one.
    fn auth_manager(&self) -> Option<SharedModelProviderAuthManager>;

    /// Returns the current provider-scoped auth value, if one is configured.
    fn auth(&self) -> ModelProviderFuture<'_, Option<RequestAuthSnapshot>>;

    /// Returns the current app-visible account state for this provider.
    fn account_state(&self) -> ProviderAccountResult;

    /// Resolve provider configuration and request auth from one auth snapshot.
    fn request_setup(&self) -> ModelProviderFuture<'_, ProtocolResult<ModelProviderRequestSetup>> {
        Box::pin(async move {
            let auth = self.auth().await;
            let api_provider = model_provider_info_to_api_provider(
                self.info(),
                auth.as_ref().map(RequestAuthSnapshot::auth_mode),
            );
            let (api_auth, auth_source) =
                if let Some(provider_auth) = bearer_auth_for_provider(self.info())? {
                    (
                        Arc::new(provider_auth) as SharedAuthProvider,
                        ModelProviderRequestAuthSource::ProviderConfigured,
                    )
                } else if let Some(auth) = auth.as_ref() {
                    (
                        auth_provider_from_auth_snapshot(auth),
                        ModelProviderRequestAuthSource::Snapshot,
                    )
                } else {
                    (
                        unauthenticated_auth_provider(),
                        ModelProviderRequestAuthSource::Unauthenticated,
                    )
                };
            Ok(ModelProviderRequestSetup {
                auth,
                auth_source,
                api_provider,
                api_auth,
            })
        })
    }

    /// Returns provider configuration adapted for the API client.
    fn api_provider(&self) -> ModelProviderFuture<'_, ProtocolResult<Provider>> {
        Box::pin(async move {
            let auth = self.auth().await;
            Ok(model_provider_info_to_api_provider(
                self.info(),
                auth.as_ref().map(RequestAuthSnapshot::auth_mode),
            ))
        })
    }

    /// Returns the provider base URL that will be used at request time.
    fn runtime_base_url(&self) -> ModelProviderFuture<'_, ProtocolResult<Option<String>>> {
        Box::pin(async move { Ok(self.info().base_url.clone()) })
    }

    /// Returns the auth provider used to attach request credentials.
    fn api_auth(&self) -> ModelProviderFuture<'_, ProtocolResult<SharedAuthProvider>> {
        Box::pin(async move {
            let auth = self.auth().await;
            resolve_provider_auth(auth.as_ref(), self.info())
        })
    }

    /// Creates the model manager implementation appropriate for this provider.
    ///
    /// `model_metadata_overrides` lets providers derive a servable fallback
    /// catalog from configured `model_options` before any network call.
    fn models_manager(
        &self,
        provider_id: &str,
        codex_home: PathBuf,
        config_model_catalog: Option<ModelsResponse>,
        model_metadata_overrides: &[ModelMetadataOverride],
    ) -> SharedModelsManager;
}

/// Shared runtime model provider handle.
pub type SharedModelProvider = Arc<dyn ModelProvider>;

/// Factory for creating runtime model provider implementations.
///
/// Runtime orchestration crates depend on this trait so they can request a
/// provider for a configured backend without depending on the concrete
/// provider implementation crate.
pub trait ModelProviderFactory: fmt::Debug + Send + Sync {
    /// Create a runtime provider for the supplied provider metadata and optional auth manager.
    fn create_model_provider(
        &self,
        provider_info: ModelProviderInfo,
        auth_manager: Option<SharedModelProviderAuthManager>,
    ) -> SharedModelProvider;

    /// Create a runtime provider while preserving its registry identity.
    ///
    /// Provider-owned capabilities that differ by registered backend must use
    /// this entry point rather than inferring identity from display metadata.
    fn create_model_provider_for_id(
        &self,
        _provider_id: &str,
        provider_info: ModelProviderInfo,
        auth_manager: Option<SharedModelProviderAuthManager>,
    ) -> SharedModelProvider {
        self.create_model_provider(provider_info, auth_manager)
    }
}

/// Shared runtime model provider factory handle.
pub type SharedModelProviderFactory = Arc<dyn ModelProviderFactory>;

/// Resolves the auth provider used for runtime API requests.
pub fn resolve_provider_auth(
    auth: Option<&RequestAuthSnapshot>,
    provider: &ModelProviderInfo,
) -> ProtocolResult<SharedAuthProvider> {
    if let Some(auth) = bearer_auth_for_provider(provider)? {
        return Ok(Arc::new(auth));
    }

    Ok(match auth {
        Some(auth) => auth_provider_from_auth_snapshot(auth),
        None => unauthenticated_auth_provider(),
    })
}

fn bearer_auth_for_provider(
    provider: &ModelProviderInfo,
) -> ProtocolResult<Option<BearerAuthProvider>> {
    if let Some(api_key) = provider.api_key()? {
        return Ok(Some(BearerAuthProvider::new(api_key)));
    }

    if let Some(token) = provider.experimental_bearer_token.clone() {
        return Ok(Some(BearerAuthProvider::new(token)));
    }

    Ok(None)
}
