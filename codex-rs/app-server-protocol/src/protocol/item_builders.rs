//! Shared helpers for app-server protocol compatibility projections.
use crate::protocol::AutoReviewDecisionSource;
use crate::protocol::CommandAction;
use crate::protocol::CommandExecutionNotifyOn;
use crate::protocol::CommandExecutionSource;
use crate::protocol::CommandExecutionStatus;
use crate::protocol::FileUpdateChange;
use crate::protocol::GuardianApprovalReview;
use crate::protocol::GuardianApprovalReviewStatus;
use crate::protocol::ItemGuardianApprovalReviewCompletedNotification;
use crate::protocol::ItemGuardianApprovalReviewStartedNotification;
use crate::protocol::PatchApplyStatus;
use crate::protocol::PatchChangeKind;
use crate::protocol::ThreadItem;
use crate::protocol::common::ServerNotification;
use protocol::ThreadId;
use protocol::protocol::ApplyPatchApprovalRequestEvent;
use protocol::protocol::ExecCommandBeginEvent;
use protocol::protocol::ExecCommandEndEvent;
use protocol::protocol::ExecCommandNotifyOn as CoreExecCommandNotifyOn;
use protocol::protocol::FileChange;
use protocol::protocol::GuardianAssessmentAction;
use protocol::protocol::GuardianAssessmentEvent;
use protocol::protocol::PatchApplyBeginEvent;
use protocol::protocol::PatchApplyEndEvent;
use std::collections::HashMap;
use std::path::PathBuf;

impl From<CoreExecCommandNotifyOn> for CommandExecutionNotifyOn {
    fn from(value: CoreExecCommandNotifyOn) -> Self {
        match value {
            CoreExecCommandNotifyOn::Output => Self::Output,
            CoreExecCommandNotifyOn::Exit => Self::Exit,
        }
    }
}

pub(crate) fn build_file_change_approval_request_item(
    payload: &ApplyPatchApprovalRequestEvent,
) -> ThreadItem {
    ThreadItem::FileChange {
        id: payload.effective_display_item_id().to_string(),
        changes: convert_patch_changes(&payload.changes),
        status: PatchApplyStatus::InProgress,
    }
}

pub(crate) fn build_file_change_begin_item(payload: &PatchApplyBeginEvent) -> ThreadItem {
    ThreadItem::FileChange {
        id: payload.call_id.clone(),
        changes: convert_patch_changes(&payload.changes),
        status: PatchApplyStatus::InProgress,
    }
}

pub(crate) fn build_file_change_end_item(payload: &PatchApplyEndEvent) -> ThreadItem {
    ThreadItem::FileChange {
        id: payload.call_id.clone(),
        changes: convert_patch_changes(&payload.changes),
        status: (&payload.status).into(),
    }
}

pub(crate) fn build_command_execution_begin_item(payload: &ExecCommandBeginEvent) -> ThreadItem {
    ThreadItem::CommandExecution {
        id: payload.call_id.clone(),
        command: format_shell_command(&payload.command),
        cwd: payload.cwd.clone(),
        process_id: payload.process_id.clone(),
        source: payload.source.into(),
        status: CommandExecutionStatus::InProgress,
        initial_wait_ms: payload
            .initial_wait_ms
            .and_then(|value| i64::try_from(value).ok()),
        notify_on: payload.notify_on.map(CommandExecutionNotifyOn::from),
        command_actions: payload
            .parsed_cmd
            .iter()
            .cloned()
            .map(|parsed| CommandAction::from_core_with_cwd(parsed, &payload.cwd))
            .collect(),
        aggregated_output: None,
        exit_code: None,
        duration_ms: None,
    }
}

pub(crate) fn build_command_execution_end_item(payload: &ExecCommandEndEvent) -> ThreadItem {
    let aggregated_output = if payload.aggregated_output.is_empty() {
        None
    } else {
        Some(payload.aggregated_output.clone())
    };
    let duration_ms = i64::try_from(payload.duration.as_millis()).unwrap_or(i64::MAX);

    ThreadItem::CommandExecution {
        id: payload.call_id.clone(),
        command: format_shell_command(&payload.command),
        cwd: payload.cwd.clone(),
        process_id: payload.process_id.clone(),
        source: payload.source.into(),
        status: (&payload.status).into(),
        initial_wait_ms: payload
            .initial_wait_ms
            .and_then(|value| i64::try_from(value).ok()),
        notify_on: payload.notify_on.map(CommandExecutionNotifyOn::from),
        command_actions: payload
            .parsed_cmd
            .iter()
            .cloned()
            .map(|parsed| CommandAction::from_core_with_cwd(parsed, &payload.cwd))
            .collect(),
        aggregated_output,
        exit_code: Some(payload.exit_code),
        duration_ms: Some(duration_ms),
    }
}

