use crate::TurnContext;
use context_manager::ContextManager;
use context_usage::ContextUsageSkillDetection;
use utils_absolute_path::AbsolutePathBuf;
use protocol::protocol::ThreadContextUsage;
use protocol::protocol::ThreadSkill;

pub(crate) fn set_compact_budget_observation(
    usage: &mut ThreadContextUsage,
    tokens: i64,
    context_window: Option<i64>,
    compact_ratio: f64,
) {
    let window = context_window.filter(|window| *window > 0);
    usage.budget_tokens = window.map(|_| tokens.max(0));
    usage.budget_context_window = window;
    usage.budget_used_percent = window.map(|window|
        ((i128::from(tokens.max(0)) * 100) / i128::from(window)).clamp(0, 100) as i64
    );
    usage.compact_trigger_tokens = window.and_then(|window| {
        config_types::AutoCompactPolicy::resolve(Some(compact_ratio))
            .ok()
            .and_then(|policy| policy.trigger(Some(window)))
            .map(config_types::AutoCompactTrigger::token_count)
    });
}

pub(crate) fn prepared_tool_metadata_bytes(tools: &[serde_json::Value]) -> Option<i64> {
    if tools.is_empty() {
        return Some(0);
    }
    serde_json::to_vec(tools)
        .ok()
        .and_then(|bytes| i64::try_from(bytes.len()).ok())
}

/// Restore only corrected observations, never infer definitions from audit text.
pub(crate) fn registered_tool_metadata_from_rollout(
    items: &[protocol::protocol::RolloutItem],
) -> Option<i64> {
    use protocol::protocol::{EventMsg, RolloutItem, ToolsMetadataSource};
    for item in items.iter().rev() {
        match item {
            RolloutItem::Compacted(_)
            | RolloutItem::EventMsg(EventMsg::ThreadRolledBack(_)) => return None,
            RolloutItem::EventMsg(EventMsg::ThreadContextUsageUpdated(event)) => {
                return (event.usage.tools_metadata_source
                    == Some(ToolsMetadataSource::RegisteredTools))
                    .then_some(event.usage.categories.tools_metadata);
            }
            _ => {}
        }
    }
    None
}

/// Compatibility projection at the existing rollout-read boundary.
pub fn context_usage_from_rollout(items: &[protocol::protocol::RolloutItem]) -> ThreadContextUsage {
    let reconstructed = rollout_api::reconstruct_history_from_rollout(
        items,
        rollout_api::RolloutReconstructionOptions {
            truncation_policy: protocol::protocol::TruncationPolicy::Bytes(usize::MAX),
            summary_prefix: Some(crate::compact::SUMMARY_PREFIX),
        },
    );
    let mut history = ContextManager::new();
    history.replace(reconstructed.history);
    history.set_registered_tool_metadata_bytes(registered_tool_metadata_from_rollout(items));
    // Raw auxiliary facts do not have canonical surviving-turn ownership.
    // On rollback, keep history authoritative and omit these optional hints
    // rather than attribute a removed skill update or compact boundary.
    let has_rollback = items.iter().any(|item| matches!(item,
        protocol::protocol::RolloutItem::EventMsg(
            protocol::protocol::EventMsg::ThreadRolledBack(_)
        )
    ));
    let skills = (!has_rollback).then(|| items.iter().rev().find_map(|item| match item {
        protocol::protocol::RolloutItem::EventMsg(
            protocol::protocol::EventMsg::ThreadSkillsUpdated(event),
        ) => Some(event.skills.as_slice()),
        _ => None,
    })).flatten().unwrap_or(&[]);
    build_thread_context_usage_from_history(
        &history,
        skills,
        (!has_rollback)
            .then(|| crate::session::session::Session::last_compact_window_start_from_rollout(items))
            .flatten(),
    )
}

