//! Request-local usage observation capabilities. These do not authorize sends,
//! control retries, or constitute durable request identities.

use std::sync::Arc;

use protocol::protocol::SourceTokenUsage;

use crate::ProviderAttemptContext;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ModelUsageTransport {
    Http,
    Websocket,
}

/// Bounded observation returned once to the original thread usage owner.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ModelRequestUsage {
    pub reported_requests: u64,
    pub ended_requests: Option<u64>,
    pub input_tokens: u128,
    pub cached_input_tokens: u128,
    pub missing_usage: bool,
    pub invalid_counts: bool,
    pub overflow: bool,
}

pub trait ModelUsageObservation: Send {
    fn observer(&self) -> Option<Arc<dyn ModelUsageObserver>>;
    fn finish(self: Box<Self>) -> ModelRequestUsage;
}

/// Entered by the exact native request receiving this capability. A live
/// invocation lease must remain outstanding while it can initiate more sends.
pub trait ModelUsageObserver: Send + Sync {
    fn enter(&self) -> Arc<dyn ModelUsageInvocation>;
}

pub trait ModelUsageInvocation: Send + Sync {
    fn begin_attempt(
        &self,
        context: ProviderAttemptContext,
        transport: ModelUsageTransport,
    ) -> Arc<dyn ModelUsageAttempt>;
}

/// A single attempt cannot create other attempts. WS queued work and its pump
/// keep this same capability, independently of connection-cached telemetry.
pub trait ModelUsageAttempt: Send + Sync {
    fn possible_send(&self);
    fn no_send(&self);
    fn source_completed(&self, usage: &SourceTokenUsage);
    fn missing_terminal(&self);
}

pub struct UnknownModelUsageObservation;

impl ModelUsageObservation for UnknownModelUsageObservation {
    fn observer(&self) -> Option<Arc<dyn ModelUsageObserver>> {
        None
    }

    fn finish(self: Box<Self>) -> ModelRequestUsage {
        // Capability absence must not default to complete zero requests.
        ModelRequestUsage::default()
    }
}
