use std::sync::Arc;

use crate::client::AnalyticsEventsClient;
use crate::events;
use crate::facts;
use codex_analytics_api as api;
use codex_analytics_api::AnalyticsEventsSink;

impl AnalyticsEventsClient {
    pub fn api_client(&self) -> api::AnalyticsEventsClient {
        api::AnalyticsEventsClient::from_sink(Arc::new(self.clone()))
    }
}

impl AnalyticsEventsSink for AnalyticsEventsClient {
    fn track_skill_invocations(
        &self,
        tracking: api::TrackEventsContext,
        invocations: Vec<api::SkillInvocation>,
    ) {
        self.track_skill_invocations(tracking, invocations);
    }

    fn track_subagent_thread_started(&self, input: api::SubAgentThreadStartedInput) {
        self.track_subagent_thread_started(input);
    }

    fn track_guardian_review(
        &self,
        tracking: &api::GuardianReviewTrackContext,
        result: api::GuardianReviewAnalyticsResult,
        completed_at_ms: u64,
    ) {
        self.record_fact(facts::AnalyticsFact::Custom(
            facts::CustomAnalyticsFact::GuardianReview(Box::new(
                tracking.event_params(result, completed_at_ms).into(),
            )),
        ));
    }

    fn track_app_mentioned(
        &self,
        tracking: api::TrackEventsContext,
        mentions: Vec<api::AppInvocation>,
    ) {
        self.track_app_mentioned(tracking, mentions);
    }

    fn track_app_used(&self, tracking: api::TrackEventsContext, app: api::AppInvocation) {
        self.track_app_used(tracking, app);
    }

    fn track_hook_run(&self, tracking: api::TrackEventsContext, hook: api::HookRunFact) {
        self.track_hook_run(tracking, hook);
    }

    fn track_plugin_used(
        &self,
        tracking: api::TrackEventsContext,
        plugin: plugin_service_api::PluginTelemetryMetadata,
    ) {
        self.track_plugin_used(tracking, plugin);
    }

    fn track_compaction(&self, event: api::CodexCompactionEvent) {
        self.track_compaction(event);
    }

    fn track_turn_resolved_config(&self, fact: api::TurnResolvedConfigFact) {
        self.track_turn_resolved_config(fact);
    }

    fn track_turn_token_usage(&self, fact: api::TurnTokenUsageFact) {
        self.track_turn_token_usage(fact);
    }
}

impl From<api::GuardianReviewDecision> for events::GuardianReviewDecision {
    fn from(value: api::GuardianReviewDecision) -> Self {
        match value {
            api::GuardianReviewDecision::Approved => Self::Approved,
            api::GuardianReviewDecision::Denied => Self::Denied,
            api::GuardianReviewDecision::Aborted => Self::Aborted,
        }
    }
}

impl From<api::GuardianReviewTerminalStatus> for events::GuardianReviewTerminalStatus {
    fn from(value: api::GuardianReviewTerminalStatus) -> Self {
        match value {
            api::GuardianReviewTerminalStatus::Approved => Self::Approved,
            api::GuardianReviewTerminalStatus::Denied => Self::Denied,
            api::GuardianReviewTerminalStatus::Aborted => Self::Aborted,
            api::GuardianReviewTerminalStatus::TimedOut => Self::TimedOut,
            api::GuardianReviewTerminalStatus::FailedClosed => Self::FailedClosed,
        }
    }
}

impl From<api::GuardianReviewFailureReason> for events::GuardianReviewFailureReason {
    fn from(value: api::GuardianReviewFailureReason) -> Self {
        match value {
            api::GuardianReviewFailureReason::Timeout => Self::Timeout,
            api::GuardianReviewFailureReason::Cancelled => Self::Cancelled,
            api::GuardianReviewFailureReason::PromptBuildError => Self::PromptBuildError,
            api::GuardianReviewFailureReason::SessionError => Self::SessionError,
            api::GuardianReviewFailureReason::ParseError => Self::ParseError,
        }
    }
}

