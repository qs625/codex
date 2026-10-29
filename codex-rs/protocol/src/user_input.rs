use schemars::JsonSchema;
use serde::Deserialize;
use serde::Serialize;
use ts_rs::TS;

/// Conservative cap so one user message cannot monopolize a large context window.
pub const MAX_USER_INPUT_TEXT_CHARS: usize = 1 << 20;

#[derive(Debug, Clone, Deserialize, Serialize, PartialEq, TS, JsonSchema)]
pub struct BrowserAnnotationSelection {
    pub id: String,
    pub summary: String,
    pub selector_hint: String,
    pub role: Option<String>,
}

#[derive(Debug, Clone, Deserialize, Serialize, PartialEq, TS, JsonSchema)]
pub struct BrowserAnnotationInput {
    pub annotation_session_id: String,
    pub browser_tab_id: String,
    pub page_url: String,
    pub page_title: String,
    pub destination_thread_id: String,
    pub comment: String,
    pub selections: Vec<BrowserAnnotationSelection>,
}

#[derive(Debug, Clone, Deserialize, Serialize, PartialEq, TS, JsonSchema)]
pub struct AppAnnotationInput {
    pub request_id: String,
    pub annotation_id: String,
    pub surface: String,
    pub region: String,
    pub tag: String,
    pub role: Option<String>,
    pub label: Option<String>,
    pub text_excerpt: Option<String>,
    #[serde(default)]
    pub ancestry_hints: Vec<String>,
    pub comment: String,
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
    /// `app://<connector-id>` or `plugin://<plugin-name>@<marketplace-name>`.
    Mention { name: String, path: String },
    /// A browser-page annotation authored in the desktop client.
    BrowserAnnotation {
        annotation_session_id: String,
        browser_tab_id: String,
        page_url: String,
        page_title: String,
        destination_thread_id: String,
        comment: String,
        selections: Vec<BrowserAnnotationSelection>,
    },
    /// A structured live-DOM App annotation submitted to the system `/self` thread.
    AppAnnotation {
        request_id: String,
        annotation_id: String,
        surface: String,
        region: String,
        tag: String,
        role: Option<String>,
        label: Option<String>,
        text_excerpt: Option<String>,
        #[serde(default)]
        ancestry_hints: Vec<String>,
        comment: String,
    },
}

impl BrowserAnnotationInput {
    pub fn prompt_text(&self) -> String {
        let selections = self
            .selections
            .iter()
            .enumerate()
            .map(|(index, selection)| {
                let role = selection
                    .role
                    .as_deref()
                    .map(|role| format!("; role={role}"))
                    .unwrap_or_default();
                format!(
                    "{}. {}{}; selector={}",
                    index + 1,
                    selection.summary,
                    role,
                    selection.selector_hint
                )
            })
            .collect::<Vec<_>>()
            .join("\n");
        format!(
            "Browser annotation\nPage: {} ({})\nTab: {}\nDestination: {}\nSelections:\n{}\nComment: {}",
            self.page_title,
            self.page_url,
            self.browser_tab_id,
            self.destination_thread_id,
            selections,
            self.comment
        )
    }
}

impl AppAnnotationInput {
    pub fn prompt_text(&self) -> String {
        let role = self
            .role
            .as_deref()
            .map(|value| format!(" role={value}"))
            .unwrap_or_default();
        let label = self
            .label
            .as_deref()
            .or(self.text_excerpt.as_deref())
            .unwrap_or("(unlabelled)");
        let ancestry = if self.ancestry_hints.is_empty() {
            String::new()
        } else {
            format!("\nAncestry: {}", self.ancestry_hints.join(" > "))
        };
        format!(
            "Morpheus App DOM annotation\nRequest: {}\nAnnotation: {}\nTarget: {}/{} <{}>{}\nLabel: {}{}\nComment: {}",
            self.request_id,
            self.annotation_id,
            self.surface,
            self.region,
            self.tag,
            role,
            label,
            ancestry,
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

    /// Returns a copy of this element with a remapped byte range.
    ///
    /// The placeholder is preserved as-is; callers must ensure the new range
    /// still refers to the same logical element (and same placeholder)
    /// within the new text.
    pub fn map_range<F>(&self, map: F) -> Self
    where
        F: FnOnce(ByteRange) -> ByteRange,
    {
        Self {
            byte_range: map(self.byte_range),
            placeholder: self.placeholder.clone(),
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
