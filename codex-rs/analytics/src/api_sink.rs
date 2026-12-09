use std::sync::Arc;

use crate::client::AnalyticsEventsClient;
use crate::facts;
use analytics_api as api;
use analytics_api::AnalyticsEventsSink;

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
                tracking.event_params(result, completed_at_ms),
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

    fn track_compaction(&self, event: api::CompactionEvent) {
        self.track_compaction(event);
    }

    fn track_turn_resolved_config(&self, fact: api::TurnResolvedConfigFact) {
        self.track_turn_resolved_config(fact);
    }

    fn track_turn_token_usage(&self, fact: api::TurnTokenUsageFact) {
        self.track_turn_token_usage(fact);
    }
}
