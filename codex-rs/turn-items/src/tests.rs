use super::AssistantMessageStreamParsers;
use super::PlanModeStreamAction;
use super::PlanModeStreamState;
use super::ProposedPlanSegment;
use super::injected_context_item_from_response_items;
use super::last_assistant_message_from_item;
use super::parse_turn_item;
use super::strip_hidden_assistant_markup;
use pretty_assertions::assert_eq;
use protocol::AgentPath;
use protocol::event_command::EventCommandEvent;
use protocol::event_command::EventCommandEventKind;
use protocol::event_driven_tool::EventDrivenToolTrigger;
use protocol::items::AgentMessageContent;
use protocol::items::AgentMessageItem;
use protocol::items::HookPromptFragment;
use protocol::items::TurnItem;
use protocol::items::WebSearchItem;
use protocol::items::build_hook_prompt_message;
use protocol::models::ContentItem;
use protocol::models::DEFAULT_IMAGE_DETAIL;
use protocol::models::ReasoningItemContent;
use protocol::models::ReasoningItemReasoningSummary;
use protocol::models::ResponseItem;
use protocol::models::WebSearchAction;
use protocol::protocol::AgentStatus;
use protocol::protocol::InterAgentCommunication;
use protocol::protocol::InterAgentOperation;
use protocol::user_input::UserInput;

#[test]
fn assistant_message_stream_parsers_can_be_seeded_from_output_item_added_text() {
    let mut parsers = AssistantMessageStreamParsers::new(/*plan_mode*/ false);
    let item_id = "msg-1";

    let seeded = parsers.seed_item_text(item_id, "hello <oai-mem-citation>doc");
    let parsed = parsers.parse_delta(item_id, "1</oai-mem-citation> world");
    let tail = parsers.finish_item(item_id);

    assert_eq!(seeded.visible_text, "hello ");
    assert_eq!(seeded.citations, Vec::<String>::new());
    assert_eq!(parsed.visible_text, " world");
    assert_eq!(parsed.citations, vec!["doc1".to_string()]);
    assert_eq!(tail.visible_text, "");
    assert_eq!(tail.citations, Vec::<String>::new());
}

#[test]
fn assistant_message_stream_parsers_seed_buffered_prefix_stays_out_of_finish_tail() {
    let mut parsers = AssistantMessageStreamParsers::new(/*plan_mode*/ false);
    let item_id = "msg-1";

    let seeded = parsers.seed_item_text(item_id, "hello <oai-mem-");
    let parsed = parsers.parse_delta(item_id, "citation>doc</oai-mem-citation> world");
    let tail = parsers.finish_item(item_id);

    assert_eq!(seeded.visible_text, "hello ");
    assert_eq!(seeded.citations, Vec::<String>::new());
    assert_eq!(parsed.visible_text, " world");
    assert_eq!(parsed.citations, vec!["doc".to_string()]);
    assert_eq!(tail.visible_text, "");
    assert_eq!(tail.citations, Vec::<String>::new());
}

#[test]
fn assistant_message_stream_parsers_seed_plan_parser_across_added_and_delta_boundaries() {
    let mut parsers = AssistantMessageStreamParsers::new(/*plan_mode*/ true);
    let item_id = "msg-1";

    let seeded = parsers.seed_item_text(item_id, "Intro\n<proposed");
    let parsed = parsers.parse_delta(item_id, "_plan>\n- step\n</proposed_plan>\nOutro");
    let tail = parsers.finish_item(item_id);

    assert_eq!(seeded.visible_text, "Intro\n");
    assert_eq!(
        seeded.plan_segments,
        vec![ProposedPlanSegment::Normal("Intro\n".to_string())]
    );
    assert_eq!(parsed.visible_text, "Outro");
    assert_eq!(
        parsed.plan_segments,
        vec![
            ProposedPlanSegment::ProposedPlanStart,
            ProposedPlanSegment::ProposedPlanDelta("- step\n".to_string()),
            ProposedPlanSegment::ProposedPlanEnd,
            ProposedPlanSegment::Normal("Outro".to_string()),
        ]
    );
    assert_eq!(tail.visible_text, "");
    assert!(tail.plan_segments.is_empty());
}

fn assistant_output_text(text: &str) -> ResponseItem {
    ResponseItem::Message {
        id: Some("msg-1".to_string()),
        role: "assistant".to_string(),
        content: vec![ContentItem::OutputText {
            text: text.to_string(),
        }],
        phase: None,
    }
}

fn context_message(role: &str, text: &str) -> ResponseItem {
    ResponseItem::Message {
        id: None,
        role: role.to_string(),
        content: vec![ContentItem::InputText {
            text: text.to_string(),
        }],
        phase: None,
    }
}

fn agent_message_item(id: &str, text: &str) -> AgentMessageItem {
    AgentMessageItem {
        id: id.to_string(),
        content: vec![AgentMessageContent::Text {
            text: text.to_string(),
        }],
        phase: None,
        memory_citation: None,
    }
}

