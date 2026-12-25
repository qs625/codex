use std::sync::Arc;

use protocol::models::FunctionCallOutputBody;
use protocol::models::FunctionCallOutputPayload;
use protocol::models::ResponseItem;
use tokio::sync::RwLock;
use tokio_util::either::Either;
use tool_service_api::ToolCall;
use tool_service_api::ToolPayload;

/// Per-turn parallel-execution gate for direct and code-mode tool calls.
///
/// Tools that declare parallel support share read access; all other tools take
/// the write lock so they run one at a time. Code-mode gets its own gate so a
/// nested tool call never deadlocks behind the direct `exec` call that started
/// it.
#[derive(Clone, Default)]
pub(crate) struct ToolParallelGate {
    lock: Arc<RwLock<()>>,
}

impl ToolParallelGate {
    pub(crate) fn new() -> Self {
        Self::default()
    }

    pub(crate) async fn acquire(
        &self,
        supports_parallel: bool,
    ) -> Either<tokio::sync::RwLockReadGuard<'_, ()>, tokio::sync::RwLockWriteGuard<'_, ()>> {
        if supports_parallel {
            Either::Left(self.lock.read().await)
        } else {
            Either::Right(self.lock.write().await)
        }
    }
}

pub(crate) fn aborted_response_item(call: &ToolCall, secs: f32) -> ResponseItem {
    let message = abort_message(call, secs);
    match &call.payload {
        ToolPayload::ToolSearch { .. } => ResponseItem::ToolSearchOutput {
            call_id: Some(call.call_id.clone()),
            status: "completed".to_string(),
            execution: "client".to_string(),
            tools: Vec::new(),
        },
        ToolPayload::Custom { .. } => ResponseItem::CustomToolCallOutput {
            call_id: call.call_id.clone(),
            name: None,
            output: FunctionCallOutputPayload {
                body: FunctionCallOutputBody::Text(message),
                success: None,
            },
        },
        ToolPayload::Function { .. } => ResponseItem::FunctionCallOutput {
            call_id: call.call_id.clone(),
            output: FunctionCallOutputPayload {
                body: FunctionCallOutputBody::Text(message),
                success: None,
            },
        },
    }
}

fn abort_message(call: &ToolCall, secs: f32) -> String {
    if call.tool_name.namespace.is_none()
        && matches!(
            call.tool_name.name.as_str(),
            "shell_command" | "unified_exec" | "exec_command"
        )
    {
        format!("Wall time: {secs:.1} seconds\naborted by user")
    } else {
        format!("aborted by user after {secs:.1}s")
    }
}
