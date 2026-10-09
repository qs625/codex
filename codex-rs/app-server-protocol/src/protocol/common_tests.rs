use super::*;
use anyhow::Result;
use pretty_assertions::assert_eq;
use serde_json::json;

#[test]
fn client_response_payload_returns_jsonrpc_parts_and_client_response() -> Result<()> {
    let (request_id, result, payload) =
        ClientResponsePayload::ThreadArchive(crate::protocol::ThreadArchiveResponse {})
            .into_jsonrpc_parts_and_payload(RequestId::Integer(7))?;

    assert_eq!(request_id, RequestId::Integer(7));
    assert_eq!(result, json!({}));

    let Some(ClientResponse::ThreadArchive {
        request_id,
        response: _,
    }) = payload.and_then(|payload| payload.into_client_response(RequestId::Integer(7)))
    else {
        panic!("expected thread/archive client response");
    };
    assert_eq!(request_id, RequestId::Integer(7));
    Ok(())
}

#[test]
fn agent_delete_response_payload_uses_typed_outcome_and_ids() -> Result<()> {
    let response = crate::protocol::AgentDeleteResponse {
        outcome: crate::protocol::AgentDeleteOutcome::Deleted,
        deleted_thread_ids: vec!["thread-a".to_string(), "thread-b".to_string()],
    };
    let (request_id, result, payload) = ClientResponsePayload::AgentDelete(response.clone())
        .into_jsonrpc_parts_and_payload(RequestId::Integer(9))?;

    assert_eq!(request_id, RequestId::Integer(9));
    assert_eq!(
        result,
        json!({
            "outcome": "deleted",
            "deletedThreadIds": ["thread-a", "thread-b"],
        })
    );
    let Some(ClientResponse::AgentDelete {
        request_id,
        response: actual,
    }) = payload.and_then(|payload| payload.into_client_response(RequestId::Integer(9)))
    else {
        panic!("expected agent/delete client response");
    };
    assert_eq!(request_id, RequestId::Integer(9));
    assert_eq!(actual, response);
    Ok(())
}
