//! Shared normalization for derived chat thread titles.
//!
//! Both the state extraction path and the live metadata sync path derive a
//! chat title from the first user message; they must agree byte-for-byte, so
//! the normalization lives here instead of being duplicated per crate.

/// Maximum number of characters kept in a derived chat thread title.
pub const CHAT_THREAD_TITLE_MAX_CHARS: usize = 80;

/// Collapse whitespace and truncate a derived chat thread title.
pub fn normalize_chat_thread_title(message: &str) -> Option<String> {
    let normalized = message.split_whitespace().collect::<Vec<_>>().join(" ");
    if normalized.is_empty() {
        return None;
    }
    if normalized.chars().count() <= CHAT_THREAD_TITLE_MAX_CHARS {
        return Some(normalized);
    }
    let prefix = normalized
        .chars()
        .take(CHAT_THREAD_TITLE_MAX_CHARS.saturating_sub(3))
        .collect::<String>();
    Some(format!("{}...", prefix.trim_end()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn normalizes_whitespace_and_truncates() {
        assert_eq!(normalize_chat_thread_title("  hello   world  "), Some("hello world".to_string()));
        assert_eq!(normalize_chat_thread_title("   "), None);
        let long = "a".repeat(CHAT_THREAD_TITLE_MAX_CHARS + 10);
        let normalized = normalize_chat_thread_title(&long).expect("long title");
        assert_eq!(normalized.chars().count(), CHAT_THREAD_TITLE_MAX_CHARS);
        assert!(normalized.ends_with("..."));
    }
}
