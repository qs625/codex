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

/// Counts the leading spaces of `line`, rejecting tabs with `tabs_message`.
///
/// `tabs_message` is the crate-specific text placed after `line {n}: `, so each
/// caller keeps its exact wording.
pub fn indent(line: &str, line_number: usize, tabs_message: &str) -> Result<usize, String> {
    let mut indent = 0;
    for byte in line.bytes() {
        match byte {
            b' ' => indent += 1,
            b'\t' => return Err(format!("line {line_number}: {tabs_message}")),
            _ => break,
        }
    }
    Ok(indent)
}

/// Splits a `key: value` line, trimming the key and left-trimming the value.
///
/// `empty_key_message` is the crate-specific text placed after `line {n}: ` for
/// an empty key, so each caller keeps its exact wording.
pub fn split_key_value<'a>(
    line: &'a str,
    line_number: usize,
    empty_key_message: &str,
) -> Result<(&'a str, &'a str), String> {
    let Some((key, value)) = line.split_once(':') else {
        return Err(format!("line {line_number}: expected `key: value`"));
    };
    let key = key.trim();
    if key.is_empty() {
        return Err(format!("line {line_number}: {empty_key_message}"));
    }
    Ok((key, value.trim_start()))
}

/// Validates text following a quoted scalar: it must be empty or a `#` comment.
///
/// `message` is the crate-specific text placed after `line {n}: `, so each
/// caller keeps its exact wording.
pub fn validate_trailing_comment(
    trailing: &str,
    line_number: usize,
    message: &str,
) -> Result<(), String> {
    let trailing = trailing.trim();
    if trailing.is_empty() || trailing.starts_with('#') {
        return Ok(());
    }
    Err(format!("line {line_number}: {message}"))
}

/// Splits an inline `[...]` list into its contents and the trailing text.
///
/// The `invalid inline list` message is crate-agnostic (every caller shares the
/// same wording), so it is intentionally not parameterized.
pub fn bracketed_list(value: &str, line_number: usize) -> Result<(&str, &str), String> {
    let mut quote = None;
    let mut escaped = false;
    let mut iter = value.char_indices().skip(1).peekable();
    while let Some((index, ch)) = iter.next() {
        if let Some(active_quote) = quote {
            if active_quote == '"' && escaped {
                escaped = false;
                continue;
            }
            if active_quote == '"' && ch == '\\' {
                escaped = true;
                continue;
            }
            if active_quote == '\''
                && ch == '\''
                && iter.peek().is_some_and(|(_, next)| *next == '\'')
            {
                iter.next();
                continue;
            }
            if ch == active_quote {
                quote = None;
            }
            continue;
        }
        match ch {
            '"' | '\'' => quote = Some(ch),
            ']' => return Ok((&value[1..index], &value[index + 1..])),
            _ => {}
        }
    }
    Err(format!("line {line_number}: invalid inline list"))
}

/// Parses a single inline-list item, returning it plus the remaining text.
///
/// The `invalid double-quoted scalar`, `inline list item must not be empty`, and
/// `nested inline collections are not supported` messages are crate-agnostic
/// (every caller shares the same wording), so they are intentionally not
/// parameterized.
pub fn parse_flow_list_item(value: &str, line_number: usize) -> Result<(String, &str), String> {
    if value.starts_with('"') {
        let end = double_quote_end(value, line_number)?;
        validate_scalar_separator(&value[end + 1..], line_number)?;
        return serde_json::from_str::<String>(&value[..=end])
            .map(|parsed| (parsed, &value[end + 1..]))
            .map_err(|err| format!("line {line_number}: invalid double-quoted scalar: {err}"));
    }
    if value.starts_with('\'') {
        let (parsed, trailing) = parse_single_quoted_scalar(value, line_number)?;
        validate_scalar_separator(trailing, line_number)?;
        return Ok((parsed, trailing));
    }
    let end = value
        .char_indices()
        .find_map(|(index, ch)| (ch == ',').then_some(index))
        .unwrap_or(value.len());
    let raw = value[..end].trim();
    if raw.is_empty() {
        return Err(format!(
            "line {line_number}: inline list item must not be empty"
        ));
    }
    if raw.starts_with('[') || raw.starts_with('{') {
        return Err(format!(
            "line {line_number}: nested inline collections are not supported"
        ));
    }
    Ok((raw.to_string(), &value[end..]))
}

/// Validates that text after a flow-list item is empty or begins with a comma.
///
/// The `inline list items must be separated by commas` message is crate-agnostic
/// (every caller shares the same wording), so it is intentionally not
/// parameterized.
pub fn validate_scalar_separator(trailing: &str, line_number: usize) -> Result<(), String> {
    let trailing = trailing.trim_start();
    if trailing.is_empty() || trailing.starts_with(',') {
        return Ok(());
    }
    Err(format!(
        "line {line_number}: inline list items must be separated by commas"
    ))
}

/// Parses an inline `[a, b, c]` flow list into its items.
///
/// `trailing_comment_message` is the crate-specific text placed after
/// `line {n}: ` when unexpected content follows the closing bracket, so each
/// caller keeps its exact wording.
pub fn parse_flow_list(
    value: &str,
    line_number: usize,
    trailing_comment_message: &str,
) -> Result<Vec<String>, String> {
    let (inside, trailing) = bracketed_list(value, line_number)?;
    validate_trailing_comment(trailing, line_number, trailing_comment_message)?;
    let mut items = Vec::new();
    let mut rest = inside.trim();
    while !rest.is_empty() {
        let (item, next) = parse_flow_list_item(rest, line_number)?;
        items.push(item);
        rest = next.trim_start();
        if rest.is_empty() {
            break;
        }
        let Some(after_comma) = rest.strip_prefix(',') else {
            return Err(format!(
                "line {line_number}: inline list items must be separated by commas"
            ));
        };
        rest = after_comma.trim_start();
        if rest.is_empty() {
            return Err(format!(
                "line {line_number}: inline list must not end with a trailing comma"
            ));
        }
    }
    Ok(items)
}
