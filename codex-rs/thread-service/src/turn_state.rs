//! Turn-scoped mutable state that does not depend on concrete session runtime types.

use std::collections::HashMap;

use sandboxing_api::policy_transforms::merge_permission_profiles;
use utils_absolute_path::AbsolutePathBuf;
use mcp_types::ElicitationResponse;
use protocol::dynamic_tools::DynamicToolResponse;
use protocol::mcp::RequestId;
use protocol::models::AdditionalPermissionProfile;
use protocol::protocol::ReviewDecision;
use protocol::protocol::TokenUsage;
use protocol::request_permissions::RequestPermissionProfile;
use protocol::request_permissions::RequestPermissionsResponse;
use protocol::request_user_input::RequestUserInputResponse;
use tokio::sync::oneshot;

use crate::PendingInputItem;

/// Terminal request-size failures that end a turn without a model response.
///
/// A turn can only be retried by `RegularTask` while it has no terminal
/// handoff, so these failures must mark the turn terminal. The counter is a
/// defensive cap: if a size-failure path ever fails to mark the turn terminal,
/// the same repeated failure is still bounded instead of looping forever.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum TerminalSizeFailureKind {
    RequestBodyTooLarge,
    ContextWindowExceeded,
}

pub(crate) const MAX_CONSECUTIVE_TERMINAL_SIZE_FAILURES: u32 = 3;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum TerminalSizeFailureReport {
    Report,
    Suppress,
}

/// Mutable state for a single turn.
pub struct TurnState {
    pending_approvals: HashMap<String, oneshot::Sender<ReviewDecision>>,
    early_approval_decisions: HashMap<(String, String), ReviewDecision>,
    pending_request_permissions: HashMap<String, PendingRequestPermissions>,
    pending_user_input: HashMap<String, oneshot::Sender<RequestUserInputResponse>>,
    pending_elicitations: HashMap<(String, RequestId), oneshot::Sender<ElicitationResponse>>,
    pending_dynamic_tools: HashMap<String, oneshot::Sender<DynamicToolResponse>>,
    pending_input: Vec<PendingInputItem>,
    accepts_async_input_for_current_turn: bool,
    granted_permissions: Option<AdditionalPermissionProfile>,
    strict_auto_review_enabled: bool,
    terminal_handoff: bool,
    terminal_failure: bool,
    terminal_size_failures: Option<(TerminalSizeFailureKind, u32)>,
    pub tool_calls: u64,
    pub has_memory_citation: bool,
    pub token_usage_at_turn_start: TokenUsage,
}

impl Default for TurnState {
    fn default() -> Self {
        Self {
            pending_approvals: HashMap::default(),
            early_approval_decisions: HashMap::default(),
            pending_request_permissions: HashMap::default(),
            pending_user_input: HashMap::default(),
            pending_elicitations: HashMap::default(),
            pending_dynamic_tools: HashMap::default(),
            pending_input: Vec::default(),
            accepts_async_input_for_current_turn: true,
            granted_permissions: None,
            strict_auto_review_enabled: false,
            terminal_handoff: false,
            terminal_failure: false,
            terminal_size_failures: None,
            tool_calls: 0,
            has_memory_citation: false,
            token_usage_at_turn_start: TokenUsage::default(),
        }
    }
}

/// Pending response channel for a model-visible request-permissions call.
pub struct PendingRequestPermissions {
    pub tx_response: oneshot::Sender<RequestPermissionsResponse>,
    pub requested_permissions: RequestPermissionProfile,
    pub cwd: AbsolutePathBuf,
}

impl TurnState {
    pub(crate) fn prune_closed_tool_callbacks(&mut self) {
        self.pending_approvals.retain(|_, sender| !sender.is_closed());
        self.pending_request_permissions.retain(|_, pending| !pending.tx_response.is_closed());
        self.pending_user_input.retain(|_, sender| !sender.is_closed());
        self.pending_elicitations.retain(|_, sender| !sender.is_closed());
        self.pending_dynamic_tools.retain(|_, sender| !sender.is_closed());
    }

