use schemars::JsonSchema;
use serde::Deserialize;
use serde::Serialize;
use ts_rs::TS;

/// Conservative cap so one user message cannot monopolize a large context window.
pub const MAX_USER_INPUT_TEXT_CHARS: usize = 1 << 20;

#[derive(Debug, Clone, Deserialize, Serialize, PartialEq, TS, JsonSchema)]
pub struct ConversationAnnotationInput {
    pub id: String,
    pub destination_thread_id: String,
    pub source: ConversationAnnotationSource,
    pub comment: String,
    pub selections: Vec<ConversationAnnotationSelection>,
}

#[derive(Debug, Clone, Deserialize, Serialize, PartialEq, TS, JsonSchema)]
#[serde(tag = "type", rename_all = "snake_case", rename_all_fields = "camelCase")]
pub enum ConversationAnnotationSource {
    BrowserDom {
        annotation_session_id: String,
        browser_tab_id: String,
        page_url: String,
        page_title: String,
    },
    AppDom {
        surface: String,
    },
}

#[derive(Debug, Clone, Deserialize, Serialize, PartialEq, TS, JsonSchema)]
#[serde(tag = "type", rename_all = "snake_case", rename_all_fields = "camelCase")]
pub enum ConversationAnnotationSelection {
    BrowserDom {
        id: String,
        summary: String,
        selector_hint: String,
        role: Option<String>,
    },
    AppDom {
        id: String,
        #[serde(default)]
        ordinal: u32,
        summary: String,
        #[serde(default)]
        comment: String,
        descriptor: AppDomAnnotationDescriptor,
    },
}

#[derive(Debug, Clone, Deserialize, Serialize, PartialEq, TS, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct AppDomAnnotationDescriptor {
    pub surface: String,
    pub region: String,
    pub tag: String,
    pub role: Option<String>,
    pub label: Option<String>,
    pub text_excerpt: Option<String>,
    #[serde(default)]
    pub ancestry_hints: Vec<String>,
}

/// User input
#[non_exhaustive]
#[derive(Debug, Clone, Deserialize, Serialize, PartialEq, TS, JsonSchema)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum UserInput {
    Text {
        text: String,
        /// UI-defined spans within `text` that should be treated as special elements.
        /// These are byte ranges into the UTF-8 `text` buffer and are used to render
        /// or persist rich input markers (e.g., image placeholders) across history
        /// and resume without mutating the literal text.
        #[serde(default)]
        text_elements: Vec<TextElement>,
    },
    /// Pre‑encoded data: URI image.
    Image {
        image_url: String,
        /// Stable opaque identity assigned when the image first enters a thread.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[ts(optional)]
        attachment_id: Option<String>,
    },

    /// Local image path provided by the user.  This will be converted to an
    /// `Image` variant (base64 data URL) during request serialization.
    LocalImage {
        path: std::path::PathBuf,
        /// Stable opaque identity assigned when the image first enters a thread.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[ts(optional)]
        attachment_id: Option<String>,
    },

    /// Skill selected by the user (name + path to SKILL.md).
    Skill {
        name: String,
        path: std::path::PathBuf,
    },
    /// Explicit structured mention selected by the user.
    ///
    /// `path` identifies the exact mention target, for example
    /// `app://<connector-id>`.
    Mention { name: String, path: String },
    /// A structured annotation authored against a live Browser or App DOM surface.
    ConversationAnnotation {
        id: String,
        destination_thread_id: String,
        source: ConversationAnnotationSource,
        comment: String,
        selections: Vec<ConversationAnnotationSelection>,
    },
    /// Client-authored inter-agent message envelope.
    ///
    /// The client owns agent identity; `author` and `recipient` must be valid
    /// absolute `AgentPath` values (the same rules `AgentPath` enforces on
    /// deserialize) so the recorded envelope can be read back from rollouts.
    /// The server maps this into a model-visible
    /// `InterAgentCommunication` record so the existing model envelope and the
    /// `collabAgentMessage` UI card both render without new projection code.
    InterAgent {
        author: String,
        recipient: String,
        /// Opaque operation label, e.g. `spawn_agent` or `followup_task`.
        #[serde(default)]
        operation: String,
        #[serde(default)]
        content: String,
    },
}