pub fn build_item_from_guardian_event(
    assessment: &GuardianAssessmentEvent,
    status: CommandExecutionStatus,
) -> Option<ThreadItem> {
    match &assessment.action {
        GuardianAssessmentAction::Command { command, cwd, .. } => {
            let id = assessment.target_item_id.as_ref()?;
            let command = command.clone();
            let command_actions = vec![CommandAction::Unknown {
                command: command.clone(),
            }];
            Some(ThreadItem::CommandExecution {
                id: id.clone(),
                command,
                cwd: cwd.clone(),
                process_id: None,
                source: CommandExecutionSource::Agent,
                status,
                initial_wait_ms: None,
                notify_on: None,
                command_actions,
                aggregated_output: None,
                exit_code: None,
                duration_ms: None,
            })
        }
        GuardianAssessmentAction::Execve {
            program, argv, cwd, ..
        } => {
            let id = assessment.target_item_id.as_ref()?;
            let argv = if argv.is_empty() {
                vec![program.clone()]
            } else {
                std::iter::once(program.clone())
                    .chain(argv.iter().skip(1).cloned())
                    .collect::<Vec<_>>()
            };
            let command = format_shell_command(&argv);
            let command_actions = vec![CommandAction::Unknown {
                command: command.clone(),
            }];
            Some(ThreadItem::CommandExecution {
                id: id.clone(),
                command,
                cwd: cwd.clone(),
                process_id: None,
                source: CommandExecutionSource::Agent,
                status,
                initial_wait_ms: None,
                notify_on: None,
                command_actions,
                aggregated_output: None,
                exit_code: None,
                duration_ms: None,
            })
        }
        GuardianAssessmentAction::ApplyPatch { .. }
        | GuardianAssessmentAction::NetworkAccess { .. }
        | GuardianAssessmentAction::McpToolCall { .. }
        | GuardianAssessmentAction::RequestPermissions { .. } => None,
    }
}

pub fn guardian_auto_approval_review_notification(
    conversation_id: &ThreadId,
    event_turn_id: &str,
    assessment: &GuardianAssessmentEvent,
) -> ServerNotification {
    let turn_id = if assessment.turn_id.is_empty() {
        event_turn_id.to_string()
    } else {
        assessment.turn_id.clone()
    };
    let review = GuardianApprovalReview {
        status: match assessment.status {
            protocol::protocol::GuardianAssessmentStatus::InProgress => {
                GuardianApprovalReviewStatus::InProgress
            }
            protocol::protocol::GuardianAssessmentStatus::Approved => {
                GuardianApprovalReviewStatus::Approved
            }
            protocol::protocol::GuardianAssessmentStatus::Denied => {
                GuardianApprovalReviewStatus::Denied
            }
            protocol::protocol::GuardianAssessmentStatus::TimedOut => {
                GuardianApprovalReviewStatus::TimedOut
            }
            protocol::protocol::GuardianAssessmentStatus::Aborted => {
                GuardianApprovalReviewStatus::Aborted
            }
        },
        risk_level: assessment.risk_level.map(Into::into),
        user_authorization: assessment.user_authorization.map(Into::into),
        rationale: assessment.rationale.clone(),
    };
    let action = assessment.action.clone().into();
    match assessment.status {
        protocol::protocol::GuardianAssessmentStatus::InProgress => {
            ServerNotification::ItemGuardianApprovalReviewStarted(
                ItemGuardianApprovalReviewStartedNotification {
                    thread_id: conversation_id.to_string(),
                    turn_id,
                    review_id: assessment.id.clone(),
                    started_at_ms: assessment.started_at_ms,
                    target_item_id: assessment.target_item_id.clone(),
                    review,
                    action,
                },
            )
        }
        protocol::protocol::GuardianAssessmentStatus::Approved
        | protocol::protocol::GuardianAssessmentStatus::Denied
        | protocol::protocol::GuardianAssessmentStatus::TimedOut
        | protocol::protocol::GuardianAssessmentStatus::Aborted => {
            ServerNotification::ItemGuardianApprovalReviewCompleted(
                ItemGuardianApprovalReviewCompletedNotification {
                    thread_id: conversation_id.to_string(),
                    turn_id,
                    review_id: assessment.id.clone(),
                    started_at_ms: assessment.started_at_ms,
                    completed_at_ms: assessment
                        .completed_at_ms
                        .unwrap_or(assessment.started_at_ms),
                    target_item_id: assessment.target_item_id.clone(),
                    decision_source: assessment
                        .decision_source
                        .map(AutoReviewDecisionSource::from)
                        .unwrap_or(AutoReviewDecisionSource::Agent),
                    review,
                    action,
                },
            )
        }
    }
}