    pub fn mark_terminal_handoff(&mut self) {
        self.terminal_handoff = true;
    }

    pub fn terminal_handoff(&self) -> bool {
        self.terminal_handoff
    }

    /// Marks a turn that ended on a failure rather than a model response.
    pub(crate) fn mark_terminal_failure(&mut self) {
        self.terminal_handoff = true;
        self.terminal_failure = true;
    }

    /// Records one terminal request-size failure and reports whether it should
    /// still be surfaced to the user.
    ///
    /// Consecutive failures of the same kind share a counter; a different kind
    /// starts over. Past the cap the failure is suppressed, so a defensive
    /// retry loop cannot flood the transcript with identical errors.
    pub(crate) fn record_terminal_size_failure(
        &mut self,
        kind: TerminalSizeFailureKind,
    ) -> TerminalSizeFailureReport {
        let count = match self.terminal_size_failures {
            Some((previous, count)) if previous == kind => count.saturating_add(1),
            _ => 1,
        };
        self.terminal_size_failures = Some((kind, count));
        self.terminal_failure = true;
        if count <= MAX_CONSECUTIVE_TERMINAL_SIZE_FAILURES {
            TerminalSizeFailureReport::Report
        } else {
            TerminalSizeFailureReport::Suppress
        }
    }

    /// Whether this turn ended on a failure rather than a normal model
    /// response. Such a turn produced no model output, so its unconsumed input
    /// must not be recorded as if the model had seen it.
    pub(crate) fn terminal_failure(&self) -> bool {
        self.terminal_failure
    }

    pub fn insert_pending_approval(
        &mut self,
        turn_id: &str,
        key: String,
        tx: oneshot::Sender<ReviewDecision>,
    ) -> Option<oneshot::Sender<ReviewDecision>> {
        if let Some(decision) = self
            .early_approval_decisions
            .remove(&(turn_id.to_string(), key.clone()))
        {
            tx.send(decision).ok();
            return None;
        }
        self.pending_approvals.insert(key, tx)
    }

    pub fn resolve_pending_approval(
        &mut self,
        key: &str,
        turn_id: Option<&str>,
        decision: ReviewDecision,
    ) -> Option<oneshot::Sender<ReviewDecision>> {
        let pending = self.pending_approvals.remove(key);
        if pending.is_none()
            && let Some(turn_id) = turn_id
        {
            self.early_approval_decisions
                .entry((turn_id.to_string(), key.to_string()))
                .or_insert(decision);
        }
        pending
    }

    pub fn clear_pending(&mut self) {
        self.pending_approvals.clear();
        self.early_approval_decisions.clear();
        self.pending_request_permissions.clear();
        self.pending_user_input.clear();
        self.pending_elicitations.clear();
        self.pending_dynamic_tools.clear();
        self.pending_input.clear();
    }

    pub fn insert_pending_request_permissions(
        &mut self,
        key: String,
        pending_request_permissions: PendingRequestPermissions,
    ) -> Option<PendingRequestPermissions> {
        self.pending_request_permissions
            .insert(key, pending_request_permissions)
    }

    pub fn remove_pending_request_permissions(
        &mut self,
        key: &str,
    ) -> Option<PendingRequestPermissions> {
        self.pending_request_permissions.remove(key)
    }

    pub fn insert_pending_user_input(
        &mut self,
        key: String,
        tx: oneshot::Sender<RequestUserInputResponse>,
    ) -> Option<oneshot::Sender<RequestUserInputResponse>> {
        self.pending_user_input.insert(key, tx)
    }

    pub fn remove_pending_user_input(
        &mut self,
        key: &str,
    ) -> Option<oneshot::Sender<RequestUserInputResponse>> {
        self.pending_user_input.remove(key)
    }

    pub fn insert_pending_elicitation(
        &mut self,
        server_name: String,
        request_id: RequestId,
        tx: oneshot::Sender<ElicitationResponse>,
    ) -> Option<oneshot::Sender<ElicitationResponse>> {
        self.pending_elicitations
            .insert((server_name, request_id), tx)
    }

