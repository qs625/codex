use super::*;

#[test]
fn compact_coverage_uses_last_successful_baseline_and_preserves_explicit_exclusion() {
    let reasoning = ResponseItem::Reasoning {
        id: "opaque".into(), summary: vec![], content: None,
        encrypted_content: Some("x".repeat(900)),
    };
    let user = user_input_text_msg("next turn");
    let mut history = create_history_with_items(vec![reasoning.clone(), user]);
    let old_reasoning = estimate_item_token_count(&reasoning);
    for baseline in [100, 200, 300] {
        let call_id = format!("local-{baseline}");
        let call = ResponseItem::FunctionCall {
            id: None, namespace: None, name: "tool".into(), arguments: "{}".into(), call_id: call_id.clone(),
        };
        let local = ResponseItem::FunctionCallOutput {
            call_id, output: FunctionCallOutputPayload::from_text("local tool result".into()),
        };
        history.record_items([&call], TruncationPolicy::Tokens(10000));
        history.update_token_info(&TokenUsage { total_tokens: baseline, ..Default::default() }, Some(1000));
        history.record_items([&local], TruncationPolicy::Tokens(10000));
        for coverage in [None, Some(true), Some(false)] {
            let usage = history.token_usage_estimate_for_model_input_with_coverage(coverage, true);
            let compensation = if coverage == Some(false) { old_reasoning } else { 0 };
            assert_eq!(usage.added_reasoning_tokens, compensation);
            assert_eq!(usage.total_tokens, baseline + estimate_item_token_count(&local) + compensation);
            assert_eq!(usage.server_reasoning_coverage, coverage);
        }
        assert_eq!(history.token_usage_estimate_for_model_input_with_coverage(Some(false), false)
            .added_reasoning_tokens, 0);
    }
    // A compact replacement is a local projection, never an API baseline with
    // proved excluded reasoning. Old compensation must not survive it.
    history.replace(vec![user_input_text_msg("compact summary")]);
    history.set_recomputed_token_info(TokenUsageInfo {
        total_token_usage: TokenUsage::default(),
        last_token_usage: TokenUsage { total_tokens: 40, ..Default::default() },
        model_context_window: Some(1000),
    });
    for coverage in [None, Some(true), Some(false)] {
        let usage = history.token_usage_estimate_for_model_input_with_coverage(coverage, true);
        assert_eq!(usage.total_tokens, 40);
        assert_eq!(usage.added_reasoning_tokens, 0);
    }
}

#[test]
fn local_usage_keeps_reasoning_origin_after_boundary_invalidation() {
    let reasoning = ResponseItem::Reasoning {
        id: "r".into(),
        summary: vec![],
        content: None,
        encrypted_content: Some("x".repeat(900)),
    };
    let user = ResponseItem::Message {
        id: None,
        role: "user".into(),
        content: vec![ContentItem::InputText { text: "hello".into() }],
        phase: None,
    };
    let mut history = ContextManager::new();
    history.record_items([&reasoning, &user, &user], TruncationPolicy::Tokens(10_000));
    let recompute = |history: &mut ContextManager| {
        let tokens = history.estimate_token_count_with_base_instructions(
            &BaseInstructions { text: String::new() },
        ).unwrap();
        let info = TokenUsageInfo {
            total_token_usage: TokenUsage::default(),
            last_token_usage: TokenUsage { total_tokens: tokens, ..Default::default() },
            model_context_window: None,
        };
        history.set_recomputed_token_info(info);
        tokens
    };
    let baseline = recompute(&mut history);
    assert_eq!(history.token_usage_estimate(false).total_tokens, baseline);
    assert_eq!(history.clone().token_usage_estimate(true).total_tokens, baseline);
    for mutation in 0..4 {
        let mut invalid = history.clone();
        match mutation {
            0 => { invalid.remove_last_item(); }
            1 => { invalid.replace(invalid.raw_items().to_vec()); }
            3 => { invalid.remove_first_item(); }
            _ => {
                let image = ResponseItem::FunctionCallOutput {
                    call_id: "image".into(),
                    output: FunctionCallOutputPayload {
                        body: FunctionCallOutputBody::ContentItems(vec![
                            FunctionCallOutputContentItem::InputImage {
                                image_url: "data:image/png;base64,AAA".into(),
                                detail: Some(DEFAULT_IMAGE_DETAIL),
                            },
                        ]),
                        success: Some(true),
                    },
                };
                invalid.record_items([&image], TruncationPolicy::Tokens(10_000));
                recompute(&mut invalid);
                assert!(invalid.replace_last_turn_images("image removed"));
            }
        }
        assert_eq!(invalid.token_usage_estimate(false).added_reasoning_tokens, 0);
        invalid.record_items([&reasoning, &user], TruncationPolicy::Tokens(10_000));
        assert_eq!(invalid.token_usage_estimate(false).added_reasoning_tokens, 0);
        assert_eq!(invalid.token_usage_estimate(false).added_history_tokens,
            estimate_item_token_count(&user));
        let rebuilt = recompute(&mut invalid);
        assert_eq!(invalid.token_usage_estimate(false).total_tokens, rebuilt);
        assert_eq!(invalid.token_usage_estimate(true).total_tokens, rebuilt);
    }
    history.record_items([&reasoning, &user], TruncationPolicy::Tokens(10_000));
    let estimate = history.token_usage_estimate(false);
    assert_eq!(estimate.added_reasoning_tokens, 0);
    assert_eq!(estimate.added_history_tokens,
        estimate_item_token_count(&reasoning) + estimate_item_token_count(&user));
    history.update_token_info(&TokenUsage { total_tokens: 100, ..Default::default() }, None);
    assert!(history.token_usage_estimate(false).added_reasoning_tokens > 0);
    let chat = history.token_usage_estimate_for_model_input(false, false);
    assert_eq!(chat.added_reasoning_tokens, 0);
    assert_eq!(chat.total_tokens, 100);
}

#[test]
fn reasoning_usage_boundary_separates_compensation_from_new_input() {
    let reasoning = ResponseItem::Reasoning {
        id: "r".into(), summary: vec![], content: None,
        encrypted_content: Some("x".repeat(900)),
    };
    let user = user_input_text_msg("hello");
    let mut history = create_history_with_items(vec![reasoning.clone(), user.clone()]);
    history.update_token_info(&TokenUsage { total_tokens: 100, ..Default::default() }, None);
    history.record_items([&reasoning, &user], TruncationPolicy::Tokens(10_000));
    let user_tokens = estimate_item_token_count(&user);
    let responses = history.token_usage_estimate(false);
    assert_eq!(responses.added_reasoning_tokens, 7);
    assert_eq!(responses.added_history_tokens, 7 + user_tokens);
    assert_eq!(responses.total_tokens, 114 + user_tokens);
    let chat = history.token_usage_estimate_for_model_input(false, false);
    assert_eq!(chat.added_reasoning_tokens, 0);
    assert_eq!(chat.added_history_tokens, user_tokens);
    assert_eq!(chat.total_tokens, 100 + user_tokens);
    let info = history.token_info().unwrap();
    history.set_recomputed_token_info(info.clone());
    assert_eq!(history.token_usage_estimate(false).added_reasoning_tokens, 0);
    history.set_token_info(Some(info));
    assert_eq!(history.token_usage_estimate(false).added_reasoning_tokens, 14);
    history.set_token_info(None);
    assert_eq!(history.token_usage_estimate(false).added_reasoning_tokens, 14);
    history.set_token_usage_full(i64::MAX);
    assert_eq!(history.token_usage_estimate(false).total_tokens, i64::MAX);
    assert_eq!(history.token_usage_estimate(false).added_reasoning_tokens, 14);
}

#[test]
fn reasoning_projection_uses_current_provider_and_observable_representation() {
    let item = ResponseItem::Reasoning {
        id: String::new(),
        summary: vec![],
        content: Some(vec![ReasoningItemContent::ReasoningText {
            text: "visible reasoning".repeat(100),
        }]),
        encrypted_content: Some("x".repeat(38)),
    };
    assert!(estimate_projected_reasoning_bytes(&item, true).unwrap() > 1700);
    assert_eq!(estimate_projected_reasoning_bytes(&item, false), None);
    let mut opaque = item.clone();
    if let ResponseItem::Reasoning { encrypted_content, .. } = &mut opaque {
        *encrypted_content = Some("x".repeat(4000));
    }
    assert_eq!(estimate_projected_reasoning_bytes(&opaque, false), Some(2350));
    let mut summarized = item.clone();
    if let ResponseItem::Reasoning { summary, .. } = &mut summarized {
        summary.push(ReasoningItemReasoningSummary::SummaryText {
            text: "visible summary".to_string(),
        });
    }
    assert!(estimate_projected_reasoning_bytes(&summarized, false).unwrap() > 15);
    if let ResponseItem::Reasoning { summary, .. } = &mut summarized {
        *summary = vec![ReasoningItemReasoningSummary::SummaryText { text: String::new() }];
    }
    assert_eq!(estimate_projected_reasoning_bytes(&summarized, false), None);
    // Projection does not mutate stored history.
    assert!(matches!(item, ResponseItem::Reasoning { content: Some(_), .. }));
}

#[test]
fn reasoning_projection_basis_is_ephemeral_and_false_is_known() {
    let mut history = ContextManager::new();
    assert_eq!(history.reasoning_content_replay(), None);
    history.set_reasoning_content_replay(false);
    assert_eq!(history.reasoning_content_replay(), Some(false));
    history.set_reasoning_content_replay(true);
    assert_eq!(history.reasoning_content_replay(), Some(true));
    history.replace(vec![]);
    assert_eq!(history.reasoning_content_replay(), None);
}
use base64::Engine;
use base64::engine::general_purpose::STANDARD as BASE64_STANDARD;
use utils_output_truncation::TruncationPolicy;
use utils_output_truncation::truncate_text;
use image::ImageBuffer;
use image::ImageFormat;
use image::Luma;
use image::Rgba;
use pretty_assertions::assert_eq;
use protocol::AgentPath;
use protocol::config_types::ReasoningSummary;
use protocol::models::BaseInstructions;
use protocol::models::ContentItem;
use protocol::models::DEFAULT_IMAGE_DETAIL;
use protocol::models::FunctionCallOutputBody;
use protocol::models::FunctionCallOutputContentItem;
use protocol::models::FunctionCallOutputPayload;
use protocol::models::ImageDetail;
use protocol::models::LocalShellAction;
use protocol::models::LocalShellExecAction;
use protocol::models::LocalShellStatus;
use protocol::models::ReasoningItemContent;
use protocol::models::ReasoningItemReasoningSummary;
use protocol::openai_models::InputModality;
use protocol::openai_models::default_input_modalities;
use protocol::protocol::AskForApproval;
use protocol::protocol::InterAgentCommunication;
use protocol::protocol::InterAgentOperation;
use protocol::protocol::SandboxPolicy;
use protocol::protocol::TurnContextItem;
use regex_lite::Regex;
use std::path::PathBuf;

const EXEC_FORMAT_MAX_BYTES: usize = 10_000;
const EXEC_FORMAT_MAX_TOKENS: usize = 2_500;

fn assistant_msg(text: &str) -> ResponseItem {
    ResponseItem::Message {
        id: None,
        role: "assistant".to_string(),
        content: vec![ContentItem::OutputText {
            text: text.to_string(),
        }],
        phase: None,
    }
}

fn inter_agent_response_item(text: &str, trigger_turn: bool) -> ResponseItem {
    let communication = InterAgentCommunication::new(
        AgentPath::root(),
        AgentPath::root().join("worker").unwrap(),
        Vec::new(),
        text.to_string(),
        InterAgentOperation::Unknown,
    )
    .with_trigger_turn(trigger_turn);
    ResponseItem::InterAgentCommunication {
        id: None,
        communication,
    }
}

fn legacy_inter_agent_assistant_json_msg(text: &str) -> ResponseItem {
    let communication = InterAgentCommunication::new(
        AgentPath::root(),
        AgentPath::root().join("worker").unwrap(),
        Vec::new(),
        text.to_string(),
        InterAgentOperation::Unknown,
    );
    ResponseItem::Message {
        id: None,
        role: "assistant".to_string(),
        content: vec![ContentItem::OutputText {
            text: serde_json::to_string(&communication).unwrap(),
        }],
        phase: None,
    }
}

fn create_history_with_items(items: Vec<ResponseItem>) -> ContextManager {
    let mut h = ContextManager::new();
    // Use a generous but fixed token budget; tests only rely on truncation
    // behavior, not on a specific model's token limit.
    h.record_items(items.iter(), TruncationPolicy::Tokens(10_000));
    h
}

fn user_msg(text: &str) -> ResponseItem {
    ResponseItem::Message {
        id: None,
        role: "user".to_string(),
        content: vec![ContentItem::OutputText {
            text: text.to_string(),
        }],
        phase: None,
    }
}

fn user_input_text_msg(text: &str) -> ResponseItem {
    ResponseItem::Message {
        id: None,
        role: "user".to_string(),
        content: vec![ContentItem::InputText {
            text: text.to_string(),
        }],
        phase: None,
    }
}

fn input_text_ptr(item: &ResponseItem) -> *const u8 {
    let ResponseItem::Message { content, .. } = item else {
        panic!("expected message");
    };
    let Some(ContentItem::InputText { text }) = content.first() else {
        panic!("expected input text");
    };
    text.as_ptr()
}

fn developer_msg(text: &str) -> ResponseItem {
    ResponseItem::Message {
        id: None,
        role: "developer".to_string(),
        content: vec![ContentItem::InputText {
            text: text.to_string(),
        }],
        phase: None,
    }
}

fn developer_msg_with_fragments(texts: &[&str]) -> ResponseItem {
    ResponseItem::Message {
        id: None,
        role: "developer".to_string(),
        content: texts
            .iter()
            .map(|text| ContentItem::InputText {
                text: (*text).to_string(),
            })
            .collect(),
        phase: None,
    }
}

fn reference_context_item() -> TurnContextItem {
    TurnContextItem {
        turn_id: Some("reference-turn".to_string()),
        trace_id: None,
        cwd: PathBuf::from("/tmp/reference-cwd"),
        current_date: Some("2026-03-23".to_string()),
        timezone: Some("America/Los_Angeles".to_string()),
        approval_policy: AskForApproval::OnRequest,
        sandbox_policy: SandboxPolicy::new_read_only_policy(),
        permission_profile: None,
        network: None,
        file_system_sandbox_policy: None,
        model: "gpt-test".to_string(),
        personality: None,
        collaboration_mode: None,
        effort: None,
        summary: ReasoningSummary::Auto,
        user_instructions: None,
        developer_instructions: None,
        init_context_snapshot: None,
        final_output_json_schema: None,
        truncation_policy: Some(protocol::protocol::TruncationPolicy::Tokens(10_000)),
    }
}

fn custom_tool_call_output(call_id: &str, output: &str) -> ResponseItem {
    ResponseItem::CustomToolCallOutput {
        call_id: call_id.to_string(),
        name: None,
        output: FunctionCallOutputPayload::from_text(output.to_string()),
    }
}

fn reference_with_snapshot(
    snapshot: Option<protocol::protocol::InitContextSnapshot>,
) -> TurnContextItem {
    let mut item = reference_context_item();
    item.user_instructions = Some("combined-user-instructions".to_string());
    item.init_context_snapshot = snapshot;
    item
}

