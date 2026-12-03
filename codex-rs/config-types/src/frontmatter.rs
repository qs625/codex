//! Shared helpers for parsing scalar values out of YAML-style frontmatter.

/// Returns the byte index of the closing `"` of a double-quoted scalar.
///
/// Backslash escapes are honored; a trailing escape or missing quote yields an
/// `invalid double-quoted scalar` error.
pub fn double_quote_end(value: &str, line_number: usize) -> Result<usize, String> {
    let mut escaped = false;
    for (index, ch) in value.char_indices().skip(1) {
        if escaped {
            escaped = false;
            continue;
        }
        match ch {
            '\\' => escaped = true,
            '"' => return Ok(index),
            _ => {}
        }
    }
    Err(format!("line {line_number}: invalid double-quoted scalar"))
}

/// Parses a single-quoted scalar, honoring `''` as an escaped quote.
///
/// Returns the decoded value plus the remaining text after the closing quote.
pub fn parse_single_quoted_scalar(
    value: &str,
    line_number: usize,
) -> Result<(String, &str), String> {
    let mut parsed = String::new();
    let mut index = 1;
    while index < value.len() {
        let Some(ch) = value[index..].chars().next() else {
            break;
        };
        if ch == '\'' {
            let next_index = index + ch.len_utf8();
            if value[next_index..].starts_with('\'') {
                parsed.push('\'');
                index = next_index + 1;
                continue;
            }
            return Ok((parsed, &value[next_index..]));
        }
        parsed.push(ch);
        index += ch.len_utf8();
    }
    Err(format!("line {line_number}: invalid single-quoted scalar"))
}

/// Truncates `value` at the first unquoted `#` that starts an inline comment.
pub fn strip_inline_comment(value: &str) -> &str {
    for (index, ch) in value.char_indices() {
        let comment_starts = ch == '#'
            && (index == 0
                || value[..index]
                    .chars()
                    .next_back()
                    .is_some_and(char::is_whitespace));
        if comment_starts {
            return &value[..index];
        }
    }
    value
}