    pub fn remove_pending_elicitation(
        &mut self,
        server_name: &str,
        request_id: &RequestId,
    ) -> Option<oneshot::Sender<ElicitationResponse>> {
        self.pending_elicitations
            .remove(&(server_name.to_string(), request_id.clone()))
    }

    pub fn insert_pending_dynamic_tool(
        &mut self,
        key: String,
        tx: oneshot::Sender<DynamicToolResponse>,
    ) -> Option<oneshot::Sender<DynamicToolResponse>> {
        self.pending_dynamic_tools.insert(key, tx)
    }

    pub fn remove_pending_dynamic_tool(
        &mut self,
        key: &str,
    ) -> Option<oneshot::Sender<DynamicToolResponse>> {
        self.pending_dynamic_tools.remove(key)
    }

    pub fn push_pending_input(&mut self, input: PendingInputItem) {
        self.pending_input.push(input);
    }

    pub fn prepend_pending_input(&mut self, mut input: Vec<PendingInputItem>) {
        if input.is_empty() {
            return;
        }

        input.append(&mut self.pending_input);
        self.pending_input = input;
    }

    pub fn take_pending_input(&mut self) -> Vec<PendingInputItem> {
        if self.pending_input.is_empty() {
            Vec::with_capacity(0)
        } else {
            let mut ret = Vec::new();
            std::mem::swap(&mut ret, &mut self.pending_input);
            ret
        }
    }

    pub fn pending_input(&self) -> &[PendingInputItem] {
        &self.pending_input
    }

    pub fn extract_pending_input_matching<F>(&mut self, mut predicate: F) -> Vec<PendingInputItem>
    where
        F: FnMut(&PendingInputItem) -> bool,
    {
        let mut extracted = Vec::new();
        let mut kept = Vec::with_capacity(self.pending_input.len());
        for item in self.pending_input.drain(..) {
            if predicate(&item) {
                extracted.push(item);
            } else {
                kept.push(item);
            }
        }
        self.pending_input = kept;
        extracted
    }

    pub fn has_pending_input(&self) -> bool {
        !self.pending_input.is_empty()
    }

    /// Whether this turn is waiting on a response only an external party can
    /// deliver (approval, permission request, user input, elicitation, or a
    /// dynamic tool call).
    ///
    /// Such a wait must never be timed out by shutdown: no local code can
    /// settle it, and aborting would drop a real effect that is still
    /// outstanding. This is what separates a legitimate wait from a turn that
    /// is merely parked in a wait that ignores cancellation (an `exec_command`
    /// yield deadline or a transport retry backoff), which has no pending
    /// callback at all.
    pub(crate) fn has_pending_external_response(&self) -> bool {
        self.pending_approvals.values().any(|tx| !tx.is_closed())
            || self
                .pending_request_permissions
                .values()
                .any(|pending| !pending.tx_response.is_closed())
            || self.pending_user_input.values().any(|tx| !tx.is_closed())
            || self.pending_elicitations.values().any(|tx| !tx.is_closed())
            || self
                .pending_dynamic_tools
                .values()
                .any(|tx| !tx.is_closed())
    }

    pub fn accept_async_input_for_current_turn(&mut self) {
        self.accepts_async_input_for_current_turn = true;
    }

    pub fn defer_async_input_to_next_turn(&mut self) {
        if self.has_pending_input() {
            return;
        }
        self.accepts_async_input_for_current_turn = false;
    }

    pub fn accepts_async_input_for_current_turn(&self) -> bool {
        self.accepts_async_input_for_current_turn
    }

    pub fn record_granted_permissions(&mut self, permissions: AdditionalPermissionProfile) {
        self.granted_permissions =
            merge_permission_profiles(self.granted_permissions.as_ref(), Some(&permissions));
    }

    pub fn granted_permissions(&self) -> Option<AdditionalPermissionProfile> {
        self.granted_permissions.clone()
    }

    pub fn enable_strict_auto_review(&mut self) {
        self.strict_auto_review_enabled = true;
    }