fn prepared_item(
    id: &str,
    sections: Vec<protocol::items::InjectedContextSection>,
) -> protocol::items::InjectedContextItem {
    protocol::items::InjectedContextItem {
        id: id.to_string(),
        kind: Some(protocol::items::InjectedContextKind::Initialization),
        injection_reason: Some("initialization".to_string()),
        title: "Init".to_string(),
        preview: "preview".to_string(),
        sections,
    }
}

fn one_section(text: &str) -> protocol::items::InjectedContextSection {
    protocol::items::InjectedContextSection {
        id: Some("s".to_string()),
        kind: "other".to_string(),
        channel: None,
        placement: None,
        order: Some(0),
        label: "label".to_string(),
        text: text.to_string(),
        structured: None,
    }
}

/// Equivalence for the user-instructions narrow view across every shape:
/// no snapshot, snapshot without sections, and a full snapshot. The view must
/// match "full clone then read the same fields" field-for-field, and must be
/// `None` exactly when the full reference is `None`.
#[test]
fn reference_user_instructions_view_matches_full_clone() {
    let shapes = vec![
        None,
        Some(protocol::protocol::InitContextSnapshot::default()),
        Some(protocol::protocol::InitContextSnapshot {
            developer_sections: vec!["dev".to_string()],
            contextual_user_sections: vec!["ctx-a".to_string(), "ctx-b".to_string()],
            prepared_display_item: Some(prepared_item("p", vec![one_section("big")])),
            assembly: Some(protocol::protocol::InjectedContextEnvelope {
                id: "env".to_string(),
                injection_reason: Some("reason".to_string()),
                sections: vec![one_section("asm")],
            }),
        }),
    ];

    for snapshot in shapes {
        let full = reference_with_snapshot(snapshot);

        // Expected values, read from a full clone exactly like the consumer did.
        let expected_user = full.user_instructions.clone();
        let expected_ctx = full
            .init_context_snapshot
            .as_ref()
            .map(|s| s.contextual_user_sections.clone());

        let mut history = ContextManager::new();
        history.set_reference_context_item(Some(full));
        let view = history
            .reference_user_instructions_view()
            .expect("reference is Some");
        assert_eq!(view.user_instructions, expected_user);
        assert_eq!(view.contextual_user_sections, expected_ctx);
    }

    // None reference must yield None view (not Default).
    let history = ContextManager::new();
    assert!(history.reference_user_instructions_view().is_none());
}

/// Equivalence for the slim settings-diff view: every field except the section
/// payloads must equal the full clone; payloads must be empty while identities
/// are preserved. None reference stays None.
#[test]
fn reference_context_item_slim_matches_full_clone_except_sections() {
    let full = reference_with_snapshot(Some(protocol::protocol::InitContextSnapshot {
        developer_sections: vec!["dev".to_string()],
        contextual_user_sections: vec!["ctx".to_string()],
        prepared_display_item: Some(prepared_item("p", vec![one_section("big")])),
        assembly: Some(protocol::protocol::InjectedContextEnvelope {
            id: "env".to_string(),
            injection_reason: Some("reason".to_string()),
            sections: vec![one_section("asm")],
        }),
    }));

    let mut history = ContextManager::new();
    history.set_reference_context_item(Some(full.clone()));
    let slim = history.reference_context_item_slim().expect("Some");

    // Full clone with section payloads cleared is the expected slim shape.
    let mut expected = full;
    let snapshot = expected.init_context_snapshot.as_mut().unwrap();
    snapshot.prepared_display_item.as_mut().unwrap().sections.clear();
    snapshot.assembly.as_mut().unwrap().sections.clear();
    assert_eq!(
        serde_json::to_value(&slim).unwrap(),
        serde_json::to_value(&expected).unwrap()
    );

    // Identity must survive even though sections are empty.
    let snap = slim.init_context_snapshot.as_ref().unwrap();
    assert_eq!(snap.prepared_display_item.as_ref().unwrap().id, "p");
    assert!(snap.prepared_display_item.as_ref().unwrap().sections.is_empty());
    assert_eq!(snap.assembly.as_ref().unwrap().id, "env");
    assert!(snap.assembly.as_ref().unwrap().sections.is_empty());

    let history = ContextManager::new();
    assert!(history.reference_context_item_slim().is_none());
}

/// Partial shapes: snapshot present but prepared/assembly `None`, and snapshot
/// present with developer sections only. The slim view must keep those fields
/// verbatim and stay None-free where the full item is Some.
#[test]
fn reference_context_item_slim_handles_partial_snapshots() {
    let shapes = vec![
        // snapshot with sections but no prepared/assembly.
        protocol::protocol::InitContextSnapshot {
            developer_sections: vec!["dev".to_string()],
            contextual_user_sections: vec!["ctx".to_string()],
            prepared_display_item: None,
            assembly: None,
        },
        // snapshot with prepared but no assembly.
        protocol::protocol::InitContextSnapshot {
            developer_sections: Vec::new(),
            contextual_user_sections: Vec::new(),
            prepared_display_item: Some(prepared_item("p2", vec![one_section("big2")])),
            assembly: None,
        },
        // snapshot with assembly but no prepared.
        protocol::protocol::InitContextSnapshot {
            developer_sections: Vec::new(),
            contextual_user_sections: Vec::new(),
            prepared_display_item: None,
            assembly: Some(protocol::protocol::InjectedContextEnvelope {
                id: "env2".to_string(),
                injection_reason: None,
                sections: vec![one_section("asm2")],
            }),
        },
    ];

    for snapshot in shapes {
        let full = reference_with_snapshot(Some(snapshot));
        let mut history = ContextManager::new();
        history.set_reference_context_item(Some(full.clone()));
        let slim = history.reference_context_item_slim().expect("Some");

        let mut expected = full;
        if let Some(snapshot) = expected.init_context_snapshot.as_mut() {
            if let Some(prepared) = snapshot.prepared_display_item.as_mut() {
                prepared.sections.clear();
            }
            if let Some(assembly) = snapshot.assembly.as_mut() {
                assembly.sections.clear();
            }
        }
        assert_eq!(
            serde_json::to_value(&slim).unwrap(),
            serde_json::to_value(&expected).unwrap()
        );
    }
}

/// The preserving setter's defensive `None` branch: when the incoming item has
/// no `init_context_snapshot` but the previous reference carried a prepared
/// payload, the setter must build a snapshot to carry it forward.
#[test]
fn set_reference_context_item_preserving_prepared_builds_snapshot_when_absent() {
    let previous = reference_with_snapshot(Some(protocol::protocol::InitContextSnapshot {
        developer_sections: Vec::new(),
        contextual_user_sections: Vec::new(),
        prepared_display_item: Some(prepared_item("p", vec![one_section("big")])),
        assembly: None,
    }));
    let mut history = ContextManager::new();
    history.set_reference_context_item(Some(previous));

    // Incoming item has no snapshot at all.
    let mut next = reference_context_item();
    next.init_context_snapshot = None;
    history.set_reference_context_item_preserving_prepared(next);

    let after = history.reference_context_item().expect("still Some");
    let snap = after
        .init_context_snapshot
        .as_ref()
        .expect("snapshot built to carry prepared");
    assert_eq!(
        snap.prepared_display_item.as_ref().unwrap().sections,
        vec![one_section("big")]
    );
}

/// The preserving setter must move the previous reference's prepared payload
/// (full sections) into the new item, leave the reference as Some (never None
/// mid-update), and reduce the assembly to identity only.
#[test]
fn set_reference_context_item_preserving_prepared_moves_full_payload() {
    let previous = reference_with_snapshot(Some(protocol::protocol::InitContextSnapshot {
        developer_sections: Vec::new(),
        contextual_user_sections: Vec::new(),
        prepared_display_item: Some(prepared_item("p", vec![one_section("big")])),
        assembly: Some(protocol::protocol::InjectedContextEnvelope {
            id: "env".to_string(),
            injection_reason: None,
            sections: vec![one_section("asm")],
        }),
    }));
    let mut history = ContextManager::new();
    history.set_reference_context_item(Some(previous));

    // New item carries only identity (as the steady path produces).
    let mut next = reference_context_item();
    next.init_context_snapshot = Some(protocol::protocol::InitContextSnapshot {
        developer_sections: vec!["new-dev".to_string()],
        contextual_user_sections: Vec::new(),
        prepared_display_item: Some(prepared_item("p", Vec::new())),
        assembly: None,
    });
    history.set_reference_context_item_preserving_prepared(next);

    let after = history.reference_context_item().expect("still Some");
    let snap = after.init_context_snapshot.as_ref().unwrap();
    // Full payload moved over from previous.
    assert_eq!(snap.prepared_display_item.as_ref().unwrap().sections, vec![one_section("big")]);
    // Assembly identity preserved but sections dropped.
    assert_eq!(snap.assembly.as_ref().unwrap().id, "env");
    assert!(snap.assembly.as_ref().unwrap().sections.is_empty());
    // New turn's own sections preserved.
    assert_eq!(snap.developer_sections, vec!["new-dev".to_string()]);
}

fn reasoning_msg(text: &str) -> ResponseItem {
    ResponseItem::Reasoning {
        id: String::new(),
        summary: vec![ReasoningItemReasoningSummary::SummaryText {
            text: "summary".to_string(),
        }],
        content: Some(vec![ReasoningItemContent::ReasoningText {
            text: text.to_string(),
        }]),
        encrypted_content: None,
    }
}

fn reasoning_with_encrypted_content(len: usize) -> ResponseItem {
    ResponseItem::Reasoning {
        id: String::new(),
        summary: vec![ReasoningItemReasoningSummary::SummaryText {
            text: "summary".to_string(),
        }],
        content: None,
        encrypted_content: Some("a".repeat(len)),
    }
}

fn truncate_exec_output(content: &str) -> String {
    truncate_text(content, TruncationPolicy::Tokens(EXEC_FORMAT_MAX_TOKENS))
}

fn approx_token_count_for_text(text: &str) -> i64 {
    i64::try_from(text.len().saturating_add(3) / 4).unwrap_or(i64::MAX)
}

#[test]
fn filters_non_api_messages() {
    let mut h = ContextManager::default();
    let policy = TruncationPolicy::Tokens(10_000);
    // System message is not API messages; Other is ignored.
    let system = ResponseItem::Message {
        id: None,
        role: "system".to_string(),
        content: vec![ContentItem::OutputText {
            text: "ignored".to_string(),
        }],
        phase: None,
    };
    let reasoning = reasoning_msg("thinking...");
    h.record_items([&system, &reasoning, &ResponseItem::Other], policy);

    // User and assistant should be retained.
    let u = user_msg("hi");
    let a = assistant_msg("hello");
    h.record_items([&u, &a], policy);

    let items = h.raw_items();
    assert_eq!(
        items,
        vec![
            ResponseItem::Reasoning {
                id: String::new(),
                summary: vec![ReasoningItemReasoningSummary::SummaryText {
                    text: "summary".to_string(),
                }],
                content: Some(vec![ReasoningItemContent::ReasoningText {
                    text: "thinking...".to_string(),
                }]),
                encrypted_content: None,
            },
            ResponseItem::Message {
                id: None,
                role: "user".to_string(),
                content: vec![ContentItem::OutputText {
                    text: "hi".to_string()
                }],
                phase: None,
            },
            ResponseItem::Message {
                id: None,
                role: "assistant".to_string(),
                content: vec![ContentItem::OutputText {
                    text: "hello".to_string()
                }],
                phase: None,
            }
        ]
    );
}

#[test]
fn non_last_reasoning_tokens_return_zero_when_no_user_messages() {
    let history =
        create_history_with_items(vec![reasoning_with_encrypted_content(/*len*/ 800)]);

    assert_eq!(history.token_usage_estimate(false).added_reasoning_tokens, 0);
}

#[test]
fn non_last_reasoning_tokens_ignore_entries_after_last_user() {
    let history = create_history_with_items(vec![
        reasoning_with_encrypted_content(/*len*/ 900),
        user_msg("first"),
        reasoning_with_encrypted_content(/*len*/ 1_000),
        user_msg("second"),
        reasoning_with_encrypted_content(/*len*/ 2_000),
    ]);
    // first: (900 * 0.75 - 650) / 4 = 6.25 tokens
    // second: (1000 * 0.75 - 650) / 4 = 25 tokens
    // first + second = 62.5
    assert_eq!(history.token_usage_estimate(false).added_reasoning_tokens, 32);
}

#[test]
fn items_after_last_model_generated_tokens_include_user_and_tool_output() {
    let history = create_history_with_items(vec![
        assistant_msg("already counted by API"),
        user_msg("new user message"),
        custom_tool_call_output("call-tail", "new tool output"),
    ]);
    let expected_tokens = estimate_item_token_count(&user_msg("new user message")).saturating_add(
        estimate_item_token_count(&custom_tool_call_output("call-tail", "new tool output")),
    );

    assert_eq!(
        history
            .items_after_last_model_generated_item()
            .iter()
            .map(estimate_item_token_count)
            .fold(0i64, i64::saturating_add),
        expected_tokens
    );
}

#[test]
fn items_after_last_model_generated_tokens_are_zero_without_model_generated_items() {
    let history = create_history_with_items(vec![user_msg("no model output yet")]);

    assert_eq!(
        history
            .items_after_last_model_generated_item()
            .iter()
            .map(estimate_item_token_count)
            .fold(0i64, i64::saturating_add),
        0
    );
}

#[test]
fn typed_inter_agent_items_are_turn_boundaries() {
    let item = inter_agent_response_item("continue", true);

    assert!(is_user_turn_boundary(&item));
}

#[test]
fn queued_inter_agent_items_are_not_turn_boundaries() {
    let item = inter_agent_response_item("continue", false);

    assert!(!is_user_turn_boundary(&item));
}

#[test]
fn for_prompt_preserves_inter_agent_response_items() {
    let item = inter_agent_response_item("continue", true);
    let history = create_history_with_items(vec![item.clone()]);

    assert_eq!(history.raw_items(), std::slice::from_ref(&item));
    assert_eq!(history.for_prompt(&default_input_modalities()), vec![item]);
}

#[test]
fn for_prompt_moves_large_input_text_without_cloning() {
    let text = "x".repeat(protocol::user_input::MAX_USER_INPUT_TEXT_CHARS);
    let expected = user_input_text_msg(&text);
    let mut history = ContextManager::new();
    history.record_items(
        [&expected],
        TruncationPolicy::Tokens(protocol::user_input::MAX_USER_INPUT_TEXT_CHARS),
    );
    let original_ptr = input_text_ptr(
        history
            .raw_items()
            .first()
            .expect("history should contain large input"),
    );

    let prompt = history.for_prompt(&default_input_modalities());

    assert_eq!(prompt, vec![expected]);
    assert_eq!(input_text_ptr(&prompt[0]), original_ptr);
}

