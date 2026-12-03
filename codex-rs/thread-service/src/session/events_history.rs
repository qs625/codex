use super::*;
#[cfg(test)]
use std::sync::Weak;

use protocol::items::InjectedContextItem;
use protocol::items::InjectedContextKind;
use protocol::items::InjectedContextSection;
use protocol::protocol::InitContextSnapshot;
use protocol::protocol::InitContextStructured;
use protocol::protocol::InitContextToolFact;
use protocol::protocol::InitContextToolInputSchema;
use protocol::protocol::InjectedContextEnvelope;

const MAX_INIT_CONTEXT_TOOL_SCHEMA_BYTES: usize = 64 * 1024;

async fn load_prepared_recovery_segment<S>(
    path: &std::path::Path,
    state: S,
    fold: impl FnMut(&mut S, RolloutItem),
) -> std::io::Result<S> {
    rollout::RolloutRecorder::fold_prepared_recovery_items(path, state, fold).await
}

/// Maximum number of rollout segments folded at once for a prepared-context
/// lineage read.
///
/// The read is CPU-bound JSONL parsing, so it only speeds up when segments run
/// on separate tasks. Measured on the 877MB / 40-segment thread: serial 2.06s,
/// 2-way 0.90s, 4-way 0.50s, 8-way 0.28s, at a peak-RSS delta of +15MB / +47MB /
/// +170MB respectively. Four keeps most of the win (4.1x) without the ~3.6x
/// extra peak memory 8-way costs, and file-descriptor use stays flat because
/// each fold streams one segment at a time.
const PREPARED_LINEAGE_CONCURRENCY: usize = 4;

/// Fold every segment of a rollout lineage for prepared-context recovery, at
/// most [`PREPARED_LINEAGE_CONCURRENCY`] at a time, and merge the per-segment
/// facts in the original segment order.
///
/// Every segment is still read and any unreadable segment still fails the whole
/// read, with the error attributed to that segment's path. Because the per
/// segment results are merged in original order, this returns exactly what a
/// serial forward scan would.
#[cfg(test)]
async fn prepared_dispatch_lineage_facts(
    segment_paths: Vec<std::path::PathBuf>,
    initialization_id: &str,
) -> ProtocolResult<PreparedRecoveryFacts> {
    let mut merged = PreparedRecoveryFacts::default();
    for facts in prepared_dispatch_segment_folds(segment_paths, initialization_id).await? {
        merge_prepared_recovery_facts(&mut merged, facts, initialization_id);
    }
    Ok(merged)
}

/// Fold each of `segment_paths` into its own [`PreparedRecoveryFacts`], at most
/// [`PREPARED_LINEAGE_CONCURRENCY`] at a time, returning the per-segment results
/// in the original segment order.
///
/// Every segment is read and any unreadable segment fails the whole read, with
/// the error attributed to that segment's path. Callers merge the results in
/// order, so the outcome is exactly what a serial forward scan would produce.
async fn prepared_dispatch_segment_folds(
    segment_paths: Vec<std::path::PathBuf>,
    initialization_id: &str,
) -> ProtocolResult<Vec<PreparedRecoveryFacts>> {
    let permit = std::sync::Arc::new(tokio::sync::Semaphore::new(PREPARED_LINEAGE_CONCURRENCY));
    let mut handles = Vec::with_capacity(segment_paths.len());
    for segment_path in segment_paths {
        let permit = std::sync::Arc::clone(&permit);
        let initialization_id = initialization_id.to_string();
        handles.push((
            segment_path.clone(),
            tokio::spawn(async move {
                let _permit = permit
                    .acquire_owned()
                    .await
                    .map_err(|_| "prepared lineage read semaphore closed".to_string())?;
                load_prepared_recovery_segment(
                    &segment_path,
                    PreparedRecoveryFacts::default(),
                    |facts, item| facts.observe(item, &initialization_id),
                )
                .await
                .map_err(|err| err.to_string())
            }),
        ));
    }

    let mut per_segment = Vec::with_capacity(handles.len());
    for (segment_path, handle) in handles {
        let facts = handle
            .await
            .map_err(|err| {
                ProtocolErr::DurableCheckpointFailed(format!(
                    "failed to join rollout lineage segment {} for compact boundary recovery: {err}",
                    segment_path.display()
                ))
            })?
            .map_err(|err| {
                ProtocolErr::DurableCheckpointFailed(format!(
                    "failed to read complete rollout lineage segment {} for compact boundary recovery: {err}",
                    segment_path.display()
                ))
            })?;
        per_segment.push(facts);
    }
    Ok(per_segment)
}

/// Test-only access to the durable lineage fold so a test can assert the
/// single-segment fast path returns exactly what the fold would.
#[cfg(test)]
pub(crate) async fn prepared_dispatch_lineage_facts_for_test(
    segment_paths: Vec<std::path::PathBuf>,
    initialization_id: &str,
) -> ProtocolResult<(Option<RolloutItem>, Option<RolloutItem>)> {
    let facts = prepared_dispatch_lineage_facts(segment_paths, initialization_id).await?;
    Ok((facts.prepared, facts.sibling))
}

pub(super) async fn retry_dispatch_durability<F, Fut, E>(
    cancellation_token: &CancellationToken,
    mut operation: F,
) -> ProtocolResult<()>
where
    F: FnMut() -> Fut,
    Fut: std::future::Future<Output = Result<(), E>>,
    E: std::fmt::Display,
{
    loop {
        tokio::select! {
            _ = cancellation_token.cancelled() => return Err(ProtocolErr::TurnAborted),
            result = operation() => match result {
                Ok(()) => return Ok(()),
                Err(err) => warn!("retrying pre-dispatch durability barrier: {err}"),
            }
        }
        tokio::select! {
            _ = cancellation_token.cancelled() => return Err(ProtocolErr::TurnAborted),
            _ = tokio::time::sleep(Duration::from_millis(100)) => {}
        }
    }
}

pub(crate) fn tool_facts(prepared_tools_json: &[serde_json::Value]) -> Vec<InitContextToolFact> {
    prepared_tools_json
        .iter()
        .flat_map(|tool| {
            let tool_type = tool.get("type").and_then(serde_json::Value::as_str);
            if tool_type == Some("namespace") {
                let namespace = tool
                    .get("name")
                    .and_then(serde_json::Value::as_str)
                    .map(ToOwned::to_owned);
                return tool
                    .get("tools")
                    .and_then(serde_json::Value::as_array)
                    .into_iter()
                    .flatten()
                    .map(|nested| tool_fact(nested, namespace.clone()))
                    .collect::<Vec<_>>();
            }
            let namespace = match tool_type {
                Some("function" | "tool_search" | "custom") => Some("functions".to_string()),
                Some(_) => Some("hosted".to_string()),
                None => None,
            };
            vec![tool_fact(tool, namespace)]
        })
        .collect()
}

fn tool_fact(tool: &serde_json::Value, namespace: Option<String>) -> InitContextToolFact {
    let tool_type = tool.get("type").and_then(serde_json::Value::as_str);
    let schema = match tool_type {
        Some("function" | "tool_search") => tool.get("parameters").cloned(),
        _ => None,
    };
    let input_schema = match schema {
        Some(schema) => {
            let captured_bytes = serde_json::to_vec(&schema)
                .map(|bytes| bytes.len())
                .unwrap_or(0);
            if captured_bytes > MAX_INIT_CONTEXT_TOOL_SCHEMA_BYTES {
                InitContextToolInputSchema::OmittedDueToSize {
                    captured_bytes,
                    max_bytes: MAX_INIT_CONTEXT_TOOL_SCHEMA_BYTES,
                }
            } else {
                InitContextToolInputSchema::Complete {
                    schema,
                    captured_bytes,
                }
            }
        }
        None => InitContextToolInputSchema::Unavailable,
    };
    InitContextToolFact {
        namespace,
        name: tool
            .get("name")
            .and_then(serde_json::Value::as_str)
            .or(tool_type)
            .map(ToOwned::to_owned),
        description: tool
            .get("description")
            .and_then(serde_json::Value::as_str)
            .map(ToOwned::to_owned),
        audit_json: tool.clone(),
        input_schema,
    }
}

pub(super) fn canonical_tools_section_is_self_consistent(
    context_id: &str,
    section_index: usize,
    section: &InjectedContextSection,
    expected_placement: &str,
) -> bool {
    let Ok(tools) = serde_json::from_str::<Vec<serde_json::Value>>(&section.text) else {
        return false;
    };
    let Ok(canonical_text) = serde_json::to_string_pretty(&tools) else {
        return false;
    };
    let expected_order = section_index as u32;
    let expected_id = format!("{context_id}:{expected_order}");
    let expected_structured = InitContextStructured::Tools {
        tools: tool_facts(&tools),
    };
    section.kind == "tools"
        && section.order == Some(expected_order)
        && section.id.as_deref() == Some(expected_id.as_str())
        && section.placement.as_deref() == Some(expected_placement)
        && section.text == canonical_text
        && section.structured.as_ref() == Some(&expected_structured)
}

#[cfg(test)]
mod init_context_tool_fact_tests {
    use super::*;
    use serde_json::json;

    fn display_item_with_sections(labels: &[&str]) -> InjectedContextItem {
        let id = "assembly".to_string();
        InjectedContextItem {
            id: id.clone(),
            kind: Some(InjectedContextKind::Initialization),
            injection_reason: Some("initialization".to_string()),
            title: "Initialization Context".to_string(),
            preview: String::new(),
            sections: labels
                .iter()
                .enumerate()
                .map(|(order, label)| InjectedContextSection {
                    id: Some(format!("{id}:{order}")),
                    kind: "other".to_string(),
                    channel: Some("developer".to_string()),
                    placement: Some("initialContext".to_string()),
                    order: Some(order as u32),
                    label: (*label).to_string(),
                    text: format!("{label} body"),
                    structured: None,
                })
                .collect(),
        }
    }

    #[test]
    fn append_mcp_servers_section_is_idempotent_and_keeps_tools_identity() {
        let mut item = display_item_with_sections(&["Permissions"]);
        // Simulate a Tools section that must keep its stable id/order.
        let tool_order = item.sections.len() as u32;
        item.sections.push(InjectedContextSection {
            id: Some(format!("assembly:{tool_order}")),
            kind: "tools".to_string(),
            channel: Some("developer".to_string()),
            placement: Some("initialContext".to_string()),
            order: Some(tool_order),
            label: "Tools".to_string(),
            text: "[]".to_string(),
            structured: None,
        });
        append_mcp_servers_display_section(&mut item, "mcp body".to_string());
        append_mcp_servers_display_section(&mut item, "mcp body".to_string());
        assert_eq!(
            item.sections
                .iter()
                .filter(|section| section.kind == "mcpServers")
                .count(),
            1
        );
        let tools = item
            .sections
            .iter()
            .find(|section| section.kind == "tools")
            .expect("tools section");
        assert_eq!(tools.order, Some(tool_order), "Tools order must not shift");
        assert_eq!(tools.id.as_deref(), Some("assembly:1"));
        let mcp = item
            .sections
            .iter()
            .find(|section| section.kind == "mcpServers")
            .expect("mcp section");
        assert_eq!(mcp.order, Some(2));
        assert_eq!(mcp.id.as_deref(), Some("assembly:2"));
        assert_eq!(mcp.text, "mcp body");
    }

    #[test]
    fn history_detects_recorded_mcp_servers_section() {
        let marker = protocol::protocol::MCP_SERVERS_INSTRUCTIONS_OPEN_TAG;
        let developer = |role: &str, text: String| ResponseItem::Message {
            id: None,
            role: role.to_string(),
            content: vec![protocol::models::ContentItem::InputText { text }],
            phase: None,
        };
        let recorded = format!("{marker}\n## MCP Servers\nbody");
        assert_eq!(
            recorded_mcp_servers_text_in_history(&[developer("developer", recorded.clone())]),
            Some(recorded.clone())
        );
        // The same marker from a user message (e.g. pasted text) is not the
        // recorded section and must not suppress injection.
        assert_eq!(
            recorded_mcp_servers_text_in_history(&[developer("user", recorded.clone())]),
            None
        );
        assert_eq!(
            recorded_mcp_servers_text_in_history(&[developer(
                "developer",
                "## MCP Servers".to_string()
            )]),
            None
        );
    }

    #[test]
    fn tool_fact_classifies_provider_types_and_honors_exact_schema_boundary() {
        let function = json!({
            "type": "function",
            "name": "function",
            "description": "kept in full",
            "parameters": "x".repeat(MAX_INIT_CONTEXT_TOOL_SCHEMA_BYTES - 2)
        });
        let tool_search = json!({
            "type": "tool_search",
            "execution": "server",
            "description": "search",
            "parameters": "x".repeat(MAX_INIT_CONTEXT_TOOL_SCHEMA_BYTES - 1)
        });
        let namespace = json!({
            "type": "namespace",
            "name": "namespace",
            "description": "nested schemas are not the namespace input schema",
            "tools": [{"type": "function", "name": "nested", "parameters": {"type": "object"}}]
        });
        let freeform = json!({"type": "custom", "name": "freeform", "format": {}});
        let web = json!({"type": "web_search"});
        let image = json!({"type": "image_generation", "output_format": "png"});
        let values = vec![
            function.clone(),
            tool_search.clone(),
            namespace.clone(),
            freeform.clone(),
            web.clone(),
            image.clone(),
        ];
        let facts = tool_facts(&values);
        let nested = namespace["tools"][0].clone();
        assert_eq!(
            facts
                .iter()
                .map(|fact| &fact.audit_json)
                .collect::<Vec<_>>(),
            [&function, &tool_search, &nested, &freeform, &web, &image],
            "audit JSON must remain exact and provider-order aligned"
        );
        assert_eq!(
            facts
                .iter()
                .map(|fact| (fact.namespace.as_deref(), fact.name.as_deref()))
                .collect::<Vec<_>>(),
            vec![
                (Some("functions"), Some("function")),
                (Some("functions"), Some("tool_search")),
                (Some("namespace"), Some("nested")),
                (Some("functions"), Some("freeform")),
                (Some("hosted"), Some("web_search")),
                (Some("hosted"), Some("image_generation")),
            ]
        );
        assert!(matches!(
            facts[0].input_schema,
            InitContextToolInputSchema::Complete {
                captured_bytes: MAX_INIT_CONTEXT_TOOL_SCHEMA_BYTES,
                ..
            }
        ));
        assert!(matches!(
            facts[1].input_schema,
            InitContextToolInputSchema::OmittedDueToSize {
                captured_bytes,
                max_bytes: MAX_INIT_CONTEXT_TOOL_SCHEMA_BYTES,
                ..
            } if captured_bytes == MAX_INIT_CONTEXT_TOOL_SCHEMA_BYTES + 1
        ));
        assert!(matches!(
            facts[2].input_schema,
            InitContextToolInputSchema::Complete { .. }
        ));
        for fact in &facts[3..] {
            assert_eq!(fact.input_schema, InitContextToolInputSchema::Unavailable);
        }
    }

    fn completed_context(id: &str, kind: InjectedContextKind, title: &str) -> RolloutItem {
        RolloutItem::EventMsg(EventMsg::ItemCompleted(ItemCompletedEvent {
            thread_id: ThreadId::new(),
            turn_id: "turn".to_string(),
            item: TurnItem::InjectedContext(InjectedContextItem {
                id: id.to_string(),
                kind: Some(kind),
                injection_reason: None,
                title: title.to_string(),
                preview: String::new(),
                sections: Vec::new(),
            }),
            completed_at_ms: 1,
        }))
    }

