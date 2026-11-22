use protocol::items::InjectedContextItem;
use protocol::items::InjectedContextKind;
use protocol::items::InjectedContextSection;
use protocol::protocol::InitContextSnapshot;
use protocol::protocol::InjectedContextEnvelope;
use protocol::protocol::RolloutItem;
use uuid::Uuid;

const LEGACY_INIT_CONTEXT_NAMESPACE: Uuid =
    Uuid::from_u128(0x7b1f_54c6_804f_4a66_925a_d2d0_2159_56b7);

/// Ensures a legacy text-only init-context snapshot has the same typed display
/// identity used by current rollouts.
///
/// The identity is derived from the exact ordered legacy sections. Empty
/// snapshots are intentionally left unchanged, and already-typed snapshots are
/// never rewritten.
pub(crate) fn ensure_legacy_init_context_snapshot(
    snapshot: &mut InitContextSnapshot,
) -> Option<InjectedContextItem> {
    if let Some(item) = snapshot.prepared_display_item.as_ref() {
        return Some(item.clone());
    }
    if snapshot.developer_sections.is_empty() && snapshot.contextual_user_sections.is_empty() {
        return None;
    }

    let context_id = legacy_init_context_id(snapshot);
    let sections = snapshot
        .developer_sections
        .iter()
        .map(|text| ("developer", text))
        .chain(
            snapshot
                .contextual_user_sections
                .iter()
                .map(|text| ("user", text)),
        )
        .enumerate()
        .map(|(order, (channel, text))| InjectedContextSection {
            id: Some(format!("{context_id}:{order}")),
            kind: "other".to_string(),
            channel: Some(channel.to_string()),
            placement: Some("initialContext".to_string()),
            order: Some(order as u32),
            label: codex_turn_items::injected_context_section_label(channel, text).to_string(),
            text: text.clone(),
            structured: None,
        })
        .collect::<Vec<_>>();
    let context = InjectedContextItem {
        id: context_id.clone(),
        kind: Some(InjectedContextKind::Initialization),
        injection_reason: Some("initialization".to_string()),
        title: "Initialization Context".to_string(),
        preview: format!(
            "{} legacy context sections captured at initialization",
            sections.len()
        ),
        sections: sections.clone(),
    };
    snapshot.prepared_display_item = Some(context.clone());
    // Keep only the envelope identity: the prepared display item already owns
    // this payload, so persisting the sections twice would double the bytes.
    snapshot.assembly = Some(InjectedContextEnvelope {
        id: context_id,
        injection_reason: Some("initialization".to_string()),
        sections: Vec::new(),
    });
    Some(context)
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct LegacyInitContextDisplayFact {
    pub turn_id: String,
    pub item: InjectedContextItem,
}

/// Applies the compatibility projection atomically to an owned history/display
/// snapshot and returns the exact display facts derived from upgraded legacy
/// snapshots. It does not mutate persisted rollout facts or invent lifecycle
/// timestamps.
pub fn project_legacy_init_context(items: &mut [RolloutItem]) -> Vec<LegacyInitContextDisplayFact> {
    let mut facts = Vec::new();
    for rollout_item in items {
        let projected = match rollout_item {
            RolloutItem::TurnContext(context) => {
                let turn_id = context
                    .turn_id
                    .clone()
                    .filter(|turn_id| !turn_id.is_empty());
                context.init_context_snapshot.as_mut().and_then(|snapshot| {
                    if snapshot.prepared_display_item.is_some() {
                        return None;
                    }
                    ensure_legacy_init_context_snapshot(snapshot)
                        .and_then(|item| turn_id.map(|turn_id| (turn_id, item)))
                })
            }
            _ => None,
        };
        if let Some((turn_id, item)) = projected {
            facts.push(LegacyInitContextDisplayFact { turn_id, item });
        }
    }
    facts
}

/// Read-only probe: whether [`project_legacy_init_context`] would report a
/// display fact for this slice. Callers use it to skip materializing a shared
/// snapshot.
///
/// This mirrors the fact-producing condition, not the projection's side
/// effects: a snapshot whose turn id is empty is still rewritten by
/// [`project_legacy_init_context`] but yields no fact, and this probe reports
/// `false` for it. Do not use this probe to decide whether an in-place snapshot
/// rewrite is required.
pub fn legacy_init_context_needs_upgrade(items: &[&RolloutItem]) -> bool {
    items.iter().any(|item| {
        let RolloutItem::TurnContext(context) = item else {
            return false;
        };
        // `project_legacy_init_context` only reports a fact when a turn id
        // exists, so an unidentifiable snapshot never materializes anything.
        if context.turn_id.as_deref().is_none_or(str::is_empty) {
            return false;
        }
        let Some(snapshot) = context.init_context_snapshot.as_ref() else {
            return false;
        };
        snapshot.prepared_display_item.is_none()
            && (!snapshot.developer_sections.is_empty()
                || !snapshot.contextual_user_sections.is_empty())
    })
}

fn legacy_init_context_id(snapshot: &InitContextSnapshot) -> String {
    let mut identity = b"morpheus.legacy-init-context.v1\0".to_vec();
    for (channel, sections) in [
        (b'd', snapshot.developer_sections.as_slice()),
        (b'u', snapshot.contextual_user_sections.as_slice()),
    ] {
        for text in sections {
            identity.push(channel);
            identity.extend_from_slice(&(text.len() as u64).to_be_bytes());
            identity.extend_from_slice(text.as_bytes());
        }
    }
    Uuid::new_v5(&LEGACY_INIT_CONTEXT_NAMESPACE, &identity).to_string()
}

#[cfg(test)]
mod tests {
    use super::*;
    use protocol::config_types::ReasoningSummary;
    use protocol::protocol::AskForApproval;
    use protocol::protocol::SandboxPolicy;
    use protocol::protocol::TurnContextItem;
    use std::path::PathBuf;

    fn legacy_snapshot() -> InitContextSnapshot {
        InitContextSnapshot {
            developer_sections: vec!["developer one".to_string(), "developer two".to_string()],
            contextual_user_sections: vec!["user one".to_string()],
            ..Default::default()
        }
    }

    fn turn_context_item(turn_id: &str, snapshot: InitContextSnapshot) -> TurnContextItem {
        TurnContextItem {
            turn_id: Some(turn_id.to_string()),
            trace_id: None,
            cwd: PathBuf::from("/tmp"),
            current_date: None,
            timezone: None,
            approval_policy: AskForApproval::Never,
            sandbox_policy: SandboxPolicy::DangerFullAccess,
            permission_profile: None,
            network: None,
            file_system_sandbox_policy: None,
            model: "test-model".to_string(),
            personality: None,
            collaboration_mode: None,
            realtime_active: None,
            effort: None,
            summary: ReasoningSummary::Auto,
            user_instructions: None,
            developer_instructions: None,
            init_context_snapshot: Some(snapshot),
            final_output_json_schema: None,
            truncation_policy: None,
        }
    }

    #[test]
    fn legacy_snapshot_upgrade_is_deterministic_and_preserves_exact_sections() {
        let mut first = legacy_snapshot();
        let mut second = legacy_snapshot();

        let first_item =
            ensure_legacy_init_context_snapshot(&mut first).expect("legacy display item");
        let second_item =
            ensure_legacy_init_context_snapshot(&mut second).expect("legacy display item");

        assert_eq!(first_item, second_item);
        assert_eq!(
            first_item
                .sections
                .iter()
                .map(|section| section.text.as_str())
                .collect::<Vec<_>>(),
            ["developer one", "developer two", "user one"]
        );
        assert_eq!(
            first.assembly.as_ref().map(|assembly| assembly.id.as_str()),
            Some(first_item.id.as_str())
        );
    }

    #[test]
    fn projection_returns_one_matching_display_fact_and_is_idempotent() {
        let mut items = vec![RolloutItem::TurnContext(turn_context_item(
            "turn-1",
            legacy_snapshot(),
        ))];
        let facts = project_legacy_init_context(&mut items);
        let prepared_id = items.iter().find_map(|item| match item {
            RolloutItem::TurnContext(context) => context
                .init_context_snapshot
                .as_ref()
                .and_then(|snapshot| snapshot.prepared_display_item.as_ref())
                .map(|item| item.id.clone()),
            _ => None,
        });
        let repeated_facts = project_legacy_init_context(&mut items);

        assert_eq!(repeated_facts, Vec::new());
        let snapshot = items.iter().find_map(|item| match item {
            RolloutItem::TurnContext(context) => context.init_context_snapshot.as_ref(),
            _ => None,
        });
        let prepared = snapshot
            .and_then(|snapshot| snapshot.prepared_display_item.as_ref())
            .expect("prepared item");
        assert_eq!(facts.len(), 1);
        assert_eq!(facts[0].turn_id, "turn-1");
        assert_eq!(facts[0].item.id, prepared.id);
        assert_eq!(prepared_id.as_deref(), Some(prepared.id.as_str()));
    }

    #[test]
    fn empty_and_typed_snapshots_are_not_rewritten() {
        let mut empty = InitContextSnapshot::default();
        assert!(ensure_legacy_init_context_snapshot(&mut empty).is_none());
        assert!(empty.is_empty());

        let mut typed = legacy_snapshot();
        let existing =
            ensure_legacy_init_context_snapshot(&mut typed).expect("initial typed projection");
        typed
            .developer_sections
            .push("later legacy text".to_string());
        assert_eq!(
            ensure_legacy_init_context_snapshot(&mut typed),
            Some(existing)
        );

        let expected = typed.clone();
        let mut typed_items = vec![RolloutItem::TurnContext(turn_context_item(
            "typed-turn",
            typed,
        ))];
        assert!(project_legacy_init_context(&mut typed_items).is_empty());
        assert!(matches!(
            &typed_items[0],
            RolloutItem::TurnContext(context)
                if context.init_context_snapshot.as_ref() == Some(&expected)
        ));
    }

    #[test]
    fn read_only_upgrade_probe_matches_projection_for_every_shape() {
        let cases: Vec<(&str, RolloutItem)> = vec![
            ("legacy", RolloutItem::TurnContext(turn_context_item(
                "turn-legacy",
                legacy_snapshot(),
            ))),
            (
                "empty",
                RolloutItem::TurnContext(turn_context_item(
                    "turn-empty",
                    InitContextSnapshot::default(),
                )),
            ),
            (
                "typed",
                RolloutItem::TurnContext(turn_context_item("turn-typed", {
                    let mut snapshot = legacy_snapshot();
                    ensure_legacy_init_context_snapshot(&mut snapshot);
                    snapshot
                })),
            ),
            (
                "no-snapshot",
                RolloutItem::TurnContext(TurnContextItem {
                    init_context_snapshot: None,
                    ..turn_context_item("turn-none", InitContextSnapshot::default())
                }),
            ),
            (
                "not-turn-context",
                RolloutItem::EventMsg(protocol::protocol::EventMsg::ContextCompacted(
                    protocol::protocol::ContextCompactedEvent {},
                )),
            ),
        ];
        for (name, item) in cases {
            let refs = [&item];
            let probed = legacy_init_context_needs_upgrade(&refs);
            let mut owned = vec![item];
            let projected = !project_legacy_init_context(&mut owned).is_empty();
            assert_eq!(probed, projected, "probe/projection mismatch for {name}");
        }
    }
}