#[test]
fn for_prompt_moves_retained_text_around_quarantined_transaction() {
    let text = "x".repeat(protocol::user_input::MAX_USER_INPUT_TEXT_CHARS);
    let retained = user_input_text_msg(&text);
    let target = ModelInputItemReference {
        kind: ModelInputItemKind::FunctionCall,
        call_id: "call-quarantined-large-text".to_string(),
    };
    let marker = ResponseItem::ModelContextQuarantine {
        target: target.clone().into(),
        reason: "provider rejected transaction".to_string(),
        error_code: Some("invalid_value".to_string()),
        error_param: None,
    };
    let items = vec![
        retained.clone(),
        ResponseItem::FunctionCall {
            id: None,
            name: "broken_tool".to_string(),
            namespace: None,
            arguments: "{\"bad\":true}".to_string(),
            call_id: target.call_id.clone(),
        },
        ResponseItem::FunctionCallOutput {
            call_id: target.call_id,
            output: FunctionCallOutputPayload::from_text("untrusted".to_string()),
        },
        marker.clone(),
    ];
    let mut history = ContextManager::new();
    history.record_items(
        items.iter(),
        TruncationPolicy::Tokens(protocol::user_input::MAX_USER_INPUT_TEXT_CHARS),
    );
    let original_ptr = input_text_ptr(&history.raw_items()[0]);

    let mut reference = reference_context_item();
    reference.developer_instructions = Some("reference only".repeat(32 * 1024));
    history.set_reference_context_item(Some(reference));
    let projected = ContextManager::project_prompt_items(
        history.raw_items().to_vec(),
        &default_input_modalities(),
    );
    let prompt = history.for_prompt(&default_input_modalities());

    assert_eq!(prompt, vec![retained, marker]);
    assert_eq!(projected, prompt);
    assert_eq!(input_text_ptr(&prompt[0]), original_ptr);
}

#[test]
fn drop_last_n_user_turns_treats_inter_agent_items_as_instruction_turns() {
    let first_turn = user_input_text_msg("first");
    let first_reply = assistant_msg("done");
    let inter_agent_turn = inter_agent_response_item("continue", true);
    let inter_agent_reply = assistant_msg("worker reply");
    let mut history = create_history_with_items(vec![
        first_turn.clone(),
        first_reply.clone(),
        inter_agent_turn,
        inter_agent_reply,
    ]);

    history.drop_last_n_user_turns(/*num_turns*/ 1);

    assert_eq!(history.raw_items(), &vec![first_turn, first_reply]);
}

#[test]
fn legacy_inter_agent_assistant_messages_are_not_turn_boundaries() {
    let item = legacy_inter_agent_assistant_json_msg("continue");

    assert!(!is_user_turn_boundary(&item));
}

#[test]
fn total_token_usage_includes_all_items_after_last_model_generated_item() {
    let mut history = create_history_with_items(vec![assistant_msg("already counted by API")]);
    history.update_token_info(
        &TokenUsage {
            total_tokens: 100,
            ..Default::default()
        },
        /*model_context_window*/ None,
    );
    let added_user = user_msg("new user message");
    let added_tool_output = custom_tool_call_output("tool-tail", "new tool output");
    history.record_items(
        [&added_user, &added_tool_output],
        TruncationPolicy::Tokens(10_000),
    );

    assert_eq!(
        history.get_total_token_usage(/*server_reasoning_included*/ true),
        100 + estimate_item_token_count(&added_user)
            + estimate_item_token_count(&added_tool_output)
    );
}

#[test]
fn for_prompt_strips_images_when_model_does_not_support_images() {
    let items = vec![
        ResponseItem::Message {
            id: None,
            role: "user".to_string(),
            content: vec![
                ContentItem::InputText {
                    text: "look at this".to_string(),
                },
                ContentItem::InputImage {
                    image_url: "https://example.com/img.png".to_string(),
                    detail: Some(DEFAULT_IMAGE_DETAIL),
                },
                ContentItem::InputText {
                    text: "caption".to_string(),
                },
            ],
            phase: None,
        },
        ResponseItem::FunctionCall {
            id: None,
            name: "view_image".to_string(),
            namespace: None,
            arguments: "{}".to_string(),
            call_id: "call-1".to_string(),
        },
        ResponseItem::FunctionCallOutput {
            call_id: "call-1".to_string(),
            output: FunctionCallOutputPayload::from_content_items(vec![
                FunctionCallOutputContentItem::InputText {
                    text: "image result".to_string(),
                },
                FunctionCallOutputContentItem::InputImage {
                    image_url: "https://example.com/result.png".to_string(),
                    detail: Some(DEFAULT_IMAGE_DETAIL),
                },
            ]),
        },
        ResponseItem::CustomToolCall {
            id: None,
            status: None,
            call_id: "tool-1".to_string(),
            name: "js_repl".to_string(),
            input: "view_image".to_string(),
        },
        ResponseItem::CustomToolCallOutput {
            call_id: "tool-1".to_string(),
            name: None,
            output: FunctionCallOutputPayload::from_content_items(vec![
                FunctionCallOutputContentItem::InputText {
                    text: "js repl result".to_string(),
                },
                FunctionCallOutputContentItem::InputImage {
                    image_url: "https://example.com/js-repl-result.png".to_string(),
                    detail: Some(DEFAULT_IMAGE_DETAIL),
                },
            ]),
        },
    ];
    let history = create_history_with_items(items);
    let text_only_modalities = vec![InputModality::Text];
    let stripped = history.for_prompt(&text_only_modalities);

    let expected = vec![
        ResponseItem::Message {
            id: None,
            role: "user".to_string(),
            content: vec![
                ContentItem::InputText {
                    text: "look at this".to_string(),
                },
                ContentItem::InputText {
                    text: "image content omitted because you do not support image input"
                        .to_string(),
                },
                ContentItem::InputText {
                    text: "caption".to_string(),
                },
            ],
            phase: None,
        },
        ResponseItem::FunctionCall {
            id: None,
            name: "view_image".to_string(),
            namespace: None,
            arguments: "{}".to_string(),
            call_id: "call-1".to_string(),
        },
        ResponseItem::FunctionCallOutput {
            call_id: "call-1".to_string(),
            output: FunctionCallOutputPayload::from_content_items(vec![
                FunctionCallOutputContentItem::InputText {
                    text: "image result".to_string(),
                },
                FunctionCallOutputContentItem::InputText {
                    text: "image content omitted because you do not support image input"
                        .to_string(),
                },
            ]),
        },
        ResponseItem::CustomToolCall {
            id: None,
            status: None,
            call_id: "tool-1".to_string(),
            name: "js_repl".to_string(),
            input: "view_image".to_string(),
        },
        ResponseItem::CustomToolCallOutput {
            call_id: "tool-1".to_string(),
            name: None,
            output: FunctionCallOutputPayload::from_content_items(vec![
                FunctionCallOutputContentItem::InputText {
                    text: "js repl result".to_string(),
                },
                FunctionCallOutputContentItem::InputText {
                    text: "image content omitted because you do not support image input"
                        .to_string(),
                },
            ]),
        },
    ];
    assert_eq!(stripped, expected);

    // With image support, images are preserved
    let modalities = default_input_modalities();
    let with_images = create_history_with_items(vec![ResponseItem::Message {
        id: None,
        role: "user".to_string(),
        content: vec![
            ContentItem::InputText {
                text: "look".to_string(),
            },
            ContentItem::InputImage {
                image_url: "https://example.com/img.png".to_string(),
                detail: Some(DEFAULT_IMAGE_DETAIL),
            },
        ],
        phase: None,
    }]);
    let preserved = with_images.for_prompt(&modalities);
    assert_eq!(preserved.len(), 1);
    if let ResponseItem::Message { content, .. } = &preserved[0] {
        assert_eq!(content.len(), 2);
        assert!(matches!(content[1], ContentItem::InputImage { .. }));
    } else {
        panic!("expected Message");
    }
}

#[test]
fn for_prompt_preserves_image_generation_calls_when_images_are_supported() {
    let history = create_history_with_items(vec![
        ResponseItem::ImageGenerationCall {
            id: "ig_123".to_string(),
            status: "generating".to_string(),
            revised_prompt: Some("lobster".to_string()),
            result: "Zm9v".to_string(),
        },
        ResponseItem::Message {
            id: None,
            role: "user".to_string(),
            content: vec![ContentItem::InputText {
                text: "hi".to_string(),
            }],
            phase: None,
        },
    ]);

    assert_eq!(
        history.for_prompt(&default_input_modalities()),
        vec![
            ResponseItem::ImageGenerationCall {
                id: "ig_123".to_string(),
                status: "generating".to_string(),
                revised_prompt: Some("lobster".to_string()),
                result: "Zm9v".to_string(),
            },
            ResponseItem::Message {
                id: None,
                role: "user".to_string(),
                content: vec![ContentItem::InputText {
                    text: "hi".to_string(),
                }],
                phase: None,
            }
        ]
    );
}

fn large_inline_png() -> Vec<u8> {
    use image::ImageBuffer;
    use image::Rgba;
    let mut buffer = ImageBuffer::from_pixel(2048, 1286, Rgba([250u8, 250, 250, 255]));
    for (x, y, pixel) in buffer.enumerate_pixels_mut() {
        *pixel = if (x / 3 + y / 3) % 2 == 0 {
            Rgba([16, 16, 16, 255])
        } else {
            Rgba([
                (x % 251) as u8,
                (y % 241) as u8,
                ((x ^ y) % 233) as u8,
                255,
            ])
        };
    }
    let mut bytes = std::io::Cursor::new(Vec::new());
    image::DynamicImage::ImageRgba8(buffer)
        .write_to(&mut bytes, image::ImageFormat::Png)
        .expect("encode png");
    bytes.into_inner()
}

fn inline_png_url(bytes: &[u8]) -> String {
    use base64::Engine;
    format!(
        "data:image/png;base64,{}",
        base64::engine::general_purpose::STANDARD.encode(bytes)
    )
}

#[test]
fn for_prompt_compresses_inline_images_before_wire_estimation() {
    let url = inline_png_url(&large_inline_png());
    let item = ResponseItem::Message {
        id: None,
        role: "user".to_string(),
        content: vec![ContentItem::InputImage {
            image_url: url.clone(),
            detail: Some(DEFAULT_IMAGE_DETAIL),
        }],
        phase: None,
    };
    let history = create_history_with_items(vec![item.clone()]);
    let prompt = history.for_prompt(&default_input_modalities());
    let ResponseItem::Message { content, .. } = &prompt[0] else {
        panic!("expected message");
    };
    let ContentItem::InputImage { image_url, .. } = &content[0] else {
        panic!("expected image");
    };
    assert!(image_url.starts_with("data:image/"));
    assert!(image_url.len() < url.len());
    use base64::Engine;
    let compressed = base64::engine::general_purpose::STANDARD
        .decode(image_url.split_once(',').expect("comma").1)
        .expect("decode");
    assert!(compressed.len() <= utils_image::INLINE_IMAGE_TARGET_BYTES);

    let projected_bytes = estimate_response_item_wire_bytes(&prompt[0]);
    let original_bytes = estimate_response_item_wire_bytes(&item);
    assert!(
        projected_bytes < original_bytes,
        "wire estimate must follow the compressed projection: {projected_bytes} vs {original_bytes}"
    );
}

#[test]
fn for_prompt_keeps_a_screenshot_heavy_request_under_the_byte_limit() {
    let url = inline_png_url(&large_inline_png());
    // Eight large screenshots is the shape that overflowed 7.2 MB in practice.
    let items = (0..8)
        .map(|index| ResponseItem::Message {
            id: None,
            role: "user".to_string(),
            content: vec![
                ContentItem::InputText {
                    text: format!("screenshot {index}"),
                },
                ContentItem::InputImage {
                    image_url: url.clone(),
                    detail: Some(DEFAULT_IMAGE_DETAIL),
                },
            ],
            phase: None,
        })
        .collect::<Vec<_>>();
    let history = create_history_with_items(items);
    let prompt = history.for_prompt(&default_input_modalities());
    let wire_bytes: i64 = prompt.iter().map(estimate_response_item_wire_bytes).sum();
    assert!(
        wire_bytes < 7_200_000,
        "compressed request is {wire_bytes} bytes"
    );
}

#[test]
fn for_prompt_clears_image_generation_result_when_images_are_unsupported() {
    let history = create_history_with_items(vec![
        ResponseItem::Message {
            id: None,
            role: "user".to_string(),
            content: vec![ContentItem::InputText {
                text: "generate a lobster".to_string(),
            }],
            phase: None,
        },
        ResponseItem::ImageGenerationCall {
            id: "ig_123".to_string(),
            status: "completed".to_string(),
            revised_prompt: Some("lobster".to_string()),
            result: "Zm9v".to_string(),
        },
    ]);

    assert_eq!(
        history.for_prompt(&[InputModality::Text]),
        vec![
            ResponseItem::Message {
                id: None,
                role: "user".to_string(),
                content: vec![ContentItem::InputText {
                    text: "generate a lobster".to_string(),
                }],
                phase: None,
            },
            ResponseItem::ImageGenerationCall {
                id: "ig_123".to_string(),
                status: "completed".to_string(),
                revised_prompt: Some("lobster".to_string()),
                result: String::new(),
            },
        ]
    );
}

#[test]
fn estimate_token_count_with_base_instructions_uses_provided_text() {
    let history = create_history_with_items(vec![assistant_msg("hello from history")]);
    let short_base = BaseInstructions {
        text: "short".to_string(),
    };
    let long_base = BaseInstructions {
        text: "x".repeat(1_000),
    };

    let short_estimate = history
        .estimate_token_count_with_base_instructions(&short_base)
        .expect("token estimate");
    let long_estimate = history
        .estimate_token_count_with_base_instructions(&long_base)
        .expect("token estimate");

    let expected_delta = approx_token_count_for_text(&long_base.text)
        - approx_token_count_for_text(&short_base.text);
    assert_eq!(long_estimate - short_estimate, expected_delta);
}

#[test]
fn remove_first_item_removes_matching_output_for_function_call() {
    let items = vec![
        ResponseItem::FunctionCall {
            id: None,
            name: "do_it".to_string(),
            namespace: None,
            arguments: "{}".to_string(),
            call_id: "call-1".to_string(),
        },
        ResponseItem::FunctionCallOutput {
            call_id: "call-1".to_string(),
            output: FunctionCallOutputPayload::from_text("ok".to_string()),
        },
    ];
    let mut h = create_history_with_items(items);
    h.remove_first_item();
    assert_eq!(h.raw_items(), vec![]);
}

#[test]
fn remove_first_item_removes_matching_call_for_output() {
    let items = vec![
        ResponseItem::FunctionCallOutput {
            call_id: "call-2".to_string(),
            output: FunctionCallOutputPayload::from_text("ok".to_string()),
        },
        ResponseItem::FunctionCall {
            id: None,
            name: "do_it".to_string(),
            namespace: None,
            arguments: "{}".to_string(),
            call_id: "call-2".to_string(),
        },
    ];
    let mut h = create_history_with_items(items);
    h.remove_first_item();
    assert_eq!(h.raw_items(), vec![]);
}

#[test]
fn remove_last_item_removes_matching_call_for_output() {
    let items = vec![
        user_msg("before tool call"),
        ResponseItem::FunctionCall {
            id: None,
            name: "do_it".to_string(),
            namespace: None,
            arguments: "{}".to_string(),
            call_id: "call-delete-last".to_string(),
        },
        ResponseItem::FunctionCallOutput {
            call_id: "call-delete-last".to_string(),
            output: FunctionCallOutputPayload::from_text("ok".to_string()),
        },
    ];
    let mut h = create_history_with_items(items);

    assert!(h.remove_last_item());
    assert_eq!(h.raw_items(), vec![user_msg("before tool call")]);
}

#[test]
fn replace_last_turn_images_replaces_tool_output_images() {
    let items = vec![
        user_input_text_msg("hi"),
        ResponseItem::FunctionCallOutput {
            call_id: "call-1".to_string(),
            output: FunctionCallOutputPayload {
                body: FunctionCallOutputBody::ContentItems(vec![
                    FunctionCallOutputContentItem::InputImage {
                        image_url: "data:image/png;base64,AAA".to_string(),
                        detail: Some(DEFAULT_IMAGE_DETAIL),
                    },
                ]),
                success: Some(true),
            },
        },
    ];
    let mut history = create_history_with_items(items);

    assert!(history.replace_last_turn_images("Invalid image"));

    assert_eq!(
        history.raw_items(),
        vec![
            user_input_text_msg("hi"),
            ResponseItem::FunctionCallOutput {
                call_id: "call-1".to_string(),
                output: FunctionCallOutputPayload {
                    body: FunctionCallOutputBody::ContentItems(vec![
                        FunctionCallOutputContentItem::InputText {
                            text: "Invalid image".to_string(),
                        },
                    ]),
                    success: Some(true),
                },
            },
        ]
    );
}