    #[tokio::test]
    async fn prepared_recovery_buffered_matches_selector_oracle() {
        let home = tempfile::TempDir::new().unwrap();
        let id = "exact";
        let init = completed_context(id, InjectedContextKind::Initialization, "init");
        let boundary = completed_context(id, InjectedContextKind::CompactionBoundary, "boundary");
        let init_tools = completed_context(id, InjectedContextKind::InitializationTools, "init tools");
        let compact_tools = completed_context(id, InjectedContextKind::CompactionTools, "compact tools");
        let other_init = completed_context("other", InjectedContextKind::Initialization, "stop");
        let other_boundary = completed_context("other", InjectedContextKind::CompactionBoundary, "sibling");
        let mut other_turn = other_boundary.clone();
        if let RolloutItem::EventMsg(EventMsg::ItemCompleted(event)) = &mut other_turn {
            event.turn_id = "other turn".into();
        }
        let mut kind_none = boundary.clone();
        if let RolloutItem::EventMsg(EventMsg::ItemCompleted(event)) = &mut kind_none
            && let TurnItem::InjectedContext(context) = &mut event.item {
            context.kind = None;
        }
        let compact = RolloutItem::Compacted(CompactedItem {
            message: "summary".into(), replacement_history: Some(vec![]),
            visible_replacement_history_len: Some(0),
        });
        let line = |item: &RolloutItem| serde_json::to_string(&protocol::protocol::RolloutLine {
            timestamp: "ts".into(), item: item.clone(),
        }).unwrap();
        let malformed_compact = r#"{"timestamp":"ts","type":"compacted","payload":{"replacement_history":false}}"#.to_string();
        let malformed_init = line(&other_init).replace(r#""thread_id":"#, r#""thread_id":false,"discarded":"#);
        let legacy_compact = r#"{"timestamp":"ts","type":"compacted","payload":{"message":"legacy","replacement_history":[{"type":"ghost_snapshot","ghost_commit":{"id":"old"}}]}}"#.to_string();
        let mut consistent = completed_context(id, InjectedContextKind::CompactionBoundary, "consistent");
        if let RolloutItem::EventMsg(EventMsg::ItemCompleted(event)) = &mut consistent
            && let TurnItem::InjectedContext(context) = &mut event.item {
            context.injection_reason = Some("compaction".into());
            context.sections.push(InjectedContextSection {
                id: Some(format!("{id}:0")), kind: "tools".into(), channel: Some("developer".into()),
                placement: Some("compactionBoundary".into()), order: Some(0), label: "Tools".into(),
                text: "[]".into(), structured: Some(InitContextStructured::Tools { tools: vec![] }),
            });
        }
        let mut inconsistent = consistent.clone();
        if let RolloutItem::EventMsg(EventMsg::ItemCompleted(event)) = &mut inconsistent
            && let TurnItem::InjectedContext(context) = &mut event.item {
            context.title = "typed-valid but inconsistent".into();
            context.injection_reason = Some("wrong".into());
            context.sections[0].order = Some(99);
            context.sections[0].text = "not Tools JSON".into();
        }
        let segments = vec![
            vec![line(&init), line(&init_tools), line(&boundary), line(&compact_tools), line(&boundary)],
            vec![line(&init), line(&other_turn), line(&other_boundary), line(&boundary)],
            vec![line(&init), line(&other_init), line(&other_boundary)],
            vec![line(&init), line(&compact), line(&other_boundary)],
            vec![line(&init), malformed_compact, malformed_init, line(&other_boundary)],
            vec![line(&init), legacy_compact, line(&other_boundary)],
            vec![line(&init)],
            vec![line(&other_boundary)], // must not pair with previous segment's init
            vec![line(&kind_none), r#"{"timestamp":"ts","type":"turn_context","payload":false}"#.into()],
            vec![line(&init), line(&consistent), line(&inconsistent)],
        ];
        let mut old_prepared = None;
        let mut new_prepared = None;
        let mut old_sibling = None;
        let mut new_sibling = None;
        for (index, lines) in segments.into_iter().enumerate() {
            let path = home.path().join(format!("{index}.jsonl"));
            std::fs::write(&path, lines.join("\r\n")).unwrap();
            let full = rollout::RolloutRecorder::load_rollout_items(&path).await.unwrap().0;
            let online = rollout::RolloutRecorder::fold_rollout_items(&path, PreparedRecoveryFacts::default(), |facts, item| facts.observe(item, id)).await.unwrap();
            let single = rollout::RolloutRecorder::fold_rollout_items(&path, None, |selected, item| fold_prepared_fact(selected, item, id)).await.unwrap();
            let old_fact = prepared_display_fact(&full, id);
            let new_fact = online.prepared;
            if index == 9 {
                assert!(matches!(&old_fact, Some(RolloutItem::EventMsg(EventMsg::ItemCompleted(event)))
                    if matches!(&event.item, TurnItem::InjectedContext(context)
                        if context.title == "typed-valid but inconsistent")));
            }
            assert_eq!(serde_json::to_value(&single).unwrap(), serde_json::to_value(&old_fact).unwrap());
            assert_eq!(serde_json::to_value(&old_fact).unwrap(), serde_json::to_value(&new_fact).unwrap(), "prepared segment {index}");
            let old_boundary = sibling_compaction_display_fact(&full, id);
            let new_boundary = online.sibling;
            assert_eq!(old_boundary.is_some(), matches!(index, 0 | 1 | 4 | 9), "oracle fixture sibling {index}");
            assert_eq!(serde_json::to_value(&old_boundary).unwrap(), serde_json::to_value(&new_boundary).unwrap(), "sibling segment {index}");
            if let Some(item) = old_fact {
                old_prepared = select_prepared_display_fact(old_prepared, item, id);
            }
            if let Some(item) = new_fact {
                new_prepared = select_prepared_display_fact(new_prepared, item, id);
            }
            if old_boundary.is_some() { old_sibling = old_boundary; }
            if new_boundary.is_some() { new_sibling = new_boundary; }
            assert_eq!(serde_json::to_value(&old_prepared).unwrap(), serde_json::to_value(&new_prepared).unwrap());
            assert_eq!(serde_json::to_value(&old_sibling).unwrap(), serde_json::to_value(&new_sibling).unwrap());
        }
    }

    #[tokio::test]
    #[ignore = "bounded full-typed buffered retention measurement; synthetic input only"]
    #[expect(clippy::print_stdout, reason = "test emits bench/diagnostic timing output to stdout")]
    async fn prepared_recovery_buffered_measurement() {
        use std::io::Write;
        let reader = std::env::var("PREPARED_MEASURE_READER").unwrap();
        assert!(matches!(reader.as_str(), "prepare" | "full" | "buffered"));
        let case = std::env::var("PREPARED_MEASURE_CASE").unwrap();
        let path = std::path::PathBuf::from(std::env::var("PREPARED_MEASURE_FIXTURE").unwrap());
        let (records, size) = match case.as_str() {
            "small" => (4, 64),
            "mixed" => (384, 16 * 1024),
            "context" => (256, 16 * 1024),
            "response" => (256, 64 * 1024),
            "targets" | "targets_payload_first" => (256, 4096),
            "onehuge" => (1, 4 * 1024 * 1024),
            "single_same_sibling" | "single_other_sibling" => (0, 64),
            _ => panic!("unknown frozen fixture"),
        };
        let single = case.starts_with("single_");
        let id = "fixture-init";
        let fixed_fact = |kind, title: &str, fact_id: &str, bytes| {
            let mut item = completed_context(fact_id, kind, title);
            if let RolloutItem::EventMsg(EventMsg::ItemCompleted(event)) = &mut item {
                event.thread_id = serde_json::from_str("\"00000000-0000-4000-8000-000000000123\"").unwrap();
                if let TurnItem::InjectedContext(context) = &mut event.item {
                    context.injection_reason = (context.kind == Some(InjectedContextKind::CompactionBoundary))
                        .then(|| "compaction".into());
                    context.sections.push(InjectedContextSection {
                        id: Some(format!("{fact_id}:0")), kind: "environment".into(),
                        channel: Some("developer".into()), placement: Some("initialContext".into()),
                        order: Some(0), label: "Environment".into(), text: "z".repeat(bytes),
                        structured: None,
                    });
                    context.sections.push(InjectedContextSection {
                        id: Some(format!("{fact_id}:1")), kind: "tools".into(),
                        channel: Some("developer".into()),
                        placement: Some(if context.kind == Some(InjectedContextKind::CompactionBoundary) {
                            "compactionBoundary"
                        } else { "initialContext" }.into()),
                        order: Some(1), label: "Tools".into(), text: "[]".into(),
                        structured: Some(InitContextStructured::Tools { tools: vec![] }),
                    });
                }
            }
            item
        };
        let wrap = |item: RolloutItem| serde_json::to_string(&protocol::protocol::RolloutLine {
            timestamp: "ts".into(), item,
        }).unwrap();
        if reader == "prepare" {
            let schema = json!({"type":"object","description":"z".repeat(size)});
            let tool = json!({"type":"function","name":"fixture","parameters":schema});
            let display = InjectedContextItem {
                id: id.into(), kind: Some(InjectedContextKind::Initialization),
                injection_reason: None, title: "fixture".into(), preview: String::new(),
                sections: vec![InjectedContextSection {
                    id: Some(format!("{id}:0")), kind: "tools".into(), channel: Some("developer".into()),
                    placement: Some("initialContext".into()), order: Some(0), label: "Tools".into(),
                    text: serde_json::to_string(&vec![tool.clone()]).unwrap(),
                    structured: Some(InitContextStructured::Tools {
                        tools: vec![InitContextToolFact {
                            namespace: Some("functions".into()), name: Some("fixture".into()),
                            description: None, audit_json: tool,
                            input_schema: InitContextToolInputSchema::Complete {
                                captured_bytes: serde_json::to_vec(&schema).unwrap().len(), schema,
                            },
                        }],
                    }),
                }],
            };
            let snapshot = InitContextSnapshot {
                developer_sections: vec!["x".repeat(size)],
                contextual_user_sections: vec!["y".repeat(size)],
                assembly: Some(InjectedContextEnvelope {
                    id: display.id.clone(), injection_reason: None, sections: display.sections.clone(),
                }),
                prepared_display_item: Some(display),
            };
            let context = protocol::protocol::TurnContextItem {
                turn_id: Some("measure".into()), trace_id: None, cwd: "/tmp".into(),
                current_date: None, timezone: None, approval_policy: protocol::protocol::AskForApproval::Never,
                sandbox_policy: protocol::protocol::SandboxPolicy::new_read_only_policy(),
                permission_profile: None, network: None, file_system_sandbox_policy: None,
                model: "fixture".into(), personality: None, collaboration_mode: None,
                realtime_active: None, effort: None,
                summary: protocol::config_types::ReasoningSummary::Auto,
                user_instructions: None, developer_instructions: None,
                init_context_snapshot: Some(snapshot), final_output_json_schema: None,
                truncation_policy: None,
            };
            let context = wrap(RolloutItem::TurnContext(context));
            let response = wrap(RolloutItem::ResponseItem(ResponseItem::Message {
                id: None, role: "user".into(),
                content: vec![ContentItem::InputText { text: "x".repeat(if case == "mixed" { 65536 } else { size }) }],
                phase: None,
            }));
            let compact = RolloutItem::Compacted(CompactedItem {
                message: "c".repeat(4096), replacement_history: Some(vec![]),
                visible_replacement_history_len: Some(0),
            });
            let compact = if case == "targets_payload_first" {
                format!(r#"{{"payload":{},"timestamp":"ts","type":"compacted"}}"#,
                    serde_json::to_value(compact).unwrap()["payload"])
            } else { wrap(compact) };
            {
                let mut file = std::fs::File::create(&path).unwrap();
                for index in 0..records {
                    let line = match case.as_str() {
                        "response" => &response,
                        "targets" | "targets_payload_first" => &compact,
                        "mixed" => match index % 3 { 0 => &context, 1 => &response, _ => &compact },
                        _ => &context,
                    };
                    writeln!(file, "{line}").unwrap();
                }
                writeln!(file, "{}", wrap(fixed_fact(InjectedContextKind::Initialization, "init", id, 2048))).unwrap();
                let sibling_id = if case == "single_other_sibling" { "other-id" } else { id };
                writeln!(file, "{}", wrap(fixed_fact(InjectedContextKind::CompactionBoundary, "boundary", sibling_id,
                    if single { 4 * 1024 * 1024 } else { 2048 }))).unwrap();
            }
            // Whole-object oracle runs only in the separate preparation process,
            // so retaining both old/new outputs cannot contaminate measured peak.
            let full = rollout::RolloutRecorder::load_rollout_items(&path).await.unwrap().0;
            if single {
                let expected = prepared_display_fact(&full, id);
                let actual = rollout::RolloutRecorder::fold_rollout_items(&path, None,
                    |selected, item| fold_prepared_fact(selected, item, id)).await.unwrap();
                assert_eq!(serde_json::to_value(expected).unwrap(), serde_json::to_value(actual).unwrap());
            } else {
                let expected = (prepared_display_fact(&full, id), sibling_compaction_display_fact(&full, id));
                let actual = rollout::RolloutRecorder::fold_rollout_items(&path, PreparedRecoveryFacts::default(),
                    |facts, item| facts.observe(item, id)).await.unwrap();
                assert_eq!(serde_json::to_value(expected).unwrap(),
                    serde_json::to_value((actual.prepared, actual.sibling)).unwrap());
            }
            return;
        }
        let bytes = std::fs::metadata(&path).unwrap().len();
        let mut times = Vec::new();
        for _ in 0..20 {
            let start = std::time::Instant::now();
            let (prepared, sibling) = if reader == "full" {
                let items = rollout::RolloutRecorder::load_rollout_items(&path).await.unwrap().0;
                (prepared_display_fact(&items, id),
                    if single { None } else { sibling_compaction_display_fact(&items, id) })
            } else if single {
                (rollout::RolloutRecorder::fold_rollout_items(&path, None,
                    |selected, item| fold_prepared_fact(selected, item, id)).await.unwrap(), None)
            } else {
                let facts = rollout::RolloutRecorder::fold_rollout_items(&path, PreparedRecoveryFacts::default(),
                    |facts, item| facts.observe(item, id)).await.unwrap();
                (facts.prepared, facts.sibling)
            };
            let Some(RolloutItem::EventMsg(EventMsg::ItemCompleted(event))) = &prepared else {
                panic!("missing prepared result");
            };
            assert!(matches!(&event.item, TurnItem::InjectedContext(context)
                if context.id == id && context.title == if case == "single_other_sibling" { "init" } else { "boundary" }));
            assert_eq!(sibling.is_some(), !single);
            drop(std::hint::black_box((prepared, sibling)));
            times.push(start.elapsed().as_nanos());
        }
        times.sort_unstable();
        println!("prepared_buffered reader={reader} case={case} records={records} bytes={bytes} segments=1 iterations=20 p50_ns={} p95_ns={}",
            times[9], times[18]);
    }

    #[tokio::test]
    async fn display_projection_ordinary_turns_preserve_durable_and_reference_payload() {
        let (mut session, mut turn) = crate::session::tests::make_session_and_context().await;
        let path = crate::session::tests::attach_thread_persistence(&mut session).await;
        session.record_initial_context_and_set_reference_context_item(&turn).await;
        let tools = vec![serde_json::json!({
            "type": "function", "name": "retained",
            "parameters": {"type": "object", "description": "schema ".repeat(1024)}
        })];
        let cancellation = CancellationToken::new();
        session.persist_initial_tools_before_dispatch(&turn, &tools, &cancellation).await.unwrap();
        for index in 0..3 {
            turn.sub_id = format!("ordinary-{index}");
            session.record_context_updates_and_set_reference_context_item(&turn).await;
            let before = session.reference_context_item().await.unwrap();
            session.persist_initial_tools_before_dispatch(&turn, &tools, &cancellation).await.unwrap();
            let after = session.reference_context_item().await.unwrap();
            assert_eq!(serde_json::to_value(&before).unwrap(), serde_json::to_value(&after).unwrap());
            let snapshot = after.init_context_snapshot.as_ref().unwrap();
            assert!(!snapshot.prepared_display_item.as_ref().unwrap().sections.is_empty());
            // The envelope keeps identity only; the prepared display item is the
            // single durable copy of the payload.
            assert!(snapshot.assembly.as_ref().unwrap().sections.is_empty());
            let display = session.live_display_snapshot().await;
            let projected = display.items.iter().find_map(|item| match item.as_ref() {
                RolloutItem::TurnContext(context) if context.turn_id.as_deref() == Some(&turn.sub_id) => Some(context),
                _ => None,
            }).unwrap();
            let snapshot = projected.init_context_snapshot.as_ref().unwrap();
            assert_eq!(snapshot.prepared_display_item.as_ref().unwrap().sections.capacity(), 0);
            assert_eq!(snapshot.assembly.as_ref().unwrap().sections.capacity(), 0);
            assert_eq!(projected.user_instructions, after.user_instructions);
            assert_eq!(projected.developer_instructions, after.developer_instructions);
        }
        session.flush_rollout().await.unwrap();
        let durable = rollout::RolloutRecorder::load_rollout_items(&path).await.unwrap().0;
        // Ordinary turns persist the prepared display identity only. Exactly one
        // earlier durable record for this id still owns the full sections, so the
        // payload is preserved once rather than repeated per turn.
        let mut ordinary_turns = 0usize;
        let mut full_records = 0usize;
        let mut prepared_id = None;
        for item in durable.iter().filter(|item| matches!(item, RolloutItem::TurnContext(_))) {
            let RolloutItem::TurnContext(context) = item else { unreachable!() };
            let snapshot = context.init_context_snapshot.as_ref().unwrap();
            let display = snapshot.prepared_display_item.as_ref().unwrap();
            assert!(snapshot.assembly.as_ref().unwrap().sections.is_empty());
            assert_eq!(
                *prepared_id.get_or_insert_with(|| display.id.clone()),
                display.id,
                "ordinary turns must keep one stable prepared id",
            );
            if display.sections.is_empty() {
                ordinary_turns += 1;
            } else {
                full_records += 1;
            }
        }
        assert_eq!(
            ordinary_turns, 3,
            "each ordinary turn persists identity-only sections"
        );
        // Two explicit full writes are expected and correct: the initialization
        // bootstrap, and the prepared-tools audit that adds the Tools section
        // (a real content change). Everything else is identity-only.
        assert_eq!(
            full_records, 2,
            "only the initialization and tools-audit bootstraps persist the payload"
        );
        let cold = crate::session::display_history::DisplayRolloutItems::from(durable);
        assert!(cold.stored_items().any(|item| matches!(item, RolloutItem::TurnContext(context)
            if context.turn_id.as_deref() == Some("ordinary-2"))));
    }

    #[tokio::test]
    async fn grouped_checkpoint_canonicalization_preserves_first_envelope_and_expanded_position() {
        let (session, _) = crate::session::tests::make_session_and_context().await;
        let response = ResponseItem::Message {
            id: None, role: "assistant".into(),
            content: vec![protocol::models::ContentItem::OutputText { text: "payload".into() }],
            phase: None,
        };
        let original = completed_context("canonical", InjectedContextKind::Initialization, "old");
        let checkpoint = vec![
            RolloutItem::Compacted(CompactedItem {
                message: "summary".into(),
                replacement_history: Some(vec![response.clone()]),
                visible_replacement_history_len: Some(1),
            }),
            RolloutItem::ResponseItem(response),
            original.clone(),
        ];
        session.append_compact_checkpoint_display_items(&checkpoint).await;
        session.append_display_rollout_items(&[
            completed_context("canonical", InjectedContextKind::Initialization, "variant"),
        ]).await;
        let replacement = completed_context("canonical", InjectedContextKind::Initialization, "new");
        assert!(session.install_canonical_prepared_display_fact("canonical", &replacement, None).await);
        assert!(session.prepared_display_fact("canonical").await.unwrap().is_some());
        let display = session.display_rollout_items.lock().await;
        assert_eq!(display.materializations(), (0, 0));
        assert_eq!(display.len(), 3);
        let mut expected = original;
        let RolloutItem::EventMsg(EventMsg::ItemCompleted(event)) = &mut expected else { unreachable!() };
        let RolloutItem::EventMsg(EventMsg::ItemCompleted(replacement)) = replacement else { unreachable!() };
        event.item = replacement.item;
        assert_eq!(serde_json::to_value(display.stored_at(2)).unwrap(), serde_json::to_value(Some(&expected)).unwrap());
        let expanded = display.to_vec();
        assert_eq!(serde_json::to_value(&expanded[..2]).unwrap(), serde_json::to_value(&checkpoint[..2]).unwrap());
        assert_eq!(serde_json::to_value(&expanded[2]).unwrap(), serde_json::to_value(&expected).unwrap());
    }

    #[test]
    #[ignore = "isolated prepared-fact scan measurement; no user rollout input"]
    #[expect(clippy::print_stderr, reason = "test emits diagnostic output to stderr")]
    fn measure_prepared_display_fact_scan() {
        let rounds = 100;
        let payload = "synthetic unrelated history ".repeat(1024);
        let mut items: Vec<_> = (0..1000)
            .map(|index| completed_context(
                &format!("unrelated-{index}"),
                InjectedContextKind::Initialization,
                &payload,
            ))
            .collect();
        items.push(completed_context(
            "measured-context",
            InjectedContextKind::Initialization,
            "selected",
        ));
        let input_bytes = serde_json::to_vec(&items).unwrap().len();
        let start = std::time::Instant::now();
        for _ in 0..rounds {
            let selected = std::hint::black_box(prepared_display_fact(
                std::hint::black_box(&items),
                "measured-context",
            ));
            assert!(matches!(selected, Some(RolloutItem::EventMsg(_))));
        }
        eprintln!(
            "prepared_scan items={} input_bytes={input_bytes} rounds={rounds} elapsed_ns={}",
            items.len(),
            start.elapsed().as_nanos(),
        );
    }

    #[test]
    fn prepared_display_fact_prefers_boundary_and_latest_same_rank_for_exact_id() {
        let first_boundary = completed_context(
            "context-1",
            InjectedContextKind::CompactionBoundary,
            "first boundary",
        );
        let later_boundary = completed_context(
            "context-1",
            InjectedContextKind::CompactionBoundary,
            "later boundary",
        );
        let initialization = completed_context(
            "context-1",
            InjectedContextKind::Initialization,
            "initialization",
        );
        let unrelated = completed_context(
            "context-2",
            InjectedContextKind::CompactionBoundary,
            "unrelated",
        );

        let selected = prepared_display_fact(
            &[
                initialization.clone(),
                first_boundary.clone(),
                later_boundary,
                unrelated,
            ],
            "context-1",
        );
        assert!(matches!(
            selected,
            Some(RolloutItem::EventMsg(EventMsg::ItemCompleted(ItemCompletedEvent {
                item: TurnItem::InjectedContext(context),
                ..
            }))) if context.title == "later boundary"
        ));
        let selected = prepared_display_fact(&[first_boundary, initialization], "context-1");
        assert!(matches!(
            selected,
            Some(RolloutItem::EventMsg(EventMsg::ItemCompleted(ItemCompletedEvent {
                item: TurnItem::InjectedContext(context),
                ..
            }))) if context.title == "first boundary"
        ));

        let first_initialization = completed_context(
            "context-3",
            InjectedContextKind::Initialization,
            "without tools",
        );
        let upgraded_initialization = completed_context(
            "context-3",
            InjectedContextKind::Initialization,
            "with tools",
        );
        let selected = select_prepared_display_fact(
            Some(first_initialization),
            upgraded_initialization,
            "context-3",
        );
        assert!(matches!(
            selected,
            Some(RolloutItem::EventMsg(EventMsg::ItemCompleted(ItemCompletedEvent {
                item: TurnItem::InjectedContext(context),
                ..
            }))) if context.title == "with tools"
        ));
    }

    // Counts only the marked synthetic text allocations, not the entire heap.
    fn measured_response_bytes(item: &ResponseItem, capacity: bool) -> usize {
        use protocol::models::{FunctionCallOutputBody, ContentItem};
        let bytes = |text: &String| if capacity { text.capacity() } else { text.len() };
        match item {
            ResponseItem::FunctionCallOutput { output, .. } => match &output.body {
                FunctionCallOutputBody::Text(text) if text.starts_with("ownership-fixture:") => bytes(text),
                _ => 0,
            },
            ResponseItem::Message { content, .. } => content.iter().map(|part| match part {
                ContentItem::OutputText { text } | ContentItem::InputText { text }
                    if text.starts_with("ownership-fixture:") => bytes(text),
                _ => 0,
            }).sum(),
            _ => 0,
        }
    }

    fn measured_rollout_bytes<'a>(items: impl IntoIterator<Item = &'a RolloutItem>, capacity: bool) -> (usize, usize, usize) {
        let mut flat = 0;
        let mut nested = 0;
        let mut completions = 0;
        for item in items {
            match item {
                RolloutItem::ResponseItem(item) => flat += measured_response_bytes(item, capacity),
                RolloutItem::Compacted(item) => {
                    nested += item.replacement_history.as_ref().map(|items|
                        items.iter().map(|item| measured_response_bytes(item, capacity)).sum::<usize>()
                    ).unwrap_or_default();
                }
                RolloutItem::EventMsg(EventMsg::ResponseItemCompleted(event)) => {
                    completions += measured_response_bytes(&event.item, capacity);
                }
                RolloutItem::EventMsg(EventMsg::ItemCompleted(event)) => {
                    if let TurnItem::AgentMessage(message) = &event.item {
                        for part in &message.content {
                            let protocol::items::AgentMessageContent::Text { text } = part;
                            if text.starts_with("ownership-fixture:") {
                                completions += if capacity { text.capacity() } else { text.len() };
                            }
                        }
                    }
                }
                _ => {}
            }
        }
        (flat, nested, completions)
    }

    #[tokio::test]
    #[ignore = "isolated synthetic owning-payload capacity measurement"]
    #[expect(clippy::print_stdout, reason = "test emits bench/diagnostic timing output to stdout")]
    async fn display_checkpoint_ownership_measurement() {
        use protocol::models::FunctionCallOutputPayload;
        for rounds in [1, 2, 4] {
            let (session, context) = crate::session::tests::make_session_and_context().await;
            assert!(session.live_thread().is_none(), "no durable or user history");
            for round in 0..rounds {
                let text = format!("ownership-fixture:{round}:{}", "x".repeat(1024 * 1024));
                let response = ResponseItem::FunctionCallOutput {
                    call_id: format!("call-{round}"),
                    output: FunctionCallOutputPayload::from_text(text),
                };
                session.persist_rollout_response_items(std::slice::from_ref(&response)).await;
                session.emit_completed_model_item_display_event(&context, &response).await;
                let message = ResponseItem::Message {
                    id: Some(format!("message-{round}")), role: "assistant".into(),
                    content: vec![protocol::models::ContentItem::OutputText {
                        text: format!("ownership-fixture:typed:{round}:{}", "y".repeat(256 * 1024)),
                    }], phase: None,
                };
                session.persist_rollout_response_items(std::slice::from_ref(&message)).await;
                session.emit_completed_model_item_display_event(&context, &message).await;
                let post = vec![response, message];
                let compacted = CompactedItem {
                    message: format!("summary-{round}"),
                    replacement_history: Some(post.clone()),
                    visible_replacement_history_len: Some(post.len()),
                };
                session.replace_compacted_history_with_context_fact(
                    post.clone(), post, None, compacted,
                    completed_context(&format!("boundary-{round}"),
                        InjectedContextKind::CompactionBoundary, "fixture boundary"),
                    None,
                ).await.unwrap();
            }
            let (steady, steady_lengths) = {
                let display = session.display_rollout_items.lock().await;
                let counts = measured_rollout_bytes(display.retained_items(), true);
                let lengths = measured_rollout_bytes(display.retained_items(), false);
                assert_eq!(display.materializations(), (0, 0));
                assert_eq!(lengths.0, lengths.1, "one original and one nested payload");
                assert_eq!(lengths.1, lengths.2, "one completion payload");
                println!("ownership rounds={rounds} owner=display flat_cap={} nested_cap={} completion_cap={} vec_backing={}",
                    counts.0, counts.1, counts.2,
                    display.container_capacity_bytes());
                let nested_vec_backing: usize = display.retained_items().filter_map(|item| match item {
                    RolloutItem::Compacted(item) => item.replacement_history.as_ref(),
                    _ => None,
                }).map(|items| items.capacity() * std::mem::size_of::<ResponseItem>()).sum();
                println!("ownership rounds={rounds} owner=display flat_len={} nested_len={} completion_len={} nested_vec_backing={nested_vec_backing}",
                    lengths.0, lengths.1, lengths.2);
                (counts, lengths)
            };
            {
                let state = session.state.lock().await;
                println!("ownership rounds={rounds} owner=history payload_cap={} items={} vec_capacity=unavailable",
                    state.history.raw_items().iter().map(|item| measured_response_bytes(item, true)).sum::<usize>(),
                    state.history.raw_items().len());
                println!("ownership rounds={rounds} owner=history payload_len={}",
                    state.history.raw_items().iter().map(|item| measured_response_bytes(item, false)).sum::<usize>());
            }
            let recovery = session.clone_in_memory_history_snapshot().await;
            println!("ownership rounds={rounds} owner=held_recovery payload_cap={} vec_backing={}",
                recovery.items.iter().map(|item| measured_response_bytes(item, true)).sum::<usize>(),
                recovery.items.capacity() * std::mem::size_of::<ResponseItem>());
            println!("ownership rounds={rounds} owner=held_recovery payload_len={}",
                recovery.items.iter().map(|item| measured_response_bytes(item, false)).sum::<usize>());
            let started = std::time::Instant::now();
            let snapshot = session.live_display_snapshot().await;
            let elapsed = started.elapsed().as_micros();
            let shared_items: Vec<&RolloutItem> =
                snapshot.items.iter().map(std::convert::AsRef::as_ref).collect();
            let counts = measured_rollout_bytes(shared_items.iter().copied(), true);
            let materializations = session.display_rollout_items.lock().await.materializations();
            println!("ownership rounds={rounds} operation=full_snapshot selected_cloned_cap={} full_materializations={} local_materializations={}",
                counts.0 + counts.1 + counts.2,
                materializations.0, materializations.1);
            println!("ownership rounds={rounds} owner=actual_display_snapshot flat_cap={} nested_cap={} completion_cap={} elapsed_us={elapsed}",
                counts.0, counts.1, counts.2);
            println!("ownership rounds={rounds} owner=actual_display_snapshot vec_backing={}",
                snapshot.items.capacity() * std::mem::size_of::<std::sync::Arc<RolloutItem>>());
            let expanded_lengths = measured_rollout_bytes(shared_items.iter().copied(), false);
            assert_eq!(expanded_lengths, (steady_lengths.0 + steady_lengths.1, steady_lengths.1, steady_lengths.2));
            let started = std::time::Instant::now();
            let identity = session.presentation_identity().await;
            let identity_elapsed = started.elapsed().as_micros();
            assert_eq!(identity.name, snapshot.presentation.name);
            assert_eq!(identity.forked_from_id, snapshot.presentation.forked_from_id);
            let selected_payload_cap: usize = identity.name.iter()
                .filter(|name| name.starts_with("ownership-fixture:"))
                .map(String::capacity).sum();
            assert_eq!(selected_payload_cap, 0);
            println!("ownership rounds={rounds} owner=actual_identity_api selected_payload_cap={selected_payload_cap} elapsed_us={identity_elapsed}");
            // Construction-only upper bound; not an actual PendingResume request.
            let second = snapshot.items.clone();
            let second_refs: Vec<&RolloutItem> = second.iter().map(std::convert::AsRef::as_ref).collect();
            assert_eq!(measured_rollout_bytes(second_refs.iter().copied(), false), expanded_lengths);
            let second_caps = measured_rollout_bytes(second_refs.iter().copied(), true);
            println!("ownership rounds={rounds} owner=hypothetical_pending_clone payload_cap={}",
                second_caps.0 + second_caps.1 + second_caps.2);
            drop(second);
            drop(snapshot);
            drop(recovery);
            assert_eq!(measured_rollout_bytes(session.display_rollout_items.lock().await.retained_items(), true), steady);
            println!("ownership rounds={rounds} phase=temporary_owners_dropped counted_temporary_owners=0");
            let started = std::time::Instant::now();
            let name = session.presentation_name().await;
            println!("ownership rounds={rounds} owner=actual_name_api name_len={} elapsed_us={}",
                name.as_ref().map_or(0, String::len), started.elapsed().as_micros());
        }
    }

    #[test]
    fn prepared_display_fact_returns_none_without_an_exact_match() {
        let unrelated = completed_context(
            "other-context",
            InjectedContextKind::CompactionBoundary,
            "unrelated",
        );
        assert!(prepared_display_fact(&[], "expected").is_none());
        assert!(prepared_display_fact(&[unrelated], "expected").is_none());
    }

    #[test]
    fn boundary_compaction_tools_have_deterministic_stable_identity() {
        let prepared_tools = vec![json!({
            "type": "function",
            "name": "exec",
            "parameters": {"type": "object"}
        })];
        let TurnItem::InjectedContext(item) =
            compaction_tools_display_item_for_boundary("boundary-1", &prepared_tools)
                .expect("compact tools")
        else {
            panic!("expected injected context");
        };

        assert_eq!(item.id, "boundary-1:tools");
        assert_eq!(item.kind, Some(InjectedContextKind::CompactionTools));
        assert_eq!(item.sections.len(), 1);
        assert_eq!(item.sections[0].id.as_deref(), Some("boundary-1:tools:0"));
        assert_eq!(item.sections[0].order, Some(0));
        assert_eq!(
            item.sections[0].placement.as_deref(),
            Some("compactionBoundary")
        );
    }

    #[test]
    fn canonical_tools_section_rejects_corrupt_audit_fields() {
        let tools = vec![json!({
            "type": "function",
            "name": "exec",
            "parameters": {"type": "object"}
        })];
        let canonical_text = serde_json::to_string_pretty(&tools).expect("serialize tools");
        let canonical = InjectedContextSection {
            id: Some("boundary-1:0".to_string()),
            kind: "tools".to_string(),
            channel: Some("developer".to_string()),
            placement: Some("compactionBoundary".to_string()),
            order: Some(0),
            label: "Tools".to_string(),
            text: canonical_text,
            structured: Some(InitContextStructured::Tools {
                tools: tool_facts(&tools),
            }),
        };
        assert!(canonical_tools_section_is_self_consistent(
            "boundary-1",
            0,
            &canonical,
            "compactionBoundary",
        ));

        let mut corruptions = Vec::new();
        let mut malformed_json = canonical.clone();
        malformed_json.text = "[".to_string();
        corruptions.push(malformed_json);
        let mut noncanonical_text = canonical.clone();
        noncanonical_text.text = serde_json::to_string(&tools).expect("serialize compact tools");
        corruptions.push(noncanonical_text);
        let mut structured_mismatch = canonical.clone();
        structured_mismatch.structured = Some(InitContextStructured::Tools {
            tools: tool_facts(&[json!({
                "type": "function",
                "name": "forged",
                "parameters": {"type": "object"}
            })]),
        });
        corruptions.push(structured_mismatch);
        let mut id_mismatch = canonical.clone();
        id_mismatch.id = Some("other:0".to_string());
        corruptions.push(id_mismatch);
        let mut order_mismatch = canonical.clone();
        order_mismatch.order = Some(1);
        corruptions.push(order_mismatch);
        let mut placement_mismatch = canonical;
        placement_mismatch.placement = Some("initialContext".to_string());
        corruptions.push(placement_mismatch);

        for corrupted in corruptions {
            assert!(!canonical_tools_section_is_self_consistent(
                "boundary-1",
                0,
                &corrupted,
                "compactionBoundary",
            ));
        }
    }

    #[test]
    fn sibling_boundary_is_selected_by_checkpoint_adjacency_not_latest_kind() {
        let initialization = completed_context(
            "init-1",
            InjectedContextKind::Initialization,
            "initialization",
        );
        let sibling = completed_context(
            "boundary-1",
            InjectedContextKind::CompactionBoundary,
            "sibling",
        );
        let later = completed_context(
            "boundary-2",
            InjectedContextKind::CompactionBoundary,
            "later",
        );

        let selected = sibling_compaction_display_fact(&[initialization, sibling, later], "init-1");

        assert!(matches!(
            selected,
            Some(RolloutItem::EventMsg(EventMsg::ItemCompleted(ItemCompletedEvent {
                item: TurnItem::InjectedContext(context),
                ..
            }))) if context.id == "boundary-1"
        ));
    }

    #[test]
    fn sibling_boundary_does_not_cross_a_new_initialization_or_checkpoint() {
        let initialization_a = completed_context(
            "init-a",
            InjectedContextKind::Initialization,
            "initialization a",
        );
        let initialization_b = completed_context(
            "init-b",
            InjectedContextKind::Initialization,
            "initialization b",
        );
        let boundary_b = completed_context(
            "boundary-b",
            InjectedContextKind::CompactionBoundary,
            "boundary b",
        );
        assert!(
            sibling_compaction_display_fact(
                &[
                    initialization_a.clone(),
                    initialization_b.clone(),
                    boundary_b.clone(),
                ],
                "init-a",
            )
            .is_none()
        );
        assert!(
            sibling_compaction_display_fact(
                &[
                    initialization_a,
                    RolloutItem::Compacted(CompactedItem {
                        message: "summary".to_string(),
                        replacement_history: None,
                        visible_replacement_history_len: None,
                    }),
                    initialization_b,
                    boundary_b,
                ],
                "init-a",
            )
            .is_none()
        );
    }
}

pub(crate) struct FreshCompactInitialContext {
    pub(crate) user_instructions: Option<String>,
    pub(crate) response_items: Vec<ResponseItem>,
    pub(crate) initialization_display_item: InjectedContextItem,
    pub(crate) reference_context_item: TurnContextItem,
}

struct AssembledInitContext {
    response_items: Vec<ResponseItem>,
    display_item: InjectedContextItem,
    snapshot: InitContextSnapshot,
    user_instructions: UserInstructionsAssembly,
    agent_role_instructions: Option<AgentRoleDeveloperInstructions>,
}

/// Opt-in segment timings for `build_initial_context_with_overrides`.
///
/// `enabled` is false on a normal install: every lap is then a no-op that never
/// reads the clock. The laps are a prefix of the call in source order: each
/// records the work since the previous boundary. `total` is the whole call, so
/// the gap between the last lap (`runtime_activity`) and `total` is the
/// remaining synchronous section assembly; the laps are not expected to sum to
/// `total` exactly. `mcp_lock` covers the lock acquisition plus the small
/// synchronous work between the previous boundary and the `mcp_list` await, not
/// the lock wait alone.
struct InitialContextBuildLaps {
    enabled: bool,
    total_started: Option<std::time::Instant>,
    lap_started: Option<std::time::Instant>,
    state_lock: Option<std::time::Duration>,
    agent_role: Option<std::time::Duration>,
    memory_prompt: Option<std::time::Duration>,
    mcp_lock: Option<std::time::Duration>,
    mcp_list: Option<std::time::Duration>,
    mcp_tools: Option<std::time::Duration>,
    plugins: Option<std::time::Duration>,
    contributors: Option<std::time::Duration>,
    runtime_activity: Option<std::time::Duration>,
}

impl InitialContextBuildLaps {
    fn start(enabled: bool) -> Self {
        let now = enabled.then(std::time::Instant::now);
        Self {
            enabled,
            total_started: now,
            lap_started: now,
            state_lock: None,
            agent_role: None,
            memory_prompt: None,
            mcp_lock: None,
            mcp_list: None,
            mcp_tools: None,
            plugins: None,
            contributors: None,
            runtime_activity: None,
        }
    }

    /// Record the time since the previous lap boundary and start the next lap.
    fn lap(&mut self) -> Option<std::time::Duration> {
        let elapsed = self.lap_started.map(|started| started.elapsed());
        self.lap_started = self.enabled.then(std::time::Instant::now);
        elapsed
    }
}

#[derive(Clone, Debug)]
struct AgentRoleDeveloperInstructions {
    role_name: String,
    source: Option<String>,
    instructions: String,
}

struct InitContextSectionDraft {
    role: &'static str,
    kind: &'static str,
    text: String,
    structured: Option<InitContextStructured>,
}

fn push_init_context_section(
    target: &mut Vec<String>,
    drafts: &mut Vec<InitContextSectionDraft>,
    role: &'static str,
    kind: &'static str,
    text: String,
    structured: Option<InitContextStructured>,
) {
    target.push(text.clone());
    drafts.push(InitContextSectionDraft {
        role,
        kind,
        text,
        structured,
    });
}

/// Append the `MCP Servers` section to a prepared init-context display item.
///
/// Idempotent: an item that already carries the section is left unchanged.
/// The section text must be the exact model-visible render so the UI projection
/// and the developer message cannot drift.
fn append_mcp_servers_display_section(
    context: &mut InjectedContextItem,
    text: String,
) {
    if context
        .sections
        .iter()
        .any(|section| section.kind == "mcpServers")
    {
        return;
    }
    // Append at the end so the existing Tools section keeps its stable
    // id/order. Inserting before Tools would reindex it and make the durable
    // Tools audit (which predates this section on legacy threads) disagree with
    // the in-memory projection.
    let order = context.sections.len() as u32;
    context.sections.push(InjectedContextSection {
        id: Some(format!("{}:{order}", context.id)),
        kind: "mcpServers".to_string(),
        channel: Some("developer".to_string()),
        placement: Some("initialContext".to_string()),
        order: Some(order),
        label: "MCP Servers".to_string(),
        text,
        structured: None,
    });
    let mut preview_labels = Vec::new();
    for section in &context.sections {
        if !preview_labels.contains(&section.label) {
            preview_labels.push(section.label.clone());
        }
        if preview_labels.len() == 3 {
            break;
        }
    }
    context.preview = preview_labels.join(" • ");
}

/// The exact `MCP Servers` developer-message text already in history, if any.
///
/// Matched on a developer message that *starts* with the section marker, so a
/// user pasting the tag never counts. This is the resume/replay source of
/// truth: the message is recorded before its display section, and compaction
/// re-emits it into the fresh context, so history always carries it once it
/// exists.
fn recorded_mcp_servers_text_in_history(items: &[ResponseItem]) -> Option<String> {
    items.iter().find_map(|item| match item {
        ResponseItem::Message { role, content, .. } if role == "developer" => {
            content.iter().find_map(|content| match content {
                protocol::models::ContentItem::InputText { text }
                    if text
                        .trim_start()
                        .starts_with(protocol::protocol::MCP_SERVERS_INSTRUCTIONS_OPEN_TAG) =>
                {
                    Some(text.clone())
                }
                _ => None,
            })
        }
        _ => None,
    })
}

/// Record an initialization-context section for display only.
///
/// Agent role instructions live in the top-level `instructions` field, so they
/// must stay out of the model-visible `input` list while remaining auditable in
/// the injected-context UI.
fn push_display_only_init_context_section(
    drafts: &mut Vec<InitContextSectionDraft>,
    role: &'static str,
    kind: &'static str,
    text: String,
    structured: Option<InitContextStructured>,
) {
    drafts.push(InitContextSectionDraft {
        role,
        kind,
        text,
        structured,
    });
}

pub(crate) struct DisplayFact {
    pub(crate) item: RolloutItem,
}

#[derive(Default)]
enum SiblingRecoveryPhase {
    #[default]
    BeforeInitialization,
    AfterInitialization(String),
    Finished,
}

#[derive(Default)]
struct PreparedRecoveryFacts {
    prepared: Option<RolloutItem>,
    sibling_phase: SiblingRecoveryPhase,
    sibling: Option<RolloutItem>,
}

/// Fold one already-folded segment result into an in-progress lineage merge.
///
/// The merge is order-sensitive and associative: `prepared` keeps the
/// highest-rank fact with later segments winning ties, and `sibling` keeps the
/// last segment that produced one. This is the exact rule the parallel lineage
/// read applies per segment, so folding a cached sealed-prefix result and then
/// the live head is bit-identical to a serial forward scan over every segment.
fn merge_prepared_recovery_facts(
    merged: &mut PreparedRecoveryFacts,
    facts: PreparedRecoveryFacts,
    initialization_id: &str,
) {
    if let Some(item) = facts.prepared {
        merged.prepared =
            select_prepared_display_fact(merged.prepared.take(), item, initialization_id);
    }
    // Later segments with a match win, exactly as reverse traversal did.
    // Keep the segment-local boundary rules; never join segment contents.
    if let Some(item) = facts.sibling {
        merged.sibling = Some(item);
    }
}

/// Cached fold of the immutable sealed prefix (every segment except the live
/// head) for one prepared initialization id.
///
/// Sealed segments never change once the manifest advances past them, so their
/// per-dispatch re-read is pure waste. This keeps only the two selected facts
/// (never the parsed history) and is invalidated by the exact manifest segment
/// list, the rollout path, and the initialization id it was computed for.
///
/// It also records each prefix segment's length and mtime so a warm hit can
/// cheaply re-stat the segments and fall back to a full re-fold (which fails
/// closed with the segment's path if it is unreadable) whenever a segment is
/// deleted, truncated, or rewritten after the cache was built. This keeps the
/// "any unreadable segment fails the dispatch" invariant on the warm path
/// without paying the full JSONL parse on every dispatch.
///
/// Coverage boundary of the warm-path stat check: it detects a prefix segment
/// that was deleted, truncated, grown, or rewritten (mtime change), which is
/// every way a sealed segment becomes unreadable or stale in normal operation.
/// It does not detect an in-place content edit that preserves both length and
/// mtime; that is accepted because sealed segments are written once and never
/// edited in place, and detecting it would require re-reading the bytes and
/// defeat the whole optimization.
///
/// The live head is never cached here; it is re-folded from its own segment
/// every dispatch so live appends (and rollback markers) are always observed.
pub(crate) struct PreparedPrefixFoldCache {
    rollout_path: std::path::PathBuf,
    initialization_id: String,
    prefix_paths: Vec<std::path::PathBuf>,
    prefix_meta: Vec<PrefixSegmentMeta>,
    prepared: Option<RolloutItem>,
    sibling: Option<RolloutItem>,
}

/// Cheap identity for a sealed prefix segment captured at cache-build time.
/// Length plus mtime is enough to detect deletion, truncation, or rewrite
/// without re-reading the file; any mismatch simply forces a full re-fold.
#[derive(Clone, PartialEq, Eq)]
struct PrefixSegmentMeta {
    path: std::path::PathBuf,
    len: u64,
    modified: Option<std::time::SystemTime>,
}

impl PrefixSegmentMeta {
    async fn read(path: &std::path::Path) -> std::io::Result<Self> {
        let metadata = tokio::fs::metadata(path).await?;
        Ok(Self {
            path: path.to_path_buf(),
            len: metadata.len(),
            modified: metadata.modified().ok(),
        })
    }
}

/// Capture the current identity of every sealed prefix segment, in order.
async fn prefix_meta_for(
    prefix_paths: &[std::path::PathBuf],
) -> std::io::Result<Vec<PrefixSegmentMeta>> {
    let mut prefix_meta = Vec::with_capacity(prefix_paths.len());
    for path in prefix_paths {
        prefix_meta.push(PrefixSegmentMeta::read(path).await?);
    }
    Ok(prefix_meta)
}

/// True only if every sealed prefix segment still has the identity it had when
/// the cached fold was built. A missing or unreadable segment returns false, so
/// the caller falls back to a full re-fold that fails closed with the path.
async fn prefix_segments_unchanged(cached: &[PrefixSegmentMeta]) -> bool {
    for expected in cached {
        match PrefixSegmentMeta::read(&expected.path).await {
            Ok(current) if &current == expected => {}
            _ => return false,
        }
    }
    true
}

/// When set, the sealed-prefix fold cache is bypassed so a benchmark can
/// measure the pre-cache ("before") cost in the same process. Test-only.
#[cfg(test)]
pub(crate) static PREPARED_PREFIX_CACHE_DISABLED: std::sync::atomic::AtomicBool =
    std::sync::atomic::AtomicBool::new(false);

fn prepared_fact_replaces(
    selected: &Option<RolloutItem>, candidate: &RolloutItem, expected_id: &str,
) -> bool {
    let Some(rank) = prepared_display_fact_rank(candidate, expected_id) else {
        return false;
    };
    rank >= selected.as_ref()
        .and_then(|item| prepared_display_fact_rank(item, expected_id))
        .unwrap_or(0)
}

fn fold_prepared_fact(selected: &mut Option<RolloutItem>, item: RolloutItem, expected_id: &str) {
    if prepared_fact_replaces(selected, &item, expected_id) {
        *selected = Some(item);
    }
}

impl PreparedRecoveryFacts {
    fn observe(&mut self, item: RolloutItem, expected_id: &str) {
        let mut sibling_wins = false;
        match &self.sibling_phase {
            SiblingRecoveryPhase::BeforeInitialization => {
                if let RolloutItem::EventMsg(EventMsg::ItemCompleted(event)) = &item
                    && matches!(&event.item, TurnItem::InjectedContext(context)
                        if context.id == expected_id
                            && context.kind == Some(InjectedContextKind::Initialization))
                {
                    self.sibling_phase = SiblingRecoveryPhase::AfterInitialization(event.turn_id.clone());
                }
            }
            SiblingRecoveryPhase::AfterInitialization(turn_id) => match &item {
                RolloutItem::Compacted(_) => self.sibling_phase = SiblingRecoveryPhase::Finished,
                RolloutItem::EventMsg(EventMsg::ItemCompleted(event)) => {
                    if let TurnItem::InjectedContext(context) = &event.item {
                        if context.kind == Some(InjectedContextKind::Initialization) {
                            self.sibling_phase = SiblingRecoveryPhase::Finished;
                        } else if context.kind == Some(InjectedContextKind::CompactionBoundary)
                            && &event.turn_id == turn_id
                        {
                            sibling_wins = true;
                            self.sibling_phase = SiblingRecoveryPhase::Finished;
                        }
                    }
                }
                _ => {}
            },
            SiblingRecoveryPhase::Finished => {}
        }
        // Only selector rank/identity rules apply here. Business consistency is
        // still validated by the existing caller after the durable winner wins.
        let prepared_wins = prepared_fact_replaces(&self.prepared, &item, expected_id);
        if sibling_wins {
            if prepared_wins {
                self.prepared = Some(item.clone());
            }
            self.sibling = Some(item);
        } else if prepared_wins {
            self.prepared = Some(item);
        }
    }
}

fn prepared_display_fact<'a>(
    items: impl IntoIterator<Item = &'a RolloutItem>,
    expected_id: &str,
) -> Option<RolloutItem> {
    let mut selected = None;
    let mut selected_rank = 0;
    for item in items {
        let Some(rank) = prepared_display_fact_rank(item, expected_id) else {
            continue;
        };
        if rank >= selected_rank {
            selected = Some(item);
            selected_rank = rank;
        }
    }
    selected.cloned()
}

