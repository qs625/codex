use chrono::DateTime;
use protocol::items::TurnItem;
use protocol::protocol::EventMsg;
use protocol::protocol::RolloutItem;
use protocol::protocol::ThreadSkill;
use thread_service_api::LiveThreadPresentationSnapshot;
use thread_store_api::StoredThread;

pub(crate) fn presentation_from_stored_thread(
    stored_thread: &StoredThread,
) -> LiveThreadPresentationSnapshot {
    LiveThreadPresentationSnapshot {
        forked_from_id: stored_thread.forked_from_id,
        preview: stored_thread.preview.clone(),
        name: stored_thread.name.clone(),
        created_at: stored_thread.created_at.timestamp(),
        updated_at: stored_thread.updated_at.timestamp(),
        cli_version: stored_thread.cli_version.clone(),
        git_info: stored_thread.git_info.clone(),
        skills: stored_thread.skills.clone(),
    }
}

pub(crate) fn hydrate_presentation_from_rollout_items(
    presentation: &mut LiveThreadPresentationSnapshot,
    items: &[RolloutItem],
) {
    for item in items {
        match item {
            RolloutItem::SessionMeta(meta) => {
                if presentation.forked_from_id.is_none() {
                    presentation.forked_from_id = meta.meta.forked_from_id;
                }
                if presentation.created_at == 0
                    && let Ok(created_at) = DateTime::parse_from_rfc3339(&meta.meta.timestamp)
                {
                    presentation.created_at = created_at.timestamp();
                }
                if presentation.cli_version.is_empty() && !meta.meta.cli_version.is_empty() {
                    presentation.cli_version.clone_from(&meta.meta.cli_version);
                }
                if presentation.git_info.is_none() {
                    presentation.git_info.clone_from(&meta.git);
                }
            }
            RolloutItem::EventMsg(EventMsg::SessionConfigured(event)) => {
                if presentation.forked_from_id.is_none() {
                    presentation.forked_from_id = event.forked_from_id;
                }
                if presentation.name.is_none() {
                    presentation.name.clone_from(&event.thread_name);
                }
            }
            RolloutItem::EventMsg(EventMsg::UserMessage(event))
                if presentation.preview.is_empty() =>
            {
                let message = event.message.trim();
                if !message.is_empty() {
                    presentation.preview = message.to_string();
                }
            }
            RolloutItem::EventMsg(EventMsg::ItemCompleted(event))
                if presentation.preview.is_empty() =>
            {
                if let TurnItem::UserMessage(item) = &event.item {
                    let message = item.message();
                    if !message.trim().is_empty() {
                        presentation.preview = message.trim().to_string();
                    }
                }
            }
            RolloutItem::EventMsg(EventMsg::ThreadSkillsUpdated(event)) => {
                presentation.skills.clone_from(&event.skills);
            }
            _ => {}
        }
    }
}

pub(crate) fn apply_live_rollout_items_to_presentation(
    presentation: &mut LiveThreadPresentationSnapshot,
    items: &[RolloutItem],
) {
    for item in items {
        match item {
            RolloutItem::EventMsg(EventMsg::UserMessage(event))
                if presentation.preview.is_empty() =>
            {
                let message = event.message.trim();
                if !message.is_empty() {
                    presentation.preview = message.to_string();
                }
            }
            RolloutItem::EventMsg(EventMsg::ItemCompleted(event))
                if presentation.preview.is_empty() =>
            {
                if let TurnItem::UserMessage(item) = &event.item {
                    let message = item.message();
                    if !message.trim().is_empty() {
                        presentation.preview = message.trim().to_string();
                    }
                }
            }
            RolloutItem::EventMsg(EventMsg::ThreadSkillsUpdated(event)) => {
                presentation.skills.clone_from(&event.skills);
            }
            _ => {}
        }
    }
}

