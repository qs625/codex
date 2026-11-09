use std::sync::Arc;
use std::sync::Weak;
use std::sync::atomic::AtomicU64;
use std::sync::atomic::Ordering;

use codex_code_mode_api::CodeModeBoxResultFuture;
use codex_code_mode_api::CodeModeNestedToolCall;
use codex_code_mode_api::CodeModeTurnHost;
use codex_code_mode_api::RuntimeResponse;
use protocol::models::CodeModeCellStatus;
use protocol::models::ContentItem;
use protocol::models::ResponseItem;
use tokio::sync::OwnedSemaphorePermit;
use tokio_util::sync::CancellationToken;

use crate::SharedTurnDiffTracker;
use crate::session::session::Session;
use crate::session::turn::TurnToolInputs;
use crate::session::turn_context::TurnContext;

/// One cell's immutable authority and delivery provenance. Neither delivery nor
/// nested dispatch borrows the current sampling attempt.
pub(crate) struct CellHost {
    session: Weak<Session>,
    origin: Arc<TurnContext>,
    call_id: String,
    inputs: Arc<TurnToolInputs>,
    tracker: SharedTurnDiffTracker,
    attempt: model_service_api::SharedModelAttemptInvocationContext,
    budget: Arc<OwnedSemaphorePermit>,
    ordinal: AtomicU64,
    max_output_tokens: usize,
}

impl CellHost {
    pub(crate) fn new(
        session: &Arc<Session>,
        origin: Arc<TurnContext>,
        call_id: String,
        inputs: Arc<TurnToolInputs>,
        tracker: SharedTurnDiffTracker,
        attempt: model_service_api::SharedModelAttemptInvocationContext,
        max_output_tokens: Option<usize>,
    ) -> Result<Arc<dyn CodeModeTurnHost>, tool_service_api::FunctionCallError> {
        // Reject before starting V8. Waiting here would retain an unbounded
        // number of scripts while all delivery slots are occupied.
        let budget = Arc::clone(&session.code_mode_output_budget)
            .try_acquire_owned()
            .map_err(|_| tool_service_api::FunctionCallError::RespondToModel(
                "exec delivery capacity is full; wait for cell notifications before starting another cell"
                    .to_string(),
            ))?;
        Ok(Arc::new(Self {
            session: Arc::downgrade(session),
            origin,
            call_id,
            inputs,
            tracker,
            attempt,
            budget: Arc::new(budget),
            ordinal: AtomicU64::new(0),
            max_output_tokens: command_service_api::resolve_max_tokens(max_output_tokens),
        }))
    }
}

impl CodeModeTurnHost for CellHost {
    fn matches_origin(&self, turn_id: &str, call_id: &str) -> bool {
        self.origin.sub_id == turn_id && self.call_id == call_id
    }