fn select_prepared_display_fact(
    selected: Option<RolloutItem>,
    candidate: RolloutItem,
    expected_id: &str,
) -> Option<RolloutItem> {
    let Some(candidate_rank) = prepared_display_fact_rank(&candidate, expected_id) else {
        return selected;
    };
    let selected_rank = selected
        .as_ref()
        .and_then(|selected| prepared_display_fact_rank(selected, expected_id))
        .unwrap_or(0);
    if candidate_rank >= selected_rank {
        Some(candidate)
    } else {
        selected
    }
}

fn prepared_display_fact_rank(item: &RolloutItem, expected_id: &str) -> Option<u8> {
    let RolloutItem::EventMsg(EventMsg::ItemCompleted(event)) = item else {
        return None;
    };
    let TurnItem::InjectedContext(context) = &event.item else {
        return None;
    };
    if context.id != expected_id {
        return None;
    }
    match &context.kind {
        Some(InjectedContextKind::CompactionBoundary | InjectedContextKind::CompactionTools) => {
            Some(2)
        }
        Some(InjectedContextKind::Initialization | InjectedContextKind::InitializationTools) => {
            Some(1)
        }
        None => None,
    }
}

fn completed_injected_context_id(item: &RolloutItem) -> Option<&str> {
    match item {
        RolloutItem::EventMsg(EventMsg::ItemCompleted(event)) => match &event.item {
            TurnItem::InjectedContext(context) => Some(context.id.as_str()),
            _ => None,
        },
        _ => None,
    }
}

#[cfg(test)]
fn compaction_display_fact(items: &[RolloutItem]) -> Option<RolloutItem> {
    items.iter().rev().find_map(|item| {
        matches!(
            item,
            RolloutItem::EventMsg(EventMsg::ItemCompleted(event))
                if matches!(
                    &event.item,
                    TurnItem::InjectedContext(InjectedContextItem {
                        kind: Some(
                            InjectedContextKind::CompactionBoundary
                                | InjectedContextKind::CompactionTools
                        ),
                        ..
                    })
                )
        )
        .then(|| item.clone())
    })
}

fn sibling_compaction_display_fact<'a>(
    items: impl IntoIterator<Item = &'a RolloutItem>,
    initialization_id: &str,
) -> Option<RolloutItem> {
    let mut initialization_turn = None;
    for item in items {
        if initialization_turn.is_none() {
            if let RolloutItem::EventMsg(EventMsg::ItemCompleted(event)) = item
                && matches!(
                    &event.item,
                    TurnItem::InjectedContext(InjectedContextItem {
                        id, kind: Some(InjectedContextKind::Initialization), ..
                    }) if id == initialization_id
                )
            {
                initialization_turn = Some(event.turn_id.as_str());
            }
            continue;
        }
        match item {
            RolloutItem::Compacted(_) => return None,
            RolloutItem::EventMsg(EventMsg::ItemCompleted(event))
                if matches!(
                    &event.item,
                    TurnItem::InjectedContext(InjectedContextItem {
                        kind: Some(InjectedContextKind::Initialization),
                        ..
                    })
                ) =>
            {
                return None;
            }
            RolloutItem::EventMsg(EventMsg::ItemCompleted(event))
                if Some(event.turn_id.as_str()) == initialization_turn
                    && matches!(
                        &event.item,
                        TurnItem::InjectedContext(InjectedContextItem {
                            kind: Some(InjectedContextKind::CompactionBoundary),
                            ..
                        })
                    ) =>
            {
                return Some(item.clone());
            }
            _ => {}
        }
    }
    None
}

#[cfg(test)]
fn canonical_tools_display_fact(items: &[RolloutItem]) -> Option<RolloutItem> {
    items.iter().rev().find_map(|item| {
        matches!(
            item,
            RolloutItem::EventMsg(EventMsg::ItemCompleted(event))
                if matches!(
                    &event.item,
                    TurnItem::InjectedContext(InjectedContextItem {
                        kind: Some(InjectedContextKind::InitializationTools
                            | InjectedContextKind::CompactionTools),
                        ..
                    })
                ) || matches!(
                    &event.item,
                    TurnItem::InjectedContext(InjectedContextItem {
                        kind: Some(InjectedContextKind::Initialization
                            | InjectedContextKind::CompactionBoundary),
                        sections,
                        ..
                    }) if sections.iter().any(|section| section.kind == "tools")
                )
        )
        .then(|| item.clone())
    })
}

/// Persistable form of an ordinary turn's `TurnContextItem`.
///
/// Ordinary turns inherit the previous reference's `prepared_display_item`
/// verbatim, so their sections are a duplicate of an earlier durable record with
/// the same id. Persisting the identity only keeps the durable baseline
/// reachable while removing the repeated ~1MB payload. Readers that need
/// sections resolve backwards to the nearest earlier full record; the in-memory
/// reference keeps the full copy so no per-turn rescan is needed.
pub(crate) fn durable_turn_context_item(
    item: &protocol::protocol::TurnContextItem,
) -> protocol::protocol::TurnContextItem {
    // Build the identity-only durable copy directly instead of cloning the
    // whole item (which deep-copies the multi-MB `prepared_display_item.sections`
    // Vec) and then dropping that Vec. The previous implementation cleared only
    // `prepared_display_item.sections`; `assembly.sections` and every other field
    // were preserved verbatim, so this keeps byte-identical output.
    protocol::protocol::TurnContextItem {
        turn_id: item.turn_id.clone(),
        trace_id: item.trace_id.clone(),
        cwd: item.cwd.clone(),
        current_date: item.current_date.clone(),
        timezone: item.timezone.clone(),
        approval_policy: item.approval_policy.clone(),
        sandbox_policy: item.sandbox_policy.clone(),
        permission_profile: item.permission_profile.clone(),
        network: item.network.clone(),
        file_system_sandbox_policy: item.file_system_sandbox_policy.clone(),
        model: item.model.clone(),
        personality: item.personality.clone(),
        collaboration_mode: item.collaboration_mode.clone(),
        realtime_active: item.realtime_active,
        effort: item.effort,
        summary: item.summary,
        user_instructions: item.user_instructions.clone(),
        developer_instructions: item.developer_instructions.clone(),
        init_context_snapshot: item.init_context_snapshot.as_ref().map(|snapshot| {
            protocol::protocol::InitContextSnapshot {
                developer_sections: snapshot.developer_sections.clone(),
                contextual_user_sections: snapshot.contextual_user_sections.clone(),
                prepared_display_item: snapshot.prepared_display_item.as_ref().map(|prepared| {
                    protocol::items::InjectedContextItem {
                        id: prepared.id.clone(),
                        kind: prepared.kind.clone(),
                        injection_reason: prepared.injection_reason.clone(),
                        title: prepared.title.clone(),
                        preview: prepared.preview.clone(),
                        sections: Vec::new(),
                    }
                }),
                assembly: snapshot.assembly.clone(),
            }
        }),
        final_output_json_schema: item.final_output_json_schema.clone(),
        truncation_policy: item.truncation_policy,
    }
}

fn developer_instructions_contains_section(
    developer_instructions: Option<&str>,
    section: &str,
) -> bool {
    let section = section.trim();
    !section.is_empty()
        && developer_instructions
            .map(str::trim)
            .is_some_and(|developer_instructions| developer_instructions.contains(section))
}

fn append_developer_instructions_section(
    developer_instructions: &mut Option<String>,
    section: String,
) {
    let section = section.trim();
    if section.is_empty() {
        return;
    }
    match developer_instructions {
        Some(existing) if !existing.trim().is_empty() => {
            existing.push_str("\n\n");
            existing.push_str(section);
        }
        _ => {
            *developer_instructions = Some(section.to_string());
        }
    }
}

fn format_agent_role_init_context_section(role: &AgentRoleDeveloperInstructions) -> String {
    format!(
        "# Agent Role: {}\n\n{}",
        role.role_name.trim(),
        role.instructions.trim()
    )
}

#[cfg(test)]
pub(crate) fn initial_tools_display_item(
    prepared_tools_json: &[serde_json::Value],
) -> Result<TurnItem, serde_json::Error> {
    let tools_json = serde_json::to_string_pretty(prepared_tools_json)?;
    Ok(TurnItem::InjectedContext(InjectedContextItem {
        id: uuid::Uuid::new_v4().to_string(),
        kind: Some(InjectedContextKind::InitializationTools),
        injection_reason: None,
        title: "Initialization Tools".to_string(),
        preview: format!(
            "{} tool specifications captured at initialization",
            prepared_tools_json.len()
        ),
        sections: vec![InjectedContextSection {
            id: None,
            kind: "tools".to_string(),
            channel: None,
            placement: None,
            order: None,
            label: "Tools".to_string(),
            text: tools_json,
            structured: None,
        }],
    }))
}

#[cfg(test)]
pub(crate) fn compaction_tools_display_item(
    tool_specs: &[tool_service_api::ToolSpec],
) -> Result<TurnItem, serde_json::Error> {
    let tools_json = serde_json::to_string_pretty(tool_specs)?;
    Ok(TurnItem::InjectedContext(InjectedContextItem {
        id: uuid::Uuid::new_v4().to_string(),
        kind: Some(InjectedContextKind::CompactionTools),
        injection_reason: None,
        title: "Compact-time Tools".to_string(),
        preview: format!(
            "{} tool specifications captured at Compact time",
            tool_specs.len()
        ),
        sections: vec![InjectedContextSection {
            id: None,
            kind: "tools".to_string(),
            channel: None,
            placement: None,
            order: None,
            label: "Tools".to_string(),
            text: tools_json,
            structured: None,
        }],
    }))
}

fn compaction_tools_display_item_for_boundary(
    boundary_id: &str,
    prepared_tools_json: &[serde_json::Value],
) -> Result<TurnItem, serde_json::Error> {
    let item_id = format!("{boundary_id}:tools");
    let tools_json = serde_json::to_string_pretty(prepared_tools_json)?;
    Ok(TurnItem::InjectedContext(InjectedContextItem {
        id: item_id.clone(),
        kind: Some(InjectedContextKind::CompactionTools),
        injection_reason: Some("compaction".to_string()),
        title: "Compact-time Tools".to_string(),
        preview: format!(
            "{} tool specifications captured at Compact time",
            prepared_tools_json.len()
        ),
        sections: vec![InjectedContextSection {
            id: Some(format!("{item_id}:0")),
            kind: "tools".to_string(),
            channel: Some("developer".to_string()),
            placement: Some("compactionBoundary".to_string()),
            order: Some(0),
            label: "Tools".to_string(),
            text: tools_json,
            structured: Some(InitContextStructured::Tools {
                tools: tool_facts(prepared_tools_json),
            }),
        }],
    }))
}

impl Session {
    /// Build the `MCP Servers` section from settled server instructions, or
    /// `None` when no server has non-empty `initialize` instructions.
    async fn build_mcp_servers_section(&self) -> Option<McpServersInstructions> {
        let entries = self
            .ready_mcp_server_instructions()
            .await
            .into_iter()
            .map(|(name, instructions)| McpServerInstructionsEntry { name, instructions })
            .collect::<Vec<_>>();
        McpServersInstructions::from_servers(entries)
    }

    /// The exact `MCP Servers` developer-message text already recorded for this
    /// thread, if any. The tools audit reuses it verbatim for the display
    /// section so the model-visible message and the UI projection are
    /// byte-identical.
    async fn recorded_mcp_servers_section_text(&self) -> Option<String> {
        let state = self.state.lock().await;
        recorded_mcp_servers_text_in_history(state.history.raw_items())
    }

    /// Record the `MCP Servers` initialization-context message once per thread.
    ///
    /// Runs only after a turn has listed MCP tools, so every server that has
    /// finished initializing exposes its `initialize` instructions for free.
    /// This never starts or awaits a child: servers still starting are simply
    /// absent from this turn's section and get picked up on a later turn.
    ///
    /// The model-visible developer message is recorded here; the matching
    /// display section is appended to the prepared initialization audit by
    /// [`Self::persist_initial_tools_before_dispatch`] from the same render.
    pub(crate) async fn inject_mcp_servers_message_before_dispatch(
        &self,
        turn_context: &TurnContext,
    ) {
        let Some(section) = self.build_mcp_servers_section().await else {
            return;
        };
        // Idempotent across retries, resume, and compact: the message itself is
        // the marker, and it survives compaction because the compact path
        // re-emits it. This avoids cloning the (possibly multi-MB) prepared
        // display payload on every steady-state turn.
        {
            let state = self.state.lock().await;
            if recorded_mcp_servers_text_in_history(state.history.raw_items()).is_some() {
                return;
            }
        }

        self.record_conversation_items(
            turn_context,
            &[context_manager::ContextualUserFragment::into(section)],
        )
            .await;
    }

    #[cfg(test)]
    fn self_arc_for_initial_context(&self) -> Option<Arc<Self>> {
        self.self_weak.get().and_then(Weak::upgrade)
    }

    #[cfg(test)]
    pub(crate) async fn initial_tool_specs(
        &self,
        turn_context: &TurnContext,
    ) -> Option<Vec<tool_service_api::ToolSpec>> {
        let Some(sess) = self.self_arc_for_initial_context() else {
            warn!("skipping initial tool snapshot without session Arc");
            return None;
        };
        let Some(turn_context) = turn_context.self_weak.get().and_then(Weak::upgrade) else {
            warn!("skipping initial tool snapshot without turn context Arc");
            return None;
        };
        let session_capability: Arc<dyn thread_service_api::ThreadContextCapability> =
            Arc::clone(&sess) as Arc<dyn thread_service_api::ThreadContextCapability>;
        let tool_inputs = match crate::session::turn::built_tools(
            Arc::clone(&sess),
            Arc::clone(&turn_context),
            Arc::downgrade(&session_capability),
            &[],
            &std::collections::HashSet::new(),
            Some(turn_context.turn_skills.outcome.as_ref()),
            None,
            &CancellationToken::new(),
        )
        .await
        {
            Ok(tool_inputs) => tool_inputs,
            Err(err) => {
                warn!("failed to build initial tool snapshot: {err}");
                return None;
            }
        };
        Some(crate::session::turn::model_visible_tool_specs(
            &sess,
            &turn_context,
            &tool_inputs,
        ))
    }

    fn init_context_workflow_registry(
        &self,
        turn_context: &TurnContext,
    ) -> workflow_api::WorkflowRegistry {
        let trusted_discovery = turn_context.discovery_context();
        let mut registry = workflow_api::load_workflow_registry_from_roots(
            trusted_discovery.home_root.clone(),
            trusted_discovery.project_roots.clone(),
        );
        let mut _temp_roots = Vec::new();
        let mut disabled_project_roots = Vec::new();
        for layer in turn_context.config.config_layer_stack.get_layers(
            config_service::ConfigLayerStackOrdering::LowestPrecedenceFirst,
            /*include_disabled*/ true,
        ) {
            let config_types::ConfigLayerSource::Project { dot_codex_folder } = &layer.name
            else {
                continue;
            };
            if layer.disabled_reason.is_none() {
                continue;
            }
            let Some(project_root) = dot_codex_folder.parent() else {
                continue;
            };
            let workflow_root = dot_codex_folder.join("workflows");
            if let Some((temp_root, copied_root)) =
                copy_safe_disabled_workflow_root_for_display(workflow_root.as_path(), &project_root)
            {
                _temp_roots.push(temp_root);
                disabled_project_roots.push(copied_root);
            }
        }

        if disabled_project_roots.is_empty() {
            return registry;
        }

        let disabled_registry = workflow_api::load_workflow_registry_from_roots(
            trusted_discovery.home_root,
            disabled_project_roots,
        );
        let trusted_ids = registry
            .workflows
            .iter()
            .map(|workflow| workflow.id.clone())
            .collect::<std::collections::HashSet<_>>();
        registry.workflows.extend(
            disabled_registry
                .workflows
                .into_iter()
                .filter(|workflow| !trusted_ids.contains(&workflow.id)),
        );
        registry.diagnostics.extend(disabled_registry.diagnostics);
        registry
    }

    async fn current_user_instructions_for_turn(
        &self,
        turn_context: &TurnContext,
        fallback: UserInstructionsAssembly,
    ) -> UserInstructionsAssembly {
        match AgentsMdManager::new(&turn_context.config)
            .try_user_instruction_assembly_with_fs(file_system::LOCAL_FS.as_ref())
            .await
        {
            Ok(assembly) => assembly,
            Err(err) => {
                warn!("failed to refresh configured instruction files for turn context: {err}");
                fallback
            }
        }
    }

    async fn build_init_context_snapshot(
        &self,
        turn_context: &TurnContext,
        user_instructions: &UserInstructionsAssembly,
        _agent_role_instructions_override: Option<&Option<AgentRoleDeveloperInstructions>>,
    ) -> InitContextSnapshot {
        let mut developer_sections = Vec::new();
        let mut contextual_user_sections = Vec::new();

        // Agent role text is sent as part of the top-level `instructions` field,
        // so it must not also appear as a model-visible `developer` input item.
        if turn_context.config.include_skill_instructions
            && let Some(skills_section) = self.render_available_skills_section(turn_context).await
        {
            developer_sections.push(skills_section);
        }
        #[allow(deprecated)]
        contextual_user_sections
            .extend(user_instructions.render_sections(&turn_context.cwd.to_string_lossy()));

        InitContextSnapshot {
            developer_sections,
            contextual_user_sections,
            prepared_display_item: None,
            assembly: None,
        }
    }

    async fn render_available_skills_section(&self, turn_context: &TurnContext) -> Option<String> {
        let available_skills = build_available_skills(
            &turn_context.turn_skills.outcome,
            default_skill_metadata_budget(turn_context.model_info.context_window),
            SkillRenderSideEffects::None,
        )?;
        Some(AvailableSkillsInstructions::from(available_skills).render())
    }

    async fn current_agent_role_developer_instructions(
        &self,
        turn_context: &TurnContext,
        session_source: &SessionSource,
    ) -> Option<AgentRoleDeveloperInstructions> {
        let role_name = if let Some(role_name) = self
            .services
            .agent_control
            .get_agent_metadata(self.conversation_id)
            .and_then(|metadata| metadata.agent_role)
            .or_else(|| session_source.get_agent_role())
        {
            role_name
        } else {
            let state = self.state.lock().await;
            state
                .session_configuration
                .root_agent_metadata
                .as_ref()
                .and_then(|metadata| metadata.agent_role.clone())?
        };
        let source =
            agent_roles::resolve_role_config(&turn_context.config.agent_roles, &role_name)
                .and_then(|role| match &role.source {
                    Some(agent_roles::AgentRoleSource::Plugin { plugin_id }) => {
                        Some(format!("plugin:{plugin_id}"))
                    }
                    None => role
                        .source_path
                        .as_ref()
                        .or(role.config_file.as_ref())
                        .map(|path| path.display().to_string()),
                });
        agent_runtime::load_agent_role_layer(&turn_context.config, &role_name)
            .await
            .ok()??
            .developer_instructions()
            .map(|instructions| AgentRoleDeveloperInstructions {
                role_name,
                source,
                instructions: instructions.to_string(),
            })
    }

    /// Resolve the base instructions for this turn, folding the agent role into
    /// the top-level `instructions` field instead of a `developer` input message.
    pub(crate) async fn base_instructions_for_turn(&self, turn_context: &TurnContext) -> String {
        let base = {
            let state = self.state.lock().await;
            state.session_configuration.base_instructions.clone()
        };
        let session_source = {
            let state = self.state.lock().await;
            state.session_configuration.session_source.clone()
        };
        let Some(role) = self
            .current_agent_role_developer_instructions(turn_context, &session_source)
            .await
        else {
            return base;
        };
        let role_instructions = role.instructions.trim();
        if role_instructions.is_empty() || base.contains(role_instructions) {
            return base;
        }
        let section = format_agent_role_init_context_section(&role);
        if base.trim().is_empty() {
            section
        } else {
            format!("{base}\n\n{section}")
        }
    }

    pub(crate) async fn reference_context_item_for_turn(
        &self,
        turn_context: &TurnContext,
    ) -> TurnContextItem {
        let mut item = turn_context.to_turn_context_item();
        let (session_source, session_user_instructions) = {
            let state = self.state.lock().await;
            (
                state.session_configuration.session_source.clone(),
                state
                    .reference_user_instructions_view()
                    .map(|reference| {
                        UserInstructionsAssembly::restored(
                            reference.user_instructions,
                            reference.contextual_user_sections,
                        )
                    })
                    .unwrap_or_else(|| state.session_configuration.user_instructions.clone()),
            )
        };
        let user_instructions = self
            .current_user_instructions_for_turn(turn_context, session_user_instructions)
            .await;
        item.user_instructions = user_instructions.combined();
        // Agent role text travels in the top-level `instructions` field, so the
        // persisted developer instructions stay limited to real developer policy.
        let agent_role_instructions = self
            .current_agent_role_developer_instructions(turn_context, &session_source)
            .await;
        let snapshot = self
            .build_init_context_snapshot(
                turn_context,
                &user_instructions,
                Some(&agent_role_instructions),
            )
            .await;
        if !snapshot.is_empty() {
            item.init_context_snapshot = Some(snapshot);
        }
        item
    }

    pub(crate) async fn send_event(&self, turn_context: &TurnContext, msg: EventMsg) {
        let legacy_source = msg.clone();
        self.services
            .rollout_thread_trace
            .record_codex_turn_event(&turn_context.sub_id, &legacy_source);
        self.services
            .rollout_thread_trace
            .record_tool_call_event(turn_context.sub_id.clone(), &legacy_source);
        let event = Event {
            id: turn_context.sub_id.clone(),
            msg,
        };
        self.send_event_raw(event).await;
        self.maybe_mirror_event_text_to_realtime(&legacy_source)
            .await;
        self.maybe_clear_realtime_handoff_for_event(&legacy_source)
            .await;

        let show_raw_agent_reasoning = self.show_raw_agent_reasoning();
        for legacy in legacy_source.as_legacy_events(show_raw_agent_reasoning) {
            let legacy_event = Event {
                id: turn_context.sub_id.clone(),
                msg: legacy,
            };
            if matches!(&legacy_event.msg, EventMsg::AgentMessage(_)) {
                // The typed AgentMessage completion owns durable and
                // live-display history. Its legacy alias remains a realtime
                // compatibility notification only.
                self.deliver_event_raw(legacy_event).await;
            } else {
                self.send_event_raw(legacy_event).await;
            }
        }
    }

    /// Compatibility wrapper for the child-notification delivery point.
    pub(crate) async fn maybe_notify_parent_of_final_status(&self, turn_context: &TurnContext) {
        self.maybe_notify_parent_of_child_status_for_source(
            turn_context.sub_id.as_str(),
            &turn_context.session_source,
        )
        .await;
    }

    pub(crate) async fn maybe_notify_parent_of_final_status_for_current_source(&self) {
        let session_source = {
            let state = self.state.lock().await;
            state.session_configuration.session_source.clone()
        };
        let sub_id = self.next_internal_sub_id();
        self.maybe_notify_parent_of_child_status_for_source(&sub_id, &session_source)
            .await;
    }

    async fn maybe_notify_parent_of_child_status_for_source(
        &self,
        sub_id: &str,
        session_source: &SessionSource,
    ) {
        let SessionSource::SubAgent(SubAgentSource::ThreadSpawn {
            parent_thread_id,
            agent_path: Some(child_agent_path),
            ..
        }) = session_source
        else {
            return;
        };
        if self
            .services
            .agent_control
            .is_agent_unavailable(self.conversation_id)
            .await
        {
            return;
        }

        let status = self.agent_status.borrow().clone();
        if self
            .services
            .agent_control
            .get_agent_metadata(self.conversation_id)
            .is_some_and(|metadata| metadata.agent_mode == AgentMode::Management)
        {
            return;
        }
        let post_turn_state = Box::pin(self.thread_post_turn_state()).await;
        let system_error = self
            .last_system_error_message
            .lock()
            .await
            .clone()
            .map(Some);
        let Some(lifecycle_status) =
            Self::child_notification_lifecycle_status(&post_turn_state, &status, system_error)
        else {
            return;
        };
        {
            let last_status = self.last_parent_child_notification_status.lock().await;
            if last_status.as_ref() == Some(&lifecycle_status) {
                return;
            }
        }

        let delivered = Box::pin(self.forward_child_notification_to_parent(
            sub_id,
            *parent_thread_id,
            child_agent_path,
            status,
            lifecycle_status.clone(),
        ))
        .await;
        if delivered {
            *self.last_parent_child_notification_status.lock().await = Some(lifecycle_status);
        }
    }

    /// Sends the child status notification from a spawned MultiAgentV2 child to its parent.
    ///
    /// The wire operation remains `ChildCompletion` for persisted-event and client
    /// compatibility, but the authoritative status for new notifications is the
    /// lifecycle snapshot carried alongside it.
    async fn forward_child_notification_to_parent(
        &self,
        turn_id: &str,
        parent_thread_id: ThreadId,
        child_agent_path: &protocol::AgentPath,
        status: AgentStatus,
        lifecycle_status: ThreadLifecycleStatus,
    ) -> bool {
        let Some(parent_agent_path) = child_agent_path
            .as_str()
            .rsplit_once('/')
            .and_then(|(parent, _)| protocol::AgentPath::try_from(parent).ok())
        else {
            return false;
        };

        let message = Self::child_notification_content(&lifecycle_status, &status);
        // `communication` owns the message. Keep a second copy only when the
        // recorder will actually need it after parent delivery succeeds.
        let trace_message = self
            .services
            .rollout_thread_trace
            .is_enabled()
            .then(|| message.clone());
        let communication = InterAgentCommunication::new(
            child_agent_path.clone(),
            parent_agent_path,
            Vec::new(),
            message,
            protocol::protocol::InterAgentOperation::ChildCompletion,
        )
        .with_trigger_turn(true)
        .with_thread_ids(self.conversation_id, parent_thread_id)
        .with_status(status.clone())
        .with_lifecycle_status(lifecycle_status);
        if let Err(err) = self
            .services
            .agent_control
            .send_inter_agent_communication(parent_thread_id, communication)
            .await
        {
            debug!("failed to notify parent thread {parent_thread_id}: {err}");
            return false;
        }
        if let Some(message) = trace_message {
            self.services
                .rollout_thread_trace
                .record_agent_result_interaction(
                    turn_id,
                    parent_thread_id,
                    &AgentResultTracePayload {
                        child_agent_path: child_agent_path.as_str(),
                        message: &message,
                        status: &status,
                    },
                );
        }
        true
    }

    fn child_notification_lifecycle_status(
        post_turn_state: &ThreadPostTurnState,
        status: &AgentStatus,
        system_error: Option<Option<String>>,
    ) -> Option<ThreadLifecycleStatus> {
        if let Some(message) = system_error {
            return Some(ThreadLifecycleStatus::system_error(message));
        }
        match post_turn_state {
            ThreadPostTurnState::ThreadIdle(ThreadIdleReason::WaitCommand) => {
                Some(ThreadLifecycleStatus::Waiting {
                    reason: ThreadLifecycleWaitReason::Command,
                })
            }
            ThreadPostTurnState::ThreadIdle(ThreadIdleReason::WaitChild) => {
                Some(ThreadLifecycleStatus::Waiting {
                    reason: ThreadLifecycleWaitReason::Child,
                })
            }
            ThreadPostTurnState::ThreadIdle(ThreadIdleReason::WaitEventSubscription) => {
                Some(ThreadLifecycleStatus::Waiting {
                    reason: ThreadLifecycleWaitReason::EventSubscription,
                })
            }
            ThreadPostTurnState::ThreadCompletion if is_final(status) => {
                Some(child_lifecycle_status_from_agent_status(status))
            }
            ThreadPostTurnState::ThreadActive
            | ThreadPostTurnState::GoContextContinuation { .. }
            | ThreadPostTurnState::ThreadCompletion => None,
        }
    }