impl ConversationAnnotationInput {
    pub fn prompt_text(&self) -> String {
        let selections = self
            .selections
            .iter()
            .enumerate()
            .map(|(index, selection)| match selection {
                ConversationAnnotationSelection::BrowserDom {
                    summary,
                    selector_hint,
                    role,
                    ..
                } => {
                    let role = role
                        .as_deref()
                        .map(|role| format!("; role={role}"))
                        .unwrap_or_default();
                    format!("{}. {}{}; selector={}", index + 1, summary, role, selector_hint)
                }
                ConversationAnnotationSelection::AppDom {
                    ordinal,
                    summary,
                    comment,
                    descriptor,
                    ..
                } => {
                    let ordinal = if *ordinal == 0 {
                        u32::try_from(index + 1).unwrap_or(u32::MAX)
                    } else {
                        *ordinal
                    };
                    let comment = if comment.is_empty() {
                        self.comment.as_str()
                    } else {
                        comment.as_str()
                    };
                    format!(
                        "{ordinal}. {summary}; target={}/{} <{}>; comment={comment}",
                        descriptor.surface, descriptor.region, descriptor.tag
                    )
                }
            })
            .collect::<Vec<_>>()
            .join("\n");
        let source = match &self.source {
            ConversationAnnotationSource::BrowserDom {
                browser_tab_id,
                page_url,
                page_title,
                ..
            } => format!("Browser DOM\nPage: {page_title} ({page_url})\nTab: {browser_tab_id}"),
            ConversationAnnotationSource::AppDom { surface } => {
                format!("App DOM\nSurface: {surface}")
            }
        };
        format!(
            "Conversation annotation\nAnnotation: {}\n{}\nDestination: {}\nSelections:\n{}\nComment: {}",
            self.id,
            source,
            self.destination_thread_id,
            selections,
            self.comment
        )
    }
}

#[derive(Debug, Clone, Deserialize, Serialize, PartialEq, TS, JsonSchema)]
pub struct TextElement {
    /// Byte range in the parent `text` buffer that this element occupies.
    pub byte_range: ByteRange,
    /// Optional human-readable placeholder for the element, displayed in the UI.
    placeholder: Option<String>,
}

impl TextElement {
    pub fn new(byte_range: ByteRange, placeholder: Option<String>) -> Self {
        Self {
            byte_range,
            placeholder,
        }
    }

    pub fn set_placeholder(&mut self, placeholder: Option<String>) {
        self.placeholder = placeholder;
    }

    /// Returns the stored placeholder without falling back to the text buffer.
    ///
    /// This must only be used inside `From<TextElement>` implementations on equivalent
    /// protocol types where the source text is unavailable. Prefer `placeholder(text)`
    /// everywhere else.
    #[doc(hidden)]
    pub fn _placeholder_for_conversion_only(&self) -> Option<&str> {
        self.placeholder.as_deref()
    }

    pub fn placeholder<'a>(&'a self, text: &'a str) -> Option<&'a str> {
        self.placeholder
            .as_deref()
            .or_else(|| text.get(self.byte_range.start..self.byte_range.end))
    }
}

#[derive(Debug, Clone, Copy, Deserialize, Serialize, PartialEq, Eq, TS, JsonSchema)]
pub struct ByteRange {
    /// Start byte offset (inclusive) within the UTF-8 text buffer.
    pub start: usize,
    /// End byte offset (exclusive) within the UTF-8 text buffer.
    pub end: usize,
}

impl From<std::ops::Range<usize>> for ByteRange {
    fn from(range: std::ops::Range<usize>) -> Self {
        Self {
            start: range.start,
            end: range.end,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::ConversationAnnotationInput;
    use super::ConversationAnnotationSelection;
    use super::ConversationAnnotationSource;

    #[test]
    fn browser_annotation_prompt_preserves_exact_css_locator() {
        let selector = "main > section:nth-of-type(2) > button[aria-label=\"Save\"]";
        let prompt = ConversationAnnotationInput {
            id: "annotation-1".to_string(),
            destination_thread_id: "thread-origin".to_string(),
            source: ConversationAnnotationSource::BrowserDom {
                annotation_session_id: "tab-1:3".to_string(),
                browser_tab_id: "tab-1".to_string(),
                page_url: "https://example.com".to_string(),
                page_title: "Example".to_string(),
            },
            comment: "Fix this action".to_string(),
            selections: vec![ConversationAnnotationSelection::BrowserDom {
                id: "selection-1".to_string(),
                summary: "Save".to_string(),
                selector_hint: selector.to_string(),
                role: Some("button".to_string()),
            }],
        }
        .prompt_text();

        assert!(prompt.contains(&format!("selector={selector}")));
        assert!(prompt.contains("Destination: thread-origin"));
    }

    #[test]
    fn legacy_app_dom_selection_defaults_new_identity_fields_safely() {
        let selection: ConversationAnnotationSelection = serde_json::from_value(
            serde_json::json!({
                "type": "app_dom",
                "id": "legacy-selection",
                "summary": "Legacy target",
                "descriptor": {
                    "surface": "morpheus_app",
                    "region": "conversation",
                    "tag": "article",
                    "role": null,
                    "label": "Legacy target",
                    "textExcerpt": null,
                    "ancestryHints": []
                }
            }),
        )
        .expect("legacy selection should remain readable");

        assert!(matches!(
            selection,
            ConversationAnnotationSelection::AppDom {
                ordinal: 0,
                comment,
                ..
            } if comment.is_empty()
        ));
    }
}
