use std::borrow::Cow;

use super::*;
use pretty_assertions::assert_eq;
use protocol::models::DEFAULT_IMAGE_DETAIL;

const SUMMARY_PREFIX: &str = "<summary>";

#[test]
fn content_items_to_text_remains_available_at_public_path() {
    let project: fn(&[ContentItem]) -> Option<String> = crate::content_items_to_text;
    assert_eq!(
        project(&[ContentItem::OutputText {
            text: " \n".to_string(),
        }]),
        Some(" \n".to_string()),
    );
}

fn user_message(text: &str) -> ResponseItem {
    ResponseItem::Message {
        id: None,
        role: "user".to_string(),
        content: vec![ContentItem::InputText {
            text: text.to_string(),
        }],
        phase: None,
    }
}

#[test]
fn content_items_to_text_joins_non_empty_segments() {
    let items = vec![
        ContentItem::InputText {
            text: "hello".to_string(),
        },
        ContentItem::OutputText {
            text: String::new(),
        },
        ContentItem::OutputText {
            text: "world".to_string(),
        },
    ];

    let joined = content_items_to_text(&items);

    assert_eq!(Some("hello\nworld".to_string()), joined);
}

#[test]
fn content_items_to_text_ignores_image_only_content() {
    let items = vec![ContentItem::InputImage {
        image_url: "file://image.png".to_string(),
        detail: Some(DEFAULT_IMAGE_DETAIL),
    }];

    let joined = content_items_to_text(&items);

    assert_eq!(None, joined);
}

#[test]
fn collect_compaction_user_messages_extracts_user_text_only() {
    let items = vec![
        ResponseItem::Message {
            id: Some("assistant".to_string()),
            role: "assistant".to_string(),
            content: vec![ContentItem::OutputText {
                text: "ignored".to_string(),
            }],
            phase: None,
        },
        ResponseItem::Message {
            id: Some("user".to_string()),
            role: "user".to_string(),
            content: vec![ContentItem::InputText {
                text: "first".to_string(),
            }],
            phase: None,
        },
        ResponseItem::Other,
    ];

    let collected = collect_compaction_user_messages(&items, Some(SUMMARY_PREFIX));

    assert_eq!(vec!["first".to_string()], collected);
}

#[test]
fn collect_compaction_user_messages_borrows_single_large_text() {
    let text = "x".repeat(protocol::user_input::MAX_USER_INPUT_TEXT_CHARS);
    let items = vec![ResponseItem::Message {
        id: Some("user".to_string()),
        role: "user".to_string(),
        content: vec![ContentItem::InputText { text }],
        phase: None,
    }];
    let source = match &items[0] {
        ResponseItem::Message { content, .. } => match &content[0] {
            ContentItem::InputText { text } => text,
            other => panic!("expected input text, got {other:?}"),
        },
        other => panic!("expected user message, got {other:?}"),
    };

    let collected = collect_compaction_user_messages(&items, Some(SUMMARY_PREFIX));

    assert_eq!(collected.len(), 1);
    let Cow::Borrowed(message) = &collected[0] else {
        panic!("single input text should be borrowed");
    };
    assert_eq!(message.len(), source.len());
    assert_eq!(message.as_ptr(), source.as_ptr());
}

#[test]
fn collect_compaction_user_messages_owns_exact_multi_fragment_join() {
    let items = vec![ResponseItem::Message {
        id: Some("user".to_string()),
        role: "user".to_string(),
        content: vec![
            ContentItem::InputText {
                text: "$cal".to_string(),
            },
            ContentItem::InputText {
                text: "endar".to_string(),
            },
        ],
        phase: None,
    }];

    let collected = collect_compaction_user_messages(&items, Some(SUMMARY_PREFIX));

    assert_eq!(collected, vec![Cow::<str>::Owned("$calendar".to_string())]);
}

#[test]
fn collect_compaction_user_messages_preserves_linked_mentions_across_fragments() {
    let items = vec![ResponseItem::Message {
        id: Some("user".to_string()),
        role: "user".to_string(),
        content: vec![
            ContentItem::InputText {
                text: "use [$calendar](".to_string(),
            },
            ContentItem::InputText {
                text: "app://calendar)".to_string(),
            },
        ],
        phase: None,
    }];

    let collected = collect_compaction_user_messages(&items, Some(SUMMARY_PREFIX));

    assert_eq!(
        collected,
        vec![Cow::<str>::Owned(
            "use [$calendar](app://calendar)".to_string()
        )]
    );
}

#[test]
fn collect_compaction_user_messages_filters_context_entries() {
    let items = vec![
        ResponseItem::Message {
            id: None,
            role: "user".to_string(),
            content: vec![ContentItem::InputText {
                text: r#"# Instructions for project

<INSTRUCTIONS>
do things
</INSTRUCTIONS>"#
                    .to_string(),
            }],
            phase: None,
        },
        ResponseItem::Message {
            id: None,
            role: "user".to_string(),
            content: vec![ContentItem::InputText {
                text: "<ENVIRONMENT_CONTEXT>cwd=/tmp</ENVIRONMENT_CONTEXT>".to_string(),
            }],
            phase: None,
        },
        user_message("real user message"),
    ];

    let collected = collect_compaction_user_messages(&items, Some(SUMMARY_PREFIX));

    assert_eq!(vec!["real user message".to_string()], collected);
}

