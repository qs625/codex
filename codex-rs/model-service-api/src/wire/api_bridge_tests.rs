use super::*;
use base64::Engine;
use pretty_assertions::assert_eq;

#[test]
fn diagnostic_request_ids_preserve_priority_and_tracking_fallback() {
    for (primary, secondary, expected) in [
        (
            Some(b"primary".as_slice()),
            Some("secondary"),
            Some("primary"),
        ),
        (Some(b"".as_slice()), Some("secondary"), Some("")),
        (
            Some(b"\xff".as_slice()),
            Some("secondary"),
            Some("secondary"),
        ),
        (None, Some("secondary"), Some("secondary")),
        (None, None, None),
    ] {
        let mut headers = HeaderMap::new();
        if let Some(primary) = primary {
            headers.insert(
                "x-request-id",
                http::HeaderValue::from_bytes(primary).unwrap(),
            );
        }
        if let Some(secondary) = secondary {
            headers.insert(
                "x-oai-request-id",
                http::HeaderValue::from_static(secondary),
            );
        }
        headers.insert("cf-ray", http::HeaderValue::from_static("ray"));
        let transport = |status| TransportError::Http {
            status,
            url: None,
            headers: Some(headers.clone()),
            body: None,
        };
        let debug = super::super::response_debug_context::extract_response_debug_context(
            &transport(http::StatusCode::UNAUTHORIZED),
        );
        assert_eq!(debug.request_id.as_deref(), expected);
        assert_eq!(debug.cf_ray.as_deref(), Some("ray"));
        let ProtocolErr::UnexpectedStatus(error) = map_api_error(ApiError::Transport(transport(
            http::StatusCode::UNAUTHORIZED,
        ))) else {
            panic!("expected unexpected status");
        };
        assert_eq!(error.request_id.as_deref(), expected);
        assert_eq!(error.cf_ray.as_deref(), Some("ray"));
        let ProtocolErr::RetryLimit(error) = map_api_error(ApiError::Transport(transport(
            http::StatusCode::TOO_MANY_REQUESTS,
        ))) else {
            panic!("expected retry limit");
        };
        assert_eq!(error.request_id.as_deref(), expected.or(Some("ray")));
    }
}

