use crate::models::ResponseItem;
use crate::models::user_message_response_item;
use schemars::JsonSchema;
use serde::Deserialize;
use serde::Serialize;
use ts_rs::TS;

const START_MARKER: &str = "<event_driven_tool>";
const END_MARKER: &str = "</event_driven_tool>";

#[derive(Debug, Clone, Deserialize, Serialize, PartialEq, Eq, TS, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct EventDrivenToolTrigger {
    pub tool: String,
    pub title: String,
    pub text: String,
}

impl EventDrivenToolTrigger {
    pub fn render_message_text(&self) -> String {
        // `EventDrivenToolTrigger` only contains strings, so serialization
        // cannot fail today. If a future field ever makes it fallible, emit a
        // fixed valid JSON placeholder instead of hand-built unescaped JSON.
        let body = serde_json::to_string(self)
            .unwrap_or_else(|_| r#"{"error":"serialization failed"}"#.to_string());
        format!("{START_MARKER}{body}{END_MARKER}")
    }

    pub fn to_response_item(&self) -> ResponseItem {
        user_message_response_item(self.render_message_text())
    }
}

#[cfg(test)]
mod tests {
    use super::EventDrivenToolTrigger;

    #[test]
    fn event_driven_tool_trigger_renders_provider_message() {
        let trigger = EventDrivenToolTrigger {
            tool: "fs_subscribe".to_string(),
            title: "File watch triggered".to_string(),
            text: "build.log changed".to_string(),
        };

        let text = trigger.render_message_text();
        assert!(text.starts_with("<event_driven_tool>"));
        assert!(text.ends_with("</event_driven_tool>"));
    }
}