    fn child_notification_content(
        lifecycle_status: &ThreadLifecycleStatus,
        status: &AgentStatus,
    ) -> String {
        match lifecycle_status {
            ThreadLifecycleStatus::Waiting {
                reason: ThreadLifecycleWaitReason::Command,
            } => "waiting on command".to_string(),
            ThreadLifecycleStatus::Waiting {
                reason: ThreadLifecycleWaitReason::Child,
            } => "waiting on child".to_string(),
            ThreadLifecycleStatus::Waiting {
                reason: ThreadLifecycleWaitReason::EventSubscription,
            } => "waiting on event subscription".to_string(),
            ThreadLifecycleStatus::Final { .. } => child_completion_content_from_status(status),
            ThreadLifecycleStatus::NotLoaded
            | ThreadLifecycleStatus::Initializing
            | ThreadLifecycleStatus::Active { .. }
            | ThreadLifecycleStatus::SystemError { .. } => {
                child_completion_content_from_status(status)
            }
        }
    }

    pub(crate) async fn has_active_direct_child(&self) -> bool {
        Box::pin(
            self.services
                .agent_control
                .direct_agent_children_are_active(self.conversation_id),
        )
        .await
    }

    pub(crate) async fn has_wait_command(&self) -> bool {
        #[cfg(test)]
        if self
            .force_wait_command_for_tests
            .load(std::sync::atomic::Ordering::SeqCst)
        {
            return true;
        }
        self.services
            .command_service_state
            .has_running_process_for_thread(self.conversation_id)
            .await
    }

    pub(crate) fn has_active_event_subscription(&self) -> bool {
        self.services
            .active_event_subscriptions
            .active_count(self.conversation_id)
            > 0
    }

    async fn maybe_mirror_event_text_to_realtime(&self, msg: &EventMsg) {
        let Some(text) = realtime_text_for_event(msg) else {
            return;
        };
        if self.conversation.running_state().await.is_none()
            || self.conversation.active_handoff_id().await.is_none()
        {
            return;
        }
        if let Err(err) = self.conversation.handoff_out(text).await {
            debug!("failed to mirror event text to realtime conversation: {err}");
        }
    }

    async fn maybe_clear_realtime_handoff_for_event(&self, msg: &EventMsg) {
        if !matches!(msg, EventMsg::TurnComplete(_)) {
            return;
        }
        if let Err(err) = self.conversation.handoff_complete().await {
            debug!("failed to finalize realtime handoff output: {err}");
        }
        self.conversation.clear_active_handoff().await;
    }

    pub(crate) async fn send_event_raw(&self, event: Event) {
        // Persist the event into rollout storage (the store filters as needed).
        let rollout_items = vec![RolloutItem::EventMsg(event.msg.clone())];
        let restart_completion = match &event.msg {
            EventMsg::TurnAborted(aborted)
                if aborted.reason == protocol::protocol::TurnAbortReason::RuntimeRestartInterrupted =>
            {
                aborted.turn_id.clone()
            }
            _ => None,
        };
        if let Some(turn_id) = restart_completion {
            let persisted = if let Some(writer) = self.live_thread() {
                match writer.append_items(&rollout_items).await {
                    Ok(()) => writer.flush().await.map_err(|err| err.to_string()),
                    Err(err) => Err(err.to_string()),
                }
            } else {
                Err("turn completion has no persistence backend".to_string())
            };
            self.append_display_rollout_items(&rollout_items).await;
            self.runtime_restart_interruption.send_replace(Some((
                turn_id,
                persisted.map(|()| super::session::RuntimeRestartTurnCompletion::Interrupted),
            )));
        } else if let EventMsg::TurnComplete(completed) = &event.msg {
            // Retain the result of the existing terminal append. Restart preparation
            // may later flush this exact fact without appending a duplicate terminal.
            let appended = self.persist_rollout_items_checked(&rollout_items).await;
            self.runtime_restart_interruption.send_replace(Some((
                completed.turn_id.clone(),
                appended.map(|()| super::session::RuntimeRestartTurnCompletion::CompletedAwaitingFlush),
            )));
        } else {
            self.persist_rollout_items(&rollout_items).await;
        }
        tool_service_api::tool_display_observation::event_sent(
            self.conversation_id, &event.id, &event.msg,
        );
        self.services
            .rollout_thread_trace
            .record_protocol_event(&event.msg);
        self.deliver_event_raw(event).await;
    }

    pub(crate) async fn deliver_event_raw(&self, event: Event) {
        self.update_last_system_error_from_event(&event.msg).await;
        // Record the last known agent status.
        if let Some(status) = agent_status_from_event(&event.msg) {
            self.agent_status.send_replace(status);
        }
        if let Err(e) = self.tx_event.send(event).await {
            debug!("dropping event because channel is closed: {e}");
        }
    }

    async fn update_last_system_error_from_event(&self, event: &EventMsg) {
        match event {
            EventMsg::Error(error) if error.affects_turn_status() => {
                *self.last_system_error_message.lock().await = Some(error.message.clone());
            }
            EventMsg::TurnStarted(_)
            | EventMsg::ShutdownComplete
            | EventMsg::RuntimeRestartShutdownComplete => {
                *self.last_system_error_message.lock().await = None;
            }
            _ => {}
        }
    }

    pub async fn emit_turn_item_started(&self, turn_context: &TurnContext, item: &TurnItem) {
        self.send_event(
            turn_context,
            EventMsg::ItemStarted(ItemStartedEvent {
                thread_id: self.conversation_id,
                turn_id: turn_context.sub_id.clone(),
                item: item.clone(),
                started_at_ms: now_unix_timestamp_ms(),
            }),
        )
        .await;
    }

    pub async fn emit_turn_item_completed(&self, turn_context: &TurnContext, item: TurnItem) {
        record_turn_ttfm_metric(turn_context, &item).await;
        self.send_event(
            turn_context,
            EventMsg::ItemCompleted(ItemCompletedEvent {
                thread_id: self.conversation_id,
                turn_id: turn_context.sub_id.clone(),
                item,
                completed_at_ms: now_unix_timestamp_ms(),
            }),
        )
        .await;
    }

    pub(crate) async fn emit_model_item_started_display_event(
        &self,
        turn_context: &TurnContext,
        item: &ResponseItem,
    ) {
        let now = now_unix_timestamp_ms();
        let event = match started_display_event_from_model_item(
            self.conversation_id,
            turn_context.sub_id.clone(),
            item,
            now,
        ) {
            Some(event) => event,
            None => EventMsg::ResponseItemStarted(ResponseItemStartedEvent {
                thread_id: self.conversation_id,
                turn_id: turn_context.sub_id.clone(),
                item: item.clone(),
                started_at_ms: now,
            }),
        };
        self.send_event(turn_context, event).await;
    }

    /// Adds an execpolicy amendment to both the in-memory and on-disk policies so future
    /// commands can use the newly approved prefix.
    pub(crate) async fn persist_execpolicy_amendment(
        &self,
        amendment: &ExecPolicyAmendment,
    ) -> Result<(), ExecPolicyUpdateError> {
        let codex_home = self
            .state
            .lock()
            .await
            .session_configuration
            .codex_home()
            .clone();

        self.services
            .exec_policy
            .append_amendment_and_update(&codex_home, amendment)
            .await?;

        Ok(())
    }

    pub(crate) async fn turn_context_for_sub_id(&self, sub_id: &str) -> Option<Arc<TurnContext>> {
        let active = self.active_turn.lock().await;
        active
            .as_ref()
            .and_then(|turn| turn.tasks.get(sub_id))
            .map(|task| Arc::clone(&task.turn_context))
    }

    pub(crate) async fn active_turn_context_and_cancellation_token(
        &self,
    ) -> Option<(Arc<TurnContext>, CancellationToken)> {
        let active = self.active_turn.lock().await;
        let (_, task) = active.as_ref()?.tasks.first()?;
        Some((
            Arc::clone(&task.turn_context),
            task.cancellation_token.child_token(),
        ))
    }

    pub(crate) async fn record_execpolicy_amendment_message(
        &self,
        sub_id: &str,
        amendment: &ExecPolicyAmendment,
    ) {
        let Some(prefixes) = format_allow_prefixes(vec![amendment.command.clone()]) else {
            warn!("execpolicy amendment for {sub_id} had no command prefix");
            return;
        };
        let fragment = ApprovedCommandPrefixSaved::new(prefixes);
        let text = fragment.render();
        let message: ResponseItem = ContextualUserFragment::into(fragment);

        if let Some(turn_context) = self.turn_context_for_sub_id(sub_id).await {
            self.record_conversation_items(&turn_context, std::slice::from_ref(&message))
                .await;
            return;
        }

        if self
            .inject_hook_inspectable_items(vec![ResponseInputItem::Message {
                role: "developer".to_string(),
                content: vec![ContentItem::InputText { text }],
                phase: None,
            }])
            .await
            .is_err()
        {
            warn!("no active turn found to record execpolicy amendment message for {sub_id}");
        }
    }

    pub(crate) async fn persist_network_policy_amendment(
        &self,
        amendment: &NetworkPolicyAmendment,
        network_approval_context: &NetworkApprovalContext,
    ) -> anyhow::Result<()> {
        let _refresh_guard = self
            .managed_network_proxy_refresh_lock
            .acquire()
            .await
            .map_err(|_| anyhow::anyhow!("managed network proxy refresh semaphore closed"))?;
        let host = validate_network_policy_amendment_host(amendment, network_approval_context)
            .map_err(anyhow::Error::msg)?;
        let codex_home = self
            .state
            .lock()
            .await
            .session_configuration
            .codex_home()
            .clone();
        let execpolicy_amendment =
            execpolicy_network_rule_amendment(amendment, network_approval_context, &host);

        if let Some(started_network_proxy) = self.services.network_proxy.as_ref() {
            let proxy = started_network_proxy.proxy();
            match amendment.action {
                NetworkPolicyRuleAction::Allow => proxy
                    .add_allowed_domain(&host)
                    .await
                    .map_err(|err| anyhow::anyhow!("failed to update runtime allowlist: {err}"))?,
                NetworkPolicyRuleAction::Deny => proxy
                    .add_denied_domain(&host)
                    .await
                    .map_err(|err| anyhow::anyhow!("failed to update runtime denylist: {err}"))?,
            }
        }

        self.services
            .exec_policy
            .append_network_rule_and_update(
                &codex_home,
                &host,
                execpolicy_amendment.protocol,
                execpolicy_amendment.decision,
                Some(execpolicy_amendment.justification),
            )
            .await
            .map_err(|err| {
                anyhow::anyhow!("failed to persist network policy amendment to execpolicy: {err}")
            })?;

        Ok(())
    }

    pub(crate) async fn record_network_policy_amendment_message(
        &self,
        sub_id: &str,
        amendment: &NetworkPolicyAmendment,
    ) {
        let fragment = NetworkRuleSaved::new(amendment);
        let text = fragment.render();
        let message: ResponseItem = ContextualUserFragment::into(fragment);

        if let Some(turn_context) = self.turn_context_for_sub_id(sub_id).await {
            self.record_conversation_items(&turn_context, std::slice::from_ref(&message))
                .await;
            return;
        }

        if self
            .inject_hook_inspectable_items(vec![ResponseInputItem::Message {
                role: "developer".to_string(),
                content: vec![ContentItem::InputText { text }],
                phase: None,
            }])
            .await
            .is_err()
        {
            warn!("no active turn found to record network policy amendment message for {sub_id}");
        }
    }