fn agent_message_visible_text(item: &AgentMessageItem) -> String {
    item.content
        .iter()
        .map(|entry| match entry {
            AgentMessageContent::Text { text } => text.as_str(),
        })
        .collect()
}

#[test]
fn ordinary_markdown_and_html_fences_stay_agent_message_text() {
    let text = "Here is markdown.\n\n```html\n<section>plain code</section>\n```";
    let item = TurnItem::AgentMessage(agent_message_item("msg-1", text));

    let TurnItem::AgentMessage(message) = item else {
        panic!("expected ordinary message");
    };
    assert_eq!(agent_message_visible_text(&message), text);
}

#[test]
fn marker_looking_text_stays_visible_in_streaming() {
    let mut parsers = AssistantMessageStreamParsers::new(/*plan_mode*/ false);
    let item_id = "msg-1";
    let start = "before <<<MORPHEUS_ARTIFACT {\"title\":\"Demo\",\"mime_type\":\"text/html\"}>>>";
    let end = "<p>visible</p><<<END_MORPHEUS_ARTIFACT>>> after";

    let seeded = parsers.seed_item_text(item_id, start);
    let parsed = parsers.parse_delta(item_id, end);
    let tail = parsers.finish_item(item_id);

    assert_eq!(seeded.visible_text, start);
    assert_eq!(parsed.visible_text, end);
    assert_eq!(tail.visible_text, "");
}

#[test]
fn marker_looking_text_stays_visible_after_hidden_markup_stripping() {
    let text = "before <<<MORPHEUS_ARTIFACT {\"title\":\"Demo\"}>>>content<<<END_MORPHEUS_ARTIFACT>>> after";

    assert_eq!(strip_hidden_assistant_markup(text, false), text);
}

#[test]
fn plan_mode_stream_buffers_leading_whitespace_until_agent_text() {
    let mut state = PlanModeStreamState::new("turn-1");
    state.stage_agent_message_item(
        "msg-1".to_string(),
        TurnItem::AgentMessage(agent_message_item("msg-1", "")),
    );

    let leading = state.handle_segments(
        "msg-1",
        vec![ProposedPlanSegment::Normal("  \n".to_string())],
    );
    assert!(leading.is_empty());

    let actions = state.handle_segments(
        "msg-1",
        vec![ProposedPlanSegment::Normal("hello".to_string())],
    );

    assert_eq!(actions.len(), 2);
    match &actions[0] {
        PlanModeStreamAction::TurnItemStarted(TurnItem::AgentMessage(item)) => {
            assert_eq!(item.id, "msg-1");
        }
        _ => panic!("expected agent message start action"),
    }
    match &actions[1] {
        PlanModeStreamAction::AgentMessageDelta { item_id, delta } => {
            assert_eq!(item_id, "msg-1");
            assert_eq!(delta, "  \nhello");
        }
        _ => panic!("expected agent message delta action"),
    }
}

#[test]
fn plan_mode_stream_starts_delta_and_completes_plan_from_final_message() {
    let mut state = PlanModeStreamState::new("turn-1");

    let actions = state.handle_segments(
        "msg-1",
        vec![ProposedPlanSegment::ProposedPlanDelta(
            "- step\n".to_string(),
        )],
    );

    assert_eq!(actions.len(), 2);
    match &actions[0] {
        PlanModeStreamAction::TurnItemStarted(TurnItem::Plan(item)) => {
            assert_eq!(item.id, "turn-1-plan");
            assert_eq!(item.text, "");
        }
        _ => panic!("expected plan start action"),
    }
    match &actions[1] {
        PlanModeStreamAction::PlanDelta { item_id, delta } => {
            assert_eq!(item_id, "turn-1-plan");
            assert_eq!(delta, "- step\n");
        }
        _ => panic!("expected plan delta action"),
    }

    let complete_actions = state.complete_plan_from_message(&assistant_output_text(
        "<proposed_plan>\n- step\n</proposed_plan>",
    ));

    assert_eq!(complete_actions.len(), 1);
    match &complete_actions[0] {
        PlanModeStreamAction::TurnItemCompleted(TurnItem::Plan(item)) => {
            assert_eq!(item.id, "turn-1-plan");
            assert_eq!(item.text, "- step\n");
        }
        _ => panic!("expected plan completion action"),
    }
}

#[test]
fn plan_mode_stream_scopes_provisional_plan_ids_per_sampling_attempt() {
    let mut first = PlanModeStreamState::new_scoped("turn-1", Some("attempt-1"));
    let mut second = PlanModeStreamState::new_scoped("turn-1", Some("attempt-2"));

    let first_actions = first.handle_segments(
        "msg-1",
        vec![ProposedPlanSegment::ProposedPlanDelta("first".to_string())],
    );
    let second_actions = second.handle_segments(
        "msg-2",
        vec![ProposedPlanSegment::ProposedPlanDelta("second".to_string())],
    );

    assert!(matches!(
        &first_actions[0],
        PlanModeStreamAction::TurnItemStarted(TurnItem::Plan(item))
            if item.id == "turn-1-plan-attempt-1"
    ));
    assert!(matches!(
        &second_actions[0],
        PlanModeStreamAction::TurnItemStarted(TurnItem::Plan(item))
            if item.id == "turn-1-plan-attempt-2"
    ));
}