    pub fn strict_auto_review_enabled(&self) -> bool {
        self.strict_auto_review_enabled
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn early_approval_decision_requires_the_matching_turn() {
        let mut state = TurnState::default();
        state.resolve_pending_approval("approval", Some("turn-one"), ReviewDecision::Approved);

        let (other_turn_tx, mut other_turn_rx) = oneshot::channel();
        state.insert_pending_approval("turn-two", "approval".to_string(), other_turn_tx);
        assert!(other_turn_rx.try_recv().is_err());

        let (matching_turn_tx, mut matching_turn_rx) = oneshot::channel();
        state.insert_pending_approval("turn-one", "approval".to_string(), matching_turn_tx);
        assert_eq!(matching_turn_rx.try_recv(), Ok(ReviewDecision::Approved));
    }

    #[test]
    fn approval_without_turn_id_is_not_cached_early() {
        let mut state = TurnState::default();
        state.resolve_pending_approval("approval", None, ReviewDecision::Approved);

        let (tx, mut rx) = oneshot::channel();
        state.insert_pending_approval("turn-one", "approval".to_string(), tx);
        assert!(rx.try_recv().is_err());
    }

    #[test]
    fn terminal_size_failures_report_once_and_then_suppress() {
        let mut state = TurnState::default();
        for _ in 0..MAX_CONSECUTIVE_TERMINAL_SIZE_FAILURES {
            assert_eq!(
                state.record_terminal_size_failure(TerminalSizeFailureKind::RequestBodyTooLarge),
                TerminalSizeFailureReport::Report
            );
        }
        assert_eq!(
            state.record_terminal_size_failure(TerminalSizeFailureKind::RequestBodyTooLarge),
            TerminalSizeFailureReport::Suppress
        );
        assert!(state.terminal_failure());
        // A different failure kind starts its own run of reports.
        assert_eq!(
            state.record_terminal_size_failure(TerminalSizeFailureKind::ContextWindowExceeded),
            TerminalSizeFailureReport::Report
        );
    }
}

#[cfg(test)]
mod pending_external_response_tests {
    use super::*;

    #[tokio::test]
    async fn pending_external_response_ignores_plain_local_waits() {
        let mut state = TurnState::default();
        assert!(!state.has_pending_external_response());

        // A closed callback is not a live external wait.
        let (tx, rx) = oneshot::channel::<DynamicToolResponse>();
        drop(rx);
        state.insert_pending_dynamic_tool("closed".into(), tx);
        assert!(!state.has_pending_external_response());
    }

    #[tokio::test]
    async fn pending_external_response_covers_each_external_callback() {
        let mut state = TurnState::default();

        let (dynamic, _keep_dynamic) = oneshot::channel::<DynamicToolResponse>();
        state.insert_pending_dynamic_tool("dynamic".into(), dynamic);
        assert!(state.has_pending_external_response());
        state.remove_pending_dynamic_tool("dynamic");

        let (input, _keep_input) = oneshot::channel::<RequestUserInputResponse>();
        state.insert_pending_user_input("input".into(), input);
        assert!(state.has_pending_external_response());
        state.remove_pending_user_input("input");

        let (approval, _keep_approval) = oneshot::channel::<ReviewDecision>();
        state.insert_pending_approval("turn", "approval".into(), approval);
        assert!(state.has_pending_external_response());
        state.pending_approvals.clear();

        let (permission, _keep_permission) = oneshot::channel::<RequestPermissionsResponse>();
        state.insert_pending_request_permissions(
            "permission".into(),
            PendingRequestPermissions {
                tx_response: permission,
                requested_permissions: RequestPermissionProfile::default(),
                cwd: AbsolutePathBuf::try_from(std::env::current_dir().expect("cwd"))
                    .expect("absolute cwd"),
            },
        );
        assert!(state.has_pending_external_response());
        state.pending_request_permissions.clear();

        let (elicitation, _keep_elicitation) = oneshot::channel::<ElicitationResponse>();
        state.insert_pending_elicitation(
            "server".into(),
            RequestId::String("1".into()),
            elicitation,
        );
        assert!(state.has_pending_external_response());
    }
}