pub fn convert_patch_changes(changes: &HashMap<PathBuf, FileChange>) -> Vec<FileUpdateChange> {
    let mut converted: Vec<FileUpdateChange> = changes
        .iter()
        .map(|(path, change)| FileUpdateChange {
            path: path.to_string_lossy().into_owned(),
            kind: map_patch_change_kind(change),
            diff: format_file_change_diff(change),
        })
        .collect();
    converted.sort_by(|a, b| a.path.cmp(&b.path));
    converted
}

fn map_patch_change_kind(change: &FileChange) -> PatchChangeKind {
    match change {
        FileChange::Add { .. } => PatchChangeKind::Add,
        FileChange::Delete { .. } => PatchChangeKind::Delete,
        FileChange::Update { move_path, .. } => PatchChangeKind::Update {
            move_path: move_path.clone(),
        },
    }
}

fn format_file_change_diff(change: &FileChange) -> String {
    match change {
        FileChange::Add { content } => content.clone(),
        FileChange::Delete { content } => content.clone(),
        FileChange::Update {
            unified_diff,
            move_path,
        } => {
            if let Some(path) = move_path {
                format!("{unified_diff}\n\nMoved to: {}", path.display())
            } else {
                unified_diff.clone()
            }
        }
    }
}

pub fn format_shell_command(argv: &[String]) -> String {
    argv.iter()
        .map(|arg| shell_escape(arg))
        .collect::<Vec<_>>()
        .join(" ")
}