#[test]
fn replace_last_turn_images_does_not_touch_user_images() {
    let items = vec![ResponseItem::Message {
        id: None,
        role: "user".to_string(),
        content: vec![ContentItem::InputImage {
            image_url: "data:image/png;base64,AAA".to_string(),
            detail: Some(DEFAULT_IMAGE_DETAIL),
        }],
        phase: None,
    }];
    let mut history = create_history_with_items(items.clone());

    assert!(!history.replace_last_turn_images("Invalid image"));
    assert_eq!(history.raw_items(), items);
}

#[test]
fn remove_first_item_handles_local_shell_pair() {
    let items = vec![
        ResponseItem::LocalShellCall {
            id: None,
            call_id: Some("call-3".to_string()),
            status: LocalShellStatus::Completed,
            action: LocalShellAction::Exec(LocalShellExecAction {
                command: vec!["echo".to_string(), "hi".to_string()],
                timeout_ms: None,
                working_directory: None,
                env: None,
                user: None,
            }),
        },
        ResponseItem::FunctionCallOutput {
            call_id: "call-3".to_string(),
            output: FunctionCallOutputPayload::from_text("ok".to_string()),
        },
    ];
    let mut h = create_history_with_items(items);
    h.remove_first_item();
    assert_eq!(h.raw_items(), vec![]);
}

#[test]
fn drop_last_n_user_turns_preserves_prefix() {
    let items = vec![
        assistant_msg("session prefix item"),
        user_msg("u1"),
        assistant_msg("a1"),
        user_msg("u2"),
        assistant_msg("a2"),
    ];

    let modalities = default_input_modalities();
    let mut history = create_history_with_items(items);
    history.drop_last_n_user_turns(/*num_turns*/ 1);
    assert_eq!(
        history.for_prompt(&modalities),
        vec![
            assistant_msg("session prefix item"),
            user_msg("u1"),
            assistant_msg("a1"),
        ]
    );

    let mut history = create_history_with_items(vec![
        assistant_msg("session prefix item"),
        user_msg("u1"),
        assistant_msg("a1"),
        user_msg("u2"),
        assistant_msg("a2"),
    ]);
    history.drop_last_n_user_turns(/*num_turns*/ 99);
    assert_eq!(
        history.for_prompt(&modalities),
        vec![assistant_msg("session prefix item")]
    );
}

#[test]
fn drop_last_n_user_turns_ignores_session_prefix_user_messages() {
    let items = vec![
        user_input_text_msg("<environment_context>ctx</environment_context>"),
        user_input_text_msg(
            "# AGENTS.md instructions for test_directory\n\n<INSTRUCTIONS>\ntest_text\n</INSTRUCTIONS>",
        ),
        user_input_text_msg(
            "<skill>\n<name>demo</name>\n<path>skills/demo/SKILL.md</path>\nbody\n</skill>",
        ),
        user_input_text_msg("<user_shell_command>echo 42</user_shell_command>"),
        user_input_text_msg(
            "<subagent_notification>{\"agent_id\":\"a\",\"status\":\"completed\"}</subagent_notification>",
        ),
        user_input_text_msg("turn 1 user"),
        assistant_msg("turn 1 assistant"),
        user_input_text_msg("turn 2 user"),
        assistant_msg("turn 2 assistant"),
    ];

    let modalities = default_input_modalities();
    let mut history = create_history_with_items(items);
    history.drop_last_n_user_turns(/*num_turns*/ 1);

    let expected_prefix_and_first_turn = vec![
        user_input_text_msg("<environment_context>ctx</environment_context>"),
        user_input_text_msg(
            "# AGENTS.md instructions for test_directory\n\n<INSTRUCTIONS>\ntest_text\n</INSTRUCTIONS>",
        ),
        user_input_text_msg(
            "<skill>\n<name>demo</name>\n<path>skills/demo/SKILL.md</path>\nbody\n</skill>",
        ),
        user_input_text_msg("<user_shell_command>echo 42</user_shell_command>"),
        user_input_text_msg(
            "<subagent_notification>{\"agent_id\":\"a\",\"status\":\"completed\"}</subagent_notification>",
        ),
        user_input_text_msg("turn 1 user"),
        assistant_msg("turn 1 assistant"),
    ];

    assert_eq!(
        history.for_prompt(&modalities),
        expected_prefix_and_first_turn
    );

    let expected_prefix_only = vec![
        user_input_text_msg("<environment_context>ctx</environment_context>"),
        user_input_text_msg(
            "# AGENTS.md instructions for test_directory\n\n<INSTRUCTIONS>\ntest_text\n</INSTRUCTIONS>",
        ),
        user_input_text_msg(
            "<skill>\n<name>demo</name>\n<path>skills/demo/SKILL.md</path>\nbody\n</skill>",
        ),
        user_input_text_msg("<user_shell_command>echo 42</user_shell_command>"),
        user_input_text_msg(
            "<subagent_notification>{\"agent_id\":\"a\",\"status\":\"completed\"}</subagent_notification>",
        ),
    ];

    let mut history = create_history_with_items(vec![
        user_input_text_msg("<environment_context>ctx</environment_context>"),
        user_input_text_msg(
            "# AGENTS.md instructions for test_directory\n\n<INSTRUCTIONS>\ntest_text\n</INSTRUCTIONS>",
        ),
        user_input_text_msg(
            "<skill>\n<name>demo</name>\n<path>skills/demo/SKILL.md</path>\nbody\n</skill>",
        ),
        user_input_text_msg("<user_shell_command>echo 42</user_shell_command>"),
        user_input_text_msg(
            "<subagent_notification>{\"agent_id\":\"a\",\"status\":\"completed\"}</subagent_notification>",
        ),
        user_input_text_msg("turn 1 user"),
        assistant_msg("turn 1 assistant"),
        user_input_text_msg("turn 2 user"),
        assistant_msg("turn 2 assistant"),
    ]);
    history.drop_last_n_user_turns(/*num_turns*/ 2);
    assert_eq!(history.for_prompt(&modalities), expected_prefix_only);

    let mut history = create_history_with_items(vec![
        user_input_text_msg("<environment_context>ctx</environment_context>"),
        user_input_text_msg(
            "# AGENTS.md instructions for test_directory\n\n<INSTRUCTIONS>\ntest_text\n</INSTRUCTIONS>",
        ),
        user_input_text_msg(
            "<skill>\n<name>demo</name>\n<path>skills/demo/SKILL.md</path>\nbody\n</skill>",
        ),
        user_input_text_msg("<user_shell_command>echo 42</user_shell_command>"),
        user_input_text_msg(
            "<subagent_notification>{\"agent_id\":\"a\",\"status\":\"completed\"}</subagent_notification>",
        ),
        user_input_text_msg("turn 1 user"),
        assistant_msg("turn 1 assistant"),
        user_input_text_msg("turn 2 user"),
        assistant_msg("turn 2 assistant"),
    ]);
    history.drop_last_n_user_turns(/*num_turns*/ 3);
    assert_eq!(history.for_prompt(&modalities), expected_prefix_only);
}

#[test]
fn drop_last_n_user_turns_trims_context_updates_above_rolled_back_turn() {
    let items = vec![
        assistant_msg("session prefix item"),
        user_input_text_msg("turn 1 user"),
        assistant_msg("turn 1 assistant"),
        developer_msg("Generated images are saved to /tmp as /tmp/image-1.png by default."),
        developer_msg("<collaboration_mode>ROLLED_BACK_DEV_INSTRUCTIONS</collaboration_mode>"),
        developer_msg("# Agent Role: feature-owner\n\nROLLED_BACK_AGENT_ROLE_BODY"),
        user_input_text_msg(
            "<environment_context><cwd>PRETURN_CONTEXT_DIFF_CWD</cwd></environment_context>",
        ),
        user_input_text_msg("turn 2 user"),
        assistant_msg("turn 2 assistant"),
    ];

    let modalities = default_input_modalities();
    let mut history = create_history_with_items(items);
    let reference_context_item = reference_context_item();
    history.set_reference_context_item(Some(reference_context_item.clone()));
    history.drop_last_n_user_turns(/*num_turns*/ 1);

    assert_eq!(
        history.clone().for_prompt(&modalities),
        vec![
            assistant_msg("session prefix item"),
            user_input_text_msg("turn 1 user"),
            assistant_msg("turn 1 assistant"),
            developer_msg("Generated images are saved to /tmp as /tmp/image-1.png by default."),
        ]
    );
    assert_eq!(
        serde_json::to_value(history.reference_context_item())
            .expect("serialize retained reference context item"),
        serde_json::to_value(Some(reference_context_item))
            .expect("serialize expected reference context item")
    );
}

#[test]
fn drop_last_n_user_turns_clears_reference_context_for_mixed_developer_context_bundles() {
    let items = vec![
        user_input_text_msg("turn 1 user"),
        assistant_msg("turn 1 assistant"),
        developer_msg_with_fragments(&[
            "<permissions instructions>contextual permissions</permissions instructions>",
            "persistent plugin instructions",
        ]),
        user_input_text_msg(
            "<environment_context><cwd>PRETURN_CONTEXT_DIFF_CWD</cwd></environment_context>",
        ),
        user_input_text_msg("turn 2 user"),
        assistant_msg("turn 2 assistant"),
    ];

    let modalities = default_input_modalities();
    let mut history = create_history_with_items(items);
    history.set_reference_context_item(Some(reference_context_item()));
    history.drop_last_n_user_turns(/*num_turns*/ 1);

    assert_eq!(
        history.clone().for_prompt(&modalities),
        vec![
            user_input_text_msg("turn 1 user"),
            assistant_msg("turn 1 assistant"),
        ]
    );
    assert!(history.reference_context_item().is_none());
}

#[test]
fn remove_first_item_handles_custom_tool_pair() {
    let items = vec![
        ResponseItem::CustomToolCall {
            id: None,
            status: None,
            call_id: "tool-1".to_string(),
            name: "my_tool".to_string(),
            input: "{}".to_string(),
        },
        ResponseItem::CustomToolCallOutput {
            call_id: "tool-1".to_string(),
            name: None,
            output: FunctionCallOutputPayload::from_text("ok".to_string()),
        },
    ];
    let mut h = create_history_with_items(items);
    h.remove_first_item();
    assert_eq!(h.raw_items(), vec![]);
}

#[test]
fn normalization_retains_local_shell_outputs() {
    let items = vec![
        ResponseItem::LocalShellCall {
            id: None,
            call_id: Some("shell-1".to_string()),
            status: LocalShellStatus::Completed,
            action: LocalShellAction::Exec(LocalShellExecAction {
                command: vec!["echo".to_string(), "hi".to_string()],
                timeout_ms: None,
                working_directory: None,
                env: None,
                user: None,
            }),
        },
        ResponseItem::FunctionCallOutput {
            call_id: "shell-1".to_string(),
            output: FunctionCallOutputPayload::from_text("Total output lines: 1\n\nok".to_string()),
        },
    ];

    let modalities = default_input_modalities();
    let history = create_history_with_items(items.clone());
    let normalized = history.for_prompt(&modalities);
    assert_eq!(normalized, items);
}

#[test]
fn record_items_truncates_function_call_output_content() {
    let mut history = ContextManager::new();
    // Any reasonably small token budget works; the test only cares that
    // truncation happens and the marker is present.
    let policy = TruncationPolicy::Tokens(1_000);
    let long_line = "a very long line to trigger truncation\n";
    let long_output = long_line.repeat(2_500);
    let item = ResponseItem::FunctionCallOutput {
        call_id: "call-100".to_string(),
        output: FunctionCallOutputPayload {
            body: FunctionCallOutputBody::Text(long_output.clone()),
            success: Some(true),
        },
    };

    history.record_items([&item], policy);

    assert_eq!(history.items.len(), 1);
    match &history.items[0] {
        ResponseItem::FunctionCallOutput { output, .. } => {
            let content = output.text_content().unwrap_or_default();
            assert_ne!(content, long_output);
            assert!(
                content.contains("tokens truncated"),
                "expected token-based truncation marker, got {content}"
            );
            assert!(
                content.contains("tokens truncated"),
                "expected truncation marker, got {content}"
            );
        }
        other => panic!("unexpected history item: {other:?}"),
    }
}

#[test]
fn record_items_truncates_custom_tool_call_output_content() {
    let mut history = ContextManager::new();
    let policy = TruncationPolicy::Tokens(1_000);
    let line = "custom output that is very long\n";
    let long_output = line.repeat(2_500);
    let item = ResponseItem::CustomToolCallOutput {
        call_id: "tool-200".to_string(),
        name: None,
        output: FunctionCallOutputPayload::from_text(long_output.clone()),
    };

    history.record_items([&item], policy);

    assert_eq!(history.items.len(), 1);
    match &history.items[0] {
        ResponseItem::CustomToolCallOutput { output, .. } => {
            let output = output.text_content().unwrap_or_default();
            assert_ne!(output, long_output);
            assert!(
                output.contains("tokens truncated"),
                "expected token-based truncation marker, got {output}"
            );
            assert!(
                output.contains("tokens truncated") || output.contains("bytes truncated"),
                "expected truncation marker, got {output}"
            );
        }
        other => panic!("unexpected history item: {other:?}"),
    }
}

#[test]
fn record_items_respects_custom_token_limit() {
    let mut history = ContextManager::new();
    let policy = TruncationPolicy::Tokens(10);
    let long_output = "tokenized content repeated many times ".repeat(200);
    let item = ResponseItem::FunctionCallOutput {
        call_id: "call-custom-limit".to_string(),
        output: FunctionCallOutputPayload {
            body: FunctionCallOutputBody::Text(long_output),
            success: Some(true),
        },
    };

    history.record_items([&item], policy);

    let stored = match &history.items[0] {
        ResponseItem::FunctionCallOutput { output, .. } => output,
        other => panic!("unexpected history item: {other:?}"),
    };
    assert!(
        stored
            .text_content()
            .is_some_and(|content| content.contains("tokens truncated"))
    );
}

fn assert_truncated_message_matches(message: &str, line: &str, expected_removed: usize) {
    let pattern = truncated_message_pattern(line);
    let regex = Regex::new(&pattern).unwrap_or_else(|err| {
        panic!("failed to compile regex {pattern}: {err}");
    });
    let captures = regex
        .captures(message)
        .unwrap_or_else(|| panic!("message failed to match pattern {pattern}: {message}"));
    let body = captures
        .name("body")
        .expect("missing body capture")
        .as_str();
    assert!(
        body.len() <= EXEC_FORMAT_MAX_BYTES,
        "body exceeds byte limit: {} bytes",
        body.len()
    );
    let removed: usize = captures
        .name("removed")
        .expect("missing removed capture")
        .as_str()
        .parse()
        .unwrap_or_else(|err| panic!("invalid removed tokens: {err}"));
    assert_eq!(removed, expected_removed, "mismatched removed token count");
}