#[test]
fn plan_mode_stream_suppresses_empty_pending_agent_message() {
    let mut state = PlanModeStreamState::new("turn-1");
    state.stage_agent_message_item(
        "msg-1".to_string(),
        TurnItem::AgentMessage(agent_message_item("msg-1", "")),
    );

    let actions = state.complete_turn_item(
        TurnItem::AgentMessage(agent_message_item("msg-1", " \n")),
        /*previously_active_item*/ None,
    );

    assert!(actions.is_empty());
}

#[test]
fn last_assistant_message_from_item_strips_citations_and_plan_blocks() {
    let item = assistant_output_text(
        "before<oai-mem-citation>doc1</oai-mem-citation>\n<proposed_plan>\n- x\n</proposed_plan>\nafter",
    );

    let message = last_assistant_message_from_item(&item, /*plan_mode*/ true)
        .expect("assistant text should remain after stripping");

    assert_eq!(message, "before\nafter");
}

#[test]
fn last_assistant_message_from_item_returns_none_for_citation_only_message() {
    let item = assistant_output_text("<oai-mem-citation>doc1</oai-mem-citation>");

    assert_eq!(
        last_assistant_message_from_item(&item, /*plan_mode*/ false),
        None
    );
}

#[test]
fn last_assistant_message_from_item_returns_none_for_plan_only_hidden_message() {
    let item = assistant_output_text("<proposed_plan>\n- x\n</proposed_plan>");

    assert_eq!(
        last_assistant_message_from_item(&item, /*plan_mode*/ true),
        None
    );
}

#[test]
fn parses_user_message_with_text_and_two_images() {
    let img1 = "https://example.com/one.png".to_string();
    let img2 = "https://example.com/two.jpg".to_string();

    let item = ResponseItem::Message {
        id: None,
        role: "user".to_string(),
        content: vec![
            ContentItem::InputText {
                text: "Hello world".to_string(),
            },
            ContentItem::InputImage {
                image_url: img1.clone(),
                detail: Some(DEFAULT_IMAGE_DETAIL),
            },
            ContentItem::InputImage {
                image_url: img2.clone(),
                detail: Some(DEFAULT_IMAGE_DETAIL),
            },
        ],
        phase: None,
    };

    let turn_item = parse_turn_item(&item).expect("expected user message turn item");

    match turn_item {
        TurnItem::UserMessage(user) => {
            let expected_content = vec![
                UserInput::Text {
                    text: "Hello world".to_string(),
                    text_elements: Vec::new(),
                },
                UserInput::Image {
                    image_url: img1,
                    attachment_id: None,
                },
                UserInput::Image {
                    image_url: img2,
                    attachment_id: None,
                },
            ];
            assert_eq!(user.content, expected_content);
        }
        other => panic!("expected TurnItem::UserMessage, got {other:?}"),
    }
}

#[test]
fn skips_local_image_label_text() {
    let image_url = "data:image/png;base64,abc".to_string();
    let label = protocol::models::local_image_open_tag_text(/*label_number*/ 1);
    let user_text = "Please review this image.".to_string();

    let item = ResponseItem::Message {
        id: None,
        role: "user".to_string(),
        content: vec![
            ContentItem::InputText { text: label },
            ContentItem::InputImage {
                image_url: image_url.clone(),
                detail: Some(DEFAULT_IMAGE_DETAIL),
            },
            ContentItem::InputText {
                text: "</image>".to_string(),
            },
            ContentItem::InputText {
                text: user_text.clone(),
            },
        ],
        phase: None,
    };

    let turn_item = parse_turn_item(&item).expect("expected user message turn item");

    match turn_item {
        TurnItem::UserMessage(user) => {
            let expected_content = vec![
                UserInput::Image {
                    image_url,
                    attachment_id: None,
                },
                UserInput::Text {
                    text: user_text,
                    text_elements: Vec::new(),
                },
            ];
            assert_eq!(user.content, expected_content);
        }
        other => panic!("expected TurnItem::UserMessage, got {other:?}"),
    }
}

#[test]
fn parses_assistant_message_input_text_for_backward_compatibility() {
    let item = ResponseItem::Message {
        id: None,
        role: "assistant".to_string(),
        content: vec![ContentItem::InputText {
            text: "author: /root\nrecipient: /root/worker\nother_recipients: []\nContent: continue"
                .to_string(),
        }],
        phase: None,
    };

    let turn_item = parse_turn_item(&item).expect("expected assistant message turn item");

    match turn_item {
        TurnItem::AgentMessage(message) => {
            let rendered = message
                .content
                .into_iter()
                .map(|content| {
                    let AgentMessageContent::Text { text } = content;
                    text
                })
                .collect::<Vec<_>>();
            assert_eq!(
                rendered,
                vec![
                    "author: /root\nrecipient: /root/worker\nother_recipients: []\nContent: continue"
                        .to_string()
                ]
            );
        }
        other => panic!("expected TurnItem::AgentMessage, got {other:?}"),
    }
}

