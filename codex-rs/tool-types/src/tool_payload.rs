use std::borrow::Cow;

use protocol::models::SearchToolCallParams;

/// Canonical payload shapes accepted by model-visible tool runtimes.
#[derive(Clone, Debug)]
pub enum ToolPayload {
    Function { arguments: String },
    ToolSearch { arguments: SearchToolCallParams },
    Custom { input: String },
}

impl ToolPayload {
    pub fn log_payload(&self) -> Cow<'_, str> {
        match self {
            ToolPayload::Function { arguments } => Cow::Borrowed(arguments),
            ToolPayload::ToolSearch { arguments } => Cow::Borrowed(&arguments.query),
            ToolPayload::Custom { input } => Cow::Borrowed(input),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn log_payload_preserves_exact_text_for_all_payloads() {
        for text in ["", " \nquery λ\t", r#"{"nested":[null,false,"text"]}"#] {
            let payloads = [
                ToolPayload::Function {
                    arguments: text.to_owned(),
                },
                ToolPayload::Custom {
                    input: text.to_owned(),
                },
                ToolPayload::ToolSearch {
                    arguments: SearchToolCallParams {
                        query: text.to_owned(),
                        limit: Some(7),
                server: None,
                    },
                },
            ];
            for payload in payloads {
                for _ in 0..2 {
                    let preview = payload.log_payload();
                    assert_eq!(preview.as_ref(), text);
                    assert_eq!(
                        format!("ToolCall: sample {preview}"),
                        format!("ToolCall: sample {text}")
                    );
                }
                assert_eq!(payload.log_payload().into_owned(), text);
            }
        }
    }
}