    fn invoke_tool(
        &self,
        invocation: CodeModeNestedToolCall,
        cancellation: codex_code_mode_api::CodeModeBoxFuture<'static, ()>,
    ) -> CodeModeBoxResultFuture<'_, serde_json::Value> {
        Box::pin(async move {
            let session = self.session.upgrade().ok_or("exec session has shut down")?;
            let token = CancellationToken::new();
            let call = crate::code_mode_turn_bridge::call_nested_tool(
                crate::code_mode_turn_bridge::ExecContext {
                    session,
                    turn: Arc::clone(&self.origin),
                },
                Arc::clone(&self.inputs),
                Arc::clone(&self.tracker),
                Arc::clone(&self.attempt),
                invocation,
                token.clone(),
            );
            tokio::pin!(call);
            let result = tokio::select! {
                result = &mut call => result,
                _ = cancellation => {
                    token.cancel();
                    // Cancellation is a request to the real effect owner.
                    call.await
                }
            };
            result.map_err(|error| error.to_string())
        })
    }

    fn notify(&self, _: String, _: String, _: String) -> CodeModeBoxResultFuture<'_, ()> {
        Box::pin(async { Err("exec notify must use the ordered cell stream".to_string()) })
    }

    fn publish(&self, response: RuntimeResponse) -> CodeModeBoxResultFuture<'_, ()> {
        Box::pin(async move {
            if !matches!(&response, RuntimeResponse::Yielded { .. }) {
                let cell_id = match &response {
                    RuntimeResponse::Yielded { cell_id, .. }
                    | RuntimeResponse::Terminated { cell_id, .. }
                    | RuntimeResponse::Result { cell_id, .. } => cell_id,
                };
                if let Some(session) = self.session.upgrade() {
                    session.record_code_mode_cell_ended(&self.origin.sub_id, cell_id, &response);
                }
            }
            let (cell_id, status, items, error) = match response {
                RuntimeResponse::Yielded { cell_id, content_items } =>
                    (cell_id, CodeModeCellStatus::Output, content_items, None),
                RuntimeResponse::Terminated { cell_id, content_items } =>
                    (cell_id, CodeModeCellStatus::Terminated, content_items, None),
                RuntimeResponse::Result { cell_id, content_items, error_text, .. } => {
                    let status = if error_text.is_some() {
                        CodeModeCellStatus::Failed
                    } else {
                        CodeModeCellStatus::Completed
                    };
                    (cell_id, status, content_items, error_text)
                }
            };
            let mut content = items.into_iter().map(|item| match item {
                codex_code_mode_api::FunctionCallOutputContentItem::InputText { text } =>
                    ContentItem::InputText { text },
                codex_code_mode_api::FunctionCallOutputContentItem::InputImage { image_url, detail } => {
                    let detail = detail.map(|detail| match detail {
                        codex_code_mode_api::ImageDetail::Auto => protocol::models::ImageDetail::Auto,
                        codex_code_mode_api::ImageDetail::Low => protocol::models::ImageDetail::Low,
                        codex_code_mode_api::ImageDetail::High => protocol::models::ImageDetail::High,
                        codex_code_mode_api::ImageDetail::Original
                            if self.origin.can_request_original_image_detail() =>
                                protocol::models::ImageDetail::Original,
                        codex_code_mode_api::ImageDetail::Original =>
                            protocol::models::DEFAULT_IMAGE_DETAIL,
                    }).or(Some(protocol::models::DEFAULT_IMAGE_DETAIL));
                    ContentItem::InputImage { image_url, detail }
                }
            }).collect::<Vec<_>>();
            if let Some(error) = error {
                content.push(ContentItem::InputText { text: format!("Script error:\n{error}") });
            }
            let items = content.into_iter().map(|item| match item {
                ContentItem::InputText { text } | ContentItem::OutputText { text } =>
                    protocol::models::FunctionCallOutputContentItem::InputText { text },
                ContentItem::InputImage { image_url, detail } =>
                    protocol::models::FunctionCallOutputContentItem::InputImage { image_url, detail },
            }).collect::<Vec<_>>();
            let policy = codex_utils_output_truncation::TruncationPolicy::Tokens(self.max_output_tokens);
            let items = if items.iter().all(|item| matches!(
                item, protocol::models::FunctionCallOutputContentItem::InputText { .. }
            )) {
                codex_utils_output_truncation::formatted_truncate_text_content_items_with_policy(
                    &items, policy,
                ).0
            } else {
                codex_utils_output_truncation::truncate_function_output_items_with_policy(&items, policy)
            };
            let content = items.into_iter().map(|item| match item {
                protocol::models::FunctionCallOutputContentItem::InputText { text } =>
                    ContentItem::InputText { text },
                protocol::models::FunctionCallOutputContentItem::InputImage { image_url, detail } =>
                    ContentItem::InputImage { image_url, detail },
            }).collect::<Vec<_>>();
            if status == CodeModeCellStatus::Output && content.is_empty() {
                return Ok(());
            }
            let ordinal = self.ordinal.fetch_add(1, Ordering::Relaxed);
            // UUID v5 is unnecessary: length-prefixed components are injective,
            // stable on replay, and contain no independently maintained ledger.
            let id = format!("exec:{}:{}:{}:{}:{}:{}:{ordinal}",
                self.origin.sub_id.len(), self.origin.sub_id,
                self.call_id.len(), self.call_id, cell_id.len(), cell_id);
            let item = ResponseItem::CodeModeCellNotification {
                id: Some(id),
                origin_turn_id: self.origin.sub_id.clone(),
                origin_call_id: self.call_id.clone(),
                cell_id,
                status,
                content,
            };
            let envelope = Arc::new(thread_service_api::CodeModePendingNotification::new(
                item,
                Arc::clone(&self.origin) as Arc<dyn thread_service_api::ThreadRuntimeCapability>,
                Arc::clone(&self.budget),
            ));
            let session = self.session.upgrade().ok_or("exec session has shut down")?;
            session.enqueue_code_mode_notification(envelope).await
        })
    }
}