fn shell_escape(arg: &str) -> String {
    if arg.is_empty() {
        return "''".to_string();
    }
    if arg
        .bytes()
        .all(|byte| matches!(byte, b'a'..=b'z' | b'A'..=b'Z' | b'0'..=b'9' | b'_' | b'-' | b'.' | b'/' | b':' | b'@' | b'%' | b'+' | b',' | b'=')) {
        return arg.to_string();
    }

    let escaped = arg.replace('\'', "'\"'\"'");
    format!("'{escaped}'")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn guardian_item_projection_preserves_target_status_and_action_boundaries() {
        use protocol::protocol::GuardianAssessmentStatus;
        use serde_json::json;

        let cwd = std::env::current_dir().expect("test cwd");
        let actions = [
            (
                json!({"type":"command","source":"shell","command":" raw '$HOME' \n","cwd":cwd}),
                Some(" raw '$HOME' \n"),
            ),
            (
                json!({"type":"execve","source":"shell","program":"program","argv":[],"cwd":cwd}),
                Some("program"),
            ),
            (
                json!({"type":"execve","source":"shell","program":"program","argv":["discarded","two words"],"cwd":cwd}),
                Some("program 'two words'"),
            ),
            (json!({"type":"apply_patch","cwd":cwd,"files":[]}), None),
            (
                json!({"type":"network_access","target":"example.com:443","host":"example.com","protocol":"https","port":443}),
                None,
            ),
            (
                json!({"type":"mcp_tool_call","server":"server","tool_name":"tool"}),
                None,
            ),
            (
                json!({"type":"request_permissions","reason":null,"permissions":{}}),
                None,
            ),
        ];
        for (action, expected_command) in actions {
            let mut assessment = GuardianAssessmentEvent {
                id: "review-id".into(),
                target_item_id: Some("target-id".into()),
                turn_id: "turn-id".into(),
                started_at_ms: 0,
                completed_at_ms: None,
                status: GuardianAssessmentStatus::Approved,
                risk_level: None,
                user_authorization: None,
                rationale: None,
                decision_source: None,
                action: serde_json::from_value(action).expect("guardian action"),
            };
            let item =
                build_item_from_guardian_event(&assessment, CommandExecutionStatus::Declined);
            match expected_command {
                Some(command) => assert_eq!(
                    item,
                    Some(ThreadItem::CommandExecution {
                        id: "target-id".into(),
                        command: command.into(),
                        cwd: cwd.clone().try_into().expect("absolute cwd"),
                        process_id: None,
                        source: CommandExecutionSource::Agent,
                        status: CommandExecutionStatus::Declined,
                        initial_wait_ms: None,
                        notify_on: None,
                        command_actions: vec![CommandAction::Unknown {
                            command: command.into()
                        }],
                        aggregated_output: None,
                        exit_code: None,
                        duration_ms: None,
                    })
                ),
                None => assert_eq!(item, None),
            }
            assessment.target_item_id = None;
            assert_eq!(
                build_item_from_guardian_event(&assessment, CommandExecutionStatus::InProgress),
                None
            );
        }
    }

    #[test]
    fn command_display_preserves_quoting_and_argument_order() {
        let cases: &[(&[&str], &str)] = &[
            (&[], ""),
            (&[""], "''"),
            (
                &["abcdefghijklmnopqrstuvwxyzABCDEFGHIJKLMNOPQRSTUVWXYZ0123456789_-./:@%+,="],
                "abcdefghijklmnopqrstuvwxyzABCDEFGHIJKLMNOPQRSTUVWXYZ0123456789_-./:@%+,=",
            ),
            (&["two words"], "'two words'"),
            (&["\t"], "'\t'"),
            (&["中文"], "'中文'"),
            (&["line\nbreak"], "'line\nbreak'"),
            (&[r"a\b"], r"'a\b'"),
            (&["$HOME"], "'$HOME'"),
            (&["a\"b"], "'a\"b'"),
            (&["a'b"], "'a'\"'\"'b'"),
            (
                &["second", "", "first arg", "a'b"],
                "second '' 'first arg' 'a'\"'\"'b'",
            ),
        ];
        for (args, expected) in cases {
            let argv = args
                .iter()
                .map(|arg| (*arg).to_string())
                .collect::<Vec<_>>();
            assert_eq!(format_shell_command(&argv), *expected, "argv: {args:?}");
        }
    }

    #[test]
    fn patch_changes_preserve_sorted_paths_kinds_and_exact_diff_text() {
        let changes = HashMap::from([
            (
                "e-empty-move",
                FileChange::Update {
                    unified_diff: "empty move\n".into(),
                    move_path: Some(PathBuf::new()),
                },
            ),
            (
                "c-update",
                FileChange::Update {
                    unified_diff: "unchanged diff\n".into(),
                    move_path: None,
                },
            ),
            (
                "a-add",
                FileChange::Add {
                    content: "added\n".into(),
                },
            ),
            (
                "d-move",
                FileChange::Update {
                    unified_diff: "moved diff\n".into(),
                    move_path: Some(PathBuf::from("destination")),
                },
            ),
            (
                "b-delete",
                FileChange::Delete {
                    content: "deleted\n".into(),
                },
            ),
        ])
        .into_iter()
        .map(|(path, change)| (PathBuf::from(path), change))
        .collect();

        let projected = convert_patch_changes(&changes);
        assert_eq!(
            projected,
            vec![
                FileUpdateChange {
                    path: "a-add".into(),
                    kind: PatchChangeKind::Add,
                    diff: "added\n".into()
                },
                FileUpdateChange {
                    path: "b-delete".into(),
                    kind: PatchChangeKind::Delete,
                    diff: "deleted\n".into()
                },
                FileUpdateChange {
                    path: "c-update".into(),
                    kind: PatchChangeKind::Update { move_path: None },
                    diff: "unchanged diff\n".into()
                },
                FileUpdateChange {
                    path: "d-move".into(),
                    kind: PatchChangeKind::Update {
                        move_path: Some(PathBuf::from("destination"))
                    },
                    diff: "moved diff\n\n\nMoved to: destination".into()
                },
                FileUpdateChange {
                    path: "e-empty-move".into(),
                    kind: PatchChangeKind::Update {
                        move_path: Some(PathBuf::new())
                    },
                    diff: "empty move\n\n\nMoved to: ".into()
                },
            ]
        );
    }
}