#[test]
fn parses_typed_event_driven_tool_as_typed_turn_item() {
    let trigger = EventDrivenToolTrigger {
        tool: "process_exit_subscribe".to_string(),
        title: "Process exited".to_string(),
        text: "Session 42 exited with code 0".to_string(),
    };
    let item = ResponseItem::EventDrivenTool {
        id: Some("event-1".to_string()),
        trigger,
    };

    let turn_item = parse_turn_item(&item).expect("expected event-driven tool turn item");

    match turn_item {
        TurnItem::EventDrivenTool(event_driven_tool) => {
            assert_eq!(event_driven_tool.id, "event-1");
            assert_eq!(event_driven_tool.tool, "process_exit_subscribe");
            assert_eq!(event_driven_tool.title, "Process exited");
            assert_eq!(event_driven_tool.text, "Session 42 exited with code 0");
        }
        other => panic!("expected TurnItem::EventDrivenTool, got {other:?}"),
    }
}

#[test]
fn keeps_event_driven_tool_marker_as_user_message() {
    let trigger = EventDrivenToolTrigger {
        tool: "process_exit_subscribe".to_string(),
        title: "Process exited".to_string(),
        text: "Session 42 exited with code 0".to_string(),
    };
    let text = trigger.render_message_text();
    let item = ResponseItem::Message {
        id: Some("event-1".to_string()),
        role: "user".to_string(),
        content: vec![ContentItem::InputText { text: text.clone() }],
        phase: None,
    };

    let turn_item = parse_turn_item(&item).expect("expected user message turn item");

    match turn_item {
        TurnItem::UserMessage(user) => {
            assert_eq!(
                user.content,
                vec![UserInput::Text {
                    text,
                    text_elements: Vec::new(),
                }]
            );
        }
        other => panic!("expected TurnItem::UserMessage, got {other:?}"),
    }
}

#[test]
fn parses_typed_inter_agent_item_as_typed_turn_item() {
    let communication = InterAgentCommunication::new(
        AgentPath::try_from("/root/worker").expect("agent path"),
        AgentPath::root(),
        Vec::new(),
        "completed".to_string(),
        InterAgentOperation::ChildCompletion,
    )
    .with_status(AgentStatus::Completed(Some("done".to_string())));
    let item = ResponseItem::InterAgentCommunication {
        id: Some("collab-1".to_string()),
        communication: communication.clone(),
    };

    let turn_item = parse_turn_item(&item).expect("expected collab turn item");

    match turn_item {
        TurnItem::CollabAgentMessage(collab) => {
            assert_eq!(collab.id, "collab-1");
            assert_eq!(collab.communication, communication);
        }
        other => panic!("expected TurnItem::CollabAgentMessage, got {other:?}"),
    }
}

#[test]
fn keeps_inter_agent_json_assistant_message_as_agent_message() {
    let communication = InterAgentCommunication::new(
        AgentPath::try_from("/root/worker").expect("agent path"),
        AgentPath::root(),
        Vec::new(),
        "completed".to_string(),
        InterAgentOperation::ChildCompletion,
    );
    let text = serde_json::to_string(&communication).expect("serialize communication");
    let item = ResponseItem::Message {
        id: Some("agent-1".to_string()),
        role: "assistant".to_string(),
        content: vec![ContentItem::OutputText { text: text.clone() }],
        phase: None,
    };

    let turn_item = parse_turn_item(&item).expect("expected agent message turn item");

    match turn_item {
        TurnItem::AgentMessage(agent) => {
            assert_eq!(agent.id, "agent-1");
            let rendered = agent
                .content
                .into_iter()
                .map(|content| {
                    let AgentMessageContent::Text { text } = content;
                    text
                })
                .collect::<Vec<_>>();
            assert_eq!(rendered, vec![text]);
        }
        other => panic!("expected TurnItem::AgentMessage, got {other:?}"),
    }
}

