//! Ephemeral observation of display events sent while polling one tool call.
//! This is not history or an authority for tool execution outcomes.

use std::cell::Cell;
use std::future::Future;

use protocol::protocol::EventMsg;

tokio::task_local! {
    static CURRENT: Observation;
}

struct Observation {
    thread_id: String,
    turn_id: String,
    call_id: String,
    display_id: String,
    seen: Cell<bool>,
}

pub async fn observe<F: Future>(
    thread_id: String,
    turn_id: String,
    call_id: String,
    display_id: String,
    future: F,
) -> (F::Output, bool) {
    CURRENT
        .scope(
            Observation {
                thread_id,
                turn_id,
                call_id,
                display_id,
                seen: Cell::new(false),
            },
            async {
                let result = future.await;
                let seen = CURRENT.with(|current| current.seen.get());
                (result, seen)
            },
        )
        .await
}

/// Called by the original Session sender after its persistence attempt. This
/// observes a display emission, not successful storage or receiver consumption.
pub fn event_sent(thread_id: impl std::fmt::Display, turn_id: &str, event: &EventMsg) {
    let id = match event {
        EventMsg::ItemStarted(e) => match &e.item {
            protocol::items::TurnItem::McpToolCall(item) => &item.id,
            protocol::items::TurnItem::FileChange(item) => &item.id,
            protocol::items::TurnItem::ImageGeneration(item) => &item.id,
            _ => return,
        },
        EventMsg::ItemCompleted(e) => match &e.item {
            protocol::items::TurnItem::McpToolCall(item) => &item.id,
            protocol::items::TurnItem::FileChange(item) => &item.id,
            protocol::items::TurnItem::ImageGeneration(item) => &item.id,
            _ => return,
        },
        EventMsg::BuiltinToolCallStarted(e) | EventMsg::BuiltinToolCallCompleted(e) => &e.id,
        EventMsg::ExternalToolCallStarted(e) | EventMsg::ExternalToolCallCompleted(e) => &e.id,
        EventMsg::McpToolCallBegin(e) => &e.call_id,
        EventMsg::McpToolCallEnd(e) => &e.call_id,
        EventMsg::ExecCommandBegin(e) => &e.call_id,
        EventMsg::ExecCommandEnd(e) => &e.call_id,
        EventMsg::PatchApplyBegin(e) => &e.call_id,
        EventMsg::PatchApplyEnd(e) => &e.call_id,
        EventMsg::ImageGenerationBegin(e) => &e.call_id,
        EventMsg::ImageGenerationEnd(e) => &e.call_id,
        EventMsg::DynamicToolCallRequest(e) => &e.call_id,
        EventMsg::DynamicToolCallResponse(e) => &e.call_id,
        EventMsg::CommandWriteStdinCompleted(e) => &e.id,
        EventMsg::CollabAgentSpawnBegin(e) => &e.call_id,
        EventMsg::CollabAgentSpawnEnd(e) => &e.call_id,
        EventMsg::CollabAgentInteractionBegin(e) => &e.call_id,
        EventMsg::CollabAgentInteractionEnd(e) => &e.call_id,
        EventMsg::CollabWaitingBegin(e) => &e.call_id,
        EventMsg::CollabWaitingEnd(e) => &e.call_id,
        EventMsg::CollabCloseBegin(e) => &e.call_id,
        EventMsg::CollabCloseEnd(e) => &e.call_id,
        EventMsg::CollabResumeBegin(e) => &e.call_id,
        EventMsg::CollabResumeEnd(e) => &e.call_id,
        EventMsg::CollabListAgentsBegin(e) => &e.call_id,
        EventMsg::CollabListAgentsEnd(e) => &e.call_id,
        _ => return,
    };
    let _ = CURRENT.try_with(|current| {
        if turn_id == current.turn_id
            && (id == &current.call_id || id == &current.display_id)
            && thread_id.to_string() == current.thread_id
        {
            current.seen.set(true);
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    use protocol::ThreadId;
    use protocol::protocol::BuiltinToolCallDisplayEvent;
    use protocol::protocol::BuiltinToolCallStatus;

    fn terminal(id: &str) -> EventMsg {
        EventMsg::BuiltinToolCallCompleted(BuiltinToolCallDisplayEvent {
            thread_id: ThreadId::new(),
            turn_id: "turn".into(),
            id: id.into(),
            tool: "tool".into(),
            arguments: serde_json::Value::Null,
            status: BuiltinToolCallStatus::Failed,
            output: None,
            lifecycle_at_ms: 1,
        })
    }

    #[tokio::test]
    async fn terminal_only_and_display_identity_are_observed() {
        for id in ["call", "display"] {
            let (result, seen) = observe(
                "thread".into(),
                "turn".into(),
                "call".into(),
                "display".into(),
                async {
                    event_sent("thread", "turn", &terminal(id));
                    7
                },
            )
            .await;
            assert_eq!(result, 7);
            assert!(seen);
        }
    }

    #[tokio::test]
    async fn typed_mcp_terminal_is_observed_but_business_item_is_not() {
        let item = protocol::items::TurnItem::McpToolCall(protocol::items::McpToolCallItem {
            id: "call".into(),
            server: "test".into(),
            tool: "list_mcp_resources".into(),
            arguments: serde_json::Value::Null,
            mcp_app_resource_uri: None,
            status: protocol::items::McpToolCallStatus::Completed,
            result: None,
            error: None,
            duration: None,
        });
        let event = EventMsg::ItemCompleted(protocol::protocol::ItemCompletedEvent {
            thread_id: ThreadId::new(),
            turn_id: "turn".into(),
            item,
            completed_at_ms: 1,
        });
        let (_, seen) = observe(
            "thread".into(),
            "turn".into(),
            "call".into(),
            "display".into(),
            async {
                event_sent("thread", "turn", &event);
            },
        )
        .await;
        assert!(seen);
        let (_, seen) = observe(
            "thread".into(),
            "turn".into(),
            "call".into(),
            "display".into(),
            async {
                event_sent(
                    "thread",
                    "turn",
                    &EventMsg::DeprecationNotice(protocol::protocol::DeprecationNoticeEvent {
                        summary: "unrelated".into(),
                        details: None,
                    }),
                );
            },
        )
        .await;
        assert!(!seen);
    }

    #[tokio::test]
    async fn unrelated_events_and_spawned_tasks_do_not_mark_the_call() {
        let (_, seen) = observe(
            "thread".into(),
            "turn".into(),
            "call".into(),
            "display".into(),
            async {
                event_sent("other", "turn", &terminal("call"));
                event_sent("thread", "other", &terminal("call"));
                event_sent("thread", "turn", &terminal("other"));
                tokio::spawn(async {
                    event_sent("thread", "turn", &terminal("call"));
                })
                .await
                .unwrap();
            },
        )
        .await;
        assert!(!seen);
    }

    #[tokio::test]
    async fn nested_scopes_restore_parent_and_parallel_polls_stay_isolated() {
        let outer = observe(
            "thread".into(),
            "turn".into(),
            "call".into(),
            "display".into(),
            async {
                let (_, nested_seen) = observe(
                    "thread".into(),
                    "turn".into(),
                    "nested".into(),
                    "nested-display".into(),
                    async {
                        event_sent("thread", "turn", &terminal("call"));
                        tokio::task::yield_now().await;
                    },
                )
                .await;
                assert!(!nested_seen);
                event_sent("thread", "turn", &terminal("call"));
            },
        );
        let unrelated = observe(
            "thread".into(),
            "turn".into(),
            "other".into(),
            "other-display".into(),
            async {
                tokio::task::yield_now().await;
                event_sent("thread", "turn", &terminal("call"));
            },
        );
        let ((_, seen), (_, other_seen)) = tokio::join!(outer, unrelated);
        assert!(seen);
        assert!(!other_seen);
        assert!(CURRENT.try_with(|_| ()).is_err());
    }
}
