use super::*;

#[test]
fn notification_round_trip_retains_identity_origin_status_and_ordered_images() {
    for status in [
        CodeModeCellStatus::Output,
        CodeModeCellStatus::Completed,
        CodeModeCellStatus::Failed,
        CodeModeCellStatus::Terminated,
    ] {
        let content = vec![
            ContentItem::InputText { text: "before λ".into() },
            ContentItem::InputImage {
                image_url: "data:image/png;base64,AA==".into(),
                detail: Some(ImageDetail::Low),
            },
            ContentItem::OutputText { text: "after".into() },
        ];
        let item = ResponseItem::CodeModeCellNotification {
            id: Some("origin:call:cell:2".into()),
            origin_turn_id: "origin".into(),
            origin_call_id: "call".into(),
            cell_id: "cell".into(),
            status,
            content: content.clone(),
        };
        let encoded = serde_json::to_string(&item).unwrap();
        let decoded: ResponseItem = serde_json::from_str(&encoded).unwrap();
        assert_eq!(decoded, item);
        let ResponseItem::Message { role, content: projected, .. } =
            code_mode_cell_notification_message(decoded)
        else { panic!("expected provider message") };
        assert_eq!(role, "user");
        assert_eq!(projected.len(), 4);
        assert_eq!(projected[1], content[0]);
        assert_eq!(projected[2], content[1]);
        assert_eq!(projected[3], ContentItem::InputText { text: "after".into() });
    }
}

#[test]
fn unknown_future_response_item_remains_other() {
    let item: ResponseItem = serde_json::from_str(
        r#"{"type":"future_cell_fact","content":[{"type":"input_text","text":"x"}]}"#,
    ).unwrap();
    assert_eq!(item, ResponseItem::Other);
}