#[test]
fn skips_unnamed_image_label_text() {
    let image_url = "data:image/png;base64,abc".to_string();
    let label = protocol::models::image_open_tag_text();
    let user_text = "Please review this image.".to_string();

    let item = ResponseItem::Message {
        id: None,
        role: "user".to_string(),
        content: vec![
            ContentItem::InputText { text: label },
            ContentItem::InputImage {
                image_url: image_url.clone(),
                detail: Some(DEFAULT_IMAGE_DETAIL),
            },
            ContentItem::InputText {
                text: protocol::models::image_close_tag_text(),
            },
            ContentItem::InputText {
                text: user_text.clone(),
            },
        ],
        phase: None,
    };

    let turn_item = parse_turn_item(&item).expect("expected user message turn item");

    match turn_item {
        TurnItem::UserMessage(user) => {
            let expected_content = vec![
                UserInput::Image {
                    image_url,
                    attachment_id: None,
                },
                UserInput::Text {
                    text: user_text,
                    text_elements: Vec::new(),
                },
            ];
            assert_eq!(user.content, expected_content);
        }
        other => panic!("expected TurnItem::UserMessage, got {other:?}"),
    }
}

#[test]
fn skips_attachment_image_label_text() {
    let image_url = "data:image/png;base64,abc".to_string();
    let user_text = "Please review this image.".to_string();
    let attachment_id = "img-0123456789abcdef0123456789abcdef";

    let item = ResponseItem::Message {
        id: None,
        role: "user".to_string(),
        content: vec![
            ContentItem::InputText {
                text: protocol::models::image_open_tag_text_with_attachment_id(attachment_id),
            },
            ContentItem::InputImage {
                image_url: image_url.clone(),
                detail: Some(DEFAULT_IMAGE_DETAIL),
            },
            ContentItem::InputText {
                text: protocol::models::image_close_tag_text(),
            },
            ContentItem::InputText {
                text: user_text.clone(),
            },
        ],
        phase: None,
    };

    let turn_item = parse_turn_item(&item).expect("expected user message turn item");

    match turn_item {
        TurnItem::UserMessage(user) => {
            let expected_content = vec![
                UserInput::Image {
                    image_url,
                    attachment_id: Some(attachment_id.to_string()),
                },
                UserInput::Text {
                    text: user_text,
                    text_elements: Vec::new(),
                },
            ];
            assert_eq!(user.content, expected_content);
        }
        other => panic!("expected TurnItem::UserMessage, got {other:?}"),
    }
}

#[test]
fn parses_event_command_event_as_distinct_turn_item() {
    let event = EventCommandEvent {
        subscription_id: "sub-command".to_string(),
        kind: EventCommandEventKind::Output,
        label: Some("build log".to_string()),
        command: "tail -f /tmp/build.log".to_string(),
        cwd: Some("/repo".to_string()),
        line: Some("changed:/tmp/build.log".to_string()),
        sequence: Some(1),
        exit_code: None,
        signal: None,
        message: None,
        truncated: false,
        created_at: 1,
    };
    let item = ResponseItem::EventCommandEvent {
        id: Some("event-command-event-1".to_string()),
        event: event.clone(),
    };

    let turn_item = parse_turn_item(&item).expect("expected event command turn item");

    match turn_item {
        TurnItem::EventCommandEvent(event_item) => {
            assert_eq!(event_item.id, "event-command-event-1");
            assert_eq!(event_item.event, event);
        }
        other => panic!("expected TurnItem::EventCommandEvent, got {other:?}"),
    }
}

#[test]
fn keeps_event_command_marker_as_user_message() {
    let event = EventCommandEvent {
        subscription_id: "sub-command".to_string(),
        kind: EventCommandEventKind::Output,
        label: Some("build log".to_string()),
        command: "tail -f /tmp/build.log".to_string(),
        cwd: Some("/repo".to_string()),
        line: Some("changed:/tmp/build.log".to_string()),
        sequence: Some(1),
        exit_code: None,
        signal: None,
        message: None,
        truncated: false,
        created_at: 1,
    };
    let mut item = event.to_response_item();
    let ResponseItem::Message { content, .. } = &item else {
        panic!("expected event command provider formatting to produce a message");
    };
    let text = match content.as_slice() {
        [ContentItem::InputText { text }] => text.clone(),
        other => panic!("expected one input text item, got {other:?}"),
    };
    if let ResponseItem::Message { id, .. } = &mut item {
        *id = Some("event-command-event-1".to_string());
    }

    let turn_item = parse_turn_item(&item).expect("expected user message turn item");

    match turn_item {
        TurnItem::UserMessage(user) => {
            assert_eq!(
                user.content,
                vec![UserInput::Text {
                    text,
                    text_elements: Vec::new(),
                }]
            );
        }
        other => panic!("expected TurnItem::UserMessage, got {other:?}"),
    }
}

#[test]
fn parses_event_command_event_without_id_using_stable_event_id() {
    let event = EventCommandEvent {
        subscription_id: "sub-command".to_string(),
        kind: EventCommandEventKind::Exited,
        label: Some("build log".to_string()),
        command: "cargo test".to_string(),
        cwd: Some("/repo".to_string()),
        line: None,
        sequence: None,
        exit_code: Some(0),
        signal: None,
        message: Some("done".to_string()),
        truncated: false,
        created_at: 1,
    };
    let item = ResponseItem::EventCommandEvent {
        id: None,
        event: event.clone(),
    };

    let turn_item = parse_turn_item(&item).expect("expected event command turn item");

    match turn_item {
        TurnItem::EventCommandEvent(event_item) => {
            assert_eq!(event_item.id, event.stable_item_id());
            assert_eq!(event_item.event, event);
        }
        other => panic!("expected TurnItem::EventCommandEvent, got {other:?}"),
    }
}

