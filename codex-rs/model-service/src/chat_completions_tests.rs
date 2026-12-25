use super::*;
use assert_matches::assert_matches;
use futures::StreamExt;
use pretty_assertions::assert_eq;
use protocol::models::FunctionCallOutputBody;
use protocol::models::FunctionCallOutputPayload;
use serde_json::json;

#[tokio::test]
async fn source_usage_new_details_do_not_change_chat_success_or_legacy_usage() {
    use protocol::protocol::SourceTokenCount::*;
    let cases = [
        (json!(null), Missing),
        (json!({}), Missing),
        (json!({"cached_tokens": null}), Missing),
        (json!({"cached_tokens": 0}), Integer { value: 0 }),
        (json!({"cached_tokens": -1}), Integer { value: -1 }),
        (json!({"cached_tokens": 7}), Integer { value: 7 }),
        (json!({"cached_tokens": 1.0}), Invalid),
        (json!({"cached_tokens": u64::MAX}), Invalid),
        (json!({"cached_tokens": "7"}), Invalid),
        (json!([]), Invalid),
        (json!(true), Invalid),
    ];
    for (details, expected) in cases {
        let response = parse_chat_response(&serde_json::to_vec(&json!({
            "id": "chat-source",
            "choices": [{"message": {"content": "ok"}, "finish_reason": "stop"}],
            "usage": {
                "prompt_tokens": 10, "completion_tokens": 2, "total_tokens": 12,
                "prompt_tokens_details": details,
            },
        })).unwrap()).unwrap();
        let mut stream = stream_from_chat_response(response, None).await;
        assert_matches!(stream.next().await, Some(Ok(ResponseEvent::Created)));
        assert_matches!(stream.next().await, Some(Ok(ResponseEvent::OutputItemDone(_))));
        match stream.next().await.unwrap().unwrap() {
            ResponseEvent::Completed { source_usage, token_usage, .. } => {
                assert_eq!(source_usage.input_tokens, Integer { value: 10 });
                assert_eq!(source_usage.cached_input_tokens, expected);
                assert_eq!(source_usage.output_tokens, Integer { value: 2 });
                assert_eq!(token_usage.unwrap(), TokenUsage {
                    input_tokens: 10, cached_input_tokens: 0, output_tokens: 2,
                    reasoning_output_tokens: 0, total_tokens: 12,
                });
            }
            event => panic!("unexpected {event:?}"),
        }
        assert!(stream.next().await.is_none());
    }
    assert!(serde_json::from_value::<ChatUsage>(json!({"prompt_tokens": "bad"})).is_err());
}

#[tokio::test]
async fn source_usage_chat_total_output_preserves_missing_and_zero() {
    use protocol::protocol::SourceTokenCount;
    for (completion, expected) in [
        (None, SourceTokenCount::Missing),
        (Some(0), SourceTokenCount::Integer { value: 0 }),
        (Some(349), SourceTokenCount::Integer { value: 349 }),
    ] {
        let mut usage = json!({"prompt_tokens":10,"total_tokens":10});
        if let Some(completion) = completion {
            usage["completion_tokens"] = json!(completion);
        }
        let response = parse_chat_response(&serde_json::to_vec(&json!({
            "id":"chat-rate","choices":[{"message":{"content":"fixture"},"finish_reason":"stop"}],
            "usage":usage,
        })).unwrap()).unwrap();
        let mut stream = stream_from_chat_response(response, None).await;
        let mut completed = false;
        while let Some(event) = stream.next().await {
            if let ResponseEvent::Completed { source_usage, .. } = event.unwrap() {
                assert_eq!(source_usage.output_tokens, expected);
                completed = true;
            }
        }
        assert!(completed);
    }
}