fn truncated_message_pattern(line: &str) -> String {
    let escaped_line = regex_lite::escape(line);
    format!(r"(?s)^(?P<body>{escaped_line}.*?)(?:\r?)?…(?P<removed>\d+) tokens truncated…(?:.*)?$")
}

#[test]
fn format_exec_output_truncates_large_error() {
    let line = "very long execution error line that should trigger truncation\n";
    let large_error = line.repeat(2_500); // way beyond both byte and line limits

    let truncated = truncate_exec_output(&large_error);

    assert_truncated_message_matches(&truncated, line, /*expected_removed*/ 36250);
    assert_ne!(truncated, large_error);
}

#[test]
fn format_exec_output_marks_byte_truncation_without_omitted_lines() {
    let long_line = "a".repeat(EXEC_FORMAT_MAX_BYTES + 10000);
    let truncated = truncate_exec_output(&long_line);
    assert_ne!(truncated, long_line);
    assert_truncated_message_matches(&truncated, "a", /*expected_removed*/ 2500);
    assert!(
        !truncated.contains("omitted"),
        "line omission marker should not appear when no lines were dropped: {truncated}"
    );
}

#[test]
fn format_exec_output_returns_original_when_within_limits() {
    let content = "example output\n".repeat(10);
    assert_eq!(truncate_exec_output(&content), content);
}

#[test]
fn format_exec_output_reports_omitted_lines_and_keeps_head_and_tail() {
    let total_lines = 2_000;
    let filler = "x".repeat(64);
    let content: String = (0..total_lines)
        .map(|idx| format!("line-{idx}-{filler}\n"))
        .collect();

    let truncated = truncate_exec_output(&content);
    assert_truncated_message_matches(&truncated, "line-0-", /*expected_removed*/ 34_723);
    assert!(
        truncated.contains("line-0-"),
        "expected head line to remain: {truncated}"
    );

    let last_line = format!("line-{}-", total_lines - 1);
    assert!(
        truncated.contains(&last_line),
        "expected tail line to remain: {truncated}"
    );
}

#[test]
fn format_exec_output_prefers_line_marker_when_both_limits_exceeded() {
    let total_lines = 300;
    let long_line = "x".repeat(256);
    let content: String = (0..total_lines)
        .map(|idx| format!("line-{idx}-{long_line}\n"))
        .collect();

    let truncated = truncate_exec_output(&content);

    assert_truncated_message_matches(&truncated, "line-0-", /*expected_removed*/ 17_423);
}

#[cfg(not(debug_assertions))]
#[test]
fn normalize_adds_missing_output_for_function_call() {
    let items = vec![ResponseItem::FunctionCall {
        id: None,
        name: "do_it".to_string(),
        namespace: None,
        arguments: "{}".to_string(),
        call_id: "call-x".to_string(),
    }];
    let mut h = create_history_with_items(items);

    h.normalize_history(&default_input_modalities(), true);

    assert_eq!(
        h.raw_items(),
        vec![
            ResponseItem::FunctionCall {
                id: None,
                name: "do_it".to_string(),
                namespace: None,
                arguments: "{}".to_string(),
                call_id: "call-x".to_string(),
            },
            ResponseItem::FunctionCallOutput {
                call_id: "call-x".to_string(),
                output: FunctionCallOutputPayload::from_text("aborted".to_string()),
            },
        ]
    );
}

#[cfg(not(debug_assertions))]
#[test]
fn normalize_adds_missing_output_for_custom_tool_call() {
    let items = vec![ResponseItem::CustomToolCall {
        id: None,
        status: None,
        call_id: "tool-x".to_string(),
        name: "custom".to_string(),
        input: "{}".to_string(),
    }];
    let mut h = create_history_with_items(items);

    h.normalize_history(&default_input_modalities(), true);

    assert_eq!(
        h.raw_items(),
        vec![
            ResponseItem::CustomToolCall {
                id: None,
                status: None,
                call_id: "tool-x".to_string(),
                name: "custom".to_string(),
                input: "{}".to_string(),
            },
            ResponseItem::CustomToolCallOutput {
                call_id: "tool-x".to_string(),
                name: None,
                output: FunctionCallOutputPayload::from_text("aborted".to_string()),
            },
        ]
    );
}

#[cfg(not(debug_assertions))]
#[test]
fn normalize_adds_missing_output_for_local_shell_call_with_id() {
    let items = vec![ResponseItem::LocalShellCall {
        id: None,
        call_id: Some("shell-1".to_string()),
        status: LocalShellStatus::Completed,
        action: LocalShellAction::Exec(LocalShellExecAction {
            command: vec!["echo".to_string(), "hi".to_string()],
            timeout_ms: None,
            working_directory: None,
            env: None,
            user: None,
        }),
    }];
    let mut h = create_history_with_items(items);

    h.normalize_history(&default_input_modalities(), true);

    assert_eq!(
        h.raw_items(),
        vec![
            ResponseItem::LocalShellCall {
                id: None,
                call_id: Some("shell-1".to_string()),
                status: LocalShellStatus::Completed,
                action: LocalShellAction::Exec(LocalShellExecAction {
                    command: vec!["echo".to_string(), "hi".to_string()],
                    timeout_ms: None,
                    working_directory: None,
                    env: None,
                    user: None,
                }),
            },
            ResponseItem::FunctionCallOutput {
                call_id: "shell-1".to_string(),
                output: FunctionCallOutputPayload::from_text("aborted".to_string()),
            },
        ]
    );
}

#[cfg(not(debug_assertions))]
#[test]
fn normalize_removes_orphan_function_call_output() {
    let items = vec![ResponseItem::FunctionCallOutput {
        call_id: "orphan-1".to_string(),
        output: FunctionCallOutputPayload::from_text("ok".to_string()),
    }];
    let mut h = create_history_with_items(items);

    h.normalize_history(&default_input_modalities(), true);

    assert_eq!(h.raw_items(), vec![]);
}

#[cfg(not(debug_assertions))]
#[test]
fn normalize_removes_orphan_custom_tool_call_output() {
    let items = vec![ResponseItem::CustomToolCallOutput {
        call_id: "orphan-2".to_string(),
        name: None,
        output: FunctionCallOutputPayload::from_text("ok".to_string()),
    }];
    let mut h = create_history_with_items(items);

    h.normalize_history(&default_input_modalities(), true);

    assert_eq!(h.raw_items(), vec![]);
}

#[cfg(not(debug_assertions))]
#[test]
fn normalize_mixed_inserts_and_removals() {
    let items = vec![
        // Will get an inserted output
        ResponseItem::FunctionCall {
            id: None,
            name: "f1".to_string(),
            namespace: None,
            arguments: "{}".to_string(),
            call_id: "c1".to_string(),
        },
        // Orphan output that should be removed
        ResponseItem::FunctionCallOutput {
            call_id: "c2".to_string(),
            output: FunctionCallOutputPayload::from_text("ok".to_string()),
        },
        // Will get an inserted custom tool output
        ResponseItem::CustomToolCall {
            id: None,
            status: None,
            call_id: "t1".to_string(),
            name: "tool".to_string(),
            input: "{}".to_string(),
        },
        // Local shell call also gets an inserted function call output
        ResponseItem::LocalShellCall {
            id: None,
            call_id: Some("s1".to_string()),
            status: LocalShellStatus::Completed,
            action: LocalShellAction::Exec(LocalShellExecAction {
                command: vec!["echo".to_string()],
                timeout_ms: None,
                working_directory: None,
                env: None,
                user: None,
            }),
        },
    ];
    let mut h = create_history_with_items(items);

    h.normalize_history(&default_input_modalities(), true);

    assert_eq!(
        h.raw_items(),
        vec![
            ResponseItem::FunctionCall {
                id: None,
                name: "f1".to_string(),
                namespace: None,
                arguments: "{}".to_string(),
                call_id: "c1".to_string(),
            },
            ResponseItem::FunctionCallOutput {
                call_id: "c1".to_string(),
                output: FunctionCallOutputPayload::from_text("aborted".to_string()),
            },
            ResponseItem::CustomToolCall {
                id: None,
                status: None,
                call_id: "t1".to_string(),
                name: "tool".to_string(),
                input: "{}".to_string(),
            },
            ResponseItem::CustomToolCallOutput {
                call_id: "t1".to_string(),
                name: None,
                output: FunctionCallOutputPayload::from_text("aborted".to_string()),
            },
            ResponseItem::LocalShellCall {
                id: None,
                call_id: Some("s1".to_string()),
                status: LocalShellStatus::Completed,
                action: LocalShellAction::Exec(LocalShellExecAction {
                    command: vec!["echo".to_string()],
                    timeout_ms: None,
                    working_directory: None,
                    env: None,
                    user: None,
                }),
            },
            ResponseItem::FunctionCallOutput {
                call_id: "s1".to_string(),
                output: FunctionCallOutputPayload::from_text("aborted".to_string()),
            },
        ]
    );
}

#[test]
fn normalize_adds_missing_output_for_function_call_inserts_output() {
    let items = vec![ResponseItem::FunctionCall {
        id: None,
        name: "do_it".to_string(),
        namespace: None,
        arguments: "{}".to_string(),
        call_id: "call-x".to_string(),
    }];
    let mut h = create_history_with_items(items);
    h.normalize_history(&default_input_modalities(), true);
    assert_eq!(
        h.raw_items(),
        vec![
            ResponseItem::FunctionCall {
                id: None,
                name: "do_it".to_string(),
                namespace: None,
                arguments: "{}".to_string(),
                call_id: "call-x".to_string(),
            },
            ResponseItem::FunctionCallOutput {
                call_id: "call-x".to_string(),
                output: FunctionCallOutputPayload::from_text("aborted".to_string()),
            },
        ]
    );
}

#[test]
fn normalize_adds_missing_output_for_tool_search_call() {
    let items = vec![ResponseItem::ToolSearchCall {
        id: None,
        call_id: Some("search-call-x".to_string()),
        status: Some("completed".to_string()),
        execution: "client".to_string(),
        arguments: "{}".into(),
    }];
    let mut h = create_history_with_items(items);

    h.normalize_history(&default_input_modalities(), true);

    assert_eq!(
        h.raw_items(),
        vec![
            ResponseItem::ToolSearchCall {
                id: None,
                call_id: Some("search-call-x".to_string()),
                status: Some("completed".to_string()),
                execution: "client".to_string(),
                arguments: "{}".into(),
            },
            ResponseItem::ToolSearchOutput {
                call_id: Some("search-call-x".to_string()),
                status: "completed".to_string(),
                execution: "client".to_string(),
                tools: Vec::new(),
            },
        ]
    );
}

/// Regression for the in-flight call window: an auxiliary scan of live history
/// (used while a turn is still running, e.g. to forward tool images in a
/// followup) must not synthesize an `aborted` output for a call whose output
/// has not arrived yet. `for_prompt` is the model-request projection and keeps
/// its existing normalization for settled history.
#[test]
fn model_visible_items_for_scan_keeps_in_flight_call_without_output() {
    let call = ResponseItem::CustomToolCall {
        id: None,
        status: Some("completed".to_string()),
        call_id: "exec-in-flight".to_string(),
        name: "exec".to_string(),
        input: "{}".to_string(),
    };
    let history = create_history_with_items(vec![call.clone()]);

    let scanned = history.model_visible_items_for_scan(&default_input_modalities());

    // The pending call survives verbatim; no `aborted` output is inserted.
    assert_eq!(scanned, vec![call]);
}

#[test]
fn model_visible_items_for_scan_filters_quarantined_items() {
    let target = ModelInputItemReference {
        kind: ModelInputItemKind::FunctionCall,
        call_id: "call-quarantined".to_string(),
    };
    let items = vec![
        ResponseItem::FunctionCall {
            id: None,
            name: "do_it".to_string(),
            namespace: None,
            arguments: "{}".to_string(),
            call_id: "call-quarantined".to_string(),
        },
        ResponseItem::FunctionCallOutput {
            call_id: "call-quarantined".to_string(),
            output: FunctionCallOutputPayload::from_text("untrusted".to_string()),
        },
        ResponseItem::ModelContextQuarantine {
            target: target.into(),
            reason: "provider rejected transaction".to_string(),
            error_code: None,
            error_param: None,
        },
        user_input_text_msg("keep me"),
    ];
    let history = create_history_with_items(items);

    let scanned = history.model_visible_items_for_scan(&default_input_modalities());

    // The quarantined call/output pair is dropped; the quarantine marker itself
    // and the unrelated user message remain.
    assert_eq!(
        scanned,
        vec![
            ResponseItem::ModelContextQuarantine {
                target: ModelInputItemReference {
                    kind: ModelInputItemKind::FunctionCall,
                    call_id: "call-quarantined".to_string(),
                }
                .into(),
                reason: "provider rejected transaction".to_string(),
                error_code: None,
                error_param: None,
            },
            user_input_text_msg("keep me"),
        ]
    );
}

#[test]
fn quarantine_excludes_complete_tool_transaction_before_normalization() {
    let target = ModelInputItemReference {
        kind: ModelInputItemKind::FunctionCall,
        call_id: "call-quarantined".to_string(),
    };
    let items = vec![
        ResponseItem::FunctionCall {
            id: None,
            name: "broken_tool".to_string(),
            namespace: None,
            arguments: "{\"bad\":true}".to_string(),
            call_id: target.call_id.clone(),
        },
        ResponseItem::FunctionCallOutput {
            call_id: target.call_id.clone(),
            output: FunctionCallOutputPayload::from_text("untrusted".to_string()),
        },
        ResponseItem::ModelContextQuarantine {
            target: target.clone().into(),
            reason: "provider rejected transaction".to_string(),
            error_code: Some("invalid_value".to_string()),
            error_param: Some("input[0].arguments".to_string()),
        },
    ];
    let history = create_history_with_items(items);

    assert!(!history.has_complete_unique_model_input_transaction(&target));
    let prompt = history.clone().for_prompt(&default_input_modalities());

    assert_eq!(
        prompt,
        vec![ResponseItem::ModelContextQuarantine {
            target: target.into(),
            reason: "provider rejected transaction".to_string(),
            error_code: Some("invalid_value".to_string()),
            error_param: Some("input[0].arguments".to_string()),
        }]
    );
    assert_eq!(history.raw_items().len(), 3);
}

#[test]
fn quarantine_prevents_synthetic_output_for_locally_rejected_call() {
    let items = vec![
        ResponseItem::ToolSearchCall {
            id: None,
            call_id: Some("search-invalid".to_string()),
            status: Some("completed".to_string()),
            execution: "client".to_string(),
            arguments: serde_json::json!({"unexpected": true}),
        },
        ResponseItem::ModelContextQuarantine {
            target: ModelInputItemReference {
                kind: ModelInputItemKind::ToolSearchCall,
                call_id: "search-invalid".to_string(),
            }
            .into(),
            reason: "local parse failed".to_string(),
            error_code: Some("local_tool_call_parse_failed".to_string()),
            error_param: None,
        },
    ];
    let prompt = create_history_with_items(items).for_prompt(&default_input_modalities());

    assert!(matches!(
        prompt.as_slice(),
        [ResponseItem::ModelContextQuarantine { .. }]
    ));
}

