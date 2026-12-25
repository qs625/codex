use std::collections::HashSet;
use std::future::Future;
use std::sync::Arc;

use super::SessionTask;
use super::SessionTaskContext;
use crate::session::session::Session;
use crate::session::turn::run_turn_with_model_context_quarantine_state;
use crate::session::turn::send_terminal_local_proxy_body_limit_error;
use crate::session::turn::send_terminal_request_body_too_large_error;
use crate::session::turn::{built_tools, model_visible_tool_specs};
use crate::session::turn_context::TurnContext;
use crate::state::TaskKind;
use extension_api::ExtensionData;
use protocol::models::ResponseInputItem;
use protocol::models::ResponseItem;
use protocol::error::ProtocolErr;
use protocol::user_input::UserInput;
use tokio_util::sync::CancellationToken;

#[derive(Clone, Copy, Default)]
pub(crate) struct CompactTask;

async fn transition_active_task_to_regular(
    session: &SessionTaskContext,
    turn_context: &TurnContext,
) -> bool {
    let sess = session.clone_session();
    let mut active_turn = sess.active_turn.lock().await;
    let Some(active_turn) = active_turn.as_mut() else {
        return false;
    };

    active_turn.update_task_metadata(
        &turn_context.sub_id,
        TaskKind::Regular,
        /*records_turn_token_usage_on_span*/ true,
    )
}

pub(crate) async fn continue_compact_turn_after_success<F, Fut>(
    session: Arc<SessionTaskContext>,
    ctx: Arc<TurnContext>,
    cancellation_token: CancellationToken,
    mut run_continuation: F,
) -> Option<String>
where
    F: FnMut(Arc<Session>, Arc<TurnContext>, Arc<ExtensionData>, CancellationToken) -> Fut,
    Fut: Future<Output = Option<String>>,
{
    if !transition_active_task_to_regular(session.as_ref(), ctx.as_ref()).await {
        return None;
    }

    let sess = session.clone_session();
    let turn_extension_data = session.turn_extension_data();
    let mut last_agent_message = None;
    while sess.has_pending_input().await {
        last_agent_message = run_continuation(
            Arc::clone(&sess),
            Arc::clone(&ctx),
            Arc::clone(&turn_extension_data),
            cancellation_token.child_token(),
        )
        .await;
    }

    last_agent_message
}

impl SessionTask for CompactTask {
    fn kind(&self) -> TaskKind {
        TaskKind::Compact
    }

    fn span_name(&self) -> &'static str {
        "session_task.compact"
    }

    async fn run(
        self: Arc<Self>,
        session: Arc<SessionTaskContext>,
        ctx: Arc<TurnContext>,
        input: Vec<UserInput>,
        cancellation_token: CancellationToken,
    ) -> Option<String> {
        let sess = session.clone_session();
        sess.services.session_telemetry.counter(
            "codex.task.compact",
            /*inc*/ 1,
            &[("type", "local")],
        );
        let model_context_quarantines = Arc::new(tokio::sync::Mutex::new(HashSet::new()));
        let model_client_api = match crate::session::turn::model_client_api_for_turn(
            sess.as_ref(),
            ctx.as_ref(),
        )
        .await
        {
            Ok(client) => client,
            Err(err) => {
                tracing::error!("failed to resolve compact model client api: {err}");
                return None;
            }
        };
        let mut client_session = match model_client_api
            .create_turn_client_with_prepared_request(ctx.prepared_model_provider_request.clone())
            .await
        {
            Ok(client) => client,
            Err(err) => {
                tracing::error!("failed to create compact turn client: {err}");
                return None;
            }
        };
        let session_capability: Arc<dyn thread_service_api::ThreadContextCapability> =
            Arc::clone(&sess) as Arc<dyn thread_service_api::ThreadContextCapability>;
        let tool_input = (!input.is_empty())
            .then(|| {
                let item: ResponseInputItem =
                    model_input::response_input_item_from_user_input(input.clone());
                ResponseItem::from(item)
            })
            .into_iter()
            .collect::<Vec<_>>();
        let effective_tool_specs = match built_tools(
            Arc::clone(&sess),
            Arc::clone(&ctx),
            Arc::downgrade(&session_capability),
            &tool_input,
            &cancellation_token,
        )
        .await
        {
            Ok(tool_inputs) => Some(model_visible_tool_specs(&sess, &ctx, &tool_inputs)),
            Err(err) => {
                tracing::warn!(
                    "manual Compact will continue without a tool capture after assembly failed: {err}"
                );
                None
            }
        };
        let compact_result = crate::compact::run_compact_task(
            Arc::clone(&sess),
            Arc::clone(&ctx),
            &mut *client_session,
            effective_tool_specs.as_deref(),
            cancellation_token.child_token(),
            Arc::clone(&model_context_quarantines),
        )
        .await;
        match compact_result {
            Ok(()) => {}
            Err(ProtocolErr::RequestBodyTooLarge { bytes, limit }) => {
                send_terminal_request_body_too_large_error(
                    sess.as_ref(),
                    ctx.as_ref(),
                    bytes,
                    limit,
                )
                .await;
                return None;
            }
            Err(ProtocolErr::LocalProxyBodyLimit(error)) => {
                send_terminal_local_proxy_body_limit_error(sess.as_ref(), ctx.as_ref(), error)
                    .await;
                return None;
            }
            Err(_) => return None,
        }

        drop(client_session);
        let continuation_quarantines = Arc::clone(&model_context_quarantines);
        continue_compact_turn_after_success(
            session,
            ctx,
            cancellation_token,
            move |sess, ctx, turn_extension_data, cancellation_token| {
                let model_context_quarantines = Arc::clone(&continuation_quarantines);
                async move {
                    run_turn_with_model_context_quarantine_state(
                        sess,
                        ctx,
                        turn_extension_data,
                        Vec::new(),
                        /*allow_empty_input_without_pending*/ false,
                        /*prewarmed_client_session*/ None,
                        cancellation_token,
                        model_context_quarantines,
                    )
                    .await
                }
            },
        )
        .await
    }
}