    /// Emit an exec approval request event and await the user's decision.
    ///
    /// The request is keyed by `call_id` + `approval_id` so matching responses
    /// are delivered to the correct in-flight turn. If the pending approval is
    /// cleared before a response arrives, treat it as an abort so interrupted
    /// turns do not continue on a synthetic denial.
    ///
    /// Note that if `available_decisions` is `None`, then the other fields will
    /// be used to derive the available decisions via
    /// [ExecApprovalRequestEvent::default_available_decisions].
    #[allow(clippy::too_many_arguments)]
    #[expect(
        clippy::await_holding_invalid_type,
        reason = "active turn checks and turn state updates must remain atomic"
    )]
    pub async fn request_command_approval(
        &self,
        turn_context: &TurnContext,
        call_id: String,
        display_item_id: String,
        approval_id: Option<String>,
        command: Vec<String>,
        cwd: AbsolutePathBuf,
        reason: Option<String>,
        network_approval_context: Option<NetworkApprovalContext>,
        proposed_execpolicy_amendment: Option<ExecPolicyAmendment>,
        additional_permissions: Option<AdditionalPermissionProfile>,
        available_decisions: Option<Vec<ReviewDecision>>,
    ) -> ReviewDecision {
        //  command-level approvals use `call_id`.
        // `approval_id` is only present for subcommand callbacks (execve intercept)
        let effective_approval_id = approval_id.clone().unwrap_or_else(|| call_id.clone());
        // Add the tx_approve callback to the map before sending the request.
        let (tx_approve, rx_approve) = oneshot::channel();
        let prev_entry = {
            let mut active = self.active_turn.lock().await;
            match active.as_mut() {
                Some(at) if at.tasks.contains_key(&turn_context.sub_id) => {
                    let mut ts = at.turn_state.lock().await;
                    ts.insert_pending_approval(
                        &turn_context.sub_id,
                        effective_approval_id.clone(),
                        tx_approve,
                    )
                }
                None | Some(_) => return ReviewDecision::Abort,
            }
        };
        if prev_entry.is_some() {
            warn!("Overwriting existing pending approval for call_id: {effective_approval_id}");
        }

        let parsed_cmd = parse_command(&command);
        let proposed_network_policy_amendments = network_approval_context.as_ref().map(|context| {
            vec![
                NetworkPolicyAmendment {
                    host: context.host.clone(),
                    action: NetworkPolicyRuleAction::Allow,
                },
                NetworkPolicyAmendment {
                    host: context.host.clone(),
                    action: NetworkPolicyRuleAction::Deny,
                },
            ]
        });
        let available_decisions = available_decisions.unwrap_or_else(|| {
            ExecApprovalRequestEvent::default_available_decisions(
                network_approval_context.as_ref(),
                proposed_execpolicy_amendment.as_ref(),
                proposed_network_policy_amendments.as_deref(),
                additional_permissions.as_ref(),
            )
        });
        let event = EventMsg::ExecApprovalRequest(ExecApprovalRequestEvent {
            call_id,
            display_item_id,
            approval_id,
            turn_id: turn_context.sub_id.clone(),
            started_at_ms: now_unix_timestamp_ms(),
            command,
            cwd,
            reason,
            network_approval_context,
            proposed_execpolicy_amendment,
            proposed_network_policy_amendments,
            additional_permissions,
            available_decisions: Some(available_decisions),
            parsed_cmd,
        });
        self.send_event(turn_context, event).await;
        rx_approve.await.unwrap_or(ReviewDecision::Abort)
    }

    #[expect(
        clippy::await_holding_invalid_type,
        reason = "active turn checks and turn state updates must remain atomic"
    )]
    pub async fn request_patch_approval(
        &self,
        turn_context: &TurnContext,
        call_id: String,
        display_item_id: String,
        changes: HashMap<PathBuf, FileChange>,
        reason: Option<String>,
        grant_root: Option<PathBuf>,
    ) -> oneshot::Receiver<ReviewDecision> {
        // Add the tx_approve callback to the map before sending the request.
        let (tx_approve, rx_approve) = oneshot::channel();
        let approval_id = call_id.clone();
        let prev_entry = {
            let mut active = self.active_turn.lock().await;
            match active.as_mut() {
                Some(at) if at.tasks.contains_key(&turn_context.sub_id) => {
                    let mut ts = at.turn_state.lock().await;
                    ts.insert_pending_approval(
                        &turn_context.sub_id,
                        approval_id.clone(),
                        tx_approve,
                    )
                }
                None | Some(_) => return rx_approve,
            }
        };
        if prev_entry.is_some() {
            warn!("Overwriting existing pending approval for call_id: {approval_id}");
        }

        let event = EventMsg::ApplyPatchApprovalRequest(ApplyPatchApprovalRequestEvent {
            call_id,
            display_item_id,
            turn_id: turn_context.sub_id.clone(),
            started_at_ms: now_unix_timestamp_ms(),
            changes,
            reason,
            grant_root,
        });
        self.send_event(turn_context, event).await;
        rx_approve
    }

    pub async fn request_permissions(
        self: &Arc<Self>,
        turn_context: &Arc<TurnContext>,
        call_id: String,
        args: RequestPermissionsArgs,
        cancellation_token: CancellationToken,
    ) -> Option<RequestPermissionsResponse> {
        self.request_permissions_for_cwd(
            turn_context,
            call_id,
            args,
            #[allow(deprecated)]
            turn_context.cwd.clone(),
            cancellation_token,
        )
        .await
    }

    #[expect(
        clippy::await_holding_invalid_type,
        reason = "active turn checks and turn state updates must remain atomic"
    )]
    pub(crate) async fn request_permissions_for_cwd(
        self: &Arc<Self>,
        turn_context: &Arc<TurnContext>,
        call_id: String,
        args: RequestPermissionsArgs,
        cwd: AbsolutePathBuf,
        cancellation_token: CancellationToken,
    ) -> Option<RequestPermissionsResponse> {
        if !crate::session_capability::approval_origin_active(turn_context.as_ref()).await {
            return Some(RequestPermissionsResponse {
                permissions: RequestPermissionProfile::default(),
                scope: PermissionGrantScope::Turn,
                strict_auto_review: false,
            });
        }
        match turn_context.as_ref().approval_policy.value() {
            AskForApproval::Never => {
                return Some(RequestPermissionsResponse {
                    permissions: RequestPermissionProfile::default(),
                    scope: PermissionGrantScope::Turn,
                    strict_auto_review: false,
                });
            }
            AskForApproval::Granular(granular_config)
                if !granular_config.allows_request_permissions() =>
            {
                return Some(RequestPermissionsResponse {
                    permissions: RequestPermissionProfile::default(),
                    scope: PermissionGrantScope::Turn,
                    strict_auto_review: false,
                });
            }
            AskForApproval::OnFailure
            | AskForApproval::OnRequest
            | AskForApproval::UnlessTrusted
            | AskForApproval::Granular(_) => {}
        }

        let requested_permissions = args.permissions;

        if routes_approval_to_guardian(
            &turn_context.approval_policy.value(),
            turn_context.config.approvals_reviewer,
        ) {
            let originating_turn_state = {
                let active = self.active_turn.lock().await;
                active.as_ref().filter(|active| active.tasks.contains_key(&turn_context.sub_id))
                    .map(|active| Arc::clone(&active.turn_state))
            };
            let request = guardian::GuardianApprovalRequest::RequestPermissions {
                id: call_id,
                turn_id: turn_context.sub_id.clone(),
                reason: args.reason,
                permissions: requested_permissions.clone(),
            };
            let decision = self
                .services
                .approval_service
                .review_guardian_request(GuardianReviewDispatch {
                    session: Arc::clone(self)
                        as Arc<dyn approval_service_api::ApprovalSessionCapability>,
                    turn: Arc::clone(turn_context)
                        as Arc<dyn thread_service_api::ThreadRuntimeCapability>,
                    review_id: uuid::Uuid::new_v4().to_string(),
                    request,
                    retry_reason: None,
                    approval_request_source:
                        analytics_api::GuardianApprovalRequestSource::MainTurn,
                    cancellation_token: Some(cancellation_token.clone()),
                })
                .await
                .decision;
            let response = match decision {
                ReviewDecision::Approved | ReviewDecision::ApprovedExecpolicyAmendment { .. } => {
                    RequestPermissionsResponse {
                        permissions: requested_permissions.clone(),
                        scope: PermissionGrantScope::Turn,
                        strict_auto_review: false,
                    }
                }
                ReviewDecision::ApprovedForSession => RequestPermissionsResponse {
                    permissions: requested_permissions.clone(),
                    scope: PermissionGrantScope::Session,
                    strict_auto_review: false,
                },
                ReviewDecision::NetworkPolicyAmendment {
                    network_policy_amendment,
                } => match network_policy_amendment.action {
                    NetworkPolicyRuleAction::Allow => RequestPermissionsResponse {
                        permissions: requested_permissions.clone(),
                        scope: PermissionGrantScope::Turn,
                        strict_auto_review: false,
                    },
                    NetworkPolicyRuleAction::Deny => RequestPermissionsResponse {
                        permissions: RequestPermissionProfile::default(),
                        scope: PermissionGrantScope::Turn,
                        strict_auto_review: false,
                    },
                },
                ReviewDecision::Abort | ReviewDecision::Denied | ReviewDecision::TimedOut => {
                    RequestPermissionsResponse {
                        permissions: RequestPermissionProfile::default(),
                        scope: PermissionGrantScope::Turn,
                        strict_auto_review: false,
                    }
                }
            };
            let response = normalize_request_permissions_response(
                requested_permissions,
                response,
                cwd.as_path(),
            );
            self.record_granted_request_permissions_for_turn(
                &response,
                originating_turn_state.as_ref(),
            )
            .await;
            return Some(response);
        }

        let (tx_response, rx_response) = oneshot::channel();
        let prev_entry = {
            let mut active = self.active_turn.lock().await;
            match active.as_mut() {
                Some(at) if at.tasks.contains_key(&turn_context.sub_id) => {
                    let mut ts = at.turn_state.lock().await;
                    ts.insert_pending_request_permissions(
                        call_id.clone(),
                        PendingRequestPermissions {
                            tx_response,
                            requested_permissions: requested_permissions.clone(),
                            cwd: cwd.clone(),
                        },
                    )
                }
                None | Some(_) => return None,
            }
        };
        if prev_entry.is_some() {
            warn!("Overwriting existing pending request_permissions for call_id: {call_id}");
        }

        let event = EventMsg::RequestPermissions(RequestPermissionsEvent {
            call_id: call_id.clone(),
            turn_id: turn_context.sub_id.clone(),
            started_at_ms: now_unix_timestamp_ms(),
            reason: args.reason,
            permissions: requested_permissions,
            cwd: Some(cwd),
        });
        self.send_event(turn_context.as_ref(), event).await;
        tokio::select! {
            biased;
            _ = cancellation_token.cancelled() => {
                let mut active = self.active_turn.lock().await;
                if let Some(at) = active.as_mut() {
                    let mut ts = at.turn_state.lock().await;
                    let _ = ts.remove_pending_request_permissions(&call_id);
                }
                None
            }
            response = rx_response => response.ok(),
        }
    }

    #[expect(
        clippy::await_holding_invalid_type,
        reason = "active turn checks and turn state updates must remain atomic"
    )]
    pub async fn request_user_input(
        &self,
        turn_context: &TurnContext,
        call_id: String,
        args: RequestUserInputArgs,
    ) -> Option<RequestUserInputResponse> {
        let sub_id = turn_context.sub_id.clone();
        let (tx_response, rx_response) = oneshot::channel();
        let event_id = sub_id.clone();
        let prev_entry = {
            let mut active = self.active_turn.lock().await;
            match active.as_mut() {
                Some(at) if at.tasks.contains_key(&turn_context.sub_id) => {
                    let mut ts = at.turn_state.lock().await;
                    ts.insert_pending_user_input(sub_id, tx_response)
                }
                None | Some(_) => return None,
            }
        };
        if prev_entry.is_some() {
            warn!("Overwriting existing pending user input for sub_id: {event_id}");
        }

        let event = EventMsg::RequestUserInput(RequestUserInputEvent {
            call_id,
            turn_id: turn_context.sub_id.clone(),
            questions: args.questions,
        });
        turn_context
            .turn_metadata_state
            .mark_user_input_requested_during_turn();
        self.send_event(turn_context, event).await;
        rx_response.await.ok()
    }

    #[expect(
        clippy::await_holding_invalid_type,
        reason = "active turn checks and turn state updates must remain atomic"
    )]
    pub async fn notify_user_input_response(
        &self,
        sub_id: &str,
        response: RequestUserInputResponse,
    ) {
        let entry = {
            let mut active = self.active_turn.lock().await;
            match active.as_mut() {
                Some(at) => {
                    let mut ts = at.turn_state.lock().await;
                    ts.remove_pending_user_input(sub_id)
                }
                None => None,
            }
        };
        match entry {
            Some(tx_response) => {
                tx_response.send(response).ok();
            }
            None => {
                warn!("No pending user input found for sub_id: {sub_id}");
            }
        }
    }

    #[expect(
        clippy::await_holding_invalid_type,
        reason = "active turn checks and turn state updates must remain atomic"
    )]
    pub async fn notify_request_permissions_response(
        &self,
        call_id: &str,
        response: RequestPermissionsResponse,
    ) {
        let (entry, originating_turn_state) = {
            let mut active = self.active_turn.lock().await;
            match active.as_mut() {
                Some(at) => {
                    let mut ts = at.turn_state.lock().await;
                    let entry = ts.remove_pending_request_permissions(call_id);
                    let originating_turn_state = entry.as_ref().map(|_| Arc::clone(&at.turn_state));
                    (entry, originating_turn_state)
                }
                None => (None, None),
            }
        };
        match entry {
            Some(entry) => {
                let response = normalize_request_permissions_response(
                    entry.requested_permissions,
                    response,
                    entry.cwd.as_path(),
                );
                self.record_granted_request_permissions_for_turn(
                    &response,
                    originating_turn_state.as_ref(),
                )
                .await;
                entry.tx_response.send(response).ok();
            }
            None => {
                warn!("No pending request_permissions found for call_id: {call_id}");
            }
        }
    }

    pub(crate) async fn record_granted_request_permissions_for_turn(
        &self,
        response: &RequestPermissionsResponse,
        originating_turn_state: Option<&Arc<Mutex<crate::state::TurnState>>>,
    ) {
        if response.permissions.is_empty() {
            return;
        }
        match response.scope {
            PermissionGrantScope::Turn => {
                if let Some(turn_state) = originating_turn_state {
                    let mut ts = turn_state.lock().await;
                    let permissions: AdditionalPermissionProfile =
                        response.permissions.clone().into();
                    ts.record_granted_permissions(permissions);
                    if response.strict_auto_review {
                        ts.enable_strict_auto_review();
                    }
                }
            }
            PermissionGrantScope::Session => {
                let mut state = self.state.lock().await;
                state.record_granted_permissions(response.permissions.clone().into());
            }
        }
    }

    #[cfg(test)]
    #[expect(
        clippy::await_holding_invalid_type,
        reason = "active turn reads must stay consistent with the matching turn state"
    )]
    pub(crate) async fn granted_turn_permissions(&self) -> Option<AdditionalPermissionProfile> {
        let active = self.active_turn.lock().await;
        let active = active.as_ref()?;
        let ts = active.turn_state.lock().await;
        ts.granted_permissions()
    }

    #[expect(
        clippy::await_holding_invalid_type,
        reason = "active turn reads must stay consistent with the matching turn state"
    )]
    pub(crate) async fn strict_auto_review_enabled_for_turn(&self) -> bool {
        let active = self.active_turn.lock().await;
        let Some(active) = active.as_ref() else {
            return false;
        };
        let ts = active.turn_state.lock().await;
        ts.strict_auto_review_enabled()
    }

    pub(crate) async fn granted_session_permissions(&self) -> Option<AdditionalPermissionProfile> {
        let state = self.state.lock().await;
        state.granted_permissions()
    }

    #[expect(
        clippy::await_holding_invalid_type,
        reason = "active turn checks and turn state updates must remain atomic"
    )]
    pub async fn notify_dynamic_tool_response(&self, call_id: &str, response: DynamicToolResponse) {
        let entry = {
            let mut active = self.active_turn.lock().await;
            match active.as_mut() {
                Some(at) => {
                    let mut ts = at.turn_state.lock().await;
                    ts.remove_pending_dynamic_tool(call_id)
                }
                None => None,
            }
        };
        match entry {
            Some(tx_response) => {
                tx_response.send(response).ok();
            }
            None => {
                warn!("No pending dynamic tool call found for call_id: {call_id}");
            }
        }
    }

    #[expect(
        clippy::await_holding_invalid_type,
        reason = "active turn checks and dynamic tool response registration must remain atomic"
    )]
    pub(crate) async fn register_pending_dynamic_tool_response(
        &self,
        owner_id: &str,
        call_id: String,
        tx_response: oneshot::Sender<DynamicToolResponse>,
    ) -> bool {
        let prev_entry = {
            let mut active = self.active_turn.lock().await;
            match active.as_mut() {
                Some(at) if at.tasks.contains_key(owner_id) => {
                    let mut ts = at.turn_state.lock().await;
                    ts.insert_pending_dynamic_tool(call_id, tx_response)
                }
                None | Some(_) => return true,
            }
        };
        prev_entry.is_some()
    }

    #[expect(
        clippy::await_holding_invalid_type,
        reason = "active turn checks and turn state updates must remain atomic"
    )]
    pub async fn notify_approval(
        &self,
        approval_id: &str,
        turn_id: Option<&str>,
        decision: ReviewDecision,
    ) {
        let entry = {
            let mut active = self.active_turn.lock().await;
            match active.as_mut() {
                Some(at) if turn_id.is_none_or(|turn_id| at.tasks.contains_key(turn_id)) => {
                    let mut ts = at.turn_state.lock().await;
                    ts.resolve_pending_approval(approval_id, turn_id, decision.clone())
                }
                None => None,
                Some(_) => None,
            }
        };
        match entry {
            Some(tx_approve) => {
                tx_approve.send(decision).ok();
            }
            None => {
                warn!("No pending approval found for call_id: {approval_id}");
            }
        }
    }

    /// Records input items: always append to conversation history and
    /// persist these response items to rollout.
    pub(crate) async fn record_conversation_items(
        &self,
        turn_context: &TurnContext,
        items: &[ResponseItem],
    ) {
        self.record_into_history(items, turn_context).await;
        self.persist_rollout_response_items(items).await;
        self.send_thread_context_usage_event(turn_context).await;
    }

    /// Goal inputs remain contextual model messages. Only their display fact is
    /// an ordinary user message, and it is allocated once per recorded input.
    pub(crate) async fn record_goal_context(
        &self,
        turn_context: &TurnContext,
        response_item: ResponseItem,
    ) {
        let display = match &response_item {
            ResponseItem::Message { role, content, .. } if role == "user" => {
                match content.as_slice() {
                    [ContentItem::InputText { text }] => {
                        Some(TurnItem::UserMessage(UserMessageItem::new(&[
                            UserInput::Text {
                                text: text.clone(),
                                text_elements: Vec::new(),
                            },
                        ])))
                    }
                    _ => None,
                }
            }
            _ => None,
        };
        // Keep the original non-strict input recording semantics, including
        // retaining model input and volatile presentation on append failure.
        self.record_into_history(std::slice::from_ref(&response_item), turn_context).await;
        let mut rollout_items = vec![RolloutItem::ResponseItem(response_item)];
        let display_event = display.map(|item| EventMsg::ItemCompleted(ItemCompletedEvent {
            thread_id: self.conversation_id,
            turn_id: turn_context.sub_id.clone(),
            item,
            completed_at_ms: now_unix_timestamp_ms(),
        }));
        if let Some(event) = &display_event {
            rollout_items.push(RolloutItem::EventMsg(event.clone()));
        }
        self.persist_rollout_items(&rollout_items).await;
        self.send_thread_context_usage_event(turn_context).await;
        if let Some(event) = display_event {
            self.services.rollout_thread_trace.record_codex_turn_event(&turn_context.sub_id, &event);
            self.services.rollout_thread_trace.record_tool_call_event(turn_context.sub_id.clone(), &event);
            self.services.rollout_thread_trace.record_protocol_event(&event);
            self.deliver_event_raw(Event { id: turn_context.sub_id.clone(), msg: event }).await;
        }
    }

    /// Records a model checkpoint only after the corresponding rollout items have crossed the
    /// durability barrier. Callers use this before dispatching side-effecting tools and before
    /// treating tool outputs as recovery proof.
    pub(crate) async fn record_conversation_items_durable(
        &self,
        turn_context: &TurnContext,
        items: &[ResponseItem],
        require_persistence: bool,
    ) -> ProtocolResult<()> {
        self.record_conversation_items_with_display_durable(turn_context, items, require_persistence, None).await
    }

    async fn record_conversation_items_with_display_durable(
        &self,
        turn_context: &TurnContext,
        items: &[ResponseItem],
        require_persistence: bool,
        display_event: Option<EventMsg>,
    ) -> ProtocolResult<()> {
        let mut rollout_items = items
            .iter()
            .cloned()
            .map(RolloutItem::ResponseItem)
            .collect::<Vec<_>>();
        if let Some(event) = &display_event {
            rollout_items.push(RolloutItem::EventMsg(event.clone()));
        }
        if let Some(live_thread) = self.live_thread() {
            live_thread
                .append_items(&rollout_items)
                .await
                .map_err(|err| {
                    ProtocolErr::DurableCheckpointFailed(format!(
                        "failed to append model checkpoint: {err}"
                    ))
                })?;
            live_thread.flush().await.map_err(|err| {
                ProtocolErr::DurableCheckpointFailed(format!(
                    "failed to flush model checkpoint: {err}"
                ))
            })?;
        } else if require_persistence {
            return Err(ProtocolErr::DurableCheckpointFailed(
                "session has no persistence backend".to_string(),
            ));
        }
        self.append_display_rollout_items_owned(rollout_items).await;
        self.record_into_history(items, turn_context).await;
        self.send_thread_context_usage_event(turn_context).await;
        if let Some(msg) = display_event {
            self.services.rollout_thread_trace.record_codex_turn_event(&turn_context.sub_id, &msg);
            self.services.rollout_thread_trace.record_tool_call_event(turn_context.sub_id.clone(), &msg);
            self.services.rollout_thread_trace.record_protocol_event(&msg);
            self.deliver_event_raw(Event { id: turn_context.sub_id.clone(), msg }).await;
        }
        Ok(())
    }

    /// Retracts provisional display items only after the typed retraction has crossed the
    /// durability barrier. This keeps live state and cold replay aligned before recovery or a
    /// tool failure path continues.
    pub(crate) async fn retract_items_durable(
        &self,
        turn_context: &TurnContext,
        item_ids: Vec<String>,
        require_persistence: bool,
    ) -> ProtocolResult<()> {
        if item_ids.is_empty() {
            return Ok(());
        }
        let msg = EventMsg::ItemRetracted(protocol::protocol::ItemRetractedEvent {
            thread_id: self.conversation_id,
            turn_id: turn_context.sub_id.clone(),
            item_ids,
        });
        let rollout_items = [RolloutItem::EventMsg(msg.clone())];
        if let Some(live_thread) = self.live_thread() {
            live_thread
                .append_items(&rollout_items)
                .await
                .map_err(|err| {
                    ProtocolErr::DurableCheckpointFailed(format!(
                        "failed to append item retraction: {err}"
                    ))
                })?;
            live_thread.flush().await.map_err(|err| {
                ProtocolErr::DurableCheckpointFailed(format!("failed to flush item retraction: {err}"))
            })?;
        } else if require_persistence {
            return Err(ProtocolErr::DurableCheckpointFailed(
                "session has no persistence backend for item retraction".to_string(),
            ));
        }

        self.append_display_rollout_items(&rollout_items).await;
        self.services
            .rollout_thread_trace
            .record_codex_turn_event(&turn_context.sub_id, &msg);
        self.services
            .rollout_thread_trace
            .record_tool_call_event(turn_context.sub_id.clone(), &msg);
        self.services
            .rollout_thread_trace
            .record_protocol_event(&msg);
        self.deliver_event_raw(Event {
            id: turn_context.sub_id.clone(),
            msg,
        })
        .await;
        Ok(())
    }

    pub(crate) async fn record_model_items_and_emit_display_events(
        &self,
        turn_context: &TurnContext,
        items: &[ResponseItem],
    ) {
        let items: Vec<ResponseItem> = items
            .iter()
            .cloned()
            .map(|mut item| {
                if !is_structured_display_response_item(&item) {
                    return item;
                }

                let id = match &mut item {
                    ResponseItem::CommandWait { id, .. }
                    | ResponseItem::CommandWriteStdin { id, .. }
                    | ResponseItem::CodeModeCellNotification { id, .. }
                    | ResponseItem::CommandExecutionNotification { id, .. }
                    | ResponseItem::WorkflowRunProgress { id, .. }
                    | ResponseItem::EventCommandEvent { id, .. }
                    | ResponseItem::EventDrivenTool { id, .. }
                    | ResponseItem::ThreadGoalUpdate { id, .. }
                    | ResponseItem::InterAgentCommunication { id, .. } => id,
                    _ => return item,
                };
                if id.is_none() {
                    *id = Some(format!("response-item-{}", Uuid::new_v4()));
                }
                item
            })
            .collect();
        let conversation_items = items
            .iter()
            .filter(|item| !is_display_only_response_item(item))
            .cloned()
            .collect::<Vec<_>>();
        if !conversation_items.is_empty() {
            self.record_conversation_items(turn_context, &conversation_items)
                .await;
        }
        self.emit_model_observed_display_events(turn_context, &items)
            .await;
        self.emit_completed_model_item_display_events(turn_context, &items)
            .await;
    }

    /// Append ResponseItems to the in-memory conversation history only.
    ///
    /// Item preparation (filtering and truncation) runs outside the session
    /// state lock so the critical section only extends the history. Prepared
    /// items depend only on the input slice and the turn's truncation policy,
    /// never on current history contents, so a concurrent rewrite (compaction
    /// or rollback) can only reorder relative to this append; it can never
    /// change which items are appended or their order.
    ///
    /// The split does widen that race window: a rewrite landing between
    /// preparation and the append keeps these items on the rewritten history,
    /// where the previous in-lock form would have discarded them with the old
    /// history. Both remain valid orderings of two concurrent events.
    pub(crate) async fn record_into_history(
        &self,
        items: &[ResponseItem],
        turn_context: &TurnContext,
    ) {
        let prepared = ContextManager::prepare_items(items.iter(), turn_context.truncation_policy);
        let mut state = self.state.lock().await;
        state.record_prepared(prepared);
    }

    pub(crate) async fn maybe_warn_on_server_model_mismatch(
        self: &Arc<Self>,
        turn_context: &Arc<TurnContext>,
        server_model: String,
    ) -> bool {
        let requested_model = turn_context.model_info.slug.clone();
        let server_model_normalized = server_model.to_ascii_lowercase();
        let requested_model_normalized = requested_model.to_ascii_lowercase();
        if server_model_normalized == requested_model_normalized {
            info!("server reported model {server_model} (matches requested model)");
            return false;
        }

        warn!("server reported model {server_model} while requested model was {requested_model}");

        let warning_message = format!(
            "Your account was flagged for potentially high-risk cyber activity and this request was routed to gpt-5.2 as a fallback. To regain access to gpt-5.3-codex, apply for trusted access: {CYBER_VERIFY_URL} or learn more: {CYBER_SAFETY_URL}"
        );

        self.send_event(
            turn_context,
            EventMsg::ModelReroute(ModelRerouteEvent {
                from_model: requested_model.clone(),
                to_model: server_model.clone(),
                reason: ModelRerouteReason::HighRiskCyberActivity,
            }),
        )
        .await;

        self.send_event(
            turn_context,
            EventMsg::Warning(WarningEvent {
                message: warning_message.clone(),
            }),
        )
        .await;
        true
    }

    pub(crate) async fn emit_model_verification(
        self: &Arc<Self>,
        turn_context: &Arc<TurnContext>,
        verifications: Vec<ModelVerification>,
    ) {
        self.send_event(
            turn_context,
            EventMsg::ModelVerification(ModelVerificationEvent { verifications }),
        )
        .await;
    }

    #[cfg(test)]
    pub(crate) async fn replace_compacted_history(
        &self,
        items: Vec<ResponseItem>,
        post_compact_response_items: Vec<ResponseItem>,
        reference_context_item: Option<TurnContextItem>,
        compacted_item: CompactedItem,
        user_instructions: Option<String>,
    ) -> ProtocolResult<()> {
        let boundary = if let Some(boundary) = self
            .canonical_tools_display_fact()
            .await
            .or(self.compaction_display_fact().await)
        {
            boundary.item
        } else {
            let item = injected_context_item_from_response_items(&post_compact_response_items)
                .unwrap_or_else(|| {
                    TurnItem::InjectedContext(InjectedContextItem {
                        id: uuid::Uuid::new_v4().to_string(),
                        kind: Some(InjectedContextKind::CompactionBoundary),
                        injection_reason: Some("compaction".to_string()),
                        title: "Compaction Boundary".to_string(),
                        preview: String::new(),
                        sections: Vec::new(),
                    })
                });
            RolloutItem::EventMsg(EventMsg::ItemCompleted(ItemCompletedEvent {
                thread_id: self.conversation_id,
                turn_id: "legacy-compaction".to_string(),
                item,
                completed_at_ms: now_unix_timestamp_ms(),
            }))
        };
        self.replace_compacted_history_with_context_fact(
            items,
            post_compact_response_items,
            reference_context_item,
            compacted_item,
            boundary,
            user_instructions,
        )
        .await
    }

    #[expect(clippy::await_holding_invalid_type, reason = "the cache-write, settings-update, and state locks are held in fixed order so the compacted-history replacement is atomic against concurrent compaction")]
    pub(crate) async fn replace_compacted_history_with_context_fact(
        &self,
        items: Vec<ResponseItem>,
        post_compact_response_items: Vec<ResponseItem>,
        reference_context_item: Option<TurnContextItem>,
        compacted_item: CompactedItem,
        context_fact: RolloutItem,
        user_instructions: Option<String>,
    ) -> ProtocolResult<()> {
        let compact_window_start = items.len();
        let _cache_write = self.cache_usage_write.lock().await;
        let cache_reset = match &context_fact {
            RolloutItem::EventMsg(EventMsg::ItemCompleted(event)) => {
                let state = self.cache_usage
                    .lock()
                    .unwrap_or_else(std::sync::PoisonError::into_inner);
                let epoch_id = event.item.id();
                (state.snapshot().epoch_id != epoch_id).then(|| {
                    crate::cache_usage::CacheUsageState::reset_candidate(epoch_id, &event.turn_id)
                })
            }
            _ => None,
        };
        let mut checkpoint_items = vec![RolloutItem::Compacted(compacted_item)];
        checkpoint_items.extend(
            post_compact_response_items
                .into_iter()
                .map(RolloutItem::ResponseItem),
        );
        if let Some(turn_context_item) = reference_context_item.clone() {
            checkpoint_items.push(RolloutItem::TurnContext(turn_context_item));
        }
        checkpoint_items.push(context_fact);
        if let Some(reset) = cache_reset.as_ref() {
            checkpoint_items.push(RolloutItem::EventMsg(EventMsg::TokenCount(TokenCountEvent {
                info: None,
                rate_limits: None,
                cache_usage: Some(reset.checkpoint()),
            })));
        }
        if let Some(live_thread) = self.live_thread() {
            live_thread
                .append_items(&checkpoint_items)
                .await
                .map_err(|err| {
                    ProtocolErr::Fatal(format!("failed to persist compact checkpoint: {err}"))
                })?;
            live_thread.flush().await.map_err(|err| {
                ProtocolErr::Fatal(format!("failed to flush compact checkpoint: {err}"))
            })?;
        }
        if let Some(mut reset) = cache_reset {
            if self.live_thread().is_some() {
                reset.installed_reset();
            } else {
                reset.mark_unknown();
            }
            *self.cache_usage
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner) = reset;
        }
        self.append_compact_checkpoint_display_items(&checkpoint_items)
            .await;

        // This path mutates `session_configuration` outside turn start, so it
        // must join the same settings commit protocol: holding
        // `settings_update_lock` keeps it from publishing a commit revision on
        // behalf of an in-flight settings mutation whose side effects (hooks,
        // proxy, MCP) are not finished yet.
        let _settings_update_guard = self.settings_update_lock.lock().await;
        let mut state = self.state.lock().await;
        state.session_configuration.user_instructions = UserInstructionsAssembly::restored(
            user_instructions,
            reference_context_item
                .as_ref()
                .and_then(|item| item.init_context_snapshot.as_ref())
                .map(|snapshot| snapshot.contextual_user_sections.clone()),
        );
        // `user_instructions` feeds the per-turn context, so a turn built
        // concurrently must not publish stale instructions. Under the lock this
        // path has no unlocked side effects, so assignment and commit advance
        // together; leaving the commit behind would force every later turn
        // build onto the locked fallback.
        state.bump_settings_revision();
        state.bump_settings_commit_revision();
        state.replace_history_with_compact_window_start(
            items,
            reference_context_item,
            Some(compact_window_start),
        );
        drop(state);
        self.services.model_client_api.advance_window_generation();
        if let Some(RolloutItem::EventMsg(EventMsg::TokenCount(event))) = checkpoint_items.last() {
            let turn_id = event.cache_usage.as_ref().and_then(|checkpoint| checkpoint.turn_id.clone());
            if let Some(turn_id) = turn_id {
                let mut event = event.clone();
                if let Some(checkpoint) = event.cache_usage.as_mut() {
                    checkpoint.snapshot = self.cache_usage
                        .lock()
                        .unwrap_or_else(std::sync::PoisonError::into_inner)
                        .snapshot();
                }
                self.deliver_event_raw(Event {
                    id: turn_id,
                    msg: EventMsg::TokenCount(event),
                }).await;
            }
        }
        Ok(())
    }

    #[cfg(test)]
    pub(crate) async fn emit_compaction_tools_if_missing(
        &self,
        turn_context: &TurnContext,
        tool_specs: &[tool_service_api::ToolSpec],
    ) {
        if self.canonical_tools_display_fact().await.is_some() {
            return;
        }
        match compaction_tools_display_item(tool_specs) {
            Ok(item) => self.emit_turn_item_completed(turn_context, item).await,
            Err(err) => warn!("failed to serialize Compact-time tool snapshot: {err}"),
        }
    }

    #[cfg(test)]
    async fn compaction_display_fact(&self) -> Option<DisplayFact> {
        if let Some(item) =
            compaction_display_fact(&self.display_rollout_items.lock().await.to_vec())
        {
            return Some(DisplayFact { item });
        }

        let live_thread = self.live_thread()?;
        let rollout_path = match live_thread.local_rollout_path().await {
            Ok(Some(path)) => path,
            Ok(None) => return None,
            Err(err) => {
                warn!("failed to locate rollout lineage for Compact-time Tools recovery: {err}");
                return None;
            }
        };
        let segment_paths = match rollout::segment_paths_for_rollout(&rollout_path) {
            Ok(paths) => paths,
            Err(err) => {
                warn!("failed to read rollout lineage for Compact-time Tools recovery: {err}");
                return None;
            }
        };
        for segment_path in segment_paths.into_iter().rev() {
            let items = match rollout::RolloutRecorder::load_rollout_items(&segment_path).await {
                Ok((items, _, _)) => items,
                Err(err) => {
                    warn!(
                        "failed to read rollout segment {} for Compact-time Tools recovery: {err}",
                        segment_path.display()
                    );
                    continue;
                }
            };
            if let Some(item) = compaction_display_fact(&items) {
                return Some(DisplayFact { item });
            }
        }
        None
    }

    #[cfg(test)]
    async fn canonical_tools_display_fact(&self) -> Option<DisplayFact> {
        if let Some(item) =
            canonical_tools_display_fact(&self.display_rollout_items.lock().await.to_vec())
        {
            return Some(DisplayFact { item });
        }

        let live_thread = self.live_thread()?;
        let rollout_path = match live_thread.local_rollout_path().await {
            Ok(Some(path)) => path,
            Ok(None) => return None,
            Err(err) => {
                warn!("failed to locate rollout lineage for canonical Tools recovery: {err}");
                return None;
            }
        };
        let segment_paths = match rollout::segment_paths_for_rollout(&rollout_path) {
            Ok(paths) => paths,
            Err(err) => {
                warn!("failed to read rollout lineage for canonical Tools recovery: {err}");
                return None;
            }
        };
        for segment_path in segment_paths.into_iter().rev() {
            let items = match rollout::RolloutRecorder::load_rollout_items(&segment_path).await {
                Ok((items, _, _)) => items,
                Err(err) => {
                    warn!(
                        "failed to read rollout segment {} for canonical Tools recovery: {err}",
                        segment_path.display()
                    );
                    continue;
                }
            };
            if let Some(item) = canonical_tools_display_fact(&items) {
                return Some(DisplayFact { item });
            }
        }
        None
    }

    async fn prepared_display_fact(&self, expected_id: &str) -> ProtocolResult<Option<DisplayFact>> {
        let live_candidate = {
            let live_items = self.display_rollout_items.lock().await;
            prepared_display_fact(live_items.stored_items(), expected_id)
        };
        let Some(live_thread) = self.live_thread() else {
            return Ok(live_candidate.map(|item| DisplayFact { item }));
        };
        let rollout_path = match live_thread.local_rollout_path().await {
            Ok(Some(path)) => path,
            Ok(None) => {
                return Ok(live_candidate.map(|item| DisplayFact { item }));
            }
            Err(err) => {
                return Err(ProtocolErr::DurableCheckpointFailed(format!(
                    "failed to locate complete rollout lineage for prepared-context recovery: {err}"
                )));
            }
        };
        let segment_paths = rollout::segment_paths_for_rollout(&rollout_path).map_err(|err| {
            ProtocolErr::DurableCheckpointFailed(format!(
                "failed to enumerate complete rollout lineage for prepared-context recovery: {err}"
            ))
        })?;
        let mut durable_candidate = None;
        for segment_path in segment_paths {
            let candidate =
                load_prepared_recovery_segment(&segment_path, None, |selected, item| {
                    fold_prepared_fact(selected, item, expected_id);
                })
                    .await
                    .map_err(|err| {
                        ProtocolErr::DurableCheckpointFailed(format!(
                            "failed to read complete rollout lineage segment {} for prepared-context recovery: {err}",
                            segment_path.display()
                        ))
                    })?;
            if let Some(item) = candidate {
                durable_candidate =
                    select_prepared_display_fact(durable_candidate, item, expected_id);
            }
        }
        Ok(durable_candidate
            .or(live_candidate)
            .map(|item| DisplayFact { item }))
    }

    /// Recover both pre-append facts in one complete lineage pass. Retain only
    /// selected facts, never all parsed segments. This result belongs to this
    /// read phase only; callers must read again after appending durable items.
    pub(super) async fn prepared_dispatch_display_facts(
        &self,
        initialization_id: &str,
    ) -> ProtocolResult<(Option<DisplayFact>, Option<DisplayFact>)> {
        let (live_prepared, live_sibling) = {
            let items = self.display_rollout_items.lock().await;
            (
                prepared_display_fact(items.stored_items(), initialization_id),
                sibling_compaction_display_fact(items.stored_items(), initialization_id),
            )
        };
        let Some(live_thread) = self.live_thread() else {
            return Ok((
                live_prepared.map(|item| DisplayFact { item }),
                live_sibling.map(|item| DisplayFact { item }),
            ));
        };
        let Some(rollout_path) = live_thread.local_rollout_path().await.map_err(|err| {
            ProtocolErr::DurableCheckpointFailed(format!(
                "failed to locate rollout lineage for compact boundary recovery: {err}"
            ))
        })?
        else {
            return Ok((
                live_prepared.map(|item| DisplayFact { item }),
                live_sibling.map(|item| DisplayFact { item }),
            ));
        };
        let segment_paths = rollout::segment_paths_for_rollout(&rollout_path).map_err(|err| {
            ProtocolErr::DurableCheckpointFailed(format!(
                "failed to enumerate rollout lineage for compact boundary recovery: {err}"
            ))
        })?;
        // Single-segment lineage fast path: when the rollout is a single segment
        // (a flat rollout file, or a one-entry segment manifest), the display
        // mirror was seeded from that exact segment on resume
        // (`load_rollout_snapshot` reads the resolved current segment) and every
        // later append updates it, so its live scan already sees the same items
        // the durable fold would. The two selectors are equivalent
        // (rank + "later wins" for prepared; identical stop state machine for
        // sibling), so re-reading the segment on every dispatch is pure waste.
        // This skips only the read: the durable audit bytes are unchanged, and
        // multi-segment (compacted) lineages still take the fold below because
        // the mirror only holds the current segment.
        if segment_paths.len() <= 1 {
            return Ok((
                live_prepared.map(|item| DisplayFact { item }),
                live_sibling.map(|item| DisplayFact { item }),
            ));
        }
        // The lineage read is the dominant cost of a dispatch on a heavily
        // compacted thread (~1.5-2s of JSONL parsing over 40 segments on the
        // measured 877MB rollout). The sealed prefix (every segment except the
        // live head) is immutable once the manifest advances past it, so its
        // fold is cached; only the live head is re-read every dispatch. The
        // head fold is always re-run from its own segment so live appends and
        // rollback markers are observed, and the cached prefix merge plus the
        // head merge is bit-identical to folding every segment in order. Any
        // unreadable segment still fails the dispatch with that segment's path.
        let durable = self
            .prepared_dispatch_cached_lineage_facts(
                &rollout_path,
                &segment_paths,
                initialization_id,
            )
            .await?;
        let durable_prepared = durable.prepared;
        let durable_sibling = durable.sibling;
        Ok((
            durable_prepared.or(live_prepared).map(|item| DisplayFact { item }),
            durable_sibling.or(live_sibling).map(|item| DisplayFact { item }),
        ))
    }

    /// Fold the sealed prefix (cached) plus the live head segment for a
    /// prepared-context lineage read.
    ///
    /// The sealed prefix is every segment except the last (the live head). Its
    /// contents never change once the manifest advances past it, so its merged
    /// facts are cached and keyed by `(rollout_path, prefix_paths,
    /// initialization_id)`. The head is always re-folded from its own segment so
    /// live appends and rollback markers are seen. Merging the cached prefix
    /// result and the head result in order is exactly equal to folding every
    /// segment in order, and any unreadable segment still fails with its path.
    async fn prepared_dispatch_cached_lineage_facts(
        &self,
        rollout_path: &std::path::Path,
        segment_paths: &[std::path::PathBuf],
        initialization_id: &str,
    ) -> ProtocolResult<PreparedRecoveryFacts> {
        // `segment_paths` is non-empty here (the single-segment fast path already
        // returned), so the head is the last entry and the prefix is the rest.
        let (head_path, prefix_paths) = segment_paths
            .split_last()
            .expect("multi-segment lineage has at least one head segment");
        let prefix_paths = prefix_paths.to_vec();

        // Reuse the cached sealed-prefix fold only if it was computed for this
        // exact rollout path, prefix segment list, and initialization id, and
        // every prefix segment still has the identity it had when folded. The
        // stat check keeps the warm path fail-closed: a segment that was
        // deleted, truncated, or rewritten since the cache was built forces a
        // full re-fold (which reports the segment's path if unreadable) instead
        // of silently trusting a stale fold.
        #[cfg(test)]
        let cache_disabled =
            PREPARED_PREFIX_CACHE_DISABLED.load(std::sync::atomic::Ordering::SeqCst);
        #[cfg(not(test))]
        let cache_disabled = false;
        let cached_prefix = {
            if cache_disabled {
                None
            } else {
                let candidate = {
                    let cache = self.prepared_prefix_fold_cache.lock().await;
                    cache.as_ref().and_then(|cached| {
                        (cached.rollout_path == rollout_path
                            && cached.initialization_id == initialization_id
                            && cached.prefix_paths == prefix_paths)
                            .then(|| {
                                (
                                    cached.prefix_meta.clone(),
                                    cached.prepared.clone(),
                                    cached.sibling.clone(),
                                )
                            })
                    })
                };
                match candidate {
                    Some((prefix_meta, prepared, sibling)) => {
                        if prefix_segments_unchanged(&prefix_meta).await {
                            Some((prepared, sibling))
                        } else {
                            // A sealed segment changed under us; fall through to
                            // a full re-fold so an unreadable segment still
                            // fails the dispatch instead of being masked.
                            None
                        }
                    }
                    None => None,
                }
            }
        };

        // Fold the sealed prefix once (cold) or reuse the cached facts (warm),
        // keeping the prefix-only result so it can be cached without re-reading.
        let prefix_only = match cached_prefix {
            Some((prepared, sibling)) => PreparedRecoveryFacts {
                prepared,
                sibling,
                ..PreparedRecoveryFacts::default()
            },
            None => {
                let mut folded = PreparedRecoveryFacts::default();
                if !prefix_paths.is_empty() {
                    #[cfg(test)]
                    self.prepared_prefix_fold_count
                        .fetch_add(1, std::sync::atomic::Ordering::SeqCst);
                    for facts in
                        prepared_dispatch_segment_folds(prefix_paths.clone(), initialization_id)
                            .await?
                    {
                        merge_prepared_recovery_facts(&mut folded, facts, initialization_id);
                    }
                }
                folded
            }
        };

        // Fold the live head every dispatch, then merge it after the prefix so
        // "later segment with a match wins" is preserved. A failure here (or in
        // the cold prefix fold above) aborts before any cache write, so a failed
        // dispatch never caches a partial result.
        let head_facts = prepared_dispatch_segment_folds(
            vec![head_path.clone()],
            initialization_id,
        )
        .await?
        .into_iter()
        .next()
        .unwrap_or_default();

        let mut merged = PreparedRecoveryFacts {
            prepared: prefix_only.prepared.clone(),
            sibling: prefix_only.sibling.clone(),
            ..PreparedRecoveryFacts::default()
        };
        merge_prepared_recovery_facts(&mut merged, head_facts, initialization_id);

        // Cache the sealed-prefix fold for the next dispatch (only the two
        // selected facts, never the parsed history). The head is never cached.
        // Capture the prefix segments' current identity so a later warm hit can
        // cheaply prove they are unchanged; if any stat fails we skip caching
        // (the next dispatch re-folds and reports the segment's path).
        let prefix_meta = match prefix_meta_for(&prefix_paths).await {
            Ok(prefix_meta) => prefix_meta,
            Err(_) => {
                let mut cache = self.prepared_prefix_fold_cache.lock().await;
                *cache = None;
                return Ok(merged);
            }
        };
        {
            let mut cache = self.prepared_prefix_fold_cache.lock().await;
            *cache = Some(PreparedPrefixFoldCache {
                rollout_path: rollout_path.to_path_buf(),
                initialization_id: initialization_id.to_string(),
                prefix_paths,
                prefix_meta,
                prepared: prefix_only.prepared,
                sibling: prefix_only.sibling,
            });
        }

        Ok(merged)
    }

    async fn persist_rollout_response_items(&self, items: &[ResponseItem]) {
        let rollout_items: Vec<RolloutItem> = items
            .iter()
            .cloned()
            .map(RolloutItem::ResponseItem)
            .collect();
        self.persist_rollout_items(&rollout_items).await;
    }

    pub fn enabled(&self, feature: Feature) -> bool {
        self.features.enabled(feature)
    }

    pub(crate) async fn collaboration_mode(&self) -> CollaborationMode {
        let state = self.state.lock().await;
        state.session_configuration.collaboration_mode.clone()
    }

    async fn emit_completed_model_item_display_events(
        &self,
        turn_context: &TurnContext,
        items: &[ResponseItem],
    ) {
        for item in items {
            if !is_structured_display_response_item(item) {
                continue;
            }

            self.emit_completed_model_item_display_event(turn_context, item)
                .await;
        }
    }

    pub(crate) async fn queue_model_observed_display_event(
        &self,
        item_id: String,
        event: EventMsg,
    ) {
        self.model_observed_display_events
            .lock()
            .await
            .entry(item_id)
            .or_default()
            .push(event);
    }

    async fn emit_model_observed_display_events(
        &self,
        turn_context: &TurnContext,
        items: &[ResponseItem],
    ) {
        let mut events = Vec::new();
        {
            let mut pending = self.model_observed_display_events.lock().await;
            for item in items {
                if let Some(item_id) = response_item_id(item)
                    && let Some(mut item_events) = pending.remove(item_id)
                {
                    events.append(&mut item_events);
                }
            }
        }
        for event in events {
            self.send_event(turn_context, event).await;
        }
    }

    pub(super) async fn emit_code_mode_notification_durable(
        &self,
        turn_context: &TurnContext,
        item: &ResponseItem,
    ) -> ProtocolResult<()> {
        let event = completed_display_event_from_model_item(
            self.conversation_id,
            turn_context.sub_id.clone(),
            item,
            now_unix_timestamp_ms(),
        ).ok_or_else(|| ProtocolErr::DurableCheckpointFailed(
            "code-mode notification has no typed display projection".into(),
        ))?;
        // Keep the original typed display audit while admitting only safe new
        // image slots into model history. This is not a replay transformation.
        let mut admitted = item.clone();
        crate::tool_image_input::admit_tool_images(&mut admitted);
        self.record_conversation_items_with_display_durable(
            turn_context,
            std::slice::from_ref(&admitted),
            true,
            Some(event),
        ).await
    }

    async fn emit_completed_model_item_display_event(
        &self,
        turn_context: &TurnContext,
        item: &ResponseItem,
    ) {
        let now = now_unix_timestamp_ms();
        let event = match completed_display_event_from_model_item(
            self.conversation_id,
            turn_context.sub_id.clone(),
            item,
            now,
        ) {
            Some(event) => event,
            None => EventMsg::ResponseItemCompleted(ResponseItemCompletedEvent {
                thread_id: self.conversation_id,
                turn_id: turn_context.sub_id.clone(),
                item: item.clone(),
                completed_at_ms: now,
            }),
        };
        self.send_event(turn_context, event).await;
    }

    #[cfg(test)]
    pub(crate) async fn build_initial_context(
        &self,
        turn_context: &TurnContext,
    ) -> Vec<ResponseItem> {
        self.build_initial_context_with_overrides(turn_context, None, None)
            .await
            .response_items
    }

    #[expect(clippy::await_holding_invalid_type, reason = "the mcp connection-manager read guard is held while assembling the initial context so the tool catalog cannot change mid-assembly")]
    async fn build_initial_context_with_overrides(
        &self,
        turn_context: &TurnContext,
        user_instructions_override: Option<&UserInstructionsAssembly>,
        agent_role_instructions_override: Option<&Option<AgentRoleDeveloperInstructions>>,
    ) -> AssembledInitContext {
        // Opt-in segment timing for the cold-start initial-context build, which
        // is the single largest cost of a new thread's first spawn (840-1063ms
        // measured on the installed Capsule). Gated by the performance-timings
        // marker so a normal install never reads the clock. The total is already
        // emitted as `initial_context_build_ms`; these laps split it.
        let mut laps =
            InitialContextBuildLaps::start(model_service::performance_timings_enabled());
        let mut developer_sections = Vec::<String>::with_capacity(8);
        let mut contextual_user_sections = Vec::<String>::with_capacity(2);
        let mut separate_developer_sections = Vec::<String>::new();
        let mut display_section_drafts = Vec::<InitContextSectionDraft>::new();
        let mut snapshot_developer_sections = Vec::new();
        let mut snapshot_contextual_user_sections = Vec::new();
        let (
            reference_context_item,
            previous_turn_settings,
            collaboration_mode,
            base_instructions,
            session_source,
            root_agent_metadata,
            session_user_instructions,
        ) = {
            let state = self.state.lock().await;
            (
                state.reference_context_item(),
                state.previous_turn_settings(),
                state.session_configuration.collaboration_mode.clone(),
                state.session_configuration.base_instructions.clone(),
                state.session_configuration.session_source.clone(),
                state.session_configuration.root_agent_metadata.clone(),
                state.session_configuration.user_instructions.clone(),
            )
        };
        laps.state_lock = laps.lap();
        if let Some(model_switch_message) =
            context_manager::build_model_instructions_update_item(
                previous_turn_settings_view(previous_turn_settings.as_ref()),
                &turn_context.model_info,
                turn_context.personality,
            )
        {
            push_init_context_section(
                &mut developer_sections,
                &mut display_section_drafts,
                "developer",
                "other",
                model_switch_message,
                None,
            );
        }
        if turn_context.config.include_permissions_instructions {
            let permissions = PermissionsInstructions::from_permission_profile(
                &turn_context.permission_profile,
                turn_context.approval_policy.value(),
                turn_context.config.approvals_reviewer,
                self.services.exec_policy.current().as_ref(),
                #[allow(deprecated)]
                &turn_context.cwd,
                turn_context
                    .features
                    .enabled(Feature::ExecPermissionApprovals),
                turn_context
                    .features
                    .enabled(Feature::RequestPermissionsTool),
            );
            let structured = permissions.structured_fact();
            push_init_context_section(
                &mut developer_sections,
                &mut display_section_drafts,
                "developer",
                "permissions",
                permissions.render(),
                Some(InitContextStructured::Permissions(structured)),
            );
        }
        let separate_guardian_developer_message = is_guardian_reviewer_source(&session_source);
        let agent_role_instructions = match agent_role_instructions_override {
            Some(instructions) => instructions.clone(),
            None => {
                self.current_agent_role_developer_instructions(turn_context, &session_source)
                    .await
            }
        };
        laps.agent_role = laps.lap();
        // Agent role text is carried by the top-level `instructions` field.
        // Keep the guardian policy prompt out of the aggregated developer bundle so it
        // stays isolated as its own top-level developer message for guardian subagents.
        if !separate_guardian_developer_message
            && let Some(developer_instructions) = turn_context.developer_instructions.as_deref()
            && !developer_instructions.is_empty()
        {
            let developer_instructions_trimmed = developer_instructions.trim();
            let is_exact_agent_role_instructions = agent_role_instructions
                .as_ref()
                .is_some_and(|role| developer_instructions_trimmed == role.instructions.trim());
            if is_exact_agent_role_instructions {
                if let Some(role) = agent_role_instructions.as_ref() {
                    push_display_only_init_context_section(
                        &mut display_section_drafts,
                        "developer",
                        "agentRole",
                        format_agent_role_init_context_section(role),
                        Some(InitContextStructured::AgentRole(
                            protocol::protocol::InitContextAgentRoleFact {
                                name: role.role_name.clone(),
                                source: role.source.clone(),
                            },
                        )),
                    );
                }
            } else {
                push_init_context_section(
                    &mut developer_sections,
                    &mut display_section_drafts,
                    "developer",
                    "other",
                    developer_instructions.to_string(),
                    None,
                );
            }
        }
        if !separate_guardian_developer_message
            && let Some(agent_role_instructions) = agent_role_instructions.as_ref()
            && !developer_instructions_contains_section(
                turn_context.developer_instructions.as_deref(),
                &agent_role_instructions.instructions,
            )
        {
            push_display_only_init_context_section(
                &mut display_section_drafts,
                "developer",
                "agentRole",
                format_agent_role_init_context_section(agent_role_instructions),
                Some(InitContextStructured::AgentRole(
                    protocol::protocol::InitContextAgentRoleFact {
                        name: agent_role_instructions.role_name.clone(),
                        source: agent_role_instructions.source.clone(),
                    },
                )),
            );
        }
        // Add developer instructions for memories.
        if turn_context.features.enabled(Feature::MemoryTool)
            && turn_context.config.memories.use_memories
            && let Some(memory_prompt) = self
                .services
                .memory_tool_developer_instructions_provider
                .build_memory_tool_developer_instructions(&turn_context.config.codex_home)
                .await
        {
            push_init_context_section(
                &mut developer_sections,
                &mut display_section_drafts,
                "developer",
                "other",
                memory_prompt,
                None,
            );
        }
        laps.memory_prompt = laps.lap();
        // Add developer instructions from collaboration_mode if they exist and are non-empty
        if turn_context.config.include_collaboration_mode_instructions
            && let Some(collab_instructions) =
                CollaborationModeInstructions::from_collaboration_mode(&collaboration_mode)
        {
            push_init_context_section(
                &mut developer_sections,
                &mut display_section_drafts,
                "developer",
                "other",
                collab_instructions.render(),
                None,
            );
        }
        if let Some(realtime_update) = context_manager::build_initial_realtime_item(
            reference_context_item.as_ref(),
            previous_turn_settings_view(previous_turn_settings.as_ref()),
            turn_context.realtime_active,
            turn_context
                .config
                .experimental_realtime_start_instructions
                .as_deref(),
        ) {
            push_init_context_section(
                &mut developer_sections,
                &mut display_section_drafts,
                "developer",
                "other",
                realtime_update,
                None,
            );
        }
        if self.features.enabled(Feature::Personality)
            && let Some(personality) = turn_context.personality
        {
            let model_info = turn_context.model_info.clone();
            let has_baked_personality = model_info.supports_personality()
                && base_instructions == model_info.get_model_instructions(Some(personality));
            if !has_baked_personality
                && let Some(personality_message) =
                    context_manager::personality_message_for(&model_info, personality)
            {
                push_init_context_section(
                    &mut developer_sections,
                    &mut display_section_drafts,
                    "developer",
                    "other",
                    PersonalitySpecInstructions::new(personality_message).render(),
                    None,
                );
            }
        }
        laps.mcp_tools = laps.lap();
        if turn_context.config.include_skill_instructions {
            let available_skills = build_available_skills(
                &turn_context.turn_skills.outcome,
                default_skill_metadata_budget(turn_context.model_info.context_window),
                SkillRenderSideEffects::ThreadStart {
                    session_telemetry: self.services.session_telemetry.as_ref(),
                },
            );
            if let Some(available_skills) = available_skills {
                let warning_message = available_skills.warning_message.clone();
                let structured = available_skills.structured_fact();
                let skills_instructions = AvailableSkillsInstructions::from(available_skills);
                if let Some(warning_message) = warning_message {
                    self.send_event_raw(Event {
                        id: String::new(),
                        msg: EventMsg::Warning(WarningEvent {
                            message: warning_message,
                        }),
                    })
                    .await;
                }
                let section = skills_instructions.render();
                snapshot_developer_sections.push(section.clone());
                push_init_context_section(
                    &mut developer_sections,
                    &mut display_section_drafts,
                    "developer",
                    "skills",
                    section,
                    Some(InitContextStructured::Skills(structured)),
                );
            }
        }
        let workflow_registry = self.init_context_workflow_registry(turn_context);
        if let Some(workflow_instructions) =
            AvailableWorkflowsInstructions::from_registry(&workflow_registry)
        {
            let structured = workflow_instructions.structured_fact();
            push_init_context_section(
                &mut developer_sections,
                &mut display_section_drafts,
                "developer",
                "workflows",
                workflow_instructions.render(),
                Some(InitContextStructured::Workflows(structured)),
            );
        }
        if let Some(agent_instructions) =
            AvailableAgentsInstructions::from_agent_roles(&turn_context.config.agent_roles)
        {
            let structured = agent_instructions.structured_fact();
            push_init_context_section(
                &mut developer_sections,
                &mut display_section_drafts,
                "developer",
                "agents",
                agent_instructions.render(),
                Some(InitContextStructured::Agents(structured)),
            );
        }
        let plugin_capability_summaries = self
            .services
            .plugins_manager
            .capability_summaries_for_config(&turn_context.config.plugins_config_input())
            .await;
        if let Some(plugin_instructions) =
            AvailablePluginsInstructions::from_plugins(&plugin_capability_summaries)
        {
            let structured = plugin_instructions.structured_facts();
            push_init_context_section(
                &mut developer_sections,
                &mut display_section_drafts,
                "developer",
                "plugins",
                plugin_instructions.render(),
                Some(InitContextStructured::Plugins {
                    plugins: structured,
                }),
            );
        }
        laps.plugins = laps.lap();
        let context_contributors = self.services.extensions.context_contributors().to_vec();
        for contributor in context_contributors {
            for fragment in contributor
                .contribute(
                    &self.services.session_extension_data,
                    &self.services.thread_extension_data,
                )
                .await
            {
                match fragment.slot() {
                    PromptSlot::DeveloperPolicy | PromptSlot::DeveloperCapabilities => {
                        push_init_context_section(
                            &mut developer_sections,
                            &mut display_section_drafts,
                            "developer",
                            "other",
                            fragment.text().to_string(),
                            None,
                        );
                    }
                    PromptSlot::ContextualUser => {
                        push_init_context_section(
                            &mut contextual_user_sections,
                            &mut display_section_drafts,
                            "user",
                            "other",
                            fragment.text().to_string(),
                            None,
                        );
                    }
                    PromptSlot::SeparateDeveloper => {
                        push_init_context_section(
                            &mut separate_developer_sections,
                            &mut display_section_drafts,
                            "developer",
                            "separateOther",
                            fragment.text().to_string(),
                            None,
                        );
                    }
                }
            }
        }
        laps.contributors = laps.lap();
        let user_instructions = user_instructions_override
            .cloned()
            .unwrap_or(session_user_instructions);
        if let Some(combined_instructions) = user_instructions.combined() {
            let section = UserInstructions {
                text: combined_instructions,
                #[allow(deprecated)]
                directory: turn_context.cwd.to_string_lossy().into_owned(),
            }
            .render();
            // Full initialization keeps the original combined wrapper. These
            // per-file wrappers are only the baseline for later diffs, not an
            // audit claim that they were sent separately.
            #[allow(deprecated)]
            snapshot_contextual_user_sections
                .extend(user_instructions.render_sections(&turn_context.cwd.to_string_lossy()));
            push_init_context_section(
                &mut contextual_user_sections,
                &mut display_section_drafts,
                "user",
                "instructions",
                section,
                None,
            );
        }
        if turn_context.config.include_environment_context {
            let shell = self.user_shell();
            let environment =
                crate::context::environment_context_from_turn_context(turn_context, shell.as_ref());
            let environment_structured = environment.structured_fact();
            push_init_context_section(
                &mut contextual_user_sections,
                &mut display_section_drafts,
                "user",
                "environment",
                environment.render(),
                Some(InitContextStructured::Environment(environment_structured)),
            );
            let multiagent = MultiagentContext::new(
                agent_runtime::current_agent_path_for_session(
                    &session_source,
                    self.services
                        .agent_control
                        .get_agent_metadata(self.conversation_id)
                        .as_ref()
                        .or(root_agent_metadata.as_ref()),
                ),
                self.services
                    .agent_control
                    .direct_subagent_paths(self.conversation_id)
                    .await,
            );
            let multiagent_structured = multiagent.structured_fact();
            push_init_context_section(
                &mut contextual_user_sections,
                &mut display_section_drafts,
                "user",
                "multiAgentContext",
                multiagent.render(),
                Some(InitContextStructured::MultiAgentContext(
                    multiagent_structured,
                )),
            );
            let running_commands = self
                .services
                .command_service_state
                .running_processes_for_thread(self.conversation_id)
                .await;
            let active_subscriptions =
                file_subscription::active_subscriptions_from_thread_store(
                    &self.services.thread_extension_data,
                )
                .await
                .unwrap_or_default();
            let pending_poll_event_counts = self.pending_poll_event_counts().await;
            let runtime_activity = crate::context::RuntimeActivityContext {
                running_commands,
                active_subscriptions,
                pending_poll_events: pending_poll_event_counts
                    .into_iter()
                    .map(
                        |(source_hint, item_count)| crate::context::RuntimePollEventSnapshot {
                            source_hint,
                            item_count,
                        },
                    )
                    .collect(),
            };
            if !runtime_activity.is_empty() {
                let structured = runtime_activity.structured_fact();
                push_init_context_section(
                    &mut contextual_user_sections,
                    &mut display_section_drafts,
                    "user",
                    "runtimeActivity",
                    runtime_activity.render(),
                    Some(InitContextStructured::RuntimeActivity(structured)),
                );
            }
        }
        laps.runtime_activity = laps.lap();

        let multi_agent_v2_usage_hint_text =
            multi_agents::usage_hint_text(turn_context, &session_source);

        let mut items = Vec::with_capacity(4);
        if let Some(developer_message) =
            context_manager::build_developer_update_item(developer_sections)
        {
            items.push(developer_message);
        }
        for section in separate_developer_sections {
            if let Some(developer_message) =
                context_manager::build_developer_update_item(vec![section])
            {
                items.push(developer_message);
            }
        }
        if let Some(usage_hint_text) = multi_agent_v2_usage_hint_text
            && let Some(usage_hint_message) =
                context_manager::build_developer_update_item(vec![
                    usage_hint_text.to_string(),
                ])
        {
            display_section_drafts.push(InitContextSectionDraft {
                role: "developer",
                kind: "usageHint",
                text: usage_hint_text.to_string(),
                structured: None,
            });
            items.push(usage_hint_message);
        }
        if let Some(contextual_user_message) =
            context_manager::build_contextual_user_message(contextual_user_sections)
        {
            items.push(contextual_user_message);
        }
        // Emit the guardian policy prompt as a separate developer item so the guardian
        // subagent sees a distinct, easy-to-audit instruction block.
        if separate_guardian_developer_message
            && let Some(developer_instructions) = turn_context.developer_instructions.as_deref()
            && !developer_instructions.is_empty()
            && let Some(guardian_developer_message) =
                context_manager::build_developer_update_item(vec![
                    developer_instructions.to_string(),
                ])
        {
            let is_exact_agent_role = agent_role_instructions
                .as_ref()
                .is_some_and(|role| developer_instructions.trim() == role.instructions.trim());
            display_section_drafts.push(InitContextSectionDraft {
                role: "developer",
                kind: if is_exact_agent_role {
                    "guardianAgentRole"
                } else {
                    "guardian"
                },
                text: developer_instructions.to_string(),
                structured: is_exact_agent_role.then(|| {
                    let role = agent_role_instructions
                        .as_ref()
                        .expect("exact role match requires resolved role");
                    InitContextStructured::AgentRole(protocol::protocol::InitContextAgentRoleFact {
                        name: role.role_name.clone(),
                        source: role.source.clone(),
                    })
                }),
            });
            items.push(guardian_developer_message);
        }
        let assembly_id = uuid::Uuid::new_v4().to_string();
        display_section_drafts.sort_by_key(|draft| match (draft.role, draft.kind) {
            ("developer", "agentRole" | "separateOther") => 1,
            ("developer", "usageHint") => 2,
            ("user", _) => 3,
            ("developer", "guardian" | "guardianAgentRole") => 4,
            _ => 0,
        });
        let sections = display_section_drafts
            .into_iter()
            .enumerate()
            .map(|(order, draft)| InjectedContextSection {
                id: Some(format!("{assembly_id}:{order}")),
                kind: match draft.kind {
                    "guardianAgentRole" => "agentRole",
                    "separateOther" | "usageHint" | "guardian" => "other",
                    kind => kind,
                }
                .to_string(),
                channel: Some(draft.role.to_string()),
                placement: Some("initialContext".to_string()),
                order: Some(order as u32),
                label: turn_items::injected_context_section_label(draft.role, &draft.text)
                    .to_string(),
                text: draft.text,
                structured: draft.structured,
            })
            .collect::<Vec<_>>();
        let mut preview_labels = Vec::new();
        for section in &sections {
            if !preview_labels.contains(&section.label) {
                preview_labels.push(section.label.clone());
            }
            if preview_labels.len() == 3 {
                break;
            }
        }
        let display_item = InjectedContextItem {
            id: assembly_id,
            kind: Some(InjectedContextKind::Initialization),
            injection_reason: Some("initialization".to_string()),
            title: "Initialization Context".to_string(),
            preview: preview_labels.join(" • "),
            sections,
        };
        let snapshot = InitContextSnapshot {
            developer_sections: snapshot_developer_sections,
            contextual_user_sections: snapshot_contextual_user_sections,
            prepared_display_item: Some(display_item.clone()),
            // `prepared_display_item` is the durable source of truth for the
            // sections; the envelope only keeps identity so the same payload is
            // not persisted twice.
            assembly: Some(InjectedContextEnvelope {
                id: display_item.id.clone(),
                injection_reason: display_item.injection_reason.clone(),
                sections: Vec::new(),
            }),
        };
        if laps.enabled {
            let ms = |value: Option<std::time::Duration>| {
                value.map(|duration| duration.as_secs_f64() * 1000.0)
            };
            let total = laps.total_started.map(|started| started.elapsed());
            tracing::info!(
                target: "app_server.performance",
                event = "initial_context_build_phases",
                thread_id = %self.conversation_id,
                turn_id = %turn_context.sub_id,
                total_ms = ms(total),
                state_lock_ms = ms(laps.state_lock),
                agent_role_ms = ms(laps.agent_role),
                memory_prompt_ms = ms(laps.memory_prompt),
                mcp_lock_ms = ms(laps.mcp_lock),
                mcp_list_ms = ms(laps.mcp_list),
                mcp_tools_ms = ms(laps.mcp_tools),
                plugins_ms = ms(laps.plugins),
                contributors_ms = ms(laps.contributors),
                runtime_activity_ms = ms(laps.runtime_activity),
                "initial context build segment timing"
            );
        }
        AssembledInitContext {
            response_items: items,
            display_item,
            snapshot,
            user_instructions,
            agent_role_instructions,
        }
    }

    pub(crate) async fn build_fresh_compact_initial_context(
        &self,
        turn_context: &TurnContext,
    ) -> ProtocolResult<FreshCompactInitialContext> {
        let compact_config = Self::reload_project_config_for_cwd(&turn_context.config)
            .await
            .map_err(|err| {
                ProtocolErr::Fatal(format!(
                    "failed to refresh project config for compact: {err}"
                ))
            })?;
        let user_instructions = AgentsMdManager::new(&compact_config)
            .try_user_instruction_assembly_with_fs(file_system::LOCAL_FS.as_ref())
            .await
            .map_err(|err| {
                ProtocolErr::Fatal(format!(
                    "failed to refresh configured instruction files for compact: {err}"
                ))
            })?;
        let session_source = {
            let state = self.state.lock().await;
            state.session_configuration.session_source.clone()
        };
        let agent_role_instructions = self
            .current_agent_role_developer_instructions(turn_context, &session_source)
            .await;
        let assembled = self
            .build_initial_context_with_overrides(
                turn_context,
                Some(&user_instructions),
                Some(&agent_role_instructions),
            )
            .await;
        let mut reference_context_item = turn_context.to_turn_context_item();
        reference_context_item.user_instructions = user_instructions.combined();
        // Agent role text travels in the top-level `instructions` field, but the
        // persisted reference baseline must still retain it as a developer
        // section so a later resume/compact can reconstruct the same context.
        // Mirror `record_initial_context_and_set_reference_context_item`, which
        // folds the loaded role into `developer_instructions`; this only affects
        // the durable baseline, not the model-visible prompt sections.
        if let Some(role) = assembled.agent_role_instructions.as_ref()
            && !developer_instructions_contains_section(
                reference_context_item.developer_instructions.as_deref(),
                &role.instructions,
            )
        {
            append_developer_instructions_section(
                &mut reference_context_item.developer_instructions,
                role.instructions.clone(),
            );
        }
        let mut initialization_display_item = assembled.display_item;
        let mut response_items = assembled.response_items;
        // Compact rebuilds the fresh initial context while servers are already
        // running, so re-include the `MCP Servers` section that the previous
        // context carried. It is added to both the model-visible items and the
        // display projection from one render.
        if let Some(section) = self.build_mcp_servers_section().await {
            let rendered = section.render();
            append_mcp_servers_display_section(&mut initialization_display_item, rendered);
            response_items.push(context_manager::ContextualUserFragment::into(section));
        }
        initialization_display_item.injection_reason = Some("compaction".to_string());
        initialization_display_item.preview = format!(
            "{} context sections captured at compaction",
            initialization_display_item.sections.len()
        );
        let mut snapshot = assembled.snapshot;
        snapshot.prepared_display_item = Some(initialization_display_item.clone());
        if let Some(assembly) = snapshot.assembly.as_mut() {
            assembly.injection_reason = initialization_display_item.injection_reason.clone();
            // The prepared display item already carries the sections.
            assembly.sections = Vec::new();
        }
        if !snapshot.is_empty() {
            reference_context_item.init_context_snapshot = Some(snapshot);
        }
        Ok(FreshCompactInitialContext {
            user_instructions: user_instructions.combined(),
            response_items,
            initialization_display_item,
            reference_context_item,
        })
    }

    pub(crate) async fn persist_rollout_items(&self, items: &[RolloutItem]) {
        if let Err(error) = self.persist_rollout_items_checked(items).await
            && self.live_thread().is_some()
        {
            error!("failed to record rollout items: {error}");
        }
    }

    async fn persist_rollout_items_checked(&self, items: &[RolloutItem]) -> Result<(), String> {
        let mut result = Err("session has no persistence backend".to_string());
        if let Some(live_thread) = self.live_thread() {
            if let Err(e) = live_thread.append_items(items).await {
                result = Err(format!("{e:#}"));
            } else {
                self.refresh_chat_thread_name_from_store(live_thread).await;
                result = Ok(());
            }
        }
        // The display mirror intentionally advances even when the durable append
        // above failed: the writer buffers unwritten items and a later flush
        // converges disk. So "present in the mirror" never means "durable". Any
        // reader that needs durable proof must re-append and flush itself, as
        // `persist_initial_tools_before_dispatch` does.
        self.append_display_rollout_items(items).await;
        result
    }

    pub(crate) async fn persist_rollout_items_without_display(&self, items: &[RolloutItem]) {
        if let Some(live_thread) = self.live_thread() {
            if let Err(e) = live_thread.append_items(items).await {
                error!("failed to record rollout items: {e:#}");
            } else {
                self.refresh_chat_thread_name_from_store(live_thread).await;
            }
        }
    }

    #[expect(clippy::await_holding_invalid_type, reason = "the state lock is held across the display update so the thread name refresh is atomic")]
    async fn refresh_chat_thread_name_from_store(
        &self,
        live_thread: &dyn thread_store_api::LiveThreadHandle,
    ) {
        if self.display_presentation.lock().await.name.is_some() {
            return;
        }
        let is_chat = matches!(
            self.state
                .lock()
                .await
                .session_configuration
                .root_thread_mode,
            Some(protocol::protocol::RootThreadMode::Chat)
        );
        if !is_chat {
            return;
        }
        let stored_thread = match live_thread
            .read_thread(
                /*include_archived*/ false, /*include_history*/ false,
            )
            .await
        {
            Ok(stored_thread) => stored_thread,
            Err(err) => {
                warn!(
                    "failed to refresh live Chat presentation for {}: {err}",
                    self.conversation_id
                );
                return;
            }
        };
        let Some(name) = stored_thread.name else {
            return;
        };

        let mut state = self.state.lock().await;
        let mut presentation = self.display_presentation.lock().await;
        if presentation.name.is_none() {
            // `thread_name` is presentation-only and never reaches TurnContext,
            // so it deliberately does not advance the settings revisions: doing
            // so would make in-flight turn builds retry for no reason.
            state.session_configuration.thread_name = Some(name.clone());
            presentation.name = Some(name);
            presentation.updated_at = stored_thread.updated_at.timestamp();
        }
    }

    #[expect(clippy::await_holding_invalid_type, reason = "the display-items lock is held across the display append so readers see a consistent snapshot")]
    pub(crate) async fn append_display_rollout_items(&self, items: &[RolloutItem]) {
        let mut display_items = self.display_rollout_items.lock().await;
        for item in items {
            if let RolloutItem::EventMsg(EventMsg::ItemRetracted(retraction)) = item {
                display_items.retain_events(|existing| {
                    !rollout_item_contains_retracted_preview(existing, retraction)
                });
            }
        }
        display_items.extend_from_slice(items);
        let mut presentation = self.display_presentation.lock().await;
        crate::live_thread_presentation::apply_live_rollout_items_to_presentation(
            &mut presentation,
            items,
        );
        presentation.updated_at = Utc::now().timestamp();
    }

    #[expect(clippy::await_holding_invalid_type, reason = "the display-items lock is held across the checkpoint append so display state stays consistent")]
    async fn append_compact_checkpoint_display_items(&self, items: &[RolloutItem]) {
        let boundary_id = items.iter().rev().find_map(|item| match item {
            RolloutItem::EventMsg(EventMsg::ItemCompleted(event)) => Some(event.item.id()),
            _ => None,
        });
        let mut display_items = self.display_rollout_items.lock().await;
        if let Some(boundary_id) = boundary_id {
            display_items.retain_events(|existing| {
                !matches!(
                    existing,
                    RolloutItem::EventMsg(EventMsg::ItemCompleted(event))
                        if event.item.id() == boundary_id
                )
            });
        }
        display_items.append_checkpoint(items);
        let mut presentation = self.display_presentation.lock().await;
        crate::live_thread_presentation::apply_live_rollout_items_to_presentation(
            &mut presentation,
            items,
        );
        presentation.updated_at = Utc::now().timestamp();
    }

    /// Atomically installs one canonical prepared-context fact in live display
    /// state, removing any same-ID variants left by an older runtime.
    #[expect(clippy::await_holding_invalid_type, reason = "the display-items lock is held across installing the prepared fact so display state stays consistent")]
    async fn install_canonical_prepared_display_fact(
        &self,
        expected_id: &str,
        item: &RolloutItem,
        projection_turn_id: Option<&str>,
    ) -> bool {
        if completed_injected_context_id(item) != Some(expected_id) {
            return false;
        }
        let mut display_items = self.display_rollout_items.lock().await;
        let first_index = display_items
            .iter()
            .position(|existing| matches!(existing,
                super::display_history::DisplayItemRef::Stored(item)
                    if completed_injected_context_id(item) == Some(expected_id)));
        let canonical_item = first_index
            .and_then(|index| display_items.stored_at(index))
            .and_then(|existing| {
                let mut preserved = existing.clone();
                let (
                    RolloutItem::EventMsg(EventMsg::ItemCompleted(preserved_event)),
                    RolloutItem::EventMsg(EventMsg::ItemCompleted(replacement_event)),
                ) = (&mut preserved, item)
                else {
                    return None;
                };
                preserved_event.item = replacement_event.item.clone();
                Some(preserved)
            })
            .unwrap_or_else(|| item.clone());
        display_items.retain_for_canonical_install(item, projection_turn_id);
        if let Some(index) = first_index {
            let insert_index = index.min(display_items.len());
            display_items.insert(insert_index, canonical_item);
        } else {
            display_items.extend(vec![canonical_item]);
        }
        let mut presentation = self.display_presentation.lock().await;
        crate::live_thread_presentation::replace_live_fields_from_rollout_items(
            &mut presentation,
            display_items.stored_items(),
        );
        presentation.updated_at = Utc::now().timestamp();
        first_index.is_some()
    }

    #[expect(clippy::await_holding_invalid_type, reason = "the display-items lock is held across the display append so readers see a consistent snapshot")]
    async fn append_display_rollout_items_owned(&self, items: Vec<RolloutItem>) {
        let mut display_items = self.display_rollout_items.lock().await;
        for item in &items {
            if let RolloutItem::EventMsg(EventMsg::ItemRetracted(retraction)) = item {
                display_items.retain_events(|existing| {
                    !rollout_item_contains_retracted_preview(existing, retraction)
                });
            }
        }
        let mut presentation = self.display_presentation.lock().await;
        crate::live_thread_presentation::apply_live_rollout_items_to_presentation(
            &mut presentation,
            &items,
        );
        presentation.updated_at = Utc::now().timestamp();
        display_items.extend(items);
    }

    #[expect(clippy::await_holding_invalid_type, reason = "the state and display-items locks are held in fixed order so replacing display items is atomic")]
    pub(crate) async fn replace_display_rollout_items(&self, items: Vec<RolloutItem>) {
        let mut state = self.state.lock().await;
        let mut display_items = self.display_rollout_items.lock().await;
        // A rollback replays history and can change what the live head (and, in
        // principle, the segment layout) projects. Drop the sealed-prefix fold
        // so the next dispatch recomputes it instead of trusting a stale key.
        *self.prepared_prefix_fold_cache.lock().await = None;
        // Rollback replays the full persisted history, which still carries the
        // per-turn `init_context_snapshot` payload the display never reads.
        // Seed the durable-full index from those full copies, then trim the
        // owned copies so a rollback cannot reload ~1MB per turn.
        display_items.replace_with_full_replay(items);
        let mut presentation = self.display_presentation.lock().await;
        crate::live_thread_presentation::replace_live_fields_from_rollout_items(
            &mut presentation,
            display_items.stored_items(),
        );
        presentation.updated_at = Utc::now().timestamp();
        state.set_thread_skills(presentation.skills.clone());
    }

    #[expect(clippy::await_holding_invalid_type, reason = "the display-items lock is held while building the snapshot so it reflects one consistent display state")]
    pub(crate) async fn live_display_snapshot(
        &self,
    ) -> thread_service_api::LiveThreadDisplaySnapshot {
        let (items, items_revision, presentation, capacity_sample) = {
            let mut display_items = self.display_rollout_items.lock().await;
            let capacity_sample = display_items.capacity_sample();
            let items_revision = display_items.revision();
            let presentation = self.display_presentation.lock().await;
            (
                display_items.snapshot(),
                items_revision,
                presentation.clone(),
                capacity_sample,
            )
        };
        if let Some(sample) = capacity_sample {
            sample.emit(self.thread_id());
        }
        let active_subscription_events_start = items
            .iter()
            .enumerate()
            .rev()
            .find_map(|(index, item)| match item.as_ref() {
                RolloutItem::SessionMeta(meta) if meta.meta.subscriptions.is_some() => {
                    Some(index + 1)
                }
                _ => None,
            })
            .unwrap_or_default();
        let usage = self
            .usage_snapshot(thread_service_api::LiveThreadContextUsageMode::Include)
            .await;
        thread_service_api::LiveThreadDisplaySnapshot {
            cache_usage: usage.cache_usage,
            items,
            items_revision,
            token_usage: usage.token_usage,
            context_usage: usage.context_usage,
            active_subscription_events_start,
            presentation,
        }
    }

    pub(crate) async fn presentation_name(&self) -> Option<String> {
        self.display_presentation.lock().await.name.clone()
    }

    pub(crate) async fn presentation_identity(
        &self,
    ) -> thread_service_api::LiveThreadPresentationIdentity {
        let presentation = self.display_presentation.lock().await;
        thread_service_api::LiveThreadPresentationIdentity {
            name: presentation.name.clone(),
            forked_from_id: presentation.forked_from_id,
        }
    }

    pub(crate) async fn replace_live_thread_presentation(
        &self,
        presentation: thread_service_api::LiveThreadPresentationSnapshot,
    ) {
        self.state
            .lock()
            .await
            .session_configuration
            .thread_name
            .clone_from(&presentation.name);
        *self.display_presentation.lock().await = presentation;
    }

    pub(crate) async fn clone_history(&self) -> ContextManager {
        let state = self.state.lock().await;
        state.clone_history()
    }

    pub(crate) async fn clone_prompt_history_items(&self) -> Vec<ResponseItem> {
        let state = self.state.lock().await;
        state.history.raw_items().to_vec()
    }

    /// Permanently drop orphan tool outputs from the stored history.
    ///
    /// `for_prompt`/`project_prompt_items` normalize a throwaway clone, so an
    /// orphan that entered the source history would be reported on every turn's
    /// projection. Pruning the source once (and reporting the first occurrence)
    /// makes it converge instead of flooding the log each turn.
    /// Returns the number of orphan outputs removed from the source history.
    pub(crate) async fn prune_orphan_outputs(&self) -> usize {
        let mut state = self.state.lock().await;
        let (count, removed_positions) = state.history.prune_orphan_outputs_with_positions();
        // Keep the window pointing at the same logical boundary: only removals
        // strictly before the start shift it left.
        state.shift_compact_window_start_for_removed_indices(&removed_positions);
        count
    }

    pub(crate) async fn history_len(&self) -> usize {
        let state = self.state.lock().await;
        state.history_len()
    }

    pub(crate) async fn clone_in_memory_history_snapshot(
        &self,
    ) -> crate::state::InMemoryHistorySnapshot {
        let state = self.state.lock().await;
        state.clone_in_memory_history_snapshot()
    }

    pub(crate) async fn restore_in_memory_history_snapshot(
        &self,
        snapshot: crate::state::InMemoryHistorySnapshot,
    ) {
        let mut state = self.state.lock().await;
        state.restore_in_memory_history_snapshot(snapshot);
    }

    pub(crate) async fn replace_in_memory_history_for_compact_prefix(
        &self,
        items: Vec<ResponseItem>,
    ) {
        let mut state = self.state.lock().await;
        state.replace_in_memory_history_for_compact_prefix(items);
    }

    pub(crate) async fn reference_context_item(&self) -> Option<TurnContextItem> {
        let state = self.state.lock().await;
        state.reference_context_item()
    }

    /// Persist the latest turn context snapshot for the first real user turn and for
    /// steady-state turns that emit model-visible context updates.
    ///
    /// This is the normal runtime path for ordinary turns. Missing in-memory
    /// reference state is recovered by constructing a current durable baseline
    /// and emitting only deterministic diff items; it is not authorization to
    /// reinject full initial context. True new-thread startup and compaction
    /// call explicit full-context paths.
    pub(crate) async fn record_context_updates_and_set_reference_context_item(
        &self,
        turn_context: &TurnContext,
    ) {
        // Read a *slim* clone of the previous reference: same identity fields
        // and the same developer/contextual sections, but without the multi-MB
        // `prepared_display_item.sections` / `assembly.sections` payload. The
        // settings-diff helpers only read narrow fields, so this keeps their
        // output byte-identical while avoiding a ~2.6ms deep copy every turn.
        let slim_reference = {
            let state = self.state.lock().await;
            state.reference_context_item_slim()
        };
        if slim_reference.is_none() {
            warn!(
                "ordinary context update missing reference context baseline; installing diagnostic baseline without full init context reinjection"
            );
        }
        let mut turn_context_item = self.reference_context_item_for_turn(turn_context).await;
        // Inherit the previous reference's prepared-display *identity* (and
        // envelope identity) into this turn's item. Only the identity travels
        // here; the multi-MB section payload is moved onto the in-memory
        // reference atomically at the end (see the preserving setter below), so
        // no turn ever deep-copies it. The settings-diff helpers never read the
        // prepared payload, so carrying identity only here changes no output.
        if let Some(slim) = slim_reference.as_ref()
            && let Some(slim_snapshot) = slim.init_context_snapshot.as_ref()
        {
            let prepared_identity = slim_snapshot.prepared_display_item.clone();
            let assembly_identity = slim_snapshot.assembly.clone();
            match turn_context_item.init_context_snapshot.as_mut() {
                Some(snapshot) => {
                    snapshot.prepared_display_item = prepared_identity;
                    snapshot.assembly = assembly_identity;
                }
                None => {
                    turn_context_item.init_context_snapshot = Some(InitContextSnapshot {
                        prepared_display_item: prepared_identity,
                        assembly: assembly_identity,
                        ..Default::default()
                    });
                }
            }
        }
        let context_items = self
            .build_settings_update_items(
                slim_reference.as_ref(),
                turn_context_item.init_context_snapshot.as_ref(),
                turn_context,
            )
            .await;
        if !context_items.is_empty() {
            self.record_conversation_items(turn_context, &context_items)
                .await;
        }
        // Persist one `TurnContextItem` per real user turn so resume/lazy replay can recover the
        // latest durable baseline even when this turn emitted no model-visible context diffs.
        //
        // The prepared display payload is inherited verbatim from the previous reference, so this
        // ordinary turn never changes it. When an earlier durable record for this id already owns
        // the full sections, persist the identity only and keep the full copy in memory; readers
        // resolve an identity-only record backwards to that earlier record.
        //
        // If no such record exists yet (for example a legacy snapshot whose display identity was
        // synthesized in memory on resume), this turn must bootstrap it by persisting the full
        // sections, otherwise a later resume reading only this segment would find no payload.
        let has_durable_full_record = self
            .has_durable_full_prepared_display(&turn_context_item)
            .await;
        let durable_item = if has_durable_full_record {
            durable_turn_context_item(&turn_context_item)
        } else {
            // Bootstrap: no earlier durable record owns the full sections yet,
            // so this turn must persist them. Pull the full prepared payload
            // from the still-intact live reference (rare first-turn-after-resume
            // path; the steady path above never reaches here).
            let mut full = turn_context_item.clone();
            let full_prepared = {
                let state = self.state.lock().await;
                state
                    .reference_context_item()
                    .and_then(|item| item.init_context_snapshot)
                    .and_then(|snapshot| snapshot.prepared_display_item)
            };
            match full.init_context_snapshot.as_mut() {
                Some(snapshot) => snapshot.prepared_display_item = full_prepared,
                None => {
                    if let Some(prepared) = full_prepared {
                        full.init_context_snapshot =
                            Some(InitContextSnapshot {
                                prepared_display_item: Some(prepared),
                                ..Default::default()
                            });
                    }
                }
            }
            full
        };
        self.persist_rollout_items(&[RolloutItem::TurnContext(durable_item)])
            .await;

        // Advance the in-memory diff baseline even when this turn emitted no model-visible
        // context items. This keeps later runtime diffing aligned with the current turn state.
        //
        // The full prepared payload is *moved* from the live reference into the
        // new item under this single lock, so the in-memory reference stays
        // complete (invariant) without any deep copy, and there is no window in
        // which the reference is observable as `None`.
        let mut state = self.state.lock().await;
        state.set_reference_context_item_preserving_prepared(turn_context_item);
    }

    #[cfg(test)]
    pub(crate) async fn record_initial_context_and_set_reference_context_item(
        &self,
        turn_context: &TurnContext,
    ) {
        self.record_initial_context_and_set_reference_context_item_timed(turn_context, None)
            .await;
    }

    /// Same as the untimed variant, but reports the init-context build and the
    /// surrounding call separately. `timings` is `None` on every ordinary path,
    /// so no clock is read there.
    pub(crate) async fn record_initial_context_and_set_reference_context_item_timed(
        &self,
        turn_context: &TurnContext,
        mut timings: Option<&mut crate::session::codex_runtime::SessionInitTimings>,
    ) {
        let total_started = timings.as_ref().map(|_| std::time::Instant::now());
        let build_started = timings.as_ref().map(|_| std::time::Instant::now());
        let assembled = self
            .build_initial_context_with_overrides(turn_context, None, None)
            .await;
        if let (Some(timings), Some(started)) = (timings.as_deref_mut(), build_started) {
            timings.initial_context_build = Some(started.elapsed());
        }
        // The six laps below are contiguous: each starts where the previous one
        // ended, and the last ends right before `initial_context` is recorded.
        // Together with `initial_context_build` they tile the whole call, so
        // their sum reconstructs `initial_context`. Every clock is read only
        // when the sink is present (tracing on).
        let display_clone_started = timings.as_ref().map(|_| std::time::Instant::now());
        let initialization_event = EventMsg::ItemCompleted(ItemCompletedEvent {
            thread_id: self.conversation_id,
            turn_id: turn_context.sub_id.clone(),
            item: TurnItem::InjectedContext(assembled.display_item.clone()),
            completed_at_ms: now_unix_timestamp_ms(),
        });
        if let (Some(timings), Some(started)) = (timings.as_deref_mut(), display_clone_started) {
            timings.initial_context_display_clone = Some(started.elapsed());
        }
        let turn_item_started = timings.as_ref().map(|_| std::time::Instant::now());
        let mut turn_context_item = turn_context.to_turn_context_item();
        turn_context_item.user_instructions = assembled.user_instructions.combined();
        if let Some(role) = assembled.agent_role_instructions.as_ref()
            && !developer_instructions_contains_section(
                turn_context_item.developer_instructions.as_deref(),
                &role.instructions,
            )
        {
            append_developer_instructions_section(
                &mut turn_context_item.developer_instructions,
                role.instructions.clone(),
            );
        }
        turn_context_item.init_context_snapshot = Some(assembled.snapshot);
        if let (Some(timings), Some(started)) = (timings.as_deref_mut(), turn_item_started) {
            timings.initial_context_turn_item = Some(started.elapsed());
        }
        let context_items = assembled.response_items;
        let record_items_started = timings.as_ref().map(|_| std::time::Instant::now());
        if !context_items.is_empty() {
            self.record_conversation_items(turn_context, &context_items)
                .await;
        }
        if let (Some(timings), Some(started)) = (timings.as_deref_mut(), record_items_started) {
            timings.initial_context_record_items = Some(started.elapsed());
        }
        let persist_started = timings.as_ref().map(|_| std::time::Instant::now());
        self.persist_rollout_items(&[
            RolloutItem::TurnContext(turn_context_item.clone()),
            RolloutItem::EventMsg(initialization_event.clone()),
        ])
        .await;
        if let (Some(timings), Some(started)) = (timings.as_deref_mut(), persist_started) {
            timings.initial_context_persist = Some(started.elapsed());
        }
        let deliver_started = timings.as_ref().map(|_| std::time::Instant::now());
        self.deliver_event_raw(Event {
            id: turn_context.sub_id.clone(),
            msg: initialization_event,
        })
        .await;
        if let (Some(timings), Some(started)) = (timings.as_deref_mut(), deliver_started) {
            timings.initial_context_deliver = Some(started.elapsed());
        }

        let set_reference_started = timings.as_ref().map(|_| std::time::Instant::now());
        let mut state = self.state.lock().await;
        state.set_reference_context_item(Some(turn_context_item));
        if let (Some(timings), Some(started)) = (timings.as_deref_mut(), set_reference_started) {
            timings.initial_context_set_reference = Some(started.elapsed());
        }
        if let (Some(timings), Some(started)) = (timings, total_started) {
            timings.initial_context = Some(started.elapsed());
        }
    }

    /// Whether an earlier record already owns the full sections for this
    /// prepared display identity.
    ///
    /// The display store intentionally slims every stored `TurnContext` payload
    /// (see `DisplayRolloutItems`), so it cannot answer this by scanning. Instead
    /// the store records the fact at append time, before slimming, and rebuilds
    /// it from the full replay on cold resume and rollback. The bootstrap turn
    /// (initialization, compaction, tools audit, or a legacy identity synthesized
    /// on resume) is the one that persists the full payload; every later turn
    /// sees it here and persists the identity only.
    async fn has_durable_full_prepared_display(
        &self,
        item: &protocol::protocol::TurnContextItem,
    ) -> bool {
        let Some(prepared_id) = item
            .init_context_snapshot
            .as_ref()
            .and_then(|snapshot| snapshot.prepared_display_item.as_ref())
            .map(|display| display.id.as_str())
        else {
            return false;
        };
        self.display_rollout_items
            .lock()
            .await
            .has_durable_full_prepared(prepared_id)
    }

    /// Persist the exact provider-facing tools before the first ordinary
    /// sampling dispatch. Existing durable facts win on retry or reload.
    pub(crate) async fn persist_initial_tools_before_dispatch(
        &self,
        turn_context: &TurnContext,
        prepared_tools_json: &[serde_json::Value],
        cancellation_token: &CancellationToken,
    ) -> ProtocolResult<()> {
        // The tool audit is a durable record of the exact provider-facing tool
        // definitions. A session without a live persistence backend (for
        // example an ephemeral guardian-review session) has nowhere to write
        // that record, and the audit is not a precondition for dispatch:
        // failing here aborted every ordinary turn of such a session. Skip the
        // audit entirely, which is exactly the behavior before the audit was
        // introduced.
        if self.live_thread().is_none() {
            return Ok(());
        }
        let tools_json = serde_json::to_string_pretty(prepared_tools_json).map_err(|err| {
            ProtocolErr::Fatal(format!(
                "failed to serialize prepared-context tool audit: {err}"
            ))
        })?;
        let mut reference_context_item = {
            let state = self.state.lock().await;
            state.reference_context_item()
        };
        let prepared_display_id = reference_context_item
            .as_ref()
            .and_then(|item| item.init_context_snapshot.as_ref())
            .and_then(|snapshot| snapshot.prepared_display_item.as_ref())
            .map(|context| context.id.clone());
        let (preloaded_prepared_fact, sibling_compaction_boundary_fact) =
            if let Some(initialization_id) = prepared_display_id.as_deref() {
                self.prepared_dispatch_display_facts(initialization_id).await?
            } else {
                (None, None)
            };
        let sibling_compaction_boundary =
            sibling_compaction_boundary_fact
                .as_ref()
                .and_then(|fact| match &fact.item {
                    RolloutItem::EventMsg(EventMsg::ItemCompleted(ItemCompletedEvent {
                        item: TurnItem::InjectedContext(context),
                        ..
                    })) => Some(context.clone()),
                    _ => None,
                });
        let mut existing_local_tool_section = None;
        let mut standalone_compaction_tools = None;
        let mut upgrade_tools_to_current = false;
        let mut item = if let Some(snapshot) = reference_context_item
            .as_mut()
            .and_then(|item| item.init_context_snapshot.as_mut())
        {
            // Rollouts written before structured initialization boundaries retain the exact
            // legacy section text but omit the typed display identity. Use the same deterministic
            // compatibility projection as live/cold thread reads so the later durable audit keeps
            // the identity already shown to clients.
            if snapshot.prepared_display_item.is_none() {
                crate::legacy_init_context::ensure_legacy_init_context_snapshot(snapshot);
            }
            let Some(mut context) = snapshot.prepared_display_item.clone() else {
                // The tool audit is a durable record, not a precondition for
                // dispatch. A persisted session restored from a rollout that
                // predates structured init-context identity (e.g. threads older
                // than the identity migration) has no auditable display item and
                // no way to synthesize one. Hard-failing here aborted every
                // ordinary turn of such a session, so skip the audit like the
                // no-live-thread path above. Never fabricate an identity: a
                // synthetic id would record a section the model/UI never saw.
                debug!(
                    thread_id = %self.conversation_id,
                    "skipping prepared-context tool audit: no stable display identity"
                );
                return Ok(());
            };
            if context.kind == Some(InjectedContextKind::CompactionBoundary)
                && context.injection_reason.as_deref() != Some("compaction")
            {
                return Err(ProtocolErr::DurableCheckpointFailed(
                    "prepared compaction boundary has invalid canonical audit metadata".to_string(),
                ));
            }
            // Attach the `MCP Servers` section (if this thread recorded one) to
            // the prepared initialization audit, so a single durable record
            // owns both. The section text is the exact model-visible message
            // recorded this turn, so model and UI share one render. An existing
            // section is left untouched (idempotent across retries and resume).
            if matches!(
                context.kind,
                Some(InjectedContextKind::Initialization | InjectedContextKind::CompactionBoundary)
            ) && !context
                .sections
                .iter()
                .any(|section| section.kind == "mcpServers")
                && let Some(text) = self.recorded_mcp_servers_section_text().await
            {
                append_mcp_servers_display_section(&mut context, text);
            }
            let tool_sections = context
                .sections
                .iter()
                .enumerate()
                .filter(|(_, section)| section.kind == "tools")
                .collect::<Vec<_>>();
            if tool_sections.len() > 1 {
                return Err(ProtocolErr::DurableCheckpointFailed(
                    "prepared-context audit contains duplicate Tools sections".to_string(),
                ));
            }
            if let Some((index, section)) = tool_sections.first() {
                let expected_order = *index as u32;
                if context.kind == Some(InjectedContextKind::CompactionBoundary)
                    && !canonical_tools_section_is_self_consistent(
                        &context.id,
                        *index,
                        section,
                        "compactionBoundary",
                    )
                {
                    return Err(ProtocolErr::DurableCheckpointFailed(
                        "prepared compaction boundary has invalid canonical Tools audit data"
                            .to_string(),
                    ));
                }
                let Some(order) = section.order else {
                    return Err(ProtocolErr::DurableCheckpointFailed(
                        "prepared-context Tools section is missing its stable order".to_string(),
                    ));
                };
                let expected_id = format!("{}:{expected_order}", context.id);
                if order != expected_order || section.id.as_deref() != Some(expected_id.as_str()) {
                    return Err(ProtocolErr::DurableCheckpointFailed(
                        "prepared-context Tools section has a mismatched stable identity"
                            .to_string(),
                    ));
                }
                existing_local_tool_section = Some((**section).clone());
            } else if context.kind == Some(InjectedContextKind::CompactionBoundary) {
                standalone_compaction_tools = Some(
                    compaction_tools_display_item_for_boundary(&context.id, prepared_tools_json)
                        .map_err(|err| {
                            ProtocolErr::Fatal(format!(
                                "failed to serialize compact tool audit: {err}"
                            ))
                        })?,
                );
            } else if let Some(boundary) = sibling_compaction_boundary.as_ref() {
                if boundary.kind != Some(InjectedContextKind::CompactionBoundary)
                    || boundary.injection_reason.as_deref() != Some("compaction")
                {
                    return Err(ProtocolErr::DurableCheckpointFailed(
                        "latest compaction boundary has invalid canonical audit metadata"
                            .to_string(),
                    ));
                }
                let boundary_tool_sections = boundary
                    .sections
                    .iter()
                    .enumerate()
                    .filter(|(_, section)| section.kind == "tools")
                    .collect::<Vec<_>>();
                match boundary_tool_sections.as_slice() {
                    [] => {
                        standalone_compaction_tools = Some(
                            compaction_tools_display_item_for_boundary(
                                &boundary.id,
                                prepared_tools_json,
                            )
                            .map_err(|err| {
                                ProtocolErr::Fatal(format!(
                                    "failed to serialize compact tool audit: {err}"
                                ))
                            })?,
                        );
                    }
                    [(index, section)] => {
                        if !canonical_tools_section_is_self_consistent(
                            &boundary.id,
                            *index,
                            section,
                            "compactionBoundary",
                        ) {
                            return Err(ProtocolErr::DurableCheckpointFailed(
                                "latest compaction boundary has invalid canonical Tools audit data"
                                    .to_string(),
                            ));
                        }
                    }
                    _ => {
                        return Err(ProtocolErr::DurableCheckpointFailed(
                            "latest compaction boundary contains duplicate Tools sections"
                                .to_string(),
                        ));
                    }
                }
            } else {
                let order = context.sections.len() as u32;
                let tool_section = InjectedContextSection {
                    id: Some(format!("{}:{order}", context.id)),
                    kind: "tools".to_string(),
                    channel: Some("developer".to_string()),
                    placement: Some("initialContext".to_string()),
                    order: Some(order),
                    label: "Tools".to_string(),
                    text: tools_json.clone(),
                    structured: Some(InitContextStructured::Tools {
                        tools: tool_facts(prepared_tools_json),
                    }),
                };
                context.sections.push(tool_section);
                context.preview = format!(
                    "{} context sections and {} tool specifications captured at initialization",
                    context.sections.len().saturating_sub(1),
                    prepared_tools_json.len()
                );
            }
            snapshot.prepared_display_item = Some(context.clone());
            if let Some(assembly) = snapshot.assembly.as_mut() {
                assembly.injection_reason = context.injection_reason.clone();
                // The prepared display item owns the sections; the envelope keeps
                // identity only so the payload is not persisted twice.
                assembly.sections = Vec::new();
            }
            TurnItem::InjectedContext(context)
        } else {
            // No reference init-context snapshot at all (e.g. a resumed legacy
            // thread whose last TurnContext carried none). The audit is not a
            // dispatch precondition, so skip it rather than abort the turn.
            debug!(
                thread_id = %self.conversation_id,
                "skipping prepared-context tool audit: no init-context snapshot"
            );
            return Ok(());
        };
        let item_id = match &item {
            TurnItem::InjectedContext(context) => context.id.clone(),
            _ => unreachable!("prepared-context audit is always injected context"),
        };
        let mut preserved_display_turn_id = None;
        // Legacy snapshots acquire an identity only during normalization above,
        // so they still need their first read here. Never reuse for another ID.
        let prepared_fact = if prepared_display_id.as_deref() == Some(item_id.as_str()) {
            preloaded_prepared_fact
        } else {
            self.prepared_display_fact(&item_id).await?
        };
        if let Some(display_fact) = prepared_fact {
            let persisted_context = match &display_fact.item {
                RolloutItem::EventMsg(EventMsg::ItemCompleted(ItemCompletedEvent {
                    item: TurnItem::InjectedContext(context),
                    ..
                })) => context.clone(),
                _ => {
                    return Err(ProtocolErr::DurableCheckpointFailed(
                        "matching prepared-context display fact is not an ItemCompleted event"
                            .to_string(),
                    ));
                }
            };
            let persisted_tool_sections = persisted_context
                .sections
                .iter()
                .enumerate()
                .filter(|(_, section)| section.kind == "tools")
                .collect::<Vec<_>>();
            let persisted_fact_requires_tools_upgrade = match persisted_tool_sections.as_slice() {
                [(persisted_index, persisted_tool_section)] => {
                    let expected_order = *persisted_index as u32;
                    let Some(order) = persisted_tool_section.order else {
                        return Err(ProtocolErr::DurableCheckpointFailed(
                            "persisted prepared-context Tools section is missing its stable order"
                                .to_string(),
                        ));
                    };
                    let expected_id = format!("{}:{expected_order}", persisted_context.id);
                    if order != expected_order
                        || persisted_tool_section.id.as_deref() != Some(expected_id.as_str())
                    {
                        return Err(ProtocolErr::DurableCheckpointFailed(
                            "persisted prepared-context Tools section has a mismatched stable identity"
                                .to_string(),
                        ));
                    }
                    if existing_local_tool_section
                        .as_ref()
                        .is_some_and(|section| section != *persisted_tool_section)
                    {
                        return Err(ProtocolErr::DurableCheckpointFailed(
                            "matching prepared-context fact has different canonical Tools audit data"
                                .to_string(),
                        ));
                    }
                    // A durable record from before the `MCP Servers` section
                    // existed has the Tools audit but no MCP section. If this
                    // thread has since recorded one, upgrade instead of
                    // installing the older fact and dropping the section from
                    // the display projection.
                    let expected_has_mcp_section = matches!(
                        &item,
                        TurnItem::InjectedContext(context)
                            if context
                                .sections
                                .iter()
                                .any(|section| section.kind == "mcpServers")
                    );
                    let persisted_has_mcp_section = persisted_context
                        .sections
                        .iter()
                        .any(|section| section.kind == "mcpServers");
                    if expected_has_mcp_section && !persisted_has_mcp_section {
                        // The durable fact predates the `MCP Servers` section.
                        // Rewrite its Tools audit from this dispatch's current
                        // tool set so the upgrade can never persist a stale
                        // catalog captured by an earlier attempt.
                        upgrade_tools_to_current = true;
                        standalone_compaction_tools = None;
                        true
                    } else {
                        standalone_compaction_tools = None;
                        false
                    }
                }
                [] if standalone_compaction_tools.is_some()
                    || sibling_compaction_boundary.is_some() =>
                {
                    false
                }
                [] if persisted_context.kind == Some(InjectedContextKind::Initialization) => {
                    let TurnItem::InjectedContext(expected_context) = &item else {
                        unreachable!("prepared-context audit is always injected context");
                    };
                    let mut expected_baseline = expected_context.clone();
                    // The `MCP Servers` section is added after the initial
                    // context is recorded (once the turn's tool listing has
                    // settled MCP startup), so the durable pre-Tools baseline
                    // legitimately predates it. Strip it here for the same
                    // reason the Tools audit itself is stripped: it is not part
                    // of the baseline being compared.
                    expected_baseline
                        .sections
                        .retain(|section| section.kind != "tools" && section.kind != "mcpServers");
                    let mut preview_labels = Vec::new();
                    for section in &expected_baseline.sections {
                        if !preview_labels.contains(&section.label) {
                            preview_labels.push(section.label.clone());
                        }
                        if preview_labels.len() == 3 {
                            break;
                        }
                    }
                    expected_baseline.preview = preview_labels.join(" • ");
                    if persisted_context != expected_baseline {
                        return Err(ProtocolErr::DurableCheckpointFailed(
                            "matching initialization fact conflicts with its canonical pre-Tools baseline"
                                .to_string(),
                        ));
                    }
                    true
                }
                _ => {
                    return Err(ProtocolErr::DurableCheckpointFailed(
                        "matching prepared-context fact must contain exactly one Tools section"
                            .to_string(),
                    ));
                }
            };
            if !persisted_fact_requires_tools_upgrade {
                if let Some(snapshot) = reference_context_item
                    .as_mut()
                    .and_then(|item| item.init_context_snapshot.as_mut())
                {
                    snapshot.prepared_display_item = Some(persisted_context.clone());
                    if let Some(assembly) = snapshot.assembly.as_mut() {
                        assembly.injection_reason = persisted_context.injection_reason.clone();
                        // The prepared display item owns the sections; the envelope
                        // keeps identity only so the payload is not persisted twice.
                        assembly.sections = Vec::new();
                    }
                }
                let Some(live_thread) = self.live_thread() else {
                    return Err(ProtocolErr::DurableCheckpointFailed(
                        "matching prepared-context fact has no live persistence backend to prove flush"
                            .to_string(),
                    ));
                };
                retry_dispatch_durability(cancellation_token, || live_thread.flush()).await?;
                if let Some(reference_context_item) = reference_context_item.clone() {
                    let mut state = self.state.lock().await;
                    state.set_reference_context_item(Some(reference_context_item));
                }
                let had_live_fact = self
                    .install_canonical_prepared_display_fact(&item_id, &display_fact.item, Some(&turn_context.sub_id))
                    .await;
                if !had_live_fact
                    && let RolloutItem::EventMsg(completed @ EventMsg::ItemCompleted(_)) =
                        display_fact.item
                {
                    let EventMsg::ItemCompleted(completed_event) = &completed else {
                        unreachable!("guarded by ItemCompleted pattern");
                    };
                    self.deliver_event_raw(Event {
                        id: completed_event.turn_id.clone(),
                        msg: completed,
                    })
                    .await;
                }
                if let Some(boundary_fact) = sibling_compaction_boundary_fact {
                    let boundary_id = completed_injected_context_id(&boundary_fact.item)
                        .expect("sibling compaction fact is injected context")
                        .to_string();
                    let had_live_boundary = self
                        .install_canonical_prepared_display_fact(&boundary_id, &boundary_fact.item, Some(&turn_context.sub_id))
                        .await;
                    if !had_live_boundary
                        && let RolloutItem::EventMsg(completed @ EventMsg::ItemCompleted(_)) =
                            boundary_fact.item
                    {
                        let EventMsg::ItemCompleted(completed_event) = &completed else {
                            unreachable!("guarded by ItemCompleted pattern");
                        };
                        self.deliver_event_raw(Event {
                            id: completed_event.turn_id.clone(),
                            msg: completed,
                        })
                        .await;
                    }
                }
                if let Some(compaction_tools) = standalone_compaction_tools {
                    self.persist_compaction_tools_for_boundary(
                        turn_context,
                        compaction_tools,
                        cancellation_token,
                    )
                    .await?;
                }
                return Ok(());
            }
            preserved_display_turn_id = match &display_fact.item {
                RolloutItem::EventMsg(EventMsg::ItemCompleted(event)) => {
                    Some(event.turn_id.clone())
                }
                _ => None,
            };
        }
        if let Some(existing_tool_section) = existing_local_tool_section.as_ref() {
            let expected_structured = InitContextStructured::Tools {
                tools: tool_facts(prepared_tools_json),
            };
            let differs = existing_tool_section.text != tools_json
                || existing_tool_section.structured.as_ref() != Some(&expected_structured);
            if differs {
                // On the `MCP Servers` upgrade path the in-memory Tools audit
                // may have been captured by an earlier attempt, so a legitimate
                // tool-catalog change is expected. Rewrite the Tools section
                // from this dispatch's current tool set instead of rejecting
                // it. Outside that path a mismatch is still a real conflict.
                if !upgrade_tools_to_current {
                    return Err(ProtocolErr::DurableCheckpointFailed(
                        "unpersisted prepared-context Tools section has different audit data"
                            .to_string(),
                    ));
                }
                if let TurnItem::InjectedContext(context) = &mut item
                    && let Some(section) = context
                        .sections
                        .iter_mut()
                        .find(|section| section.kind == "tools")
                {
                    section.text = tools_json.clone();
                    section.structured = Some(expected_structured);
                    // The durable `TurnContext` and the in-memory reference
                    // carry their own clone of this prepared display item. Keep
                    // them in lockstep with the rewritten `ItemCompleted`,
                    // otherwise the next turn's audit compares the stale Tools
                    // section and hard-fails.
                    if let Some(snapshot) = reference_context_item
                        .as_mut()
                        .and_then(|item| item.init_context_snapshot.as_mut())
                    {
                        snapshot.prepared_display_item = Some(context.clone());
                    }
                }
            }
        }
        let completed = EventMsg::ItemCompleted(ItemCompletedEvent {
            thread_id: self.conversation_id,
            turn_id: preserved_display_turn_id.unwrap_or_else(|| turn_context.sub_id.clone()),
            item,
            completed_at_ms: now_unix_timestamp_ms(),
        });
        let rollout_item = RolloutItem::EventMsg(completed.clone());
        let Some(live_thread) = self.live_thread() else {
            return Err(ProtocolErr::DurableCheckpointFailed(
                "session has no persistence backend for prepared-context tool audit".to_string(),
            ));
        };
        let mut durable_items = Vec::with_capacity(2);
        if let Some(reference_context_item) = reference_context_item.clone() {
            durable_items.push(RolloutItem::TurnContext(reference_context_item));
        }
        durable_items.push(rollout_item.clone());
        live_thread
            .append_items(&durable_items)
            .await
            .map_err(|err| {
                ProtocolErr::DurableCheckpointFailed(format!(
                    "failed to append prepared-context tool audit before dispatch: {err}"
                ))
            })?;
        retry_dispatch_durability(cancellation_token, || live_thread.flush()).await?;
        self.install_canonical_prepared_display_fact(&item_id, &rollout_item, Some(&turn_context.sub_id))
            .await;
        if let Some(reference_context_item) = reference_context_item {
            let mut state = self.state.lock().await;
            state.set_reference_context_item(Some(reference_context_item));
        }
        self.deliver_event_raw(Event {
            id: turn_context.sub_id.clone(),
            msg: completed,
        })
        .await;
        if let Some(compaction_tools) = standalone_compaction_tools {
            self.persist_compaction_tools_for_boundary(
                turn_context,
                compaction_tools,
                cancellation_token,
            )
            .await?;
        }
        Ok(())
    }

    async fn persist_compaction_tools_for_boundary(
        &self,
        turn_context: &TurnContext,
        item: TurnItem,
        cancellation_token: &CancellationToken,
    ) -> ProtocolResult<()> {
        let TurnItem::InjectedContext(expected_context) = &item else {
            unreachable!("compaction tools audit is always injected context");
        };
        let item_id = expected_context.id.clone();
        if let Some(display_fact) = self.prepared_display_fact(&item_id).await? {
            let persisted_context = match &display_fact.item {
                RolloutItem::EventMsg(EventMsg::ItemCompleted(ItemCompletedEvent {
                    item: TurnItem::InjectedContext(context),
                    ..
                })) => context,
                _ => {
                    return Err(ProtocolErr::DurableCheckpointFailed(
                        "matching compact Tools fact is not an ItemCompleted event".to_string(),
                    ));
                }
            };
            let [persisted_tool_section] = persisted_context.sections.as_slice() else {
                return Err(ProtocolErr::DurableCheckpointFailed(
                    "matching compact Tools fact must contain exactly one Tools section"
                        .to_string(),
                ));
            };
            if persisted_context.kind != Some(InjectedContextKind::CompactionTools)
                || persisted_context.injection_reason.as_deref() != Some("compaction")
                || !canonical_tools_section_is_self_consistent(
                    &persisted_context.id,
                    0,
                    persisted_tool_section,
                    "compactionBoundary",
                )
            {
                return Err(ProtocolErr::DurableCheckpointFailed(
                    "matching compact Tools fact has invalid canonical audit data".to_string(),
                ));
            }
            let Some(live_thread) = self.live_thread() else {
                return Err(ProtocolErr::DurableCheckpointFailed(
                    "matching compact Tools fact has no live persistence backend to prove flush"
                        .to_string(),
                ));
            };
            loop {
                tokio::select! {
                    _ = cancellation_token.cancelled() => return Err(ProtocolErr::TurnAborted),
                    result = live_thread.flush() => match result {
                        Ok(()) => break,
                        Err(err) => {
                            warn!(
                                item_id,
                                "failed to prove matching compact Tools fact durable; retrying flush: {err}"
                            );
                            tokio::time::sleep(Duration::from_millis(100)).await;
                        }
                    }
                }
            }
            let had_live_fact = self
                .install_canonical_prepared_display_fact(&item_id, &display_fact.item, Some(&turn_context.sub_id))
                .await;
            if !had_live_fact
                && let RolloutItem::EventMsg(completed @ EventMsg::ItemCompleted(_)) =
                    display_fact.item
            {
                self.deliver_event_raw(Event {
                    id: turn_context.sub_id.clone(),
                    msg: completed,
                })
                .await;
            }
            return Ok(());
        }

        let completed = EventMsg::ItemCompleted(ItemCompletedEvent {
            thread_id: self.conversation_id,
            turn_id: turn_context.sub_id.clone(),
            item,
            completed_at_ms: now_unix_timestamp_ms(),
        });
        let rollout_item = RolloutItem::EventMsg(completed.clone());
        let Some(live_thread) = self.live_thread() else {
            return Err(ProtocolErr::DurableCheckpointFailed(
                "session has no persistence backend for compact Tools audit".to_string(),
            ));
        };
        live_thread
            .append_items(std::slice::from_ref(&rollout_item))
            .await
            .map_err(|err| {
                ProtocolErr::DurableCheckpointFailed(format!(
                    "failed to append compact Tools audit before dispatch: {err}"
                ))
            })?;
        loop {
            tokio::select! {
                _ = cancellation_token.cancelled() => return Err(ProtocolErr::TurnAborted),
                result = live_thread.flush() => match result {
                    Ok(()) => break,
                    Err(err) => {
                        warn!(
                            item_id,
                            "failed to flush compact Tools audit before dispatch; retrying without appending again: {err}"
                        );
                        tokio::time::sleep(Duration::from_millis(100)).await;
                    }
                }
            }
        }
        self.append_display_rollout_items(std::slice::from_ref(&rollout_item))
            .await;
        self.deliver_event_raw(Event {
            id: turn_context.sub_id.clone(),
            msg: completed,
        })
        .await;
        Ok(())
    }

    pub(crate) async fn record_token_usage_info(
        &self,
        turn_context: &TurnContext,
        token_usage: Option<&TokenUsage>,
        reasoning_included: Option<bool>,
    ) {
        if let Some(token_usage) = token_usage {
            let token_info = {
                let mut state = self.state.lock().await;
                state
                    .update_token_info_from_usage(token_usage, turn_context.model_context_window());
                // Bind even unknown coverage to this successful usage; a failed
                // attempt or completion without usage must not replace it.
                state.set_server_reasoning_coverage(reasoning_included);
                state.token_info()
            };
            if let Some(token_info) = token_info.as_ref() {
                for contributor in self.services.extensions.token_usage_contributors() {
                    contributor.on_token_usage(
                        &self.services.session_extension_data,
                        &self.services.thread_extension_data,
                        turn_context.extension_data.as_ref(),
                        token_info,
                    );
                }
            }
        }
    }

    pub(crate) async fn recompute_token_usage(&self, turn_context: &TurnContext) {
        if !self.recompute_token_usage_state(turn_context).await {
            return;
        }
        self.send_token_count_event(turn_context).await;
    }

    pub(crate) async fn recompute_token_usage_state(&self, turn_context: &TurnContext) -> bool {
        let base_instructions = self.get_base_instructions().await;
        {
            let mut state = self.state.lock().await;
            let Some(estimated_total_tokens) = state
                .history
                .estimate_token_count_with_base_instructions(&base_instructions)
            else {
                return false;
            };
            let mut info = state.token_info().unwrap_or(TokenUsageInfo {
                total_token_usage: TokenUsage::default(),
                last_token_usage: TokenUsage::default(),
                model_context_window: None,
            });

            info.last_token_usage = TokenUsage {
                input_tokens: 0,
                cached_input_tokens: 0,
                output_tokens: 0,
                reasoning_output_tokens: 0,
                total_tokens: estimated_total_tokens.max(0),
            };

            if let Some(model_context_window) = turn_context.model_context_window() {
                info.model_context_window = Some(model_context_window);
            }

            state.set_recomputed_token_info(info);
        }
        true
    }

    pub(crate) async fn update_rate_limits(
        &self,
        turn_context: &TurnContext,
        new_rate_limits: RateLimitSnapshot,
    ) {
        self.record_rate_limits_info(new_rate_limits).await;
        self.send_token_count_event(turn_context).await;
    }

    pub(crate) async fn record_rate_limits_info(&self, new_rate_limits: RateLimitSnapshot) {
        {
            let mut state = self.state.lock().await;
            state.set_rate_limits(new_rate_limits);
        }
    }

    pub(crate) async fn mcp_dependency_prompted(&self) -> HashSet<String> {
        let state = self.state.lock().await;
        state.mcp_dependency_prompted()
    }

    pub(crate) async fn record_mcp_dependency_prompted<I>(&self, names: I)
    where
        I: IntoIterator<Item = String>,
    {
        let mut state = self.state.lock().await;
        state.record_mcp_dependency_prompted(names);
    }

    pub async fn dependency_env(&self) -> HashMap<String, String> {
        let state = self.state.lock().await;
        state.dependency_env()
    }

    pub async fn set_dependency_env(&self, values: HashMap<String, String>) {
        let mut state = self.state.lock().await;
        state.set_dependency_env(values);
    }

    pub(crate) async fn send_token_count_event(&self, turn_context: &TurnContext) {
        let (info, rate_limits) = {
            let state = self.state.lock().await;
            state.token_info_and_rate_limits()
        };
        let event = EventMsg::TokenCount(TokenCountEvent { info, rate_limits, cache_usage: None });
        self.send_event(turn_context, event).await;
        // Legacy token publication tolerates persistence failures. Cache facts
        // require their own checked barrier before they may be published.
        self.publish_cache_usage(&turn_context.sub_id).await;
        self.send_thread_context_usage_event(turn_context).await;
    }

    pub(crate) async fn send_thread_context_usage_event(&self, turn_context: &TurnContext) {
        let usage = {
            let mut state = self.state.lock().await;
            state.history.set_reasoning_content_replay(
                turn_context.prepared_model_provider_request.capabilities.replay_reasoning_content,
            );
            // Shares the per-item byte table with `usage_snapshot`, so a turn
            // that follows a read (or vice versa) does not re-serialize history.
            state.history.ensure_item_byte_costs();
            let mut usage = crate::context_usage::build_thread_context_usage_with_byte_costs(
                &state.history,
                turn_context,
                &state.thread_skills(),
                state.compact_replacement_history_len(),
            );
            let retain_reasoning = matches!(
                turn_context.provider.info().wire_api,
                model_service_api::WireApi::Responses
            );
            let estimate = state.history.token_usage_estimate_with_byte_costs(
                state.server_reasoning_coverage(),
                retain_reasoning,
                Some(state.history.item_byte_costs()),
                Some(state.history.item_wire_byte_costs()),
            );
            crate::context_usage::set_compact_budget_observation(
                &mut usage, estimate.total_tokens, turn_context.model_context_window(),
            );
            usage
        };
        self.send_event(
            turn_context,
            EventMsg::ThreadContextUsageUpdated(ThreadContextUsageUpdatedEvent { usage }),
        )
        .await;
    }

    pub(crate) async fn set_total_tokens_full(&self, turn_context: &TurnContext) {
        if let Some(context_window) = turn_context.model_context_window() {
            let mut state = self.state.lock().await;
            state.set_token_usage_full(context_window);
        }
        self.send_token_count_event(turn_context).await;
    }

    pub(crate) async fn record_response_item_and_emit_turn_item(
        &self,
        turn_context: &TurnContext,
        response_item: ResponseItem,
    ) {
        // Add to conversation history and persist response item to rollout.
        self.record_conversation_items(turn_context, std::slice::from_ref(&response_item))
            .await;

        // Derive a turn item and emit lifecycle events if applicable.
        if let Some(item) = parse_turn_item(&response_item) {
            self.emit_turn_item_started(turn_context, &item).await;
            self.emit_turn_item_completed(turn_context, item).await;
        }
    }

    pub(crate) async fn record_user_prompt_and_emit_turn_item(
        &self,
        turn_context: &TurnContext,
        input: &[UserInput],
        response_item: ResponseItem,
        model_input_provenance: protocol::items::ModelInputProvenance,
    ) {
        // Persist the user message to history, but emit the turn item from `UserInput` so
        // UI-only `text_elements` are preserved. `ResponseItem::Message` does not carry
        // those spans, and `record_response_item_and_emit_turn_item` would drop them.
        self.record_conversation_items(turn_context, std::slice::from_ref(&response_item))
            .await;
        let turn_item = TurnItem::UserMessage(UserMessageItem::with_model_input_provenance(
            input,
            model_input_provenance,
        ));
        self.emit_turn_item_started(turn_context, &turn_item).await;
        self.emit_turn_item_completed(turn_context, turn_item).await;
        self.ensure_rollout_materialized().await;
    }
}