#[test]
fn item_quarantine_excludes_missing_id_tool_search_before_normalization() {
    let call = ResponseItem::ToolSearchCall {
        id: None,
        call_id: None,
        status: Some("completed".to_string()),
        execution: "client".to_string(),
        arguments: serde_json::json!({"unexpected": true}),
    };
    let fingerprint = protocol::models::model_context_item_fingerprint(&call).expect("fingerprint");
    let marker = ResponseItem::ModelContextQuarantine {
        target: protocol::error::ModelContextQuarantineReference::ModelItem {
            kind: ModelInputItemKind::ToolSearchCall,
            call_id: None,
            item_id: None,
            fingerprint,
        },
        reason: "local parse failed".to_string(),
        error_code: Some("local_tool_call_parse_failed".to_string()),
        error_param: None,
    };

    let prompt =
        create_history_with_items(vec![call, marker]).for_prompt(&default_input_modalities());

    assert!(matches!(
        prompt.as_slice(),
        [ResponseItem::ModelContextQuarantine { .. }]
    ));
}

#[test]
fn item_quarantine_fingerprint_survives_serde_roundtrip() {
    let call = ResponseItem::ToolSearchCall {
        id: Some("transient-provider-id".to_string()),
        call_id: None,
        status: Some("completed".to_string()),
        execution: "client".to_string(),
        arguments: serde_json::json!({"unexpected": true}),
    };
    let fingerprint = protocol::models::model_context_item_fingerprint(&call).expect("fingerprint");
    let marker = ResponseItem::ModelContextQuarantine {
        target: protocol::error::ModelContextQuarantineReference::ModelItem {
            kind: ModelInputItemKind::ToolSearchCall,
            call_id: None,
            item_id: Some("transient-provider-id".to_string()),
            fingerprint,
        },
        reason: "local parse failed".to_string(),
        error_code: Some("local_tool_call_parse_failed".to_string()),
        error_param: None,
    };
    let serialized = serde_json::to_string(&vec![call, marker]).expect("serialize");
    let restored: Vec<ResponseItem> = serde_json::from_str(&serialized).expect("deserialize");

    let prompt = create_history_with_items(restored).for_prompt(&default_input_modalities());

    assert!(matches!(
        prompt.as_slice(),
        [ResponseItem::ModelContextQuarantine { .. }]
    ));
}

#[test]
fn quarantine_token_estimates_use_bounded_notice_instead_of_raw_transaction() {
    let target = ModelInputItemReference {
        kind: ModelInputItemKind::FunctionCall,
        call_id: "call-quarantined-estimate".to_string(),
    };
    let reason = "invalid historical tool output ".repeat(1_000);
    let error_param = format!("input[0].output.{}", "x".repeat(10_000));
    let quarantine = ResponseItem::ModelContextQuarantine {
        target: target.clone().into(),
        reason: reason.clone(),
        error_code: Some("invalid_value".to_string()),
        error_param: Some(error_param.clone()),
    };
    let notice = protocol::models::model_context_quarantine_notice(
        match &quarantine {
            ResponseItem::ModelContextQuarantine { target, .. } => target,
            _ => unreachable!(),
        },
        &reason,
        Some("invalid_value"),
        Some(&error_param),
    );
    let expected_notice_tokens = estimate_item_token_count(&notice);
    let expected_notice_bytes = estimate_response_item_model_visible_bytes(&notice);
    let history = create_history_with_items(vec![
        ResponseItem::FunctionCall {
            id: None,
            name: "lookup".to_string(),
            namespace: None,
            arguments: "{}".to_string(),
            call_id: target.call_id.clone(),
        },
        ResponseItem::FunctionCallOutput {
            call_id: target.call_id,
            output: FunctionCallOutputPayload::from_text("x".repeat(100_000)),
        },
        quarantine,
    ]);

    assert_eq!(
        history
            .estimate_token_count_with_base_instructions(&BaseInstructions {
                text: String::new(),
            })
            .expect("token estimate"),
        expected_notice_tokens
    );
    assert_eq!(
        history.get_total_token_usage(/*server_reasoning_included*/ true),
        expected_notice_tokens
    );
    let breakdown = history.get_total_token_usage_breakdown();
    assert_eq!(
        breakdown.all_history_items_model_visible_bytes,
        expected_notice_bytes
    );
    assert_eq!(
        breakdown.estimated_tokens_of_items_added_since_last_successful_api_response,
        expected_notice_tokens
    );
    assert_eq!(
        breakdown.estimated_bytes_of_items_added_since_last_successful_api_response,
        expected_notice_bytes
    );
    assert!(expected_notice_bytes < 2_000);
}

#[test]
fn recomputed_quarantine_usage_does_not_double_count_notice() {
    let target = ModelInputItemReference {
        kind: ModelInputItemKind::FunctionCall,
        call_id: "call-recomputed-quarantine".to_string(),
    };
    let quarantine = ResponseItem::ModelContextQuarantine {
        target: target.clone().into(),
        reason: "provider rejected transaction".to_string(),
        error_code: Some("invalid_value".to_string()),
        error_param: Some("input[0].arguments".to_string()),
    };
    let notice = protocol::models::model_context_quarantine_notice(
        match &quarantine {
            ResponseItem::ModelContextQuarantine { target, .. } => target,
            _ => unreachable!(),
        },
        "provider rejected transaction",
        Some("invalid_value"),
        Some("input[0].arguments"),
    );
    let expected_notice_tokens = estimate_item_token_count(&notice);
    let mut history = create_history_with_items(vec![
        ResponseItem::FunctionCall {
            id: None,
            name: "lookup".to_string(),
            namespace: None,
            arguments: "{}".to_string(),
            call_id: target.call_id.clone(),
        },
        ResponseItem::FunctionCallOutput {
            call_id: target.call_id,
            output: FunctionCallOutputPayload::from_text("rejected".to_string()),
        },
        quarantine,
    ]);
    history.set_token_info(Some(TokenUsageInfo {
        total_token_usage: TokenUsage {
            total_tokens: 500,
            ..Default::default()
        },
        last_token_usage: TokenUsage {
            total_tokens: 500,
            ..Default::default()
        },
        model_context_window: None,
    }));

    assert_eq!(
        history.get_total_token_usage(/*server_reasoning_included*/ true),
        500 + expected_notice_tokens
    );

    history.set_recomputed_token_info(TokenUsageInfo {
        total_token_usage: TokenUsage {
            total_tokens: 500,
            ..Default::default()
        },
        last_token_usage: TokenUsage {
            total_tokens: expected_notice_tokens,
            ..Default::default()
        },
        model_context_window: None,
    });

    assert_eq!(
        history.get_total_token_usage(/*server_reasoning_included*/ true),
        expected_notice_tokens
    );
    assert_eq!(
        history
            .get_total_token_usage_breakdown()
            .estimated_tokens_of_items_added_since_last_successful_api_response,
        0
    );
}

#[test]
fn recomputed_quarantine_usage_only_estimates_items_after_exact_boundary() {
    let target = ModelInputItemReference {
        kind: ModelInputItemKind::FunctionCall,
        call_id: "call-quarantine-boundary".to_string(),
    };
    let quarantine = ResponseItem::ModelContextQuarantine {
        target: target.clone().into(),
        reason: "provider rejected transaction".to_string(),
        error_code: Some("invalid_value".to_string()),
        error_param: Some("input[0].arguments".to_string()),
    };
    let notice = protocol::models::model_context_quarantine_notice(
        match &quarantine {
            ResponseItem::ModelContextQuarantine { target, .. } => target,
            _ => unreachable!(),
        },
        "provider rejected transaction",
        Some("invalid_value"),
        Some("input[0].arguments"),
    );
    let expected_notice_tokens = estimate_item_token_count(&notice);
    let mut history = create_history_with_items(vec![
        ResponseItem::FunctionCall {
            id: None,
            name: "lookup".to_string(),
            namespace: None,
            arguments: "{}".to_string(),
            call_id: target.call_id.clone(),
        },
        ResponseItem::FunctionCallOutput {
            call_id: target.call_id,
            output: FunctionCallOutputPayload::from_text("rejected".to_string()),
        },
        quarantine,
    ]);
    history.set_recomputed_token_info(TokenUsageInfo {
        total_token_usage: TokenUsage::default(),
        last_token_usage: TokenUsage {
            total_tokens: expected_notice_tokens,
            ..Default::default()
        },
        model_context_window: None,
    });

    let later_assistant = assistant_msg("later assistant response");
    history.record_items([&later_assistant], TruncationPolicy::Tokens(10_000));

    assert_eq!(
        history.get_total_token_usage(/*server_reasoning_included*/ true),
        expected_notice_tokens + estimate_item_token_count(&later_assistant)
    );
    let provider_usage = TokenUsage {
        total_tokens: 700,
        ..Default::default()
    };
    history.update_token_info(&provider_usage, None);
    assert_eq!(
        history.get_total_token_usage(/*server_reasoning_included*/ true),
        provider_usage.total_tokens
    );
}

#[test]
fn rollback_preserves_quarantine_when_target_transaction_survives() {
    let call_id = "call-before-rollback".to_string();
    let quarantine = ResponseItem::ModelContextQuarantine {
        target: ModelInputItemReference {
            kind: ModelInputItemKind::FunctionCall,
            call_id: call_id.clone(),
        }
        .into(),
        reason: "provider rejected transaction".to_string(),
        error_code: Some("invalid_value".to_string()),
        error_param: Some("input[2].arguments".to_string()),
    };
    let mut history = create_history_with_items(vec![
        user_msg("first turn"),
        ResponseItem::FunctionCall {
            id: None,
            name: "lookup".to_string(),
            namespace: None,
            arguments: "{}".to_string(),
            call_id: call_id.clone(),
        },
        ResponseItem::FunctionCallOutput {
            call_id,
            output: FunctionCallOutputPayload::from_text("done".to_string()),
        },
        user_msg("turn that discovered the invalid history"),
        quarantine.clone(),
    ]);

    history.drop_last_n_user_turns(1);

    assert_eq!(history.raw_items().last(), Some(&quarantine));
    let prompt = history.for_prompt(&default_input_modalities());
    assert!(!prompt.iter().any(|item| {
        matches!(
            item,
            ResponseItem::FunctionCall { call_id, .. }
                | ResponseItem::FunctionCallOutput { call_id, .. }
                if call_id == "call-before-rollback"
        )
    }));
}

#[test]
fn rollback_preserves_item_quarantine_when_fingerprinted_call_survives() {
    let call = ResponseItem::ToolSearchCall {
        id: None,
        call_id: None,
        status: Some("completed".to_string()),
        execution: "client".to_string(),
        arguments: serde_json::json!({"query": {"invalid": true}}),
    };
    let fingerprint = protocol::models::model_context_item_fingerprint(&call).expect("fingerprint");
    let quarantine = ResponseItem::ModelContextQuarantine {
        target: protocol::error::ModelContextQuarantineReference::ModelItem {
            kind: ModelInputItemKind::ToolSearchCall,
            call_id: None,
            item_id: None,
            fingerprint,
        },
        reason: "local parse failed".to_string(),
        error_code: Some("local_tool_call_parse_failed".to_string()),
        error_param: None,
    };
    let mut history = create_history_with_items(vec![
        user_msg("first turn"),
        call,
        user_msg("turn that discovered the invalid item"),
        quarantine.clone(),
    ]);

    history.drop_last_n_user_turns(1);

    assert_eq!(history.raw_items().last(), Some(&quarantine));
    let prompt = history.for_prompt(&default_input_modalities());
    assert!(
        !prompt
            .iter()
            .any(|item| matches!(item, ResponseItem::ToolSearchCall { .. }))
    );
}

#[cfg(debug_assertions)]
#[test]
#[should_panic]
fn normalize_adds_missing_output_for_custom_tool_call_panics_in_debug() {
    let items = vec![ResponseItem::CustomToolCall {
        id: None,
        status: None,
        call_id: "tool-x".to_string(),
        name: "custom".to_string(),
        input: "{}".to_string(),
    }];
    let mut h = create_history_with_items(items);
    h.normalize_history(&default_input_modalities(), true);
}

#[cfg(debug_assertions)]
#[test]
#[should_panic]
fn normalize_adds_missing_output_for_local_shell_call_with_id_panics_in_debug() {
    let items = vec![ResponseItem::LocalShellCall {
        id: None,
        call_id: Some("shell-1".to_string()),
        status: LocalShellStatus::Completed,
        action: LocalShellAction::Exec(LocalShellExecAction {
            command: vec!["echo".to_string(), "hi".to_string()],
            timeout_ms: None,
            working_directory: None,
            env: None,
            user: None,
        }),
    }];
    let mut h = create_history_with_items(items);
    h.normalize_history(&default_input_modalities(), true);
}

#[cfg(debug_assertions)]
#[test]
#[should_panic]
fn normalize_removes_orphan_function_call_output_panics_in_debug() {
    let items = vec![ResponseItem::FunctionCallOutput {
        call_id: "orphan-1".to_string(),
        output: FunctionCallOutputPayload::from_text("ok".to_string()),
    }];
    let mut h = create_history_with_items(items);
    h.normalize_history(&default_input_modalities(), true);
}

#[cfg(debug_assertions)]
#[test]
#[should_panic]
fn normalize_removes_orphan_custom_tool_call_output_panics_in_debug() {
    let items = vec![ResponseItem::CustomToolCallOutput {
        call_id: "orphan-2".to_string(),
        name: None,
        output: FunctionCallOutputPayload::from_text("ok".to_string()),
    }];
    let mut h = create_history_with_items(items);
    h.normalize_history(&default_input_modalities(), true);
}

#[cfg(not(debug_assertions))]
#[test]
fn normalize_removes_orphan_client_tool_search_output() {
    let items = vec![ResponseItem::ToolSearchOutput {
        call_id: Some("orphan-search".to_string()),
        status: "completed".to_string(),
        execution: "client".to_string(),
        tools: Vec::new(),
    }];
    let mut h = create_history_with_items(items);

    h.normalize_history(&default_input_modalities(), true);

    assert_eq!(h.raw_items(), vec![]);
}

#[cfg(debug_assertions)]
#[test]
#[should_panic]
fn normalize_removes_orphan_client_tool_search_output_panics_in_debug() {
    let items = vec![ResponseItem::ToolSearchOutput {
        call_id: Some("orphan-search".to_string()),
        status: "completed".to_string(),
        execution: "client".to_string(),
        tools: Vec::new(),
    }];
    let mut h = create_history_with_items(items);
    h.normalize_history(&default_input_modalities(), true);
}

#[test]
fn normalize_keeps_server_tool_search_output_without_matching_call() {
    let items = vec![ResponseItem::ToolSearchOutput {
        call_id: Some("server-search".to_string()),
        status: "completed".to_string(),
        execution: "server".to_string(),
        tools: Vec::new(),
    }];
    let mut h = create_history_with_items(items);

    h.normalize_history(&default_input_modalities(), true);

    assert_eq!(
        h.raw_items(),
        vec![ResponseItem::ToolSearchOutput {
            call_id: Some("server-search".to_string()),
            status: "completed".to_string(),
            execution: "server".to_string(),
            tools: Vec::new(),
        }]
    );
}

#[cfg(debug_assertions)]
#[test]
#[should_panic]
fn normalize_mixed_inserts_and_removals_panics_in_debug() {
    let items = vec![
        ResponseItem::FunctionCall {
            id: None,
            name: "f1".to_string(),
            namespace: None,
            arguments: "{}".to_string(),
            call_id: "c1".to_string(),
        },
        ResponseItem::FunctionCallOutput {
            call_id: "c2".to_string(),
            output: FunctionCallOutputPayload::from_text("ok".to_string()),
        },
        ResponseItem::CustomToolCall {
            id: None,
            status: None,
            call_id: "t1".to_string(),
            name: "tool".to_string(),
            input: "{}".to_string(),
        },
        ResponseItem::LocalShellCall {
            id: None,
            call_id: Some("s1".to_string()),
            status: LocalShellStatus::Completed,
            action: LocalShellAction::Exec(LocalShellExecAction {
                command: vec!["echo".to_string()],
                timeout_ms: None,
                working_directory: None,
                env: None,
                user: None,
            }),
        },
    ];
    let mut h = create_history_with_items(items);
    h.normalize_history(&default_input_modalities(), true);
}