#[test]
fn collect_compaction_user_messages_filters_legacy_warnings() {
    let items = vec![
        user_message(
            "Warning: The maximum number of unified exec processes you can keep open is 60 and you currently have 61 processes open. Reuse older processes or close them to prevent automatic pruning of old processes",
        ),
        user_message(
            "Warning: apply_patch was requested via exec_command. Use the apply_patch tool instead of exec_command.",
        ),
        user_message(
            "Warning: Your account was flagged for potentially high-risk cyber activity and this request was routed to gpt-5.2 as a fallback. To regain access to gpt-5.3-codex, apply for trusted access: https://chatgpt.com/cyber or learn more: https://developers.openai.com/codex/concepts/cyber-safety",
        ),
        user_message("real user message"),
    ];

    let collected = collect_compaction_user_messages(&items, Some(SUMMARY_PREFIX));

    assert_eq!(vec!["real user message".to_string()], collected);
}

#[test]
fn collect_compaction_user_messages_filters_summary_messages() {
    let items = vec![
        user_message("first"),
        user_message(&format!("{SUMMARY_PREFIX}\nsummary text")),
    ];

    let collected = collect_compaction_user_messages(&items, Some(SUMMARY_PREFIX));

    assert_eq!(vec!["first".to_string()], collected);
}

#[test]
fn build_token_limited_compacted_history_truncates_overlong_user_messages() {
    let max_tokens = 16;
    let big = "word ".repeat(200);
    let history = build_compacted_history_with_limit(
        Vec::new(),
        std::slice::from_ref(&big),
        "SUMMARY",
        max_tokens,
    );
    assert_eq!(history.len(), 2);

    let truncated_message = &history[0];
    let summary_message = &history[1];

    let truncated_text = match truncated_message {
        ResponseItem::Message { role, content, .. } if role == "user" => {
            content_items_to_text(content).unwrap_or_default()
        }
        other => panic!("unexpected item in history: {other:?}"),
    };

    assert!(
        truncated_text.contains("tokens truncated"),
        "expected truncation marker in truncated user message"
    );
    assert!(
        !truncated_text.contains(&big),
        "truncated user message should not include the full oversized user text"
    );

    let summary_text = match summary_message {
        ResponseItem::Message { role, content, .. } if role == "user" => {
            content_items_to_text(content).unwrap_or_default()
        }
        other => panic!("unexpected item in history: {other:?}"),
    };
    assert_eq!(summary_text, "SUMMARY");
}

#[test]
fn build_token_limited_compacted_history_appends_summary_message() {
    let initial_context: Vec<ResponseItem> = Vec::new();
    let user_messages = vec!["first user message".to_string()];
    let summary_text = "summary text";

    let history = build_compacted_history(initial_context, &user_messages, summary_text);
    assert!(
        !history.is_empty(),
        "expected compacted history to include summary"
    );

    let last = history.last().expect("history should have a summary entry");
    let summary = match last {
        ResponseItem::Message { role, content, .. } if role == "user" => {
            content_items_to_text(content).unwrap_or_default()
        }
        other => panic!("expected summary message, found {other:?}"),
    };
    assert_eq!(summary, summary_text);
}

#[test]
fn insert_initial_context_before_last_real_user_or_summary_keeps_summary_last() {
    let compacted_history = vec![
        user_message("older user"),
        user_message("latest user"),
        user_message(&format!("{SUMMARY_PREFIX}\nsummary text")),
    ];
    let initial_context = vec![ResponseItem::Message {
        id: None,
        role: "developer".to_string(),
        content: vec![ContentItem::InputText {
            text: "fresh permissions".to_string(),
        }],
        phase: None,
    }];

    let refreshed = insert_initial_context_before_last_real_user_or_summary(
        compacted_history,
        initial_context,
        Some(SUMMARY_PREFIX),
    );
    let expected = vec![
        user_message("older user"),
        ResponseItem::Message {
            id: None,
            role: "developer".to_string(),
            content: vec![ContentItem::InputText {
                text: "fresh permissions".to_string(),
            }],
            phase: None,
        },
        user_message("latest user"),
        user_message(&format!("{SUMMARY_PREFIX}\nsummary text")),
    ];
    assert_eq!(refreshed, expected);
}

#[test]
fn insert_initial_context_before_last_real_user_or_summary_keeps_compaction_last() {
    let compacted_history = vec![ResponseItem::Compaction {
        encrypted_content: "encrypted".to_string(),
    }];
    let initial_context = vec![ResponseItem::Message {
        id: None,
        role: "developer".to_string(),
        content: vec![ContentItem::InputText {
            text: "fresh permissions".to_string(),
        }],
        phase: None,
    }];

    let refreshed = insert_initial_context_before_last_real_user_or_summary(
        compacted_history,
        initial_context,
        Some(SUMMARY_PREFIX),
    );
    let expected = vec![
        ResponseItem::Message {
            id: None,
            role: "developer".to_string(),
            content: vec![ContentItem::InputText {
                text: "fresh permissions".to_string(),
            }],
            phase: None,
        },
        ResponseItem::Compaction {
            encrypted_content: "encrypted".to_string(),
        },
    ];
    assert_eq!(refreshed, expected);
}