pub(crate) fn response_item_id(item: &ResponseItem) -> Option<&str> {
    match item {
        ResponseItem::CommandWait { id, .. }
        | ResponseItem::CommandWriteStdin { id, .. }
        | ResponseItem::CodeModeCellNotification { id, .. }
        | ResponseItem::CommandExecutionNotification { id, .. }
        | ResponseItem::WorkflowRunProgress { id, .. }
        | ResponseItem::EventCommandEvent { id, .. }
        | ResponseItem::EventDrivenTool { id, .. }
        | ResponseItem::ThreadGoalUpdate { id, .. }
        | ResponseItem::InterAgentCommunication { id, .. } => id.as_deref(),
        _ => None,
    }
}

fn rollout_item_contains_retracted_preview(
    item: &RolloutItem,
    retraction: &protocol::protocol::ItemRetractedEvent,
) -> bool {
    let contains_id = |item_id: &str| retraction.item_ids.iter().any(|id| id == item_id);
    match item {
        RolloutItem::EventMsg(EventMsg::ItemStarted(event)) => {
            event.turn_id == retraction.turn_id && contains_id(&event.item.id())
        }
        RolloutItem::EventMsg(EventMsg::AgentMessageContentDelta(event)) => {
            event.turn_id == retraction.turn_id && contains_id(&event.item_id)
        }
        RolloutItem::EventMsg(EventMsg::PlanDelta(event)) => {
            event.turn_id == retraction.turn_id && contains_id(&event.item_id)
        }
        RolloutItem::EventMsg(EventMsg::ReasoningContentDelta(event)) => {
            event.turn_id == retraction.turn_id && contains_id(&event.item_id)
        }
        RolloutItem::EventMsg(EventMsg::ReasoningRawContentDelta(event)) => {
            event.turn_id == retraction.turn_id && contains_id(&event.item_id)
        }
        RolloutItem::EventMsg(EventMsg::AgentReasoningSectionBreak(event)) => {
            event.turn_id == retraction.turn_id && contains_id(&event.item_id)
        }
        RolloutItem::EventMsg(EventMsg::PatchApplyUpdated(event)) => {
            event.turn_id == retraction.turn_id && contains_id(&event.call_id)
        }
        RolloutItem::EventMsg(EventMsg::WebSearchBegin(event)) => {
            event.turn_id == retraction.turn_id && contains_id(&event.call_id)
        }
        RolloutItem::EventMsg(EventMsg::ImageGenerationBegin(event)) => {
            event.turn_id == retraction.turn_id && contains_id(&event.call_id)
        }
        _ => false,
    }
}