#[test]
fn image_data_url_payload_does_not_dominate_message_estimate() {
    let payload = "A".repeat(100_000);
    let image_url = format!("data:image/png;base64,{payload}");
    let image_item = ResponseItem::Message {
        id: None,
        role: "user".to_string(),
        content: vec![
            ContentItem::InputText {
                text: "Here is the screenshot".to_string(),
            },
            ContentItem::InputImage {
                image_url,
                detail: Some(DEFAULT_IMAGE_DETAIL),
            },
        ],
        phase: None,
    };
    let text_only_item = ResponseItem::Message {
        id: None,
        role: "user".to_string(),
        content: vec![ContentItem::InputText {
            text: "Here is the screenshot".to_string(),
        }],
        phase: None,
    };

    let raw_len = serde_json::to_string(&image_item).unwrap().len() as i64;
    let estimated = estimate_response_item_model_visible_bytes(&image_item);
    let expected = raw_len - payload.len() as i64 + RESIZED_IMAGE_BYTES_ESTIMATE;
    let text_only_estimated = estimate_response_item_model_visible_bytes(&text_only_item);

    assert_eq!(estimated, expected);
    assert!(estimated < raw_len);
    assert!(estimated > text_only_estimated);
}

#[test]
fn image_data_url_payload_does_not_dominate_function_call_output_estimate() {
    let payload = "B".repeat(50_000);
    let image_url = format!("data:image/png;base64,{payload}");
    let item = ResponseItem::FunctionCallOutput {
        call_id: "call-abc".to_string(),
        output: FunctionCallOutputPayload::from_content_items(vec![
            FunctionCallOutputContentItem::InputText {
                text: "Screenshot captured".to_string(),
            },
            FunctionCallOutputContentItem::InputImage {
                image_url,
                detail: Some(DEFAULT_IMAGE_DETAIL),
            },
        ]),
    };

    let raw_len = serde_json::to_string(&item).unwrap().len() as i64;
    let estimated = estimate_response_item_model_visible_bytes(&item);
    let expected = raw_len - payload.len() as i64 + RESIZED_IMAGE_BYTES_ESTIMATE;

    assert_eq!(estimated, expected);
    assert!(estimated < raw_len);
}

#[test]
fn image_data_url_payload_does_not_dominate_custom_tool_call_output_estimate() {
    let payload = "C".repeat(50_000);
    let image_url = format!("data:image/png;base64,{payload}");
    let item = ResponseItem::CustomToolCallOutput {
        call_id: "call-js-repl".to_string(),
        name: None,
        output: FunctionCallOutputPayload::from_content_items(vec![
            FunctionCallOutputContentItem::InputText {
                text: "Screenshot captured".to_string(),
            },
            FunctionCallOutputContentItem::InputImage {
                image_url,
                detail: Some(DEFAULT_IMAGE_DETAIL),
            },
        ]),
    };

    let raw_len = serde_json::to_string(&item).unwrap().len() as i64;
    let estimated = estimate_response_item_model_visible_bytes(&item);
    let expected = raw_len - payload.len() as i64 + RESIZED_IMAGE_BYTES_ESTIMATE;

    assert_eq!(estimated, expected);
    assert!(estimated < raw_len);
}

fn inline_image_function_output(payload_len: usize) -> ResponseItem {
    let payload = "A".repeat(payload_len);
    let image_url = format!("data:image/png;base64,{payload}");
    ResponseItem::FunctionCallOutput {
        call_id: "call-img".to_string(),
        output: FunctionCallOutputPayload::from_content_items(vec![
            FunctionCallOutputContentItem::InputText {
                text: "<image attachment>".to_string(),
            },
            FunctionCallOutputContentItem::InputImage {
                image_url,
                detail: Some(DEFAULT_IMAGE_DETAIL),
            },
        ]),
    }
}

#[test]
fn wire_bytes_keep_full_base64_while_model_visible_discounts() {
    let item = inline_image_function_output(1_000_000);
    let raw_len = serde_json::to_string(&item).unwrap().len() as i64;
    let (model_visible, wire) = estimate_response_item_byte_costs(&item);

    // The on-the-wire cost is the true serialized length: no image discount.
    assert_eq!(wire, raw_len);
    assert_eq!(estimate_response_item_wire_bytes(&item), raw_len);
    // The model-visible cost keeps the token-accounting discount.
    assert_eq!(model_visible, estimate_response_item_model_visible_bytes(&item));
    assert!(model_visible < wire);
    // The gap is large (a full base64 screenshot), which is exactly why a
    // byte-limit gate must not use the model-visible number.
    assert!(wire > model_visible * 10);
}

#[test]
fn wire_bytes_estimate_matches_request_body_for_mixed_history() {
    let items = vec![
        user_input_text_msg("plain text"),
        inline_image_function_output(400_000),
        inline_image_function_output(250_000),
        ResponseItem::Message {
            id: None,
            role: "assistant".to_string(),
            content: vec![ContentItem::OutputText {
                text: "done".to_string(),
            }],
            phase: None,
        },
    ];
    let expected_wire = items
        .iter()
        .map(|item| serde_json::to_string(item).unwrap().len() as i64)
        .sum::<i64>();
    let history = create_history_with_items(items);
    let estimate = history.token_usage_estimate(false);

    assert_eq!(estimate.wire_bytes, expected_wire);
    assert!(estimate.total_bytes < estimate.wire_bytes);
}

#[test]
fn small_text_only_history_wire_equals_model_visible() {
    let items = vec![
        user_input_text_msg("hello"),
        ResponseItem::Message {
            id: None,
            role: "assistant".to_string(),
            content: vec![ContentItem::OutputText {
                text: "hi".to_string(),
            }],
            phase: None,
        },
    ];
    let history = create_history_with_items(items);
    let estimate = history.token_usage_estimate(false);

    // No inline images: wire and model-visible bytes coincide, so small
    // sessions are not newly flagged by a byte-limit gate.
    assert_eq!(estimate.wire_bytes, estimate.total_bytes);
    assert!(estimate.wire_bytes > 0);
}

#[test]
fn non_base64_image_urls_are_unchanged() {
    let message_item = ResponseItem::Message {
        id: None,
        role: "user".to_string(),
        content: vec![ContentItem::InputImage {
            image_url: "https://example.com/foo.png".to_string(),
            detail: Some(DEFAULT_IMAGE_DETAIL),
        }],
        phase: None,
    };
    let function_output_item = ResponseItem::FunctionCallOutput {
        call_id: "call-1".to_string(),
        output: FunctionCallOutputPayload::from_content_items(vec![
            FunctionCallOutputContentItem::InputImage {
                image_url: "file:///tmp/foo.png".to_string(),
                detail: Some(DEFAULT_IMAGE_DETAIL),
            },
        ]),
    };

    assert_eq!(
        estimate_response_item_model_visible_bytes(&message_item),
        serde_json::to_string(&message_item).unwrap().len() as i64
    );
    assert_eq!(
        estimate_response_item_model_visible_bytes(&function_output_item),
        serde_json::to_string(&function_output_item).unwrap().len() as i64
    );
}

#[test]
fn data_url_without_base64_marker_is_unchanged() {
    let item = ResponseItem::Message {
        id: None,
        role: "user".to_string(),
        content: vec![ContentItem::InputImage {
            image_url: "data:image/svg+xml,<svg xmlns='http://www.w3.org/2000/svg'/>".to_string(),
            detail: Some(DEFAULT_IMAGE_DETAIL),
        }],
        phase: None,
    };

    assert_eq!(
        estimate_response_item_model_visible_bytes(&item),
        serde_json::to_string(&item).unwrap().len() as i64
    );
}

#[test]
fn non_image_base64_data_url_is_unchanged() {
    let payload = "C".repeat(4_096);
    let image_url = format!("data:application/octet-stream;base64,{payload}");
    let item = ResponseItem::FunctionCallOutput {
        call_id: "call-octet".to_string(),
        output: FunctionCallOutputPayload::from_content_items(vec![
            FunctionCallOutputContentItem::InputImage {
                image_url,
                detail: Some(DEFAULT_IMAGE_DETAIL),
            },
        ]),
    };

    let raw_len = serde_json::to_string(&item).unwrap().len() as i64;
    let estimated = estimate_response_item_model_visible_bytes(&item);

    assert_eq!(estimated, raw_len);
}

#[test]
fn mixed_case_data_url_markers_are_adjusted() {
    let payload = "F".repeat(1_024);
    let image_url = format!("DATA:image/png;BASE64,{payload}");
    let item = ResponseItem::Message {
        id: None,
        role: "user".to_string(),
        content: vec![ContentItem::InputImage {
            image_url,
            detail: Some(DEFAULT_IMAGE_DETAIL),
        }],
        phase: None,
    };

    let raw_len = serde_json::to_string(&item).unwrap().len() as i64;
    let estimated = estimate_response_item_model_visible_bytes(&item);
    let expected = raw_len - payload.len() as i64 + RESIZED_IMAGE_BYTES_ESTIMATE;

    assert_eq!(estimated, expected);
}

#[test]
fn multiple_inline_images_apply_multiple_fixed_costs() {
    let payload_one = "D".repeat(100);
    let payload_two = "E".repeat(200);
    let image_url_one = format!("data:image/png;base64,{payload_one}");
    let image_url_two = format!("data:image/jpeg;base64,{payload_two}");
    let item = ResponseItem::Message {
        id: None,
        role: "user".to_string(),
        content: vec![
            ContentItem::InputText {
                text: "images".to_string(),
            },
            ContentItem::InputImage {
                image_url: image_url_one,
                detail: Some(DEFAULT_IMAGE_DETAIL),
            },
            ContentItem::InputImage {
                image_url: image_url_two,
                detail: Some(DEFAULT_IMAGE_DETAIL),
            },
        ],
        phase: None,
    };

    let raw_len = serde_json::to_string(&item).unwrap().len() as i64;
    let payload_sum = (payload_one.len() + payload_two.len()) as i64;
    let estimated = estimate_response_item_model_visible_bytes(&item);
    let expected = raw_len - payload_sum + (2 * RESIZED_IMAGE_BYTES_ESTIMATE);

    assert_eq!(estimated, expected);
}

#[test]
fn original_detail_images_scale_with_dimensions() {
    // 2304x864 at 32px patches yields 72 * 27 = 1,944 patches.
    // The byte heuristic uses 4 bytes per token, so the replacement cost is 7,776 bytes.
    const EXPECTED_ORIGINAL_DETAIL_IMAGE_BYTES: i64 = 7_776;

    let width = 2304;
    let height = 864;
    let image = ImageBuffer::from_pixel(width, height, Rgba([12u8, 34, 56, 255]));
    let mut bytes = std::io::Cursor::new(Vec::new());
    image
        .write_to(&mut bytes, ImageFormat::Png)
        .expect("encode png");
    let payload = BASE64_STANDARD.encode(bytes.get_ref());
    let image_url = format!("data:image/png;base64,{payload}");
    let item = ResponseItem::FunctionCallOutput {
        call_id: "call-original".to_string(),
        output: FunctionCallOutputPayload::from_content_items(vec![
            FunctionCallOutputContentItem::InputImage {
                image_url,
                detail: Some(ImageDetail::Original),
            },
        ]),
    };

    let raw_len = serde_json::to_string(&item).unwrap().len() as i64;
    let estimated = estimate_response_item_model_visible_bytes(&item);
    let expected = raw_len - payload.len() as i64 + EXPECTED_ORIGINAL_DETAIL_IMAGE_BYTES;

    assert_eq!(estimated, expected);
}

#[test]
fn original_detail_images_are_capped_at_max_patch_count() {
    // 3201x3201 at 32px patches yields 101 * 101 = 10,201 patches,
    // which exceeds the original-detail patch budget.
    let width = 3201;
    let height = 3201;
    let image = ImageBuffer::from_pixel(width, height, Luma([12u8]));
    let mut bytes = std::io::Cursor::new(Vec::new());
    image
        .write_to(&mut bytes, ImageFormat::Png)
        .expect("encode png");
    let payload = BASE64_STANDARD.encode(bytes.get_ref());
    let image_url = format!("data:image/png;base64,{payload}");
    let item = ResponseItem::FunctionCallOutput {
        call_id: "call-original-capped".to_string(),
        output: FunctionCallOutputPayload::from_content_items(vec![
            FunctionCallOutputContentItem::InputImage {
                image_url,
                detail: Some(ImageDetail::Original),
            },
        ]),
    };

    let raw_len = serde_json::to_string(&item).unwrap().len() as i64;
    let estimated = estimate_response_item_model_visible_bytes(&item);
    let capped_original_detail_image_bytes =
        i64::try_from(utils_output_truncation::approx_bytes_for_tokens(
            utils_image::ORIGINAL_IMAGE_MAX_PATCHES,
        ))
        .unwrap();
    let expected = raw_len - payload.len() as i64 + capped_original_detail_image_bytes;

    assert_eq!(estimated, expected);
}

#[test]
fn original_detail_webp_images_scale_with_dimensions() {
    // Same dimensions as the PNG case above, so the patch-based replacement cost is the same.
    const EXPECTED_ORIGINAL_DETAIL_IMAGE_BYTES: i64 = 7_776;

    let width = 2304;
    let height = 864;
    let image = ImageBuffer::from_pixel(width, height, Rgba([12u8, 34, 56, 255]));
    let mut bytes = std::io::Cursor::new(Vec::new());
    image
        .write_to(&mut bytes, ImageFormat::WebP)
        .expect("encode webp");
    let payload = BASE64_STANDARD.encode(bytes.get_ref());
    let image_url = format!("data:image/webp;base64,{payload}");
    let item = ResponseItem::FunctionCallOutput {
        call_id: "call-original-webp".to_string(),
        output: FunctionCallOutputPayload::from_content_items(vec![
            FunctionCallOutputContentItem::InputImage {
                image_url,
                detail: Some(ImageDetail::Original),
            },
        ]),
    };

    let raw_len = serde_json::to_string(&item).unwrap().len() as i64;
    let estimated = estimate_response_item_model_visible_bytes(&item);
    let expected = raw_len - payload.len() as i64 + EXPECTED_ORIGINAL_DETAIL_IMAGE_BYTES;

    assert_eq!(estimated, expected);
}

#[test]
fn text_only_items_unchanged() {
    let item = ResponseItem::Message {
        id: None,
        role: "assistant".to_string(),
        content: vec![ContentItem::OutputText {
            text: "Hello world, this is a response.".to_string(),
        }],
        phase: None,
    };

    let estimated = estimate_response_item_model_visible_bytes(&item);
    let raw_len = serde_json::to_string(&item).unwrap().len() as i64;

    assert_eq!(estimated, raw_len);
}