impl From<api::GuardianReviewSessionKind> for events::GuardianReviewSessionKind {
    fn from(value: api::GuardianReviewSessionKind) -> Self {
        match value {
            api::GuardianReviewSessionKind::TrunkNew => Self::TrunkNew,
            api::GuardianReviewSessionKind::TrunkReused => Self::TrunkReused,
            api::GuardianReviewSessionKind::EphemeralForked => Self::EphemeralForked,
        }
    }
}

impl From<api::GuardianApprovalRequestSource> for events::GuardianApprovalRequestSource {
    fn from(value: api::GuardianApprovalRequestSource) -> Self {
        match value {
            api::GuardianApprovalRequestSource::MainTurn => Self::MainTurn,
            api::GuardianApprovalRequestSource::DelegatedSubagent => Self::DelegatedSubagent,
        }
    }
}

impl From<api::GuardianReviewedAction> for events::GuardianReviewedAction {
    fn from(value: api::GuardianReviewedAction) -> Self {
        match value {
            api::GuardianReviewedAction::Shell {
                sandbox_permissions,
                additional_permissions,
            } => Self::Shell {
                sandbox_permissions,
                additional_permissions,
            },
            api::GuardianReviewedAction::UnifiedExec {
                sandbox_permissions,
                additional_permissions,
                tty,
            } => Self::UnifiedExec {
                sandbox_permissions,
                additional_permissions,
                tty,
            },
            api::GuardianReviewedAction::Execve {
                source,
                program,
                additional_permissions,
            } => Self::Execve {
                source,
                program,
                additional_permissions,
            },
            api::GuardianReviewedAction::ApplyPatch {} => Self::ApplyPatch {},
            api::GuardianReviewedAction::NetworkAccess { protocol, port } => {
                Self::NetworkAccess { protocol, port }
            }
            api::GuardianReviewedAction::McpToolCall {
                server,
                tool_name,
                connector_id,
                connector_name,
                tool_title,
            } => Self::McpToolCall {
                server,
                tool_name,
                connector_id,
                connector_name,
                tool_title,
            },
            api::GuardianReviewedAction::RequestPermissions {} => Self::RequestPermissions {},
        }
    }
}

impl From<api::GuardianReviewEventParams> for events::GuardianReviewEventParams {
    fn from(value: api::GuardianReviewEventParams) -> Self {
        Self {
            thread_id: value.thread_id,
            turn_id: value.turn_id,
            review_id: value.review_id,
            target_item_id: value.target_item_id,
            approval_request_source: value.approval_request_source.into(),
            reviewed_action: value.reviewed_action.into(),
            reviewed_action_truncated: value.reviewed_action_truncated,
            decision: value.decision.into(),
            terminal_status: value.terminal_status.into(),
            failure_reason: value.failure_reason.map(Into::into),
            risk_level: value.risk_level,
            user_authorization: value.user_authorization,
            outcome: value.outcome,
            guardian_thread_id: value.guardian_thread_id,
            guardian_session_kind: value.guardian_session_kind.map(Into::into),
            guardian_model: value.guardian_model,
            guardian_reasoning_effort: value.guardian_reasoning_effort,
            had_prior_review_context: value.had_prior_review_context,
            review_timeout_ms: value.review_timeout_ms,
            tool_call_count: value.tool_call_count,
            time_to_first_token_ms: value.time_to_first_token_ms,
            completion_latency_ms: value.completion_latency_ms,
            started_at: value.started_at,
            completed_at: value.completed_at,
            input_tokens: value.input_tokens,
            cached_input_tokens: value.cached_input_tokens,
            output_tokens: value.output_tokens,
            reasoning_output_tokens: value.reasoning_output_tokens,
            total_tokens: value.total_tokens,
        }
    }
}
