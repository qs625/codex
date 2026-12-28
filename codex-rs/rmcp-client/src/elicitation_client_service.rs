use std::sync::Arc;

use mcp_types::ElicitationAction;
use mcp_types::ElicitationResponse;
use rmcp::RoleClient;
use rmcp::model::ClientInfo;
use rmcp::model::ClientResult;
use rmcp::model::CustomResult;
use rmcp::model::Meta;
use rmcp::model::RequestParamsMeta;
use rmcp::model::ServerNotification;
use rmcp::model::ServerRequest;
use rmcp::service::NotificationContext;
use rmcp::service::RequestContext;
use rmcp::service::Service;
use serde::Serialize;
use serde_json::Value;

use crate::logging_client_handler::LoggingClientHandler;
use crate::rmcp_client::Elicitation;
use crate::rmcp_client::ElicitationPauseState;
use crate::rmcp_client::OnToolsListChanged;
use crate::rmcp_client::SendElicitation;
use crate::rmcp_client::SendMcpInput;

const MCP_PROGRESS_TOKEN_META_KEY: &str = "progressToken";

/// MCP input method: server-pushed inputs delivered to the owning thread.
const MCP_INPUT_METHOD: &str = "notifications/mcp-input";

#[derive(serde::Deserialize)]
#[serde(rename_all = "camelCase")]
struct McpInputNotificationParams {
    /// Target thread for a shared/global push channel. Carried as a plain param
    /// field (not `_meta`) because rmcp's untagged `ServerNotification` parse
    /// drops `params._meta` for custom server notifications.
    #[serde(default)]
    thread_id: Option<String>,
    #[serde(default)]
    text: Option<String>,
    #[serde(default)]
    attachments: Vec<protocol::mcp_input::McpAttachment>,
    #[serde(default)]
    content: Value,
}

#[derive(Clone)]
pub(crate) struct ElicitationClientService {
    handler: LoggingClientHandler,
    send_elicitation: Arc<SendElicitation>,
    send_mcp_input: Option<Arc<SendMcpInput>>,
    pause_state: ElicitationPauseState,
}

impl ElicitationClientService {
    pub(crate) fn new(
        client_info: ClientInfo,
        send_elicitation: SendElicitation,
        send_mcp_input: Option<SendMcpInput>,
        on_tools_list_changed: Option<OnToolsListChanged>,
        pause_state: ElicitationPauseState,
    ) -> Self {
        let send_elicitation = Arc::new(send_elicitation);
        Self {
            handler: LoggingClientHandler::new(
                client_info,
                clone_send_elicitation(Arc::clone(&send_elicitation)),
                on_tools_list_changed,
            ),
            send_elicitation,
            send_mcp_input: send_mcp_input.map(Arc::new),
            pause_state,
        }
    }

    async fn create_elicitation(
        &self,
        request: Elicitation,
        context: RequestContext<RoleClient>,
    ) -> Result<ElicitationResponse, rmcp::ErrorData> {
        let RequestContext { id, meta, .. } = context;
        let request = restore_context_meta(request, meta);
        let _pause = self.pause_state.enter();
        (self.send_elicitation)(id, request)
            .await
            .map_err(|err| rmcp::ErrorData::internal_error(err.to_string(), None))
    }
}

fn clone_send_elicitation(send_elicitation: Arc<SendElicitation>) -> SendElicitation {
    Box::new(move |request_id, request| send_elicitation(request_id, request))
}

impl Service<RoleClient> for ElicitationClientService {
    async fn handle_request(
        &self,
        request: ServerRequest,
        context: RequestContext<RoleClient>,
    ) -> Result<ClientResult, rmcp::ErrorData> {
        match request {
            ServerRequest::CreateElicitationRequest(request) => {
                let response = self.create_elicitation(request.params, context).await?;
                // RMCP's typed CreateElicitationResult does not model result-level `_meta`.
                let result = elicitation_response_result(response)?;
                Ok(ClientResult::CustomResult(result))
            }
            request => {
                <LoggingClientHandler as Service<RoleClient>>::handle_request(
                    &self.handler,
                    request,
                    context,
                )
                .await
            }
        }
    }

    async fn handle_notification(
        &self,
        notification: ServerNotification,
        context: NotificationContext<RoleClient>,
    ) -> Result<(), rmcp::ErrorData> {
        if let ServerNotification::CustomNotification(custom) = &notification {
            self.handle_custom_notification(custom).await;
        }
        <LoggingClientHandler as Service<RoleClient>>::handle_notification(
            &self.handler,
            notification,
            context,
        )
        .await
    }

