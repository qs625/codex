use std::path::Path;

use permissions_service_api::Policy;
use protocol::config_types::ApprovalsReviewer;
use protocol::config_types::CollaborationMode;
use protocol::config_types::Personality;
use protocol::models::ContentItem;
use protocol::models::PermissionProfile;
use protocol::models::ResponseItem;
use protocol::openai_models::ModelInfo;
use protocol::protocol::AskForApproval;
use protocol::protocol::InitContextSnapshot;
use protocol::protocol::TurnContextItem;

use crate::CollaborationModeInstructions;
use crate::ContextualUserFragment;
use crate::EnvironmentContext;
use crate::ModelSwitchInstructions;
use crate::PermissionsInstructions;
use crate::PersonalitySpecInstructions;
use crate::RealtimeEndInstructions;
use crate::RealtimeStartInstructions;
use crate::RealtimeStartWithInstructions;

/// Previous turn settings needed to decide whether to emit model-visible
/// context updates. This mirrors persisted rollout state without making
/// `codex-context-manager` depend on rollout/session crates.
#[derive(Clone, Copy, Debug)]
pub struct PreviousTurnSettingsView<'a> {
    pub model: &'a str,
    pub realtime_active: Option<bool>,
}

/// Inputs for building model-visible context update items between turns.
pub struct SettingsUpdateInput<'a> {
    pub previous: Option<&'a TurnContextItem>,
    pub current_init_context_snapshot: Option<&'a InitContextSnapshot>,
    pub previous_turn_settings: Option<PreviousTurnSettingsView<'a>>,
    pub include_environment_context: bool,
    pub environment_context: Option<&'a EnvironmentContext>,
    pub shell_name: &'a str,
    pub include_permissions_instructions: bool,
    pub permission_profile: &'a PermissionProfile,
    pub approval_policy: AskForApproval,
    pub approvals_reviewer: ApprovalsReviewer,
    pub exec_policy: &'a Policy,
    pub cwd: &'a Path,
    pub exec_permission_approvals_enabled: bool,
    pub request_permissions_tool_enabled: bool,
    pub include_collaboration_mode_instructions: bool,
    pub collaboration_mode: &'a CollaborationMode,
    pub realtime_active: bool,
    pub experimental_realtime_start_instructions: Option<&'a str>,
    pub personality_feature_enabled: bool,
    pub model_info: &'a ModelInfo,
    pub personality: Option<Personality>,
}

fn build_environment_update_item(input: &SettingsUpdateInput<'_>) -> Option<ResponseItem> {
    if !input.include_environment_context {
        return None;
    }

    let prev = input.previous?;
    let prev_context =
        EnvironmentContext::from_turn_context_item(prev, input.shell_name.to_string());
    let next_context = input.environment_context?;
    if prev_context.equals_except_shell(next_context) {
        return None;
    }

    Some(ContextualUserFragment::into(
        EnvironmentContext::diff_from_turn_context_item(prev, next_context),
    ))
}

fn build_permissions_update_item(input: &SettingsUpdateInput<'_>) -> Option<String> {
    if !input.include_permissions_instructions {
        return None;
    }

    let prev = input.previous?;
    if prev.permission_profile() == *input.permission_profile
        && prev.approval_policy == input.approval_policy
    {
        return None;
    }

    Some(
        PermissionsInstructions::from_permission_profile(
            input.permission_profile,
            input.approval_policy,
            input.approvals_reviewer,
            input.exec_policy,
            input.cwd,
            input.exec_permission_approvals_enabled,
            input.request_permissions_tool_enabled,
        )
        .render(),
    )
}

fn build_collaboration_mode_update_item(input: &SettingsUpdateInput<'_>) -> Option<String> {
    if !input.include_collaboration_mode_instructions {
        return None;
    }

    let prev = input.previous?;
    if prev.collaboration_mode.as_ref() != Some(input.collaboration_mode) {
        // If the next mode has empty developer instructions, this returns None
        // and we emit no update, so prior collaboration instructions remain in
        // the prompt history.
        Some(
            CollaborationModeInstructions::from_collaboration_mode(input.collaboration_mode)?
                .render(),
        )
    } else {
        None
    }
}

pub fn build_realtime_update_item(
    previous: Option<&TurnContextItem>,
    previous_turn_settings: Option<PreviousTurnSettingsView<'_>>,
    realtime_active: bool,
    experimental_realtime_start_instructions: Option<&str>,
) -> Option<String> {
    match (
        previous.and_then(|item| item.realtime_active),
        realtime_active,
    ) {
        (Some(true), false) => Some(RealtimeEndInstructions::new("inactive").render()),
        (Some(false), true) | (None, true) => Some(
            if let Some(instructions) = experimental_realtime_start_instructions {
                RealtimeStartWithInstructions::new(instructions).render()
            } else {
                RealtimeStartInstructions.render()
            },
        ),
        (Some(true), true) | (Some(false), false) => None,
        (None, false) => previous_turn_settings
            .and_then(|settings| settings.realtime_active)
            .filter(|realtime_active| *realtime_active)
            .map(|_| RealtimeEndInstructions::new("inactive").render()),
    }
}