#[test]
fn skips_user_instructions_and_env() {
    let items = vec![
            ResponseItem::Message {
                id: None,
                role: "user".to_string(),
                content: vec![ContentItem::InputText {
                    text: "# Instructions for test_directory\n\n<INSTRUCTIONS>\ntest_text\n</INSTRUCTIONS>".to_string(),
                }],
            phase: None,
            },
            ResponseItem::Message {
                id: None,
                role: "user".to_string(),
                content: vec![ContentItem::InputText {
                    text: "<environment_context>test_text</environment_context>".to_string(),
                }],
            phase: None,
            },
            ResponseItem::Message {
                id: None,
                role: "user".to_string(),
                content: vec![ContentItem::InputText {
                    text: "# AGENTS.md instructions for test_directory\n\n<INSTRUCTIONS>\ntest_text\n</INSTRUCTIONS>".to_string(),
                }],
            phase: None,
            },
            ResponseItem::Message {
                id: None,
                role: "user".to_string(),
                content: vec![ContentItem::InputText {
                    text: "<skill>\n<name>demo</name>\n<path>skills/demo/SKILL.md</path>\nbody\n</skill>"
                        .to_string(),
                }],
            phase: None,
            },
            ResponseItem::Message {
                id: None,
                role: "user".to_string(),
                content: vec![ContentItem::InputText {
                    text: "<user_shell_command>echo 42</user_shell_command>".to_string(),
                }],
            phase: None,
            },
            ResponseItem::Message {
                id: None,
                role: "user".to_string(),
                content: vec![
                    ContentItem::InputText {
                        text: "<environment_context>ctx</environment_context>".to_string(),
                    },
                    ContentItem::InputText {
                        text:
                            "# AGENTS.md instructions for dir\n\n<INSTRUCTIONS>\nbody\n</INSTRUCTIONS>"
                                .to_string(),
                    },
                ],
                phase: None,
            },
        ];

    for item in items {
        let turn_item = parse_turn_item(&item);
        assert!(turn_item.is_none(), "expected none, got {turn_item:?}");
    }
}

#[test]
fn injected_context_labels_use_specific_source_categories() {
    let items = vec![
        context_message("developer", "# User Preferences\n- 全程中文"),
        context_message("developer", "# Project Understanding\n- Runtime facts"),
        context_message(
            "developer",
            "<skills_instructions>\n## Skills\n- openai-docs\n</skills_instructions>",
        ),
        context_message(
            "developer",
            "<apps_instructions>\n## Apps\nbody\n</apps_instructions>",
        ),
        context_message(
            "developer",
            "<workflows_instructions>\n## Workflows\nbody\n</workflows_instructions>",
        ),
        context_message(
            "developer",
            "<agents_instructions>\n## Agents\nbody\n</agents_instructions>",
        ),
        context_message(
            "developer",
            "<plugins_instructions>\n## Plugins\nbody\n</plugins_instructions>",
        ),
        context_message(
            "developer",
            "<mcp_servers_instructions>\n## MCP Servers\nbody\n</mcp_servers_instructions>",
        ),
        context_message(
            "developer",
            "<permissions instructions>\nSandbox: workspace-write\n</permissions instructions>",
        ),
        context_message(
            "developer",
            "<personality_spec>\n## Personality\nBe concise.\n</personality_spec>",
        ),
        context_message(
            "developer",
            "<collaboration_mode>\n## Collaboration Mode\nAutonomous.\n</collaboration_mode>",
        ),
        context_message(
            "developer",
            "# Agent Role: feature-owner\n\nOwn implementation end to end.",
        ),
        context_message(
            "user",
            "<multiagent_context>\n<current_thread_canonical_path>/self</current_thread_canonical_path>\n</multiagent_context>",
        ),
        context_message("developer", "Ordinary developer-only note."),
        context_message("user", "Ordinary contextual user note."),
    ];

    let TurnItem::InjectedContext(item) =
        injected_context_item_from_response_items(&items).expect("injected context")
    else {
        panic!("expected injected context item");
    };

    let labels: Vec<_> = item
        .sections
        .iter()
        .map(|section| section.label.as_str())
        .collect();
    assert_eq!(
        labels,
        vec![
            "User Preferences",
            "Project Understanding",
            "Skills",
            "Apps",
            "Workflows",
            "Agents",
            "Plugins",
            "MCP Servers",
            "Permissions",
            "Personality",
            "Collaboration Mode",
            "Agent Role",
            "Multi-agent Context",
            "Developer instructions",
            "User context",
        ]
    );
    assert_eq!(
        item.preview,
        "User Preferences • Project Understanding • Skills"
    );
}