/// Builds the turn's context usage from the history's per-item byte costs, so
/// the turn path reuses work the `thread/read` snapshot already did.
pub(crate) fn build_thread_context_usage_with_byte_costs(
    history: &ContextManager,
    turn_context: &TurnContext,
    thread_skills: &[ThreadSkill],
    compact_replacement_history_len: Option<usize>,
) -> ThreadContextUsage {
    let total_skills = turn_context
        .turn_skills
        .outcome
        .skills_with_enabled()
        .filter(|(_, enabled)| *enabled)
        .count();
    context_usage::build_thread_context_usage_with_byte_costs(
        history,
        thread_skills,
        Some(ContextUsageSkillDetection {
            outcome: &turn_context.turn_skills.outcome,
            cwd: selected_turn_cwd(turn_context),
            total_count: Some(u32::try_from(total_skills).unwrap_or(u32::MAX)),
        }),
        crate::compact::is_summary_message,
        compact_replacement_history_len,
        history.item_byte_costs(),
    )
}

pub(crate) fn build_thread_context_usage_from_history(
    history: &ContextManager,
    thread_skills: &[ThreadSkill],
    compact_replacement_history_len: Option<usize>,
) -> ThreadContextUsage {
    context_usage::build_thread_context_usage_with_compact_replacement_history(
        history,
        thread_skills,
        None,
        crate::compact::is_summary_message,
        compact_replacement_history_len,
    )
}

/// [`build_thread_context_usage_from_history`] with cached per-item byte costs.
pub(crate) fn build_thread_context_usage_from_history_with_byte_costs(
    history: &ContextManager,
    thread_skills: &[ThreadSkill],
    compact_replacement_history_len: Option<usize>,
) -> ThreadContextUsage {
    context_usage::build_thread_context_usage_with_byte_costs(
        history,
        thread_skills,
        None,
        crate::compact::is_summary_message,
        compact_replacement_history_len,
        history.item_byte_costs(),
    )
}

fn selected_turn_cwd(turn_context: &TurnContext) -> &AbsolutePathBuf {
    turn_context
        .environments
        .turn_environments
        .first()
        .map(|turn_environment| &turn_environment.cwd)
        .unwrap_or(&turn_context.config.cwd)
}

#[cfg(test)]
mod tests {
    use super::*;
    use protocol::protocol::{CompactedItem, EventMsg, RolloutItem, ThreadContextUsageUpdatedEvent, ToolsMetadataSource};
    use serde_json::json;

    #[test]
    fn effective_prepared_definition_set_and_empty_are_not_a_catalog_counter() {
        let tool = |name: &str, description: &str| {
            serde_json::from_value::<tool_service_api::ToolSpec>(json!({
                "type": "function", "name": name, "description": description,
                "strict": false, "parameters": {"type": "object", "properties": {}}
            })).unwrap()
        };
        let first = tool_service_api::create_tools_json_for_responses_api(&[tool("first", "one")]).unwrap();
        let overridden = tool_service_api::create_tools_json_for_responses_api(&[tool("dynamic", "different definition")]).unwrap();
        assert_eq!(prepared_tool_metadata_bytes(&first), Some(serde_json::to_vec(&first).unwrap().len() as i64));
        assert_eq!(prepared_tool_metadata_bytes(&overridden), Some(serde_json::to_vec(&overridden).unwrap().len() as i64));
        assert_ne!(prepared_tool_metadata_bytes(&first), prepared_tool_metadata_bytes(&overridden));
        assert_eq!(prepared_tool_metadata_bytes(&[]), Some(0));
    }

    #[test]
    fn compact_budget_observation_derives_threshold_from_ratio_and_window() {
        let mut usage = context_usage_from_rollout(&[]);

        // ceil(500_000 * 0.9) = 450_000.
        set_compact_budget_observation(&mut usage, 123_456, Some(500_000), 0.9);
        assert_eq!(usage.budget_context_window, Some(500_000));
        assert_eq!(usage.budget_tokens, Some(123_456));
        assert_eq!(usage.budget_used_percent, Some(24));
        assert_eq!(usage.compact_trigger_tokens, Some(450_000));

        // Ratio changes alone move the threshold (ceil, not trunc).
        set_compact_budget_observation(&mut usage, 123_456, Some(500_000), 0.75);
        assert_eq!(usage.compact_trigger_tokens, Some(375_000));

        // A window that is not a multiple of 100 exercises the ceil rounding:
        // 1001 * 0.9 = 900.9 -> 901.
        set_compact_budget_observation(&mut usage, 0, Some(1_001), 0.9);
        assert_eq!(usage.compact_trigger_tokens, Some(901));

        // A missing or non-positive window clears the threshold entirely.
        for window in [None, Some(0), Some(-5)] {
            set_compact_budget_observation(&mut usage, 10, window, 0.9);
            assert_eq!(usage.compact_trigger_tokens, None, "window {window:?}");
            assert_eq!(usage.budget_context_window, None);
            assert_eq!(usage.budget_tokens, None);
            assert_eq!(usage.budget_used_percent, None);
        }
    }