pub fn build_initial_realtime_item(
    previous: Option<&TurnContextItem>,
    previous_turn_settings: Option<PreviousTurnSettingsView<'_>>,
    realtime_active: bool,
    experimental_realtime_start_instructions: Option<&str>,
) -> Option<String> {
    build_realtime_update_item(
        previous,
        previous_turn_settings,
        realtime_active,
        experimental_realtime_start_instructions,
    )
}

fn build_personality_update_item(input: &SettingsUpdateInput<'_>) -> Option<String> {
    if !input.personality_feature_enabled {
        return None;
    }
    let previous = input.previous?;
    if input.model_info.slug != previous.model {
        return None;
    }

    if let Some(personality) = input.personality
        && input.personality != previous.personality
    {
        personality_message_for(input.model_info, personality)
            .map(|message| PersonalitySpecInstructions::new(message).render())
    } else {
        None
    }
}

fn build_init_context_snapshot_update_items(
    previous_snapshot: Option<&InitContextSnapshot>,
    current_snapshot: Option<&InitContextSnapshot>,
) -> (Vec<String>, Option<ResponseItem>) {
    let Some(current_snapshot) = current_snapshot else {
        return (Vec::new(), None);
    };
    let Some(previous_snapshot) = previous_snapshot else {
        return (Vec::new(), None);
    };
    let developer_sections = changed_sections(
        &previous_snapshot.developer_sections,
        &current_snapshot.developer_sections,
    );
    let contextual_user_message = build_contextual_user_message(changed_sections(
        &previous_snapshot.contextual_user_sections,
        &current_snapshot.contextual_user_sections,
    ));
    (developer_sections, contextual_user_message)
}

/// Compare only adjacent snapshots, preserving repeated sections and their order.
/// Deletion does not revoke instructions already in history. If retained sections
/// reorder, restate this group in its current order instead of sending a partial diff.
fn changed_sections(previous: &[String], current: &[String]) -> Vec<String> {
    let mut matched = vec![false; previous.len()];
    let mut last_match = None;
    let mut changed = Vec::new();
    for section in current {
        let index = previous
            .iter()
            .enumerate()
            .position(|(index, old)| !matched[index] && old == section);
        if let Some(index) = index {
            if last_match.is_some_and(|last| index <= last) {
                return current.to_vec();
            }
            matched[index] = true;
            last_match = Some(index);
        } else {
            changed.push(section.clone());
        }
    }
    changed
}

pub fn personality_message_for(model_info: &ModelInfo, personality: Personality) -> Option<String> {
    model_info
        .model_messages
        .as_ref()
        .and_then(|spec| spec.get_personality_message(Some(personality)))
        .filter(|message| !message.is_empty())
}

pub fn build_model_instructions_update_item(
    previous_turn_settings: Option<PreviousTurnSettingsView<'_>>,
    model_info: &ModelInfo,
    personality: Option<Personality>,
) -> Option<String> {
    let previous_turn_settings = previous_turn_settings?;
    if previous_turn_settings.model == model_info.slug {
        return None;
    }

    let model_instructions = model_info.get_model_instructions(personality);
    if model_instructions.is_empty() {
        return None;
    }

    Some(ModelSwitchInstructions::new(model_instructions).render())
}

pub fn build_developer_update_item(text_sections: Vec<String>) -> Option<ResponseItem> {
    build_text_message("developer", text_sections)
}

pub fn build_contextual_user_message(text_sections: Vec<String>) -> Option<ResponseItem> {
    build_text_message("user", text_sections)
}

fn build_text_message(role: &str, text_sections: Vec<String>) -> Option<ResponseItem> {
    if text_sections.is_empty() {
        return None;
    }

    let content = text_sections
        .into_iter()
        .map(|text| ContentItem::InputText { text })
        .collect();

    Some(ResponseItem::Message {
        id: None,
        role: role.to_string(),
        content,
        phase: None,
    })
}