#[test]
fn injected_context_preserves_agents_and_environment_labels() {
    let items = vec![
        context_message(
            "developer",
            "# Instructions for /repo\n\n<INSTRUCTIONS>\nbody\n</INSTRUCTIONS>",
        ),
        context_message(
            "user",
            "<environment_context>\n<cwd>/repo</cwd>\n</environment_context>",
        ),
    ];

    let TurnItem::InjectedContext(item) =
        injected_context_item_from_response_items(&items).expect("injected context")
    else {
        panic!("expected injected context item");
    };

    assert_eq!(
        item.sections
            .iter()
            .map(|section| section.label.as_str())
            .collect::<Vec<_>>(),
        vec!["Instructions", "Environment"],
    );
    assert_eq!(item.preview, "Instructions • Environment");
}

#[test]
fn injected_context_preserves_legacy_agents_label() {
    let items = vec![context_message(
        "user",
        "# AGENTS.md instructions for /repo\n\n<INSTRUCTIONS>\nbody\n</INSTRUCTIONS>",
    )];

    let TurnItem::InjectedContext(item) =
        injected_context_item_from_response_items(&items).expect("injected context")
    else {
        panic!("expected injected context item");
    };

    assert_eq!(item.sections[0].label, "AGENTS.md");
}

#[test]
fn agent_role_with_instructions_subheading_keeps_agent_role_label() {
    let items = vec![context_message(
        "developer",
        "# Agent Role: reviewer\n\n# Instructions for contributors\nReview carefully.",
    )];

    let TurnItem::InjectedContext(item) =
        injected_context_item_from_response_items(&items).expect("injected context")
    else {
        panic!("expected injected context item");
    };

    assert_eq!(item.sections[0].label, "Agent Role");
}

#[test]
fn parses_hook_prompt_message_as_distinct_turn_item() {
    let item = build_hook_prompt_message(&[HookPromptFragment::from_single_hook(
        "Retry with exactly the phrase meow meow meow.",
        "hook-run-1",
    )])
    .expect("hook prompt message");

    let turn_item = parse_turn_item(&item).expect("expected hook prompt turn item");

    match turn_item {
        TurnItem::HookPrompt(hook_prompt) => {
            assert_eq!(hook_prompt.fragments.len(), 1);
            assert_eq!(
                hook_prompt.fragments[0],
                HookPromptFragment {
                    text: "Retry with exactly the phrase meow meow meow.".to_string(),
                    hook_run_id: "hook-run-1".to_string(),
                }
            );
        }
        other => panic!("expected TurnItem::HookPrompt, got {other:?}"),
    }
}

#[test]
fn parses_hook_prompt_and_hides_other_contextual_fragments() {
    let item = ResponseItem::Message {
        id: Some("msg-1".to_string()),
        role: "user".to_string(),
        content: vec![
            ContentItem::InputText {
                text: "<environment_context>ctx</environment_context>".to_string(),
            },
            ContentItem::InputText {
                text:
                    "<hook_prompt hook_run_id=\"hook-run-1\">Retry with care &amp; joy.</hook_prompt>"
                        .to_string(),
            },
        ],
        phase: None,
    };

    let turn_item = parse_turn_item(&item).expect("expected hook prompt turn item");

    match turn_item {
        TurnItem::HookPrompt(hook_prompt) => {
            assert_eq!(hook_prompt.id, "msg-1");
            assert_eq!(
                hook_prompt.fragments,
                vec![HookPromptFragment {
                    text: "Retry with care & joy.".to_string(),
                    hook_run_id: "hook-run-1".to_string(),
                }]
            );
        }
        other => panic!("expected TurnItem::HookPrompt, got {other:?}"),
    }
}

#[test]
fn goal_context_does_not_parse_as_visible_turn_item() {
    let item = ResponseItem::Message {
        id: Some("msg-1".to_string()),
        role: "user".to_string(),
        content: vec![ContentItem::InputText {
            text:
                "<goal_context>\nContinue working toward the active thread goal.\n</goal_context>"
                    .to_string(),
        }],
        phase: None,
    };

    assert!(parse_turn_item(&item).is_none());
}

#[test]
fn parses_agent_message() {
    let item = ResponseItem::Message {
        id: Some("msg-1".to_string()),
        role: "assistant".to_string(),
        content: vec![ContentItem::OutputText {
            text: "Hello from Codex".to_string(),
        }],
        phase: None,
    };

    let turn_item = parse_turn_item(&item).expect("expected agent message turn item");

    match turn_item {
        TurnItem::AgentMessage(message) => {
            let Some(AgentMessageContent::Text { text }) = message.content.first() else {
                panic!("expected agent message text content");
            };
            assert_eq!(text, "Hello from Codex");
        }
        other => panic!("expected TurnItem::AgentMessage, got {other:?}"),
    }
}