    #[test]
    fn only_new_usage_observations_restore_and_compaction_invalidates_them() {
        let mut usage = context_usage_from_rollout(&[]);
        usage.categories.tools_metadata = 12000; // Legacy field is not a definition fact.
        let event = |usage| RolloutItem::EventMsg(EventMsg::ThreadContextUsageUpdated(ThreadContextUsageUpdatedEvent { usage }));
        assert_eq!(registered_tool_metadata_from_rollout(&[event(usage.clone())]), None);
        usage.tools_metadata_source = Some(ToolsMetadataSource::RegisteredTools);
        usage.categories.tools_metadata = 0;
        let known_empty = event(usage.clone());
        assert_eq!(registered_tool_metadata_from_rollout(&[known_empty.clone()]), Some(0));
        assert_eq!(context_usage_from_rollout(&[known_empty.clone()]).tools_metadata_source, Some(ToolsMetadataSource::RegisteredTools));
        let compact = RolloutItem::Compacted(CompactedItem {
            message: String::new(), replacement_history: Some(vec![]), visible_replacement_history_len: Some(0),
        });
        assert_eq!(registered_tool_metadata_from_rollout(&[known_empty, compact]), None);
        usage.categories.tools_metadata = 19;
        assert_eq!(registered_tool_metadata_from_rollout(&[event(usage)]), Some(19));
    }

    #[test]
    fn rollback_omits_raw_compact_and_skill_hints_from_removed_turns() {
        use protocol::models::{ContentItem, ResponseItem};
        use protocol::protocol::{ThreadRolledBackEvent, ThreadSkillKind, ThreadSkillsUpdatedEvent, TurnStartedEvent};
        let message = |role: &str, text: &str| RolloutItem::ResponseItem(ResponseItem::Message {
            id: None, role: role.into(), phase: None,
            content: vec![ContentItem::InputText { text: text.into() }],
        });
        let start = |id: &str| RolloutItem::EventMsg(EventMsg::TurnStarted(TurnStartedEvent {
            turn_id: id.into(), started_at: None, model_context_window: None,
            collaboration_mode_kind: protocol::config_types::ModeKind::Default,
        }));
        let prefix = vec![start("keep"), message("user", "keep"), message("assistant", "ordinary answer")];
        let mut items = prefix;
        items.extend([
            start("drop"), message("user", "drop"),
            RolloutItem::EventMsg(EventMsg::ThreadSkillsUpdated(ThreadSkillsUpdatedEvent {
                skills: vec![ThreadSkill { name: "removed".into(), path: "/removed/SKILL.md".into(), kind: ThreadSkillKind::Explicit }],
            })),
            RolloutItem::Compacted(CompactedItem {
                message: "removed compact".into(), replacement_history: Some(vec![]),
                visible_replacement_history_len: Some(100),
            }),
            RolloutItem::EventMsg(EventMsg::ThreadRolledBack(ThreadRolledBackEvent { num_turns: 1 })),
        ]);
        // The canonical history owner decides surviving contents. The statistics
        // projection must not override that with auxiliary raw rollout hints.
        let reconstructed = rollout_api::reconstruct_history_from_rollout(&items,
            rollout_api::RolloutReconstructionOptions {
                truncation_policy: protocol::protocol::TruncationPolicy::Bytes(usize::MAX),
                summary_prefix: Some(crate::compact::SUMMARY_PREFIX),
            });
        let mut history = ContextManager::new();
        history.replace(reconstructed.history);
        let expected = build_thread_context_usage_from_history(&history, &[], None);
        let actual = context_usage_from_rollout(&items);
        assert_eq!(actual.categories, expected.categories);
        assert_eq!(actual.loaded_skills.loaded_count, 0);
        assert_eq!(actual.tools_metadata_source, None);
    }
}