fn is_display_only_response_item(item: &ResponseItem) -> bool {
    matches!(item, ResponseItem::CommandExecutionNotification { .. })
}

fn copy_safe_disabled_workflow_root_for_display(
    workflow_root: &std::path::Path,
    project_root: &std::path::Path,
) -> Option<(tempfile::TempDir, std::path::PathBuf)> {
    let canonical_project_root = std::fs::canonicalize(project_root).ok()?;
    let workflow_root_meta = std::fs::symlink_metadata(workflow_root).ok()?;
    if !workflow_root_meta.is_dir() || workflow_root_meta.file_type().is_symlink() {
        return None;
    }
    canonical_path_within_root(workflow_root, &canonical_project_root)?;

    let temp_root = tempfile::tempdir().ok()?;
    let copied_root = temp_root.path().join("workflows");
    std::fs::create_dir_all(&copied_root).ok()?;

    for entry in std::fs::read_dir(workflow_root).ok()? {
        let entry = entry.ok()?;
        let source_path = entry.path();
        let file_type = entry.file_type().ok()?;
        if !file_type.is_dir() || file_type.is_symlink() {
            continue;
        }

        if canonical_path_within_root(&source_path, &canonical_project_root).is_none() {
            continue;
        }

        let destination = copied_root.join(entry.file_name());
        if copy_directory_without_symlinks(&source_path, &destination, &canonical_project_root)
            .is_err()
        {
            let _ = std::fs::remove_dir_all(&destination);
        }
    }

    Some((temp_root, copied_root))
}