#[tokio::test]
async fn source_usage_raw_chat_fields_cannot_add_provider_errors() {
    use protocol::protocol::SourceTokenCount::*;
    let details_cases = [
        r#""prompt_tokens_details":{},"prompt_tokens_details":{}"#.to_string(),
        r#""prompt_tokens_details":1e400"#.to_string(),
        r#""prompt_tokens_details":{"cached_tokens":1,"cached_tokens":2}"#.to_string(),
        r#""prompt_tokens_details":{"cached_tokens":1e400}"#.to_string(),
        format!(r#""prompt_tokens_details":{}0{}"#, "[".repeat(200), "]".repeat(200)),
    ];
    for details in details_cases {
        let body = format!(
            r#"{{"id":"raw","choices":[{{"message":{{"content":"ok"}},"finish_reason":"stop"}}],"usage":{{"prompt_tokens":10,{details}}}}}"#
        );
        let response = parse_chat_response(body.as_bytes()).expect("old ignored fields still succeed");
        let mut stream = stream_from_chat_response(response, None).await;
        let mut completed = false;
        while let Some(event) = stream.next().await {
            if let ResponseEvent::Completed { source_usage, .. } = event.unwrap() {
                assert_eq!(source_usage.input_tokens, Integer { value: 10 });
                assert_eq!(source_usage.cached_input_tokens, Invalid);
                completed = true;
            }
        }
        assert!(completed);
        let invalid_prompt = body.replace(r#""prompt_tokens":10"#, r#""prompt_tokens":"bad""#);
        let original = serde_json::from_slice::<ChatCompletionsResponse>(invalid_prompt.as_bytes())
            .unwrap_err();
        match parse_chat_response(invalid_prompt.as_bytes()) {
            Err(ApiError::Stream(message)) => assert_eq!(message, format!(
                "failed to decode chat completions response: {original}; body: {}",
                crate::decode_error_body_preview(invalid_prompt.as_bytes())
            )),
            _ => panic!("original prompt error changed"),
        }
    }
}

#[test]
fn maps_responses_request_to_chat_completions_body() {
    let request = ResponsesApiRequest {
        model: "gpt-test".to_string(),
        instructions: "Be concise".to_string(),
        input_sources: Vec::new(),
        input: vec![
            ResponseItem::Message {
                id: None,
                role: "user".to_string(),
                content: vec![ContentItem::InputText {
                    text: "hi".to_string(),
                }],
                phase: None,
            },
            ResponseItem::FunctionCall {
                id: None,
                name: "get_horoscope".to_string(),
                namespace: None,
                arguments: r#"{"sign":"Aquarius"}"#.to_string(),
                call_id: "call_1".to_string(),
            },
            ResponseItem::FunctionCallOutput {
                call_id: "call_1".to_string(),
                output: FunctionCallOutputPayload {
                    body: FunctionCallOutputBody::Text("great day".to_string()),
                    success: None,
                },
            },
        ],
        tools: vec![
            json!({
                "type": "function",
                "name": "get_horoscope",
                "description": "Get horoscope",
                "strict": false,
                "parameters": {"type": "object"}
            }),
            json!({"type": "web_search"}),
        ],
        tool_choice: "auto".to_string(),
        parallel_tool_calls: true,
        reasoning: None,
        store: false,
        stream: true,
        include: Vec::new(),
        service_tier: None,
        prompt_cache_key: None,
        text: None,
        client_metadata: None,
        chat_completions_max_tokens: Some(500),
    };

    let mapped = chat_request_from_responses(request).expect("request maps");
    assert_eq!(
        serde_json::to_value(mapped).expect("serialize"),
        json!({
            "model": "gpt-test",
            "messages": [
                {"role": "system", "content": "Be concise"},
                {"role": "user", "content": "hi"},
                {
                    "role": "assistant",
                    "tool_calls": [{
                        "id": "call_1",
                        "type": "function",
                        "function": {
                            "name": "get_horoscope",
                            "arguments": "{\"sign\":\"Aquarius\"}"
                        }
                    }]
                },
                {"role": "tool", "content": "great day", "tool_call_id": "call_1"}
            ],
            "tools": [{
                "type": "function",
                "function": {
                    "name": "get_horoscope",
                    "description": "Get horoscope",
                    "parameters": {"type": "object"},
                    "strict": false
                }
            }],
            "tool_choice": "auto",
            "parallel_tool_calls": true,
            "max_tokens": 500,
            "stream": false
        })
    );
}

#[test]
fn omits_tool_options_when_no_function_tools_are_sent() {
    let request = ResponsesApiRequest {
        model: "gpt-test".to_string(),
        instructions: String::new(),
        input_sources: Vec::new(),
        input: vec![ResponseItem::Message {
            id: None,
            role: "user".to_string(),
            content: vec![ContentItem::InputText {
                text: "hi".to_string(),
            }],
            phase: None,
        }],
        tools: Vec::new(),
        tool_choice: "auto".to_string(),
        parallel_tool_calls: true,
        reasoning: None,
        store: false,
        stream: true,
        include: Vec::new(),
        service_tier: None,
        prompt_cache_key: None,
        text: None,
        client_metadata: None,
        chat_completions_max_tokens: None,
    };

    let mapped = chat_request_from_responses(request).expect("request maps");
    assert_eq!(
        serde_json::to_value(mapped).expect("serialize"),
        json!({
            "model": "gpt-test",
            "messages": [{"role": "user", "content": "hi"}],
            "stream": false
        })
    );
}

#[test]
fn maps_chat_response_to_response_items() {
    let response: ChatCompletionsResponse = serde_json::from_value(json!({
        "id": "chatcmpl_1",
        "choices": [{
            "finish_reason": "tool_calls",
            "message": {
                "role": "assistant",
                "content": "checking",
                "tool_calls": [{
                    "id": "call_1",
                    "type": "function",
                    "function": {
                        "name": "get_horoscope",
                        "arguments": "{\"sign\":\"Aquarius\"}"
                    }
                }]
            }
        }],
        "usage": {
            "prompt_tokens": 10,
            "completion_tokens": 3,
            "total_tokens": 13
        }
    }))
    .expect("decode");

    let items = output_items_from_choice(response.choices.into_iter().next().expect("choice"));
    assert_eq!(
        items,
        vec![
            ResponseItem::Message {
                id: None,
                role: "assistant".to_string(),
                content: vec![ContentItem::OutputText {
                    text: "checking".to_string()
                }],
                phase: None,
            },
            ResponseItem::FunctionCall {
                id: None,
                name: "get_horoscope".to_string(),
                namespace: None,
                arguments: r#"{"sign":"Aquarius"}"#.to_string(),
                call_id: "call_1".to_string(),
            },
        ]
    );
}

#[test]
fn accepts_legacy_function_call_finish_reason() {
    let response: ChatCompletionsResponse = serde_json::from_value(json!({
        "id": "chatcmpl_1",
        "choices": [{
            "finish_reason": "function_call",
            "message": {
                "role": "assistant",
                "content": null,
                "function_call": {
                    "name": "get_horoscope",
                    "arguments": "{}"
                }
            }
        }]
    }))
    .expect("decode");

    let items = output_items_from_choice(response.choices.into_iter().next().expect("choice"));
    assert_eq!(
        items,
        vec![ResponseItem::FunctionCall {
            id: None,
            name: "get_horoscope".to_string(),
            namespace: None,
            arguments: "{}".to_string(),
            call_id: "legacy_function_call".to_string(),
        }]
    );
}

#[tokio::test]
async fn chat_response_stream_uses_complete_items_without_text_delta() {
    let response: ChatCompletionsResponse = serde_json::from_value(json!({
        "id": "chatcmpl_1",
        "choices": [{
            "finish_reason": "stop",
            "message": {
                "role": "assistant",
                "content": "done"
            }
        }]
    }))
    .expect("decode");

    let mut stream = stream_from_chat_response(response, Some("req_1".to_string())).await;
    assert_eq!(stream.upstream_request_id(), Some("req_1"));
    assert_matches!(
        stream.next().await.expect("created").expect("event"),
        ResponseEvent::Created
    );
    assert_matches!(
        stream.next().await.expect("output item").expect("event"),
        ResponseEvent::OutputItemDone(ResponseItem::Message { role, content, .. })
            if role == "assistant"
                && content == vec![ContentItem::OutputText { text: "done".to_string() }]
    );
    assert_matches!(
        stream.next().await.expect("completed").expect("event"),
        ResponseEvent::Completed {
            response_id,
            token_usage: None,
            source_usage,
            end_turn: Some(true),
        } if response_id == "chatcmpl_1" && source_usage == Default::default()
    );
    assert!(stream.next().await.is_none());
}

#[tokio::test]
async fn chat_response_stream_errors_on_empty_choices() {
    let response: ChatCompletionsResponse = serde_json::from_value(json!({
        "id": "chatcmpl_1",
        "choices": []
    }))
    .expect("decode");

    let mut stream = stream_from_chat_response(response, None).await;
    assert_matches!(
        stream.next().await.expect("created").expect("event"),
        ResponseEvent::Created
    );
    assert_matches!(
        stream.next().await.expect("error"),
        Err(ApiError::Stream(message)) if message.contains("choices")
    );
    assert!(stream.next().await.is_none());
}

#[tokio::test]
async fn chat_response_stream_errors_on_truncated_finish_reason() {
    let response: ChatCompletionsResponse = serde_json::from_value(json!({
        "id": "chatcmpl_1",
        "choices": [{
            "finish_reason": "length",
            "message": {
                "role": "assistant",
                "content": "partial"
            }
        }]
    }))
    .expect("decode");

    let mut stream = stream_from_chat_response(response, None).await;
    assert_matches!(
        stream.next().await.expect("created").expect("event"),
        ResponseEvent::Created
    );
    assert_matches!(
        stream.next().await.expect("error"),
        Err(ApiError::Stream(message)) if message.contains("length")
    );
    assert!(stream.next().await.is_none());
}

#[test]
fn function_call_output_content_items_keep_images_in_tool_message() {
    use protocol::models::FunctionCallOutputContentItem;
    use protocol::models::ImageDetail;
    use protocol::models::ResponseItem;

    // Mirrors `ViewImageOutput::to_response_item`: a text tag plus an image.
    let item = ResponseItem::FunctionCallOutput {
        call_id: "view-call".to_string(),
        output: FunctionCallOutputPayload {
            body: FunctionCallOutputBody::ContentItems(vec![
                FunctionCallOutputContentItem::InputText {
                    text: "<image attachment_id=img-1>".to_string(),
                },
                FunctionCallOutputContentItem::InputImage {
                    image_url: "data:image/png;base64,AA==".to_string(),
                    detail: Some(ImageDetail::High),
                },
            ]),
            success: Some(true),
        },
    };

    let message = serde_json::to_value(chat_message_from_response_item(item).unwrap()).unwrap();
    assert_eq!(message["role"], "tool");
    assert_eq!(message["tool_call_id"], "view-call");
    assert_eq!(message["content"][0]["type"], "text");
    assert_eq!(message["content"][0]["text"], "<image attachment_id=img-1>");
    assert_eq!(message["content"][1]["type"], "image_url");
    assert_eq!(
        message["content"][1]["image_url"]["url"],
        "data:image/png;base64,AA=="
    );
    assert_eq!(message["content"][1]["image_url"]["detail"], "high");
}

#[test]
fn custom_tool_call_output_content_items_keep_images_in_tool_message() {
    use protocol::models::FunctionCallOutputContentItem;
    use protocol::models::ResponseItem;

    let item = ResponseItem::CustomToolCallOutput {
        call_id: "custom-call".to_string(),
        name: Some("view_image".to_string()),
        output: FunctionCallOutputPayload {
            body: FunctionCallOutputBody::ContentItems(vec![
                FunctionCallOutputContentItem::InputText {
                    text: "label".to_string(),
                },
                FunctionCallOutputContentItem::InputImage {
                    image_url: "data:image/jpeg;base64,BB==".to_string(),
                    detail: None,
                },
            ]),
            success: None,
        },
    };

    let message = serde_json::to_value(chat_message_from_response_item(item).unwrap()).unwrap();
    assert_eq!(message["role"], "tool");
    assert_eq!(message["tool_call_id"], "custom-call");
    assert_eq!(message["content"][1]["type"], "image_url");
    assert_eq!(
        message["content"][1]["image_url"]["url"],
        "data:image/jpeg;base64,BB=="
    );
    assert!(message["content"][1]["image_url"].get("detail").is_none());
}

#[test]
fn function_call_output_image_only_content_items_still_send_image() {
    use protocol::models::FunctionCallOutputContentItem;
    use protocol::models::ResponseItem;

    let item = ResponseItem::FunctionCallOutput {
        call_id: "image-only".to_string(),
        output: FunctionCallOutputPayload {
            body: FunctionCallOutputBody::ContentItems(vec![
                FunctionCallOutputContentItem::InputImage {
                    image_url: "data:image/png;base64,CC==".to_string(),
                    detail: None,
                },
            ]),
            success: Some(true),
        },
    };

    let message = serde_json::to_value(chat_message_from_response_item(item).unwrap()).unwrap();
    assert_eq!(message["content"][0]["type"], "image_url");
    assert_eq!(
        message["content"][0]["image_url"]["url"],
        "data:image/png;base64,CC=="
    );
}