#[test]
fn diagnostic_error_codes_preserve_decode_fallbacks() {
    let encode = |value: &str| base64::engine::general_purpose::STANDARD.encode(value);
    for (encoded, expected) in [
        (None, None),
        (Some("%%%".to_string()), None),
        (Some(encode("not json")), None),
        (Some(encode("{}")), None),
        (Some(encode(r#"{"error":null}"#)), None),
        (Some(encode(r#"{"error":{"code":7}}"#)), None),
        (Some(encode(r#"{"error":{"code":null}}"#)), None),
        (Some(encode(r#"{"error":{"code":""}}"#)), Some("")),
        (
            Some(encode(r#"{"error":{"code":"expired"}}"#)),
            Some("expired"),
        ),
    ] {
        let mut headers = HeaderMap::new();
        if let Some(encoded) = encoded {
            headers.insert(
                "x-error-json",
                http::HeaderValue::from_str(&encoded).unwrap(),
            );
        }
        let transport = TransportError::Http {
            status: http::StatusCode::UNAUTHORIZED,
            url: None,
            headers: Some(headers),
            body: None,
        };
        let debug =
            super::super::response_debug_context::extract_response_debug_context(&transport);
        assert_eq!(debug.auth_error_code.as_deref(), expected);
        let ProtocolErr::UnexpectedStatus(error) = map_api_error(ApiError::Transport(transport))
        else {
            panic!("expected unexpected status");
        };
        assert_eq!(error.identity_error_code.as_deref(), expected);
    }
}

#[test]
fn map_api_error_maps_server_overloaded() {
    let err = map_api_error(ApiError::ServerOverloaded);
    assert!(matches!(err, ProtocolErr::ServerOverloaded));
}

#[test]
fn map_api_error_maps_server_overloaded_from_503_body() {
    let body = serde_json::json!({
        "error": {
            "code": "server_is_overloaded"
        }
    })
    .to_string();
    let err = map_api_error(ApiError::Transport(TransportError::Http {
        status: http::StatusCode::SERVICE_UNAVAILABLE,
        url: Some("http://example.com/v1/responses".to_string()),
        headers: None,
        body: Some(body),
    }));

    assert!(matches!(err, ProtocolErr::ServerOverloaded));
}

#[test]
fn map_api_error_maps_cyber_policy_from_400_body() {
    let body = serde_json::json!({
        "error": {
            "message": "This request has been flagged for potentially high-risk cyber activity.",
            "type": "invalid_request_error",
            "param": null,
            "code": "cyber_policy"
        }
    })
    .to_string();
    let err = map_api_error(ApiError::Transport(TransportError::Http {
        status: http::StatusCode::BAD_REQUEST,
        url: Some("http://example.com/v1/responses".to_string()),
        headers: None,
        body: Some(body),
    }));

    let ProtocolErr::CyberPolicy { message } = err else {
        panic!("expected ProtocolErr::CyberPolicy, got {err:?}");
    };
    assert_eq!(
        message,
        "This request has been flagged for potentially high-risk cyber activity."
    );
}

#[test]
fn map_api_error_maps_wrapped_websocket_cyber_policy_from_400_body() {
    let body = serde_json::json!({
        "type": "error",
        "status": 400,
        "error": {
            "message": "This websocket request was flagged.",
            "type": "invalid_request",
            "code": "cyber_policy"
        }
    })
    .to_string();
    let err = map_api_error(ApiError::Transport(TransportError::Http {
        status: http::StatusCode::BAD_REQUEST,
        url: Some("ws://example.com/v1/responses".to_string()),
        headers: None,
        body: Some(body),
    }));

    let ProtocolErr::CyberPolicy { message } = err else {
        panic!("expected ProtocolErr::CyberPolicy, got {err:?}");
    };
    assert_eq!(message, "This websocket request was flagged.");
}

#[test]
fn map_api_error_uses_cyber_policy_fallback_for_missing_message() {
    let body = serde_json::json!({
        "error": {
            "code": "cyber_policy"
        }
    })
    .to_string();
    let err = map_api_error(ApiError::Transport(TransportError::Http {
        status: http::StatusCode::BAD_REQUEST,
        url: Some("http://example.com/v1/responses".to_string()),
        headers: None,
        body: Some(body),
    }));

    let ProtocolErr::CyberPolicy { message } = err else {
        panic!("expected ProtocolErr::CyberPolicy, got {err:?}");
    };
    assert_eq!(
        message,
        "This request has been flagged for possible cybersecurity risk."
    );
}

#[test]
fn map_api_error_keeps_unknown_400_errors_generic() {
    let body = serde_json::json!({
        "error": {
            "message": "Some other bad request.",
            "code": "some_other_policy"
        }
    })
    .to_string();
    let err = map_api_error(ApiError::Transport(TransportError::Http {
        status: http::StatusCode::BAD_REQUEST,
        url: Some("http://example.com/v1/responses".to_string()),
        headers: None,
        body: Some(body.clone()),
    }));

    let ProtocolErr::InvalidRequest(message) = err else {
        panic!("expected ProtocolErr::InvalidRequest, got {err:?}");
    };
    assert_eq!(message, body);
}

#[test]
fn map_api_error_preserves_structured_invalid_model_input() {
    let body = serde_json::json!({
        "error": {
            "message": "Invalid historical tool arguments.",
            "type": "invalid_request_error",
            "param": "input[4].arguments",
            "code": "invalid_value"
        }
    })
    .to_string();
    let err = map_api_error(ApiError::Transport(TransportError::Http {
        status: http::StatusCode::BAD_REQUEST,
        url: Some("http://example.com/v1/responses".to_string()),
        headers: None,
        body: Some(body),
    }));

    let ProtocolErr::InvalidModelInput(details) = err else {
        panic!("expected ProtocolErr::InvalidModelInput, got {err:?}");
    };
    assert_eq!(details.param.as_deref(), Some("input[4].arguments"));
    assert_eq!(details.code.as_deref(), Some("invalid_value"));
    assert_eq!(details.source, None);
}

#[test]
fn attach_model_input_source_promotes_http_400_using_actual_outbound_mapping() {
    let body = serde_json::json!({
        "error": {
            "message": "Invalid historical tool arguments.",
            "type": "invalid_request_error",
            "param": "input[0].arguments",
            "code": "invalid_value"
        }
    })
    .to_string();
    let mut error = ApiError::Transport(TransportError::Http {
        status: http::StatusCode::BAD_REQUEST,
        url: Some("http://example.com/v1/responses".to_string()),
        headers: None,
        body: Some(body),
    });
    let target = ModelInputItemReference {
        kind: protocol::error::ModelInputItemKind::FunctionCall,
        call_id: "actual-call".to_string(),
    };

    attach_model_input_source(&mut error, &[Some(target.clone())]);

    let ApiError::InvalidModelInput(details) = error else {
        panic!("expected promoted invalid model input");
    };
    assert_eq!(details.input_index, Some(0));
    assert_eq!(details.source, Some(target));
}

#[test]
fn attach_model_input_source_preserves_http_cyber_policy_classification() {
    let body = serde_json::json!({
        "error": {
            "message": "This request was flagged.",
            "type": "invalid_request_error",
            "param": "input[0].arguments",
            "code": "cyber_policy"
        }
    })
    .to_string();
    let mut error = ApiError::Transport(TransportError::Http {
        status: http::StatusCode::BAD_REQUEST,
        url: Some("http://example.com/v1/responses".to_string()),
        headers: None,
        body: Some(body),
    });
    let target = ModelInputItemReference {
        kind: protocol::error::ModelInputItemKind::FunctionCall,
        call_id: "call-1".to_string(),
    };

    attach_model_input_source(&mut error, &[Some(target)]);

    assert!(matches!(error, ApiError::Transport(_)));
}

#[test]
fn map_api_error_maps_usage_limit_limit_name_header() {
    let mut headers = HeaderMap::new();
    headers.insert(
        ACTIVE_LIMIT_HEADER,
        http::HeaderValue::from_static("codex_other"),
    );
    headers.insert(
        "x-codex-other-limit-name",
        http::HeaderValue::from_static("codex_other"),
    );
    let body = serde_json::json!({
        "error": {
            "type": "usage_limit_reached",
            "plan_type": "pro",
        }
    })
    .to_string();
    let err = map_api_error(ApiError::Transport(TransportError::Http {
        status: http::StatusCode::TOO_MANY_REQUESTS,
        url: Some("http://example.com/v1/responses".to_string()),
        headers: Some(headers),
        body: Some(body),
    }));

    let ProtocolErr::UsageLimitReached(usage_limit) = err else {
        panic!("expected ProtocolErr::UsageLimitReached, got {err:?}");
    };
    assert_eq!(
        usage_limit
            .rate_limits
            .as_ref()
            .and_then(|snapshot| snapshot.limit_name.as_deref()),
        Some("codex_other")
    );
}

#[test]
fn map_api_error_does_not_fallback_limit_name_to_limit_id() {
    let mut headers = HeaderMap::new();
    headers.insert(
        ACTIVE_LIMIT_HEADER,
        http::HeaderValue::from_static("codex_other"),
    );
    let body = serde_json::json!({
        "error": {
            "type": "usage_limit_reached",
            "plan_type": "pro",
        }
    })
    .to_string();
    let err = map_api_error(ApiError::Transport(TransportError::Http {
        status: http::StatusCode::TOO_MANY_REQUESTS,
        url: Some("http://example.com/v1/responses".to_string()),
        headers: Some(headers),
        body: Some(body),
    }));

    let ProtocolErr::UsageLimitReached(usage_limit) = err else {
        panic!("expected ProtocolErr::UsageLimitReached, got {err:?}");
    };
    assert_eq!(
        usage_limit
            .rate_limits
            .as_ref()
            .and_then(|snapshot| snapshot.limit_name.as_deref()),
        None
    );
}

#[test]
fn map_api_error_extracts_identity_auth_details_from_headers() {
    let mut headers = HeaderMap::new();
    headers.insert("x-request-id", http::HeaderValue::from_static("req-401"));
    headers.insert(CF_RAY_HEADER, http::HeaderValue::from_static("ray-401"));
    headers.insert(
        X_OPENAI_AUTHORIZATION_ERROR_HEADER,
        http::HeaderValue::from_static("missing_authorization_header"),
    );
    let x_error_json =
        base64::engine::general_purpose::STANDARD.encode(r#"{"error":{"code":"token_expired"}}"#);
    headers.insert(
        "x-error-json",
        http::HeaderValue::from_str(&x_error_json).expect("valid x-error-json header"),
    );

    let err = map_api_error(ApiError::Transport(TransportError::Http {
        status: http::StatusCode::UNAUTHORIZED,
        url: Some("https://chatgpt.com/backend-api/codex/models".to_string()),
        headers: Some(headers),
        body: Some(r#"{"detail":"Unauthorized"}"#.to_string()),
    }));

    let ProtocolErr::UnexpectedStatus(err) = err else {
        panic!("expected ProtocolErr::UnexpectedStatus, got {err:?}");
    };
    assert_eq!(err.request_id.as_deref(), Some("req-401"));
    assert_eq!(err.cf_ray.as_deref(), Some("ray-401"));
    assert_eq!(
        err.identity_authorization_error.as_deref(),
        Some("missing_authorization_header")
    );
    assert_eq!(err.identity_error_code.as_deref(), Some("token_expired"));
}