#[test]
fn parses_reasoning_summary_and_raw_content() {
    let item = ResponseItem::Reasoning {
        id: "reasoning_1".to_string(),
        summary: vec![
            ReasoningItemReasoningSummary::SummaryText {
                text: "Step 1".to_string(),
            },
            ReasoningItemReasoningSummary::SummaryText {
                text: "Step 2".to_string(),
            },
        ],
        content: Some(vec![ReasoningItemContent::ReasoningText {
            text: "raw details".to_string(),
        }]),
        encrypted_content: None,
    };

    let turn_item = parse_turn_item(&item).expect("expected reasoning turn item");

    match turn_item {
        TurnItem::Reasoning(reasoning) => {
            assert_eq!(
                reasoning.summary_text,
                vec!["Step 1".to_string(), "Step 2".to_string()]
            );
            assert_eq!(reasoning.raw_content, vec!["raw details".to_string()]);
        }
        other => panic!("expected TurnItem::Reasoning, got {other:?}"),
    }
}

#[test]
fn parses_reasoning_including_raw_content() {
    let item = ResponseItem::Reasoning {
        id: "reasoning_2".to_string(),
        summary: vec![ReasoningItemReasoningSummary::SummaryText {
            text: "Summarized step".to_string(),
        }],
        content: Some(vec![
            ReasoningItemContent::ReasoningText {
                text: "raw step".to_string(),
            },
            ReasoningItemContent::Text {
                text: "final thought".to_string(),
            },
        ]),
        encrypted_content: None,
    };

    let turn_item = parse_turn_item(&item).expect("expected reasoning turn item");

    match turn_item {
        TurnItem::Reasoning(reasoning) => {
            assert_eq!(reasoning.summary_text, vec!["Summarized step".to_string()]);
            assert_eq!(
                reasoning.raw_content,
                vec!["raw step".to_string(), "final thought".to_string()]
            );
        }
        other => panic!("expected TurnItem::Reasoning, got {other:?}"),
    }
}

#[test]
fn parses_web_search_call() {
    let item = ResponseItem::WebSearchCall {
        id: Some("ws_1".to_string()),
        status: Some("completed".to_string()),
        action: Some(WebSearchAction::Search {
            query: Some("weather".to_string()),
            queries: None,
        }),
    };

    let turn_item = parse_turn_item(&item).expect("expected web search turn item");

    match turn_item {
        TurnItem::WebSearch(search) => assert_eq!(
            search,
            WebSearchItem {
                id: "ws_1".to_string(),
                query: "weather".to_string(),
                action: WebSearchAction::Search {
                    query: Some("weather".to_string()),
                    queries: None,
                },
            }
        ),
        other => panic!("expected TurnItem::WebSearch, got {other:?}"),
    }
}

#[test]
fn parses_web_search_open_page_call() {
    let item = ResponseItem::WebSearchCall {
        id: Some("ws_open".to_string()),
        status: Some("completed".to_string()),
        action: Some(WebSearchAction::OpenPage {
            url: Some("https://example.com".to_string()),
        }),
    };

    let turn_item = parse_turn_item(&item).expect("expected web search turn item");

    match turn_item {
        TurnItem::WebSearch(search) => assert_eq!(
            search,
            WebSearchItem {
                id: "ws_open".to_string(),
                query: "https://example.com".to_string(),
                action: WebSearchAction::OpenPage {
                    url: Some("https://example.com".to_string()),
                },
            }
        ),
        other => panic!("expected TurnItem::WebSearch, got {other:?}"),
    }
}

#[test]
fn parses_web_search_find_in_page_call() {
    let item = ResponseItem::WebSearchCall {
        id: Some("ws_find".to_string()),
        status: Some("completed".to_string()),
        action: Some(WebSearchAction::FindInPage {
            url: Some("https://example.com".to_string()),
            pattern: Some("needle".to_string()),
        }),
    };

    let turn_item = parse_turn_item(&item).expect("expected web search turn item");

    match turn_item {
        TurnItem::WebSearch(search) => assert_eq!(
            search,
            WebSearchItem {
                id: "ws_find".to_string(),
                query: "'needle' in https://example.com".to_string(),
                action: WebSearchAction::FindInPage {
                    url: Some("https://example.com".to_string()),
                    pattern: Some("needle".to_string()),
                },
            }
        ),
        other => panic!("expected TurnItem::WebSearch, got {other:?}"),
    }
}

#[test]
fn parses_partial_web_search_call_without_action_as_other() {
    let item = ResponseItem::WebSearchCall {
        id: Some("ws_partial".to_string()),
        status: Some("in_progress".to_string()),
        action: None,
    };

    let turn_item = parse_turn_item(&item).expect("expected web search turn item");
    match turn_item {
        TurnItem::WebSearch(search) => assert_eq!(
            search,
            WebSearchItem {
                id: "ws_partial".to_string(),
                query: String::new(),
                action: WebSearchAction::Other,
            }
        ),
        other => panic!("expected TurnItem::WebSearch, got {other:?}"),
    }
}