fn copy_directory_without_symlinks(
    source: &std::path::Path,
    destination: &std::path::Path,
    canonical_project_root: &std::path::Path,
) -> std::io::Result<()> {
    std::fs::create_dir_all(destination)?;
    for entry in std::fs::read_dir(source)? {
        let entry = entry?;
        let source_path = entry.path();
        let destination_path = destination.join(entry.file_name());
        let metadata = std::fs::symlink_metadata(&source_path)?;
        let file_type = metadata.file_type();
        if file_type.is_symlink() {
            return Err(std::io::Error::other("symlink not allowed"));
        }
        if file_type.is_dir() {
            if canonical_path_within_root(&source_path, canonical_project_root).is_none() {
                return Err(std::io::Error::other("directory escapes project root"));
            }
            copy_directory_without_symlinks(
                &source_path,
                &destination_path,
                canonical_project_root,
            )?;
            continue;
        }
        if !file_type.is_file() {
            continue;
        }

        if canonical_path_within_root(&source_path, canonical_project_root).is_none() {
            return Err(std::io::Error::other("file escapes project root"));
        }
        std::fs::copy(&source_path, &destination_path)?;
    }
    Ok(())
}

fn canonical_path_within_root(
    path: &std::path::Path,
    canonical_project_root: &std::path::Path,
) -> Option<std::path::PathBuf> {
    let canonical_path = std::fs::canonicalize(path).ok()?;
    canonical_path
        .starts_with(canonical_project_root)
        .then_some(canonical_path)
}

#[cfg(test)]
mod retraction_tests {
    use super::*;
    use protocol::models::FunctionCallOutputBody;
    use protocol::models::FunctionCallOutputPayload;
    use protocol::protocol::AgentReasoningSectionBreakEvent;
    use protocol::protocol::ImageGenerationBeginEvent;
    use protocol::protocol::PatchApplyUpdatedEvent;
    use protocol::protocol::ReasoningContentDeltaEvent;
    use protocol::protocol::ThreadSkill;
    use protocol::protocol::ThreadSkillKind;
    use protocol::protocol::ThreadSkillsUpdatedEvent;
    use protocol::protocol::UserMessageEvent;
    use protocol::protocol::WebSearchBeginEvent;

    #[test]
    fn preview_retraction_does_not_match_same_provider_id_from_earlier_attempt() {
        let first_id = "provider-id-attempt-first";
        let second_id = "provider-id-attempt-second";
        let retraction = protocol::protocol::ItemRetractedEvent {
            thread_id: protocol::ThreadId::new(),
            turn_id: "turn-1".to_string(),
            item_ids: vec![second_id.to_string()],
        };
        let previews = [
            RolloutItem::EventMsg(EventMsg::ReasoningContentDelta(
                ReasoningContentDeltaEvent {
                    thread_id: "thread-1".to_string(),
                    turn_id: "turn-1".to_string(),
                    item_id: first_id.to_string(),
                    delta: "keep reasoning".to_string(),
                    summary_index: 0,
                },
            )),
            RolloutItem::EventMsg(EventMsg::AgentReasoningSectionBreak(
                AgentReasoningSectionBreakEvent {
                    turn_id: "turn-1".to_string(),
                    item_id: first_id.to_string(),
                    summary_index: 0,
                },
            )),
            RolloutItem::EventMsg(EventMsg::PatchApplyUpdated(PatchApplyUpdatedEvent {
                call_id: first_id.to_string(),
                turn_id: "turn-1".to_string(),
                changes: std::collections::HashMap::new(),
            })),
            RolloutItem::EventMsg(EventMsg::WebSearchBegin(WebSearchBeginEvent {
                call_id: first_id.to_string(),
                turn_id: "turn-1".to_string(),
            })),
            RolloutItem::EventMsg(EventMsg::ImageGenerationBegin(ImageGenerationBeginEvent {
                call_id: first_id.to_string(),
                turn_id: "turn-1".to_string(),
                arguments: serde_json::Value::Null,
            })),
        ];

        assert!(
            previews
                .iter()
                .all(|item| !rollout_item_contains_retracted_preview(item, &retraction))
        );
    }

    #[tokio::test]
    async fn live_snapshot_retraction_preserves_preview_from_earlier_attempt() {
        let (session, _) = crate::session::tests::make_session_and_context().await;
        let preview = |item_id: &str, delta: &str| {
            RolloutItem::EventMsg(EventMsg::ReasoningContentDelta(
                ReasoningContentDeltaEvent {
                    thread_id: "thread-1".to_string(),
                    turn_id: "turn-1".to_string(),
                    item_id: item_id.to_string(),
                    delta: delta.to_string(),
                    summary_index: 0,
                },
            ))
        };
        let first = preview("provider-id-attempt-first", "keep first");
        let second = preview("provider-id-attempt-second", "discard second");
        session
            .append_compact_checkpoint_display_items(&[
                RolloutItem::Compacted(CompactedItem {
                    message: "checkpoint".into(),
                    replacement_history: Some(vec![]),
                    visible_replacement_history_len: Some(0),
                }),
                first.clone(),
                second,
            ])
            .await;
        session
            .append_display_rollout_items(&[RolloutItem::EventMsg(EventMsg::ItemRetracted(
                protocol::protocol::ItemRetractedEvent {
                    thread_id: session.conversation_id,
                    turn_id: "turn-1".to_string(),
                    item_ids: vec!["provider-id-attempt-second".to_string()],
                },
            ))])
            .await;

        assert_eq!(session.display_rollout_items.lock().await.materializations(), (0, 0));
        let snapshot = session.live_display_snapshot().await;
        assert!(snapshot.items.iter().any(|item| {
            matches!(
                item.as_ref(),
                RolloutItem::EventMsg(EventMsg::ReasoningContentDelta(event))
                    if event.item_id == "provider-id-attempt-first"
                        && event.delta == "keep first"
            )
        }));
        assert!(!format!("{:?}", snapshot.items).contains("discard second"));
    }

    #[tokio::test]
    async fn owned_display_append_moves_large_tool_output_payload() {
        let (session, _) = crate::session::tests::make_session_and_context().await;
        let output = "x".repeat(1024 * 1024);
        let output_ptr = output.as_ptr();
        let item = RolloutItem::ResponseItem(ResponseItem::FunctionCallOutput {
            call_id: "large-output".to_string(),
            output: FunctionCallOutputPayload::from_text(output),
        });

        session.append_display_rollout_items_owned(vec![item]).await;

        let display_items = session.display_rollout_items.lock().await;
        let RolloutItem::ResponseItem(ResponseItem::FunctionCallOutput { output, .. }) =
            display_items.stored_items().last().expect("display item")
        else {
            panic!("expected function call output");
        };
        let FunctionCallOutputBody::Text(output) = &output.body else {
            panic!("expected text output");
        };
        assert_eq!(output.len(), 1024 * 1024);
        assert_eq!(output.as_ptr(), output_ptr);
        assert!(output.bytes().all(|byte| byte == b'x'));
    }

    #[tokio::test]
    #[expect(clippy::await_holding_invalid_type, reason = "test deliberately holds the lock across the await to exercise concurrent behaviour")]
    async fn owned_display_append_matches_borrowed_retraction_and_presentation() {
        let (borrowed_session, _) = crate::session::tests::make_session_and_context().await;
        let (owned_session, _) = crate::session::tests::make_session_and_context().await;
        let preview = |item_id: &str, delta: &str| {
            RolloutItem::EventMsg(EventMsg::ReasoningContentDelta(
                ReasoningContentDeltaEvent {
                    thread_id: "thread-1".to_string(),
                    turn_id: "turn-1".to_string(),
                    item_id: item_id.to_string(),
                    delta: delta.to_string(),
                    summary_index: 0,
                },
            ))
        };
        let initial = [
            preview("keep", "keep preview"),
            preview("retract", "discard preview"),
        ];
        borrowed_session
            .append_display_rollout_items(&initial)
            .await;
        owned_session.append_display_rollout_items(&initial).await;

        let update = vec![
            RolloutItem::EventMsg(EventMsg::ItemRetracted(
                protocol::protocol::ItemRetractedEvent {
                    thread_id: borrowed_session.conversation_id,
                    turn_id: "turn-1".to_string(),
                    item_ids: vec!["retract".to_string()],
                },
            )),
            RolloutItem::EventMsg(EventMsg::UserMessage(UserMessageEvent {
                message: "updated preview".to_string(),
                images: None,
                local_images: Vec::new(),
                skills: Vec::new(),
                text_elements: Vec::new(),
            })),
        ];
        borrowed_session.append_display_rollout_items(&update).await;
        owned_session
            .append_display_rollout_items_owned(update)
            .await;

        let borrowed_items = borrowed_session.display_rollout_items.lock().await;
        let owned_items = owned_session.display_rollout_items.lock().await;
        assert_eq!(
            serde_json::to_value(borrowed_items.to_vec()).expect("serialize borrowed display items"),
            serde_json::to_value(owned_items.to_vec()).expect("serialize owned display items")
        );
        drop(borrowed_items);
        drop(owned_items);
        let borrowed_presentation = borrowed_session.display_presentation.lock().await;
        let owned_presentation = owned_session.display_presentation.lock().await;
        assert_eq!(borrowed_presentation.preview, owned_presentation.preview);
        assert_eq!(borrowed_presentation.name, owned_presentation.name);
        assert_eq!(borrowed_presentation.skills, owned_presentation.skills);
    }

    #[tokio::test]
    #[expect(clippy::await_holding_invalid_type, reason = "test deliberately holds the lock across the await to exercise concurrent behaviour")]
    async fn display_replacement_moves_items_and_rebuilds_live_fields() {
        let (session, _) = crate::session::tests::make_session_and_context().await;
        session
            .append_display_rollout_items(&[RolloutItem::EventMsg(EventMsg::UserMessage(
                UserMessageEvent {
                    message: "stale preview".to_string(),
                    images: None,
                    local_images: Vec::new(),
                    skills: Vec::new(),
                    text_elements: Vec::new(),
                },
            ))])
            .await;
        {
            let mut presentation = session.display_presentation.lock().await;
            presentation.name = Some("preserved name".to_string());
            presentation.updated_at = 0;
        }

        let output = "x".repeat(1024 * 1024);
        let output_ptr = output.as_ptr();
        let skills = vec![ThreadSkill {
            name: "replacement-skill".to_string(),
            path: "/tmp/replacement-skill/SKILL.md".to_string(),
            kind: ThreadSkillKind::Explicit,
        }];
        let replacement = vec![
            RolloutItem::EventMsg(EventMsg::UserMessage(UserMessageEvent {
                message: "replacement preview".to_string(),
                images: None,
                local_images: Vec::new(),
                skills: Vec::new(),
                text_elements: Vec::new(),
            })),
            RolloutItem::ResponseItem(ResponseItem::FunctionCallOutput {
                call_id: "large-output".to_string(),
                output: FunctionCallOutputPayload::from_text(output),
            }),
            RolloutItem::EventMsg(EventMsg::ThreadSkillsUpdated(ThreadSkillsUpdatedEvent {
                skills: skills.clone(),
            })),
        ];

        session.replace_display_rollout_items(replacement).await;

        let display_items = session.display_rollout_items.lock().await;
        assert_eq!(display_items.len(), 3);
        assert!(matches!(
            display_items.stored_at(0).expect("first item"),
            RolloutItem::EventMsg(EventMsg::UserMessage(event))
                if event.message == "replacement preview"
        ));
        let RolloutItem::ResponseItem(ResponseItem::FunctionCallOutput { output, .. }) =
            display_items.stored_at(1).expect("second item")
        else {
            panic!("expected function call output");
        };
        let FunctionCallOutputBody::Text(output) = &output.body else {
            panic!("expected text output");
        };
        assert_eq!(output.as_ptr(), output_ptr);
        assert_eq!(output.len(), 1024 * 1024);
        assert!(matches!(
            display_items.stored_at(2).expect("third item"),
            RolloutItem::EventMsg(EventMsg::ThreadSkillsUpdated(event))
                if event.skills == skills
        ));
        drop(display_items);

        let presentation = session.display_presentation.lock().await;
        assert_eq!(presentation.preview, "replacement preview");
        assert_eq!(presentation.skills, skills);
        assert_eq!(presentation.name.as_deref(), Some("preserved name"));
        assert!(presentation.updated_at > 0);
        drop(presentation);

        let state = session.state.lock().await;
        assert_eq!(state.thread_skills(), skills);
    }
}

#[cfg(test)]
mod legacy_delivery_tests {
    use super::*;
    use protocol::items::AgentMessageContent;
    use protocol::items::AgentMessageItem;

    #[test]
    fn initial_context_build_laps_are_inert_when_disabled() {
        // A normal install must not read the clock: every lap stays None and no
        // timestamp is taken when the performance-timings gate is off.
        let mut laps = InitialContextBuildLaps::start(false);
        assert!(!laps.enabled);
        assert!(laps.total_started.is_none());
        assert!(laps.lap_started.is_none());
        assert!(laps.lap().is_none());
        assert!(laps.state_lock.is_none());
        assert!(laps.mcp_list.is_none());
        assert!(laps.mcp_tools.is_none());

        // When enabled, a lap both records the elapsed segment and restarts the
        // boundary, and total_started is captured for the summary.
        let mut enabled = InitialContextBuildLaps::start(true);
        assert!(enabled.total_started.is_some());
        assert!(enabled.lap_started.is_some());
        assert!(enabled.lap().is_some());
    }

    #[tokio::test]
    async fn derived_agent_message_alias_is_delivery_only() {
        let (session, turn_context, rx) =
            crate::session::tests::make_session_and_context_with_rx().await;
        let text = "## Current Goal\n\nKeep this ordinary assistant text.";
        for index in 1..=3 {
            let item_id = format!("agent-message-{index}");
            let typed = EventMsg::ItemCompleted(ItemCompletedEvent {
                thread_id: session.conversation_id,
                turn_id: turn_context.sub_id.clone(),
                item: TurnItem::AgentMessage(AgentMessageItem {
                    id: item_id.clone(),
                    content: vec![AgentMessageContent::Text {
                        text: text.to_string(),
                    }],
                    phase: None,
                    memory_citation: None,
                }),
                completed_at_ms: index,
            });

            session.send_event(&turn_context, typed).await;

            let delivered = rx.recv().await.expect("typed event").msg;
            assert!(matches!(
                delivered,
                EventMsg::ItemCompleted(ref event)
                    if event.turn_id == turn_context.sub_id
                        && matches!(
                            &event.item,
                            TurnItem::AgentMessage(message) if message.id == item_id
                        )
            ));
            assert!(matches!(
                rx.recv().await.expect("legacy compatibility event").msg,
                EventMsg::AgentMessage(ref event) if event.message == text
            ));
        }
        assert!(rx.try_recv().is_err());

        let snapshot = session.live_display_snapshot().await;
        assert_eq!(
            snapshot
                .items
                .iter()
                .filter(|item| matches!(
                    item.as_ref(),
                    RolloutItem::EventMsg(EventMsg::ItemCompleted(event))
                        if matches!(
                            &event.item,
                            TurnItem::AgentMessage(message)
                                if [
                                    "agent-message-1",
                                    "agent-message-2",
                                    "agent-message-3",
                                ]
                                .contains(&message.id.as_str())
                        )
                ))
                .count(),
            3,
            "typed messages with identical summary-like text must each remain visible once"
        );
        assert!(
            snapshot
                .items
                .iter()
                .all(|item| !matches!(item.as_ref(), RolloutItem::EventMsg(EventMsg::AgentMessage(_)))),
            "derived legacy alias must not enter live display history"
        );
    }
}
