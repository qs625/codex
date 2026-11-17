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
    pub generation: ModelGenerationUsage,
}

/// Bounded, request-local sums. No request identities or content are retained.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ModelGenerationUsage {
    pub generation_rate: ModelGenerationRateUsage,
    pub completed_attempts: u64,
    pub ttft_samples: u64,
    pub ttft_total_micros: u128,
    pub output_samples: u64,
    pub output_tokens: u128,
    pub output_total_micros: u128,
    pub incomplete: bool,
    pub ttft_overflow: bool,
    pub output_overflow: bool,
}

/// Total provider output over the complete client-observed attempt duration.
/// Separate from legacy output-phase totals: never mix their denominators.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ModelGenerationRateUsage {
    pub completed_attempts: u64,
    pub samples: u64,
    pub output_tokens: u128,
    pub total_micros: u128,
    pub unavailable: bool,
}

impl ModelGenerationUsage {
    pub fn merge(&mut self, other: &Self) {
        let rate = &mut self.generation_rate;
        let incoming = &other.generation_rate;
        if let (Some(completed), Some(samples), Some(tokens), Some(time)) = (
            rate.completed_attempts.checked_add(incoming.completed_attempts),
            rate.samples.checked_add(incoming.samples),
            rate.output_tokens.checked_add(incoming.output_tokens),
            rate.total_micros.checked_add(incoming.total_micros),
        ) {
            rate.completed_attempts = completed;
            rate.samples = samples;
            rate.output_tokens = tokens;
            rate.total_micros = time;
        } else {
            rate.unavailable = true;
        }
        rate.unavailable |= incoming.unavailable;
        if let Some(completed) = self.completed_attempts.checked_add(other.completed_attempts) {
            self.completed_attempts = completed;
        } else { self.incomplete = true; }
        let ttft = (
            self.ttft_samples.checked_add(other.ttft_samples),
            self.ttft_total_micros.checked_add(other.ttft_total_micros),
        );
        if let (Some(samples), Some(time)) = ttft {
            self.ttft_samples = samples;
            self.ttft_total_micros = time;
        } else { self.ttft_overflow = true; }
        let output = (
            self.output_samples.checked_add(other.output_samples),
            self.output_tokens.checked_add(other.output_tokens),
            self.output_total_micros.checked_add(other.output_total_micros),
        );
        if let (Some(samples), Some(tokens), Some(time)) = output {
            self.output_samples = samples;
            self.output_tokens = tokens;
            self.output_total_micros = time;
        } else { self.output_overflow = true; }
        self.incomplete |= other.incomplete;
        self.ttft_overflow |= other.ttft_overflow;
        self.output_overflow |= other.output_overflow;
    }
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
    /// Existing send identity for optional, payload-free delivery diagnostics.
    fn provider_attempt_context(&self) -> Option<ProviderAttemptContext> { None }
    fn possible_send(&self);
    fn no_send(&self);
    fn source_completed(&self, usage: &SourceTokenUsage);
    fn missing_terminal(&self);
    /// Called immediately before the original transport send, not at queue admission.
    fn send_started(&self) {}
    /// Responses decode-pump observations, before forwarding into bounded channels.
    fn responses_output_observed(&self) {}
    fn responses_completed(&self, _usage: &SourceTokenUsage, _stream_complete: bool) {}
    fn responses_invalid(&self) {}
}

pub struct UnknownModelUsageObservation;

#[cfg(test)]
mod generation_tests {
    use super::ModelGenerationUsage;

    #[test]
    fn generation_rate_overflow_never_wraps_or_uses_legacy_output_phase() {
        let mut usage = ModelGenerationUsage::default();
        usage.generation_rate.output_tokens = u128::MAX;
        usage.output_tokens = 42;
        let mut incoming = ModelGenerationUsage::default();
        incoming.generation_rate.output_tokens = 1;
        usage.merge(&incoming);
        assert!(usage.generation_rate.unavailable);
        assert_eq!(usage.generation_rate.output_tokens, u128::MAX);
        assert_eq!(usage.output_tokens, 42);
    }

    #[test]
    fn generation_overflows_do_not_erase_the_other_metric() {
        let mut ttft_full = ModelGenerationUsage {
            ttft_total_micros: u128::MAX,
            ..Default::default()
        };
        ttft_full.merge(&ModelGenerationUsage {
            ttft_samples: 1,
            ttft_total_micros: 1,
            output_samples: 1,
            output_tokens: 7,
            output_total_micros: 9,
            ..Default::default()
        });
        assert!(ttft_full.ttft_overflow);
        assert!(!ttft_full.output_overflow);
        assert_eq!((ttft_full.output_samples, ttft_full.output_tokens), (1, 7));

        let mut output_full = ModelGenerationUsage {
            output_tokens: u128::MAX,
            completed_attempts: u64::MAX,
            ..Default::default()
        };
        output_full.merge(&ModelGenerationUsage {
            completed_attempts: 1,
            ttft_samples: 1,
            ttft_total_micros: 3,
            output_tokens: 1,
            ..Default::default()
        });
        assert!(output_full.incomplete);
        assert!(output_full.output_overflow);
        assert!(!output_full.ttft_overflow);
        assert_eq!((output_full.ttft_samples, output_full.ttft_total_micros), (1, 3));
    }
}

impl ModelUsageObservation for UnknownModelUsageObservation {
    fn observer(&self) -> Option<Arc<dyn ModelUsageObserver>> {
        None
    }

    fn finish(self: Box<Self>) -> ModelRequestUsage {
        // Capability absence must not default to complete zero requests.
        ModelRequestUsage {
            generation: ModelGenerationUsage { incomplete: true, ..Default::default() },
            ..Default::default()
        }
    }
}