pub(crate) fn replace_live_fields_from_rollout_items<'a>(
    presentation: &mut LiveThreadPresentationSnapshot,
    items: impl IntoIterator<Item = &'a RolloutItem>,
) {
    struct TurnPresentation {
        id: String,
        message: String,
        skills_after: Option<Vec<ThreadSkill>>,
    }

    let mut base_skills: Option<Vec<ThreadSkill>> = None;
    let mut current_skills: Option<Vec<ThreadSkill>> = None;
    let mut turns: Vec<TurnPresentation> = Vec::new();
    let mut current_turn_id: Option<String> = None;
    let mut pending_turn_skills: Option<(String, Vec<ThreadSkill>)> = None;
    let mut synthetic_turn_index = 0usize;
    let mut saw_user_message = false;
    let mut saw_skills = false;

    for item in items {
        let user_message = match item {
            RolloutItem::EventMsg(EventMsg::ItemCompleted(event)) => match &event.item {
                TurnItem::UserMessage(item) => Some((Some(event.turn_id.clone()), item.message())),
                _ => None,
            },
            RolloutItem::EventMsg(EventMsg::UserMessage(event)) => {
                Some((current_turn_id.clone(), event.message.clone()))
            }
            _ => None,
        };
        if let Some((turn_id, message)) = user_message {
            let turn_id = turn_id.unwrap_or_else(|| {
                let id = format!("legacy-{synthetic_turn_index}");
                synthetic_turn_index = synthetic_turn_index.saturating_add(1);
                id
            });
            if let Some(turn) = turns.iter_mut().rev().find(|turn| turn.id == turn_id) {
                if !message.trim().is_empty() {
                    turn.message = message.trim().to_string();
                }
            } else {
                saw_user_message = true;
                turns.push(TurnPresentation {
                    id: turn_id,
                    message: message.trim().to_string(),
                    skills_after: current_skills.clone(),
                });
            }
            if pending_turn_skills
                .as_ref()
                .is_some_and(|(pending_turn_id, _)| {
                    turns.last().is_some_and(|turn| turn.id == *pending_turn_id)
                })
            {
                pending_turn_skills = None;
            }
            continue;
        }

        match item {
            RolloutItem::TurnContext(context) => {
                current_turn_id.clone_from(&context.turn_id);
            }
            RolloutItem::EventMsg(EventMsg::TurnStarted(event)) => {
                current_turn_id = Some(event.turn_id.clone());
            }
            RolloutItem::EventMsg(EventMsg::ThreadSkillsUpdated(event)) => {
                saw_skills = true;
                current_skills = Some(event.skills.clone());
                if let Some(turn_id) = current_turn_id.as_ref() {
                    if let Some(turn) = turns.iter_mut().rev().find(|turn| turn.id == *turn_id) {
                        turn.skills_after.clone_from(&current_skills);
                    } else {
                        pending_turn_skills = Some((turn_id.clone(), event.skills.clone()));
                    }
                } else {
                    base_skills.clone_from(&current_skills);
                }
            }
            RolloutItem::EventMsg(EventMsg::ThreadRolledBack(event)) => {
                let rollback_count = usize::try_from(event.num_turns).unwrap_or(usize::MAX);
                turns.truncate(turns.len().saturating_sub(rollback_count));
                current_skills = turns
                    .last()
                    .and_then(|turn| turn.skills_after.clone())
                    .or_else(|| base_skills.clone());
                current_turn_id = None;
                pending_turn_skills = None;
            }
            RolloutItem::EventMsg(EventMsg::TurnComplete(_) | EventMsg::TurnAborted(_)) => {
                current_turn_id = None;
                pending_turn_skills = None;
            }
            _ => {}
        }
    }

    if saw_user_message {
        presentation.preview = turns
            .iter()
            .map(|turn| turn.message.trim())
            .find(|message| !message.is_empty())
            .unwrap_or_default()
            .to_string();
    }
    if saw_skills {
        presentation.skills = current_skills.unwrap_or_default();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use protocol::ThreadId;
    use protocol::items::UserMessageItem;
    use protocol::protocol::ItemCompletedEvent;
    use protocol::protocol::ThreadRolledBackEvent;
    use protocol::protocol::ThreadSkillKind;
    use protocol::protocol::ThreadSkillsUpdatedEvent;
    use protocol::protocol::TurnStartedEvent;
    use protocol::user_input::UserInput;

    fn turn_started(turn_id: &str) -> RolloutItem {
        RolloutItem::EventMsg(EventMsg::TurnStarted(TurnStartedEvent {
            turn_id: turn_id.to_string(),
            started_at: None,
            model_context_window: None,
            collaboration_mode_kind: Default::default(),
        }))
    }

    fn user_message(turn_id: &str, message: &str) -> RolloutItem {
        RolloutItem::EventMsg(EventMsg::ItemCompleted(ItemCompletedEvent {
            thread_id: ThreadId::default(),
            turn_id: turn_id.to_string(),
            item: TurnItem::UserMessage(UserMessageItem::new(&[UserInput::Text {
                text: message.to_string(),
                text_elements: Vec::new(),
            }])),
            completed_at_ms: 0,
        }))
    }

    fn skills(name: &str) -> RolloutItem {
        RolloutItem::EventMsg(EventMsg::ThreadSkillsUpdated(ThreadSkillsUpdatedEvent {
            skills: vec![ThreadSkill {
                name: name.to_string(),
                path: format!("/tmp/{name}/SKILL.md"),
                kind: ThreadSkillKind::Explicit,
            }],
        }))
    }

    #[test]
    fn rollback_rebuilds_preview_and_skills_from_visible_turns() {
        let first_skills = vec![ThreadSkill {
            name: "first".to_string(),
            path: "/tmp/first/SKILL.md".to_string(),
            kind: ThreadSkillKind::Explicit,
        }];
        let items = vec![
            turn_started("turn-1"),
            skills("first"),
            user_message("turn-1", "first turn"),
            turn_started("turn-2"),
            skills("second"),
            user_message("turn-2", "second turn"),
            RolloutItem::EventMsg(EventMsg::ThreadRolledBack(ThreadRolledBackEvent {
                num_turns: 1,
            })),
        ];
        let mut presentation = LiveThreadPresentationSnapshot {
            preview: "stale preview".to_string(),
            skills: vec![ThreadSkill {
                name: "stale".to_string(),
                path: "/tmp/stale/SKILL.md".to_string(),
                kind: ThreadSkillKind::Explicit,
            }],
            ..Default::default()
        };

        replace_live_fields_from_rollout_items(&mut presentation, &items);

        assert_eq!(presentation.preview, "first turn");
        assert_eq!(presentation.skills, first_skills);
    }

    #[test]
    fn live_append_uses_typed_user_item_for_preview() {
        let mut presentation = LiveThreadPresentationSnapshot::default();

        apply_live_rollout_items_to_presentation(
            &mut presentation,
            &[user_message("turn-1", "typed user prompt")],
        );

        assert_eq!(presentation.preview, "typed user prompt");
    }

    #[test]
    fn rollback_past_all_turns_clears_turn_owned_presentation_fields() {
        let items = vec![
            turn_started("turn-1"),
            skills("only"),
            user_message("turn-1", "only turn"),
            RolloutItem::EventMsg(EventMsg::ThreadRolledBack(ThreadRolledBackEvent {
                num_turns: 99,
            })),
        ];
        let mut presentation = LiveThreadPresentationSnapshot::default();

        replace_live_fields_from_rollout_items(&mut presentation, &items);

        assert!(presentation.preview.is_empty());
        assert!(presentation.skills.is_empty());
    }

    /// Session bootstrap derives the thread title and the stored presentation
    /// from the same `include_history = false` head read. Both must report the
    /// same stored facts for that thread.
    #[test]
    fn stored_thread_supplies_presentation_and_title_from_one_snapshot() {
        let forked_from_id = ThreadId::default();
        let git_info = protocol::protocol::GitInfo {
            commit_hash: Some(protocol::protocol::GitSha::new("abc123")),
            branch: Some("feature/one-read".to_string()),
            repository_url: Some("https://example.com/repo.git".to_string()),
        };
        let skills = vec![ThreadSkill {
            name: "skill-one".to_string(),
            path: "/tmp/skill-one/SKILL.md".to_string(),
            kind: ThreadSkillKind::Explicit,
        }];
        let stored = StoredThread {
            thread_id: ThreadId::default(),
            rollout_path: None,
            forked_from_id: Some(forked_from_id),
            preview: "first user message".to_string(),
            name: Some("renamed thread".to_string()),
            model_provider: "test-provider".to_string(),
            model: None,
            reasoning_effort: None,
            created_at: chrono::DateTime::from_timestamp(1_700_000_000, 0)
                .expect("valid created_at"),
            updated_at: chrono::DateTime::from_timestamp(1_700_000_100, 0)
                .expect("valid updated_at"),
            archived_at: None,
            cwd: std::path::PathBuf::from("/tmp"),
            cli_version: "9.9.9".to_string(),
            source: Default::default(),
            thread_source: None,
            root_thread_mode: None,
            system_thread: None,
            agent_nickname: None,
            agent_role: None,
            agent_role_description: None,
            agent_role_instructions: None,
            agent_path: None,
            git_info: Some(git_info),
            approval_mode: Default::default(),
            sandbox_policy: protocol::protocol::SandboxPolicy::new_read_only_policy(),
            token_usage: None,
            first_user_message: None,
            thread_status: None,
            skills: skills.clone(),
            history: None,
        };

        let presentation = presentation_from_stored_thread(&stored);
        assert_eq!(presentation.name.as_deref(), Some("renamed thread"));
        assert_eq!(presentation.preview, "first user message");
        assert_eq!(presentation.created_at, 1_700_000_000);
        assert_eq!(presentation.updated_at, 1_700_000_100);
        assert_eq!(presentation.cli_version, "9.9.9");
        assert_eq!(presentation.forked_from_id, Some(forked_from_id));
        let stored_git = presentation
            .git_info
            .as_ref()
            .expect("presentation must carry stored git info");
        assert_eq!(
            stored_git.commit_hash.as_ref().map(|sha| sha.0.as_str()),
            Some("abc123")
        );
        assert_eq!(stored_git.branch.as_deref(), Some("feature/one-read"));
        assert_eq!(
            stored_git.repository_url.as_deref(),
            Some("https://example.com/repo.git")
        );
        assert_eq!(presentation.skills, skills);

        // The title derivation reads the same snapshot and trims it.
        let title = crate::session::thread_title_from_stored_thread(&stored);
        assert_eq!(title.as_deref(), Some("renamed thread"));
    }

    #[test]
    fn thread_title_trims_padding_and_rejects_blank_or_missing_names() {
        let mut stored = StoredThread {
            thread_id: ThreadId::default(),
            rollout_path: None,
            forked_from_id: None,
            preview: String::new(),
            name: None,
            model_provider: "test-provider".to_string(),
            model: None,
            reasoning_effort: None,
            created_at: chrono::DateTime::from_timestamp(1_700_000_000, 0)
                .expect("valid created_at"),
            updated_at: chrono::DateTime::from_timestamp(1_700_000_100, 0)
                .expect("valid updated_at"),
            archived_at: None,
            cwd: std::path::PathBuf::from("/tmp"),
            cli_version: String::new(),
            source: Default::default(),
            thread_source: None,
            root_thread_mode: None,
            system_thread: None,
            agent_nickname: None,
            agent_role: None,
            agent_role_description: None,
            agent_role_instructions: None,
            agent_path: None,
            git_info: None,
            approval_mode: Default::default(),
            sandbox_policy: protocol::protocol::SandboxPolicy::new_read_only_policy(),
            token_usage: None,
            first_user_message: None,
            thread_status: None,
            skills: Vec::new(),
            history: None,
        };

        // Padded names are trimmed.
        stored.name = Some("  padded  ".to_string());
        assert_eq!(
            crate::session::thread_title_from_stored_thread(&stored).as_deref(),
            Some("padded")
        );

        // Whitespace-only names are rejected.
        stored.name = Some("   ".to_string());
        assert_eq!(crate::session::thread_title_from_stored_thread(&stored), None);

        // Missing names are rejected.
        stored.name = None;
        assert_eq!(crate::session::thread_title_from_stored_thread(&stored), None);
    }
}