    fn get_info(&self) -> ClientInfo {
        <LoggingClientHandler as Service<RoleClient>>::get_info(&self.handler)
    }
}

impl ElicitationClientService {
    /// Dispatch a `mcp-input` push into the owning thread. Any other custom
    /// notification is left untouched for the logging handler, so other
    /// servers' extensions are ignored with a debug log rather than an error.
    async fn handle_custom_notification(&self, custom: &rmcp::model::CustomNotification) {
        if custom.method != MCP_INPUT_METHOD {
            tracing::debug!(
                method = %custom.method,
                "ignoring unrecognized MCP custom notification"
            );
            return;
        }
        let Some(send_mcp_input) = self.send_mcp_input.as_ref() else {
            tracing::debug!(
                method = %custom.method,
                "ignoring MCP input push: no input sink is attached to this connection"
            );
            return;
        };
        let params = match custom.params_as::<McpInputNotificationParams>() {
            Ok(Some(params)) => params,
            Ok(None) => {
                tracing::warn!("MCP input notification had no params; dropping");
                return;
            }
            Err(err) => {
                tracing::warn!("failed to decode MCP input notification params: {err}");
                return;
            }
        };
        let payload = mcp_types::McpInputPayload {
            // A shared/global push channel serves many threads, so the target
            // thread rides on `params.threadId`. A per-thread connection has no
            // thread id and routes to its owning thread implicitly. We also
            // accept `_meta.threadId` for forward-compat, but note rmcp 0.15
            // drops `params._meta` for custom server notifications, so the plain
            // param is the one that actually survives the wire.
            thread_id: params
                .thread_id
                .filter(|id| !id.is_empty())
                .or_else(|| {
                    custom
                        .extensions
                        .get::<Meta>()
                        .and_then(|meta| meta.0.get("threadId"))
                        .and_then(Value::as_str)
                        .filter(|id| !id.is_empty())
                        .map(str::to_string)
                }),
            text: params.text,
            attachments: params.attachments,
            content: params.content,
        };
        if let Err(err) = send_mcp_input(payload).await {
            tracing::warn!("failed to admit MCP input into thread context: {err}");
        }
    }
}