/// `serialized_json_len` replaced an allocating `to_string().len()`. Lock the
/// two paths together on shapes that exercise escaping, nested content items,
/// large payloads, and image data URLs.
#[test]
fn counting_serializer_matches_allocating_serializer() {
    let image_payload = "iVBORw0KGgoAAAANSUhEUg".repeat(2_000);
    let items = vec![
        user_input_text_msg("plain text"),
        ResponseItem::Message {
            id: Some("msg-escapes".to_string()),
            role: "assistant".to_string(),
            content: vec![ContentItem::OutputText {
                text: "quotes \" backslash \\ newline \n tab \t unicode ✓ 😀".repeat(50),
            }],
            phase: None,
        },
        ResponseItem::Message {
            id: None,
            role: "user".to_string(),
            content: vec![
                ContentItem::InputText {
                    text: "with image".to_string(),
                },
                ContentItem::InputImage {
                    image_url: format!("data:image/png;base64,{image_payload}"),
                    detail: Some(DEFAULT_IMAGE_DETAIL),
                },
            ],
            phase: None,
        },
        ResponseItem::Reasoning {
            id: "reasoning".to_string(),
            summary: vec![ReasoningItemReasoningSummary::SummaryText {
                text: "summary".to_string(),
            }],
            content: Some(vec![ReasoningItemContent::ReasoningText {
                text: "reasoning text".to_string(),
            }]),
            encrypted_content: Some("e".repeat(4_000)),
        },
        ResponseItem::FunctionCallOutput {
            call_id: "call-long".to_string(),
            output: FunctionCallOutputPayload::from_text("long tool output line\n".repeat(5_000)),
        },
        ResponseItem::FunctionCallOutput {
            call_id: "call-items".to_string(),
            output: FunctionCallOutputPayload::from_content_items(vec![
                FunctionCallOutputContentItem::InputText {
                    text: "nested content item".to_string(),
                },
                FunctionCallOutputContentItem::InputImage {
                    image_url: format!("data:image/png;base64,{image_payload}"),
                    detail: Some(ImageDetail::Original),
                },
            ]),
        },
        ResponseItem::CustomToolCallOutput {
            call_id: "custom".to_string(),
            name: Some("tool".to_string()),
            output: FunctionCallOutputPayload::from_text("custom output".to_string()),
        },
        ResponseItem::FunctionCall {
            id: None,
            name: "shell".to_string(),
            namespace: None,
            arguments: "{\"cmd\":\"echo \\\"hi\\\"\"}".to_string(),
            call_id: "call-fn".to_string(),
        },
        ResponseItem::Compaction {
            encrypted_content: "c".repeat(1_000),
        },
        ResponseItem::Other,
    ];

    for item in &items {
        let allocated = serde_json::to_string(item).unwrap().len() as i64;
        assert_eq!(serialized_json_len(item), allocated, "item: {item:?}");
    }
}

fn two_phase_fixture() -> Vec<ResponseItem> {
    let system = ResponseItem::Message {
        id: None,
        role: "system".to_string(),
        content: vec![ContentItem::OutputText {
            text: "ignored system".to_string(),
        }],
        phase: None,
    };
    let long_output = "truncate me\n".repeat(4_000);
    let truncated_call_output = ResponseItem::FunctionCallOutput {
        call_id: "call-truncated".to_string(),
        output: FunctionCallOutputPayload {
            body: FunctionCallOutputBody::Text(long_output),
            success: Some(true),
        },
    };
    let truncated_custom_output = ResponseItem::CustomToolCallOutput {
        call_id: "custom-truncated".to_string(),
        name: Some("tool".to_string()),
        output: FunctionCallOutputPayload::from_text("custom truncate me\n".repeat(4_000)),
    };
    let truncated_content_items = ResponseItem::FunctionCallOutput {
        call_id: "call-content-items".to_string(),
        output: FunctionCallOutputPayload {
            body: FunctionCallOutputBody::ContentItems(vec![
                FunctionCallOutputContentItem::InputText {
                    text: "content item text\n".repeat(4_000),
                },
                FunctionCallOutputContentItem::InputText {
                    text: "second content item\n".repeat(4_000),
                },
            ]),
            success: Some(true),
        },
    };
    vec![
        system,
        user_msg("first"),
        reasoning_msg("thinking"),
        ResponseItem::Other,
        ResponseItem::FunctionCall {
            id: None,
            name: "shell".to_string(),
            namespace: None,
            arguments: "{}".to_string(),
            call_id: "call-truncated".to_string(),
        },
        truncated_call_output,
        truncated_content_items,
        assistant_msg("second"),
        truncated_custom_output,
        user_input_text_msg("third"),
    ]
}

#[test]
fn prepare_then_record_matches_record_items() {
    let policy = TruncationPolicy::Tokens(1_000);
    let items = two_phase_fixture();

    let mut expected = ContextManager::new();
    expected.record_items(items.iter(), policy);

    let mut actual = ContextManager::new();
    actual.record_prepared(ContextManager::prepare_items(items.iter(), policy));

    // Guard against a vacuous comparison: filtering and truncation must both
    // actually fire on this fixture.
    assert_eq!(expected.raw_items().len(), items.len() - 2);
    let truncation_markers: Vec<&str> = expected
        .raw_items()
        .iter()
        .filter_map(|item| match item {
            ResponseItem::FunctionCallOutput { output, .. } => output.text_content(),
            _ => None,
        })
        .collect();
    assert!(
        truncation_markers.iter().any(|text| text.contains("truncated")),
        "expected text-form function call output truncation, got {truncation_markers:?}"
    );
    assert!(
        expected.raw_items().iter().any(|item| match item {
            ResponseItem::FunctionCallOutput { output, .. } => match &output.body {
                FunctionCallOutputBody::ContentItems(items) => {
                    let first_text = match items.first() {
                        Some(FunctionCallOutputContentItem::InputText { text }) => text.as_str(),
                        _ => return false,
                    };
                    // Original input was two 4000-line text items; truncation must
                    // drop content and leave a marker, not preserve the payload.
                    first_text.contains("truncated")
                        && items.iter().all(|item| match item {
                            FunctionCallOutputContentItem::InputText { text } => {
                                text.len() < "content item text\n".repeat(4_000).len()
                            }
                            FunctionCallOutputContentItem::InputImage { .. } => true,
                        })
                }
                FunctionCallOutputBody::Text(_) => false,
            },
            _ => false,
        }),
        "expected ContentItems function call output to be truncated"
    );
    assert!(
        expected.raw_items().iter().any(|item| match item {
            ResponseItem::CustomToolCallOutput { output, .. } => output
                .text_content()
                .is_some_and(|text| text.contains("truncated")),
            _ => false,
        }),
        "expected custom tool call output to be truncated"
    );

    assert_eq!(actual.raw_items(), expected.raw_items());
    assert_eq!(actual.history_version(), expected.history_version());
}

#[test]
fn prepare_then_record_matches_record_items_for_empty_input() {
    let policy = TruncationPolicy::Tokens(1_000);
    let items: Vec<ResponseItem> = Vec::new();

    let mut expected = ContextManager::new();
    expected.record_items(items.iter(), policy);

    let mut actual = ContextManager::new();
    actual.record_prepared(ContextManager::prepare_items(items.iter(), policy));

    assert!(actual.raw_items().is_empty());
    assert_eq!(actual.raw_items(), expected.raw_items());
    assert_eq!(actual.history_version(), expected.history_version());
}

#[test]
fn prepare_then_record_preserves_input_order() {
    let policy = TruncationPolicy::Tokens(1_000);
    let items = two_phase_fixture();

    let mut history = ContextManager::new();
    history.record_prepared(ContextManager::prepare_items(items.iter(), policy));

    let expected: Vec<ResponseItem> = items
        .iter()
        .filter(|item| is_api_message(item))
        .map(|item| process_item(item, policy))
        .collect();
    assert_eq!(history.raw_items(), expected.as_slice());

    let expected_roles = ["user", "assistant", "user"];
    let recorded_messages: Vec<_> = history
        .raw_items()
        .iter()
        .filter_map(|item| match item {
            ResponseItem::Message { role, .. } => Some(role.clone()),
            _ => None,
        })
        .collect();
    assert_eq!(
        recorded_messages,
        expected_roles
            .iter()
            .map(|role| (*role).to_string())
            .collect::<Vec<_>>()
    );
    // Tool call precedes its truncated output; the later assistant message
    // precedes the custom tool output.
    let call_idx = history
        .raw_items()
        .iter()
        .position(|item| matches!(item, ResponseItem::FunctionCall { .. }))
        .unwrap();
    let output_idx = history
        .raw_items()
        .iter()
        .position(|item| matches!(item, ResponseItem::FunctionCallOutput { .. }))
        .unwrap();
    assert!(call_idx < output_idx);
}

/// `usage_revision` must move on *every* mutation of a usage-projection input,
/// including the ones `history_version` deliberately ignores (appends, single
/// removals, scalar setters). A cached projection keyed on it must never serve
/// stale data.
#[test]
fn usage_revision_covers_every_projection_input() {
    let mut history = ContextManager::new();
    let mut previous = history.usage_revision();
    let mut assert_bumped = |history: &ContextManager, label: &str| {
        let current = history.usage_revision();
        assert_ne!(current, previous, "{label} must bump usage_revision");
        previous = current;
    };

    // Appends: `history_version` intentionally does not move here.
    let version_before = history.history_version();
    history.record_items(&[user_msg("append one")], TruncationPolicy::Tokens(10_000));
    assert_eq!(
        history.history_version(),
        version_before,
        "this test is only meaningful while appends keep history_version stable"
    );
    assert_bumped(&history, "record_items");

    history.record_prepared(vec![user_msg("append two")]);
    assert_bumped(&history, "record_prepared");

    history.set_registered_tool_metadata_bytes(Some(7));
    assert_bumped(&history, "set_registered_tool_metadata_bytes");

    history.set_reasoning_content_replay(true);
    assert_bumped(&history, "set_reasoning_content_replay");

    history.set_token_info(None);
    assert_bumped(&history, "set_token_info");

    history.set_recomputed_token_info(TokenUsageInfo::full_context_window(1_000));
    assert_bumped(&history, "set_recomputed_token_info");

    history.update_token_info(
        &TokenUsage {
            total_tokens: 11,
            ..Default::default()
        },
        Some(1_000),
    );
    assert_bumped(&history, "update_token_info");

    history.set_token_usage_full(2_000);
    assert_bumped(&history, "set_token_usage_full");

    history.remove_first_item();
    assert_bumped(&history, "remove_first_item");

    assert!(history.remove_last_item());
    assert_bumped(&history, "remove_last_item");

    history.replace(vec![user_msg("replaced")]);
    assert_bumped(&history, "replace");

    // In-place image rewrite: same length, same version-less shape.
    history.replace(vec![ResponseItem::FunctionCallOutput {
        call_id: "call-1".to_string(),
        output: FunctionCallOutputPayload::from_content_items(vec![
            FunctionCallOutputContentItem::InputImage {
                image_url: "data:image/png;base64,AAAA".to_string(),
                detail: None,
            },
        ]),
    }]);
    assert_bumped(&history, "replace before image rewrite");
    assert!(history.replace_last_turn_images("[image omitted]"));
    assert_bumped(&history, "replace_last_turn_images");

    // `drop_last_n_user_turns` goes through `replace`, which bumps.
    history.replace(vec![user_msg("a"), user_msg("b")]);
    assert_bumped(&history, "replace before drop");
    history.drop_last_n_user_turns(1);
    assert_bumped(&history, "drop_last_n_user_turns");

    // A read must not bump: revision only tracks mutations.
    let stable = history.usage_revision();
    let _ = history.token_usage_estimate(false);
    let _ = history.token_usage_estimate_for_model_input_with_coverage(None, false);
    assert_eq!(
        history.usage_revision(),
        stable,
        "reads must never bump usage_revision"
    );
}

/// Two managers built by the same sequence of mutations must expose the same
/// revision, so a cache keyed on it is comparable across equivalent states.
#[test]
fn usage_revision_is_deterministic_for_equal_mutation_sequences() {
    let build = || {
        let mut history = ContextManager::new();
        history.record_items(&[user_msg("x")], TruncationPolicy::Tokens(10_000));
        history.set_registered_tool_metadata_bytes(Some(3));
        history
    };
    let a = build();
    let b = build();
    assert_eq!(a.usage_revision(), b.usage_revision());
    assert_eq!(a.raw_items(), b.raw_items());
}

/// `remove_corresponding_for` can drop a counterpart from the middle of the
/// list, so a byte-cost table maintained by only trimming the head/tail would
/// silently shift every later entry. This asserts the table always matches a
/// full recomputation after a paired removal.
#[test]
fn byte_costs_stay_aligned_when_a_paired_item_is_removed_from_the_middle() {
    fn call(call_id: &str) -> ResponseItem {
        ResponseItem::FunctionCall {
            id: None,
            namespace: None,
            name: "shell".to_string(),
            arguments: format!("{{\"cmd\":\"echo {call_id}\"}}"),
            call_id: call_id.to_string(),
        }
    }

    fn output(call_id: &str) -> ResponseItem {
        ResponseItem::FunctionCallOutput {
            call_id: call_id.to_string(),
            output: FunctionCallOutputPayload::from_content_items(vec![
                FunctionCallOutputContentItem::InputText {
                    text: format!("output for {call_id}"),
                },
            ]),
        }
    }

    let build = || {
        let mut history = ContextManager::new();
        history.replace(vec![call("a"), output("a"), user_msg("middle message")]);
        history
    };

    // Expected table: a fresh manager holding only the surviving item.
    let mut expected = ContextManager::new();
    expected.replace(vec![user_msg("middle message")]);
    expected.ensure_item_byte_costs();
    let expected_costs = expected.item_byte_costs().to_vec();

    let mut history = build();
    history.ensure_item_byte_costs();
    assert_eq!(history.item_byte_costs().len(), 3, "all three are measured");

    history.remove_first_item();
    assert_eq!(
        history.raw_items(),
        expected.raw_items(),
        "the paired output must be removed from the middle"
    );
    // The table may legitimately be reset (unmeasured) after a middle removal;
    // what must hold is that measuring it again yields the correct costs for the
    // surviving items, with no shifted entries carried over.
    history.ensure_item_byte_costs();
    assert_eq!(
        history.item_byte_costs(),
        expected_costs.as_slice(),
        "the cost table must describe the surviving items after a middle removal"
    );

    // Tail variant: removing the last item also deletes its call from the
    // middle, so the remaining entries must be reset rather than shifted.
    let mut history = build();
    history.ensure_item_byte_costs();
    assert!(history.remove_last_item());
    assert_eq!(
        history.raw_items(),
        &[call("a"), output("a")],
        "only the trailing message is removed here"
    );
    assert_eq!(
        history.item_byte_costs(),
        &[None, None],
        "the table must be reset rather than shifted"
    );
}

/// The in-place image rewrite invalidates exactly the rewritten item's cost,
/// and the new cost is the smaller post-replacement value.
#[test]
fn image_rewrite_reduces_that_items_cached_byte_cost() {
    let image_item = ResponseItem::FunctionCallOutput {
        call_id: "call-image".to_string(),
        output: FunctionCallOutputPayload::from_content_items(vec![
            FunctionCallOutputContentItem::InputImage {
                image_url: format!("data:image/png;base64,{}", "A".repeat(4_000)),
                detail: None,
            },
        ]),
    };
    let mut history = ContextManager::new();
    history.replace(vec![image_item]);
    history.ensure_item_byte_costs();
    let before = history.item_byte_costs()[0].expect("measured");

    assert!(history.replace_last_turn_images("[image omitted]"));
    assert_eq!(
        history.item_byte_costs()[0],
        None,
        "the rewritten item's cached cost must be invalidated, not shifted"
    );

    history.ensure_item_byte_costs();
    let remeasured = history.item_byte_costs()[0].expect("remeasured");
    assert!(
        remeasured < before,
        "replacing the base64 payload with a placeholder must shrink the cost: {before} -> {remeasured}"
    );
}
