//! Bounded, content-free completeness evidence for one Responses stream.
//! Lengths prove stream coverage only; token counts always come from usage.
use std::collections::BTreeMap;
use std::collections::BTreeSet;

use serde_json::Value;

const MAX_SEGMENTS: usize = 128;
const MAX_ID_BYTES: usize = 512;

#[derive(Default)]
pub(crate) struct ResponsesGeneration {
    segments: BTreeMap<(String, i64), u64>,
    ineligible: bool,
    total_bytes: u64,
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn text(id: &str, value: &str) -> Value {
        json!({"id":id,"type":"message","role":"assistant","content":[{"type":"output_text","text":value}]})
    }

    #[test]
    fn complete_text_and_function_arguments_match_by_segment_without_token_estimation() {
        let mut capture = ResponsesGeneration::default();
        assert!(!capture.delta("response.output_text.delta", Some("m"), Some(0), Some("")));
        assert!(capture.delta("response.output_text.delta", Some("m"), Some(0), Some("你")));
        assert!(capture.delta("response.output_text.delta", Some("m"), Some(0), Some("好")));
        assert!(capture.delta("response.function_call_arguments.delta", Some("f"), None, Some("{}")));
        assert!(capture.completed(Some(&json!({"output":[text("m","你好"),
            {"id":"f","type":"function_call","arguments":"{}"}]}))));
        assert!(!capture.completed(Some(&json!({"output":[text("m","你好!"),
            {"id":"f","type":"function_call","arguments":"{}"}]}))));
    }

    #[test]
    fn final_only_opaque_missing_duplicate_or_unmatched_segments_are_excluded() {
        for output in [
            json!([text("m","hello")]),
            json!([{"id":"m","type":"reasoning"}]),
            json!([{"id":"m","type":"image_generation_call"}]),
            json!([{"type":"message","role":"assistant","content":[]}]),
            json!([text("m","hello"),text("m","hello")]),
        ] {
            assert!(!ResponsesGeneration::default().completed(Some(&json!({"output":output}))));
        }
        let mut missing = ResponsesGeneration::default();
        missing.delta("response.output_text.delta", None, Some(0), Some("hello"));
        assert!(!missing.completed(Some(&json!({"output":[text("m","hello")]}))));
        let mut extra = ResponsesGeneration::default();
        extra.delta("response.output_text.delta", Some("m"), Some(0), Some("hello"));
        extra.delta("response.output_text.delta", Some("other"), Some(0), Some("x"));
        assert!(!extra.completed(Some(&json!({"output":[text("m","hello")]}))));
        let mut opaque = ResponsesGeneration::default();
        opaque.delta("response.reasoning_text.delta", Some("r"), Some(0), Some("reason"));
        opaque.delta("response.output_text.delta", Some("m"), Some(0), Some("hello"));
        assert!(!opaque.completed(Some(&json!({"output":[text("m","hello")]}))));
    }

    #[test]
    fn capture_limits_only_remove_metric_eligibility() {
        let mut capture = ResponsesGeneration::default();
        for index in 0..=MAX_SEGMENTS {
            capture.delta("response.output_text.delta", Some(&index.to_string()), Some(0), Some("x"));
        }
        assert_eq!(capture.segments.len(), MAX_SEGMENTS);
        assert!(capture.ineligible);
        let mut overflow = ResponsesGeneration { total_bytes: u64::MAX, ..Default::default() };
        overflow.delta("response.output_text.delta", Some("m"), Some(0), Some("x"));
        assert!(overflow.ineligible);
    }
}

impl ResponsesGeneration {
    pub(crate) fn delta(&mut self, kind: &str, id: Option<&str>, index: Option<i64>, delta: Option<&str>) -> bool {
        let Some(delta) = delta.filter(|delta| !delta.is_empty()) else { return false; };
        let segment_index = match kind {
            "response.output_text.delta" => index.filter(|index| *index >= 0),
            "response.function_call_arguments.delta" => Some(-1),
            "response.reasoning_text.delta" | "response.reasoning_summary_text.delta"
            | "response.custom_tool_call_input.delta" => {
                self.ineligible = true;
                return true;
            }
            _ => return false,
        };
        let Some((id, index)) = id.filter(|id| !id.is_empty() && id.len() <= MAX_ID_BYTES).zip(segment_index) else {
            self.ineligible = true;
            return true;
        };
        let key = (id.to_string(), index);
        let Some(total) = self.total_bytes.checked_add(delta.len() as u64) else {
            self.ineligible = true;
            return true;
        };
        self.total_bytes = total;
        if !self.segments.contains_key(&key) && self.segments.len() >= MAX_SEGMENTS {
            self.ineligible = true;
            return true;
        }
        let length = self.segments.entry(key).or_default();
        if let Some(next) = length.checked_add(delta.len() as u64) {
            *length = next;
        } else {
            self.ineligible = true;
        }
        true
    }

    pub(crate) fn completed(&self, response: Option<&Value>) -> bool {
        if self.ineligible { return false; }
        let Some(output) = response.and_then(|response| response.get("output")).and_then(Value::as_array) else { return false; };
        if output.is_empty() || output.len() > MAX_SEGMENTS { return false; }
        let mut expected = BTreeMap::new();
        let mut ids = BTreeSet::new();
        let mut total = 0u64;
        for item in output {
            let Some(id) = item.get("id").and_then(Value::as_str)
                .filter(|id| !id.is_empty() && id.len() <= MAX_ID_BYTES) else { return false; };
            if !ids.insert(id) { return false; }
            match item.get("type").and_then(Value::as_str) {
                Some("message") if item.get("role").and_then(Value::as_str) == Some("assistant") => {
                    let Some(content) = item.get("content").and_then(Value::as_array) else { return false; };
                    if content.len() > MAX_SEGMENTS { return false; }
                    for (index, part) in content.iter().enumerate() {
                        if part.get("type").and_then(Value::as_str) != Some("output_text") { return false; }
                        let Some(text) = part.get("text").and_then(Value::as_str) else { return false; };
                        let Some(next) = total.checked_add(text.len() as u64) else { return false; };
                        total = next;
                        if !text.is_empty() && expected.insert((id.to_string(), index as i64), text.len() as u64).is_some() { return false; }
                    }
                }
                Some("function_call") => {
                    let Some(arguments) = item.get("arguments").and_then(Value::as_str) else { return false; };
                    let Some(next) = total.checked_add(arguments.len() as u64) else { return false; };
                    total = next;
                    if !arguments.is_empty() && expected.insert((id.to_string(), -1), arguments.len() as u64).is_some() { return false; }
                }
                _ => return false,
            }
            if expected.len() > MAX_SEGMENTS { return false; }
        }
        !expected.is_empty() && total == self.total_bytes && expected == self.segments
    }
}