pub fn build_settings_update_items(input: SettingsUpdateInput<'_>) -> Vec<ResponseItem> {
    // TODO(ccunningham): build_settings_update_items still does not cover every
    // model-visible item emitted by build_initial_context. Persist the remaining
    // inputs or add explicit replay events so fork/resume can diff everything
    // deterministically.
    let environment_update_item = build_environment_update_item(&input);
    let (init_context_developer_sections, init_context_user_message) =
        build_init_context_snapshot_update_items(
            input
                .previous
                .and_then(|item| item.init_context_snapshot.as_ref()),
            input.current_init_context_snapshot,
        );
    let mut developer_update_sections: Vec<String> = [
        // Keep model-switch instructions first so model-specific guidance is
        // read before any other context diffs on this turn.
        build_model_instructions_update_item(
            input.previous_turn_settings,
            input.model_info,
            input.personality,
        ),
        build_permissions_update_item(&input),
        build_collaboration_mode_update_item(&input),
        build_realtime_update_item(
            input.previous,
            input.previous_turn_settings,
            input.realtime_active,
            input.experimental_realtime_start_instructions,
        ),
        build_personality_update_item(&input),
    ]
    .into_iter()
    .flatten()
    .collect();
    developer_update_sections.extend(init_context_developer_sections);

    let mut items = Vec::with_capacity(3);
    if let Some(developer_message) = build_developer_update_item(developer_update_sections) {
        items.push(developer_message);
    }
    if let Some(contextual_user_message) = init_context_user_message {
        items.push(contextual_user_message);
    }
    if let Some(contextual_user_message) = environment_update_item {
        items.push(contextual_user_message);
    }
    items
}

#[cfg(test)]
mod tests {
    use super::build_init_context_snapshot_update_items;
    use super::changed_sections;
    use protocol::protocol::InitContextSnapshot;

    #[test]
    fn snapshot_updates_isolate_developer_user_and_display_changes() {
        let previous = InitContextSnapshot {
            developer_sections: vec!["role".into(), "skills".into()],
            contextual_user_sections: vec!["project".into()],
            ..Default::default()
        };
        let mut current = previous.clone();
        current.contextual_user_sections = vec!["new project".into()];
        let (developer, user) =
            build_init_context_snapshot_update_items(Some(&previous), Some(&current));
        assert!(developer.is_empty());
        assert_eq!(
            user,
            super::build_contextual_user_message(vec!["new project".into()])
        );

        current.developer_sections[0] = "new role".into();
        let (developer, user) =
            build_init_context_snapshot_update_items(Some(&previous), Some(&current));
        assert_eq!(developer, vec!["new role"]);
        assert!(user.is_some());

        current = previous.clone();
        current.developer_sections = vec!["skills".into(), "role".into()];
        let (developer, user) =
            build_init_context_snapshot_update_items(Some(&previous), Some(&current));
        assert_eq!(developer, current.developer_sections);
        assert!(user.is_none());

        current = previous.clone();
        current.prepared_display_item = Some(protocol::items::InjectedContextItem {
            id: "display".into(),
            kind: None,
            injection_reason: None,
            title: "display".into(),
            preview: String::new(),
            sections: Vec::new(),
        });
        current.assembly = Some(protocol::protocol::InjectedContextEnvelope {
            id: "assembly".into(),
            injection_reason: None,
            sections: Vec::new(),
        });
        assert_eq!(
            build_init_context_snapshot_update_items(Some(&previous), Some(&current)),
            (Vec::new(), None)
        );
        for (previous, current) in [(None, Some(&current)), (Some(&current), None), (None, None)] {
            assert_eq!(
                build_init_context_snapshot_update_items(previous, current),
                (Vec::new(), None)
            );
        }
    }

    #[test]
    fn section_updates_preserve_changes_occurrences_and_order() {
        let cases: &[(&[&str], &[&str], &[&str])] = &[
            (&["role", "skills"], &["role", "skills"], &[]),
            (&["role", "skills"], &["new role", "skills"], &["new role"]),
            (
                &["role", "skills"],
                &["role", "new skills"],
                &["new skills"],
            ),
            (&["A"], &["B"], &["B"]),
            (&["B"], &["A"], &["A"]),
            (&["A"], &["A", "A"], &["A"]),
            (&["A", "A"], &["A"], &[]),
            (&["A", "B"], &["B"], &[]),
            (&["B"], &["A", "B"], &["A"]),
            (&["A"], &[], &[]),
            (&[], &["A"], &["A"]),
            (&["A", "B"], &["X", "A", "Y", "B"], &["X", "Y"]),
            (&["A", "B"], &["B", "A"], &["B", "A"]),
            (&["A", "B", "C"], &["C", "X", "A"], &["C", "X", "A"]),
            (&["A", "B", "A"], &["A", "A", "B"], &["A", "A", "B"]),
        ];
        for (previous, current, expected) in cases {
            let strings = |items: &[&str]| {
                items
                    .iter()
                    .map(std::string::ToString::to_string)
                    .collect::<Vec<_>>()
            };
            assert_eq!(
                changed_sections(&strings(previous), &strings(current)),
                strings(expected),
                "{previous:?} -> {current:?}"
            );
        }
    }
}
