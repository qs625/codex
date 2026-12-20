use std::collections::HashSet;
use std::sync::Arc;

use approval_service_api::is_guardian_reviewer_source;
use protocol::error::ProtocolResult;
use protocol::models::ResponseItem;
use protocol::models::BaseInstructions;
use protocol::user_input::UserInput;
use tokio_util::sync::CancellationToken;

use crate::client_common::PromptBuildParams;
use crate::client_common::build_prompt;
use crate::session::session::Session;
use crate::session::turn::built_tools;

pub(crate) async fn build_prompt_input_from_session(
    sess: Arc<Session>,
    input: Vec<UserInput>,
) -> ProtocolResult<Vec<ResponseItem>> {
    let turn_context = sess.new_default_turn().await;
    sess.record_context_updates_and_set_reference_context_item(turn_context.as_ref())
        .await;

    if !input.is_empty() {
        let input_item = model_input::response_input_item_from_user_input(input);
        let response_item = ResponseItem::from(input_item);
        sess.record_conversation_items(turn_context.as_ref(), std::slice::from_ref(&response_item))
            .await;
    }

    let prompt_input = sess
        .clone_history()
        .await
        .for_prompt(&turn_context.model_info.input_modalities);
    let session_capability: Arc<dyn thread_service_api::ThreadContextCapability> =
        Arc::clone(&sess) as Arc<dyn thread_service_api::ThreadContextCapability>;
    let router = built_tools(
        Arc::clone(&sess),
        Arc::clone(&turn_context),
        Arc::downgrade(&session_capability),
        &prompt_input,
        &HashSet::new(),
        Some(turn_context.turn_skills.outcome.as_ref()),
        None,
        &CancellationToken::new(),
    )
    .await?;
    let base_instructions = BaseInstructions {
        text: sess.base_instructions_for_turn().await,
    };
    let prompt = build_prompt(PromptBuildParams {
        input: prompt_input,
        tools: sess.services.tool_service.model_visible_specs(
            crate::session::turn::tool_service_request(&sess, &turn_context, &router),
        ),
        parallel_tool_calls: turn_context.model_info.supports_parallel_tool_calls,
        base_instructions,
        personality: turn_context.personality,
        output_schema: turn_context.final_output_json_schema.clone(),
        output_schema_strict: !is_guardian_reviewer_source(&turn_context.session_source),
    });

    Ok(prompt.get_formatted_input())
}