fn restore_context_meta(mut request: Elicitation, mut context_meta: Meta) -> Elicitation {
    // RMCP lifts JSON-RPC `_meta` into RequestContext before invoking services.
    context_meta.remove(MCP_PROGRESS_TOKEN_META_KEY);
    if context_meta.is_empty() {
        return request;
    }

    request
        .meta_mut()
        .get_or_insert_with(Meta::new)
        .extend(context_meta);
    request
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct CreateElicitationResultWithMeta {
    action: ElicitationAction,
    #[serde(skip_serializing_if = "Option::is_none")]
    content: Option<Value>,
    #[serde(rename = "_meta", skip_serializing_if = "Option::is_none")]
    meta: Option<Value>,
}

fn elicitation_response_result(
    response: ElicitationResponse,
) -> Result<CustomResult, rmcp::ErrorData> {
    let ElicitationResponse {
        action,
        content,
        meta,
    } = response;
    let result = CreateElicitationResultWithMeta {
        action,
        content,
        meta,
    };

    serde_json::to_value(result)
        .map(CustomResult)
        .map_err(|err| rmcp::ErrorData::internal_error(err.to_string(), None))
}

#[cfg(test)]
mod tests {
    use pretty_assertions::assert_eq;
    use rmcp::model::BooleanSchema;
    use rmcp::model::CreateElicitationRequestParams;
    use rmcp::model::ElicitationSchema;
    use rmcp::model::PrimitiveSchema;
    use serde_json::Value;
    use serde_json::json;

    use crate::rmcp_client::SendElicitation;
    use crate::rmcp_client::SendMcpInput;

    use super::*;

    #[test]
    fn restore_context_meta_adds_elicitation_meta_and_removes_progress_token() {
        let request = restore_context_meta(
            form_request(/*meta*/ None),
            meta(json!({
                "progressToken": "progress-token",
                "persist": ["session", "always"],
            })),
        );

        assert_eq!(
            request,
            form_request(Some(meta(json!({
                "persist": ["session", "always"],
            }))))
        );
    }

    #[test]
    fn elicitation_response_result_serializes_response_meta() {
        let result = rmcp::model::ClientResult::CustomResult(
            elicitation_response_result(ElicitationResponse {
                action: ElicitationAction::Accept,
                content: Some(json!({ "confirmed": true })),
                meta: Some(json!({ "persist": "always" })),
            })
            .expect("elicitation response should serialize"),
        );

        assert_eq!(
            serde_json::to_value(result).expect("client result should serialize"),
            json!({
                "action": "accept",
                "content": { "confirmed": true },
                "_meta": { "persist": "always" },
            })
        );
    }

    fn form_request(meta: Option<Meta>) -> CreateElicitationRequestParams {
        CreateElicitationRequestParams::FormElicitationParams {
            meta,
            message: "Confirm?".to_string(),
            requested_schema: ElicitationSchema::builder()
                .required_property("confirmed", PrimitiveSchema::Boolean(BooleanSchema::new()))
                .build()
                .expect("schema should build"),
        }
    }

    fn meta(value: Value) -> Meta {
        let Value::Object(map) = value else {
            panic!("meta must be an object");
        };
        Meta(map)
    }

    fn test_service(
        send_mcp_input: Option<SendMcpInput>,
    ) -> ElicitationClientService {
        let send_elicitation: SendElicitation =
            Box::new(|_id, _request| Box::pin(async { unreachable!("no elicitation in test") }));
        ElicitationClientService::new(
            rmcp::model::ClientInfo::default(),
            send_elicitation,
            send_mcp_input,
            /*on_tools_list_changed*/ None,
            crate::rmcp_client::ElicitationPauseState::new(),
        )
    }

    fn capturing_sink() -> (Arc<std::sync::Mutex<Vec<mcp_types::McpInputPayload>>>, SendMcpInput)
    {
        let captured = Arc::new(std::sync::Mutex::new(Vec::new()));
        let captured_for_sink = Arc::clone(&captured);
        let sink: SendMcpInput = Box::new(move |payload| {
            let captured = Arc::clone(&captured_for_sink);
            Box::pin(async move {
                captured.lock().unwrap().push(payload);
                Ok(())
            })
        });
        (captured, sink)
    }

    #[tokio::test]
    async fn mcp_input_notification_reaches_sink_with_payload() {
        let (captured, sink) = capturing_sink();
        let service = test_service(Some(sink));

        let custom = rmcp::model::CustomNotification::new(
            MCP_INPUT_METHOD,
            Some(json!({"content": {"hello": "world"}})),
        );
        service.handle_custom_notification(&custom).await;

        let captured = captured.lock().unwrap().clone();
        assert_eq!(captured.len(), 1);
        assert_eq!(captured[0].content, json!({"hello": "world"}));
        assert_eq!(captured[0].text, None);
        assert!(captured[0].attachments.is_empty());
    }

    #[tokio::test]
    async fn new_fields_are_decoded_from_notification() {
        let (captured, sink) = capturing_sink();
        let service = test_service(Some(sink));

        let custom = rmcp::model::CustomNotification::new(
            MCP_INPUT_METHOD,
            Some(json!({
                "text": "hello body",
                "attachments": [{"kind": "image", "dataUrl": "data:image/png;base64,AAAA"}],
                "content": null,
            })),
        );
        service.handle_custom_notification(&custom).await;

        let captured = captured.lock().unwrap().clone();
        assert_eq!(captured[0].text.as_deref(), Some("hello body"));
        assert_eq!(captured[0].attachments.len(), 1);
        assert_eq!(
            captured[0].attachments[0].data_url.as_deref(),
            Some("data:image/png;base64,AAAA")
        );
    }

    #[tokio::test]
    async fn other_custom_notification_is_ignored() {
        let called = Arc::new(std::sync::atomic::AtomicBool::new(false));
        let called_for_sink = Arc::clone(&called);
        let sink: SendMcpInput = Box::new(move |_payload| {
            let called = Arc::clone(&called_for_sink);
            Box::pin(async move {
                called.store(true, std::sync::atomic::Ordering::SeqCst);
                Ok(())
            })
        });
        let service = test_service(Some(sink));

        let custom = rmcp::model::CustomNotification::new(
            "notifications/some-other-extension",
            Some(json!({"inputId": "evt-1", "content": null})),
        );
        service.handle_custom_notification(&custom).await;

        assert!(!called.load(std::sync::atomic::Ordering::SeqCst));
    }
}
