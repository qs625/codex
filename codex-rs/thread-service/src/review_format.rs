use protocol::protocol::ReviewFinding;
use protocol::protocol::ReviewOutputEvent;

// Note: We keep this module UI-agnostic. It returns plain strings that
// higher layers (e.g., TUI) may style as needed.

fn format_location(item: &ReviewFinding) -> String {
    let path = item.code_location.absolute_file_path.display();
    let start = item.code_location.line_range.start;
    let end = item.code_location.line_range.end;
    format!("{path}:{start}-{end}")
}

#[cfg(test)]
mod tests {
    use super::render_review_output_text;
    use protocol::protocol::ReviewCodeLocation;
    use protocol::protocol::ReviewFinding;
    use protocol::protocol::ReviewLineRange;
    use protocol::protocol::ReviewOutputEvent;

    fn finding() -> ReviewFinding {
        ReviewFinding {
            title: "[P1] Keep the result".to_string(),
            body: "First line.\nSecond line.".to_string(),
            confidence_score: 0.9,
            priority: 1,
            code_location: ReviewCodeLocation {
                absolute_file_path: "src/main.rs".into(),
                line_range: ReviewLineRange { start: 2, end: 4 },
            },
        }
    }

    #[test]
    fn explanation_only_preserves_internal_whitespace() {
        let output = ReviewOutputEvent {
            overall_explanation: " \nLooks good.\n  Keep this spacing.\t ".to_string(),
            ..Default::default()
        };
        assert_eq!(
            render_review_output_text(&output),
            "Looks good.\n  Keep this spacing."
        );
    }

    #[test]
    fn findings_only_preserves_exact_layout() {
        let output = ReviewOutputEvent {
            findings: vec![finding()],
            overall_explanation: " \t\n ".to_string(),
            ..Default::default()
        };
        assert_eq!(
            render_review_output_text(&output),
            "Review comment:\n\n- [P1] Keep the result — src/main.rs:2-4\n  First line.\n  Second line."
        );
    }

    #[test]
    fn explanation_and_findings_use_one_blank_separator() {
        let output = ReviewOutputEvent {
            findings: vec![finding(), finding()],
            overall_explanation: "\n Summary. \t".to_string(),
            ..Default::default()
        };
        assert_eq!(
            render_review_output_text(&output),
            "Summary.\n\nFull review comments:\n\n- [P1] Keep the result — src/main.rs:2-4\n  First line.\n  Second line.\n\n- [P1] Keep the result — src/main.rs:2-4\n  First line.\n  Second line."
        );
    }

    #[test]
    fn empty_and_whitespace_only_outputs_use_exact_fallback() {
        for explanation in ["", " \n\t "] {
            let output = ReviewOutputEvent {
                overall_explanation: explanation.to_string(),
                ..Default::default()
            };
            assert_eq!(
                render_review_output_text(&output),
                "Reviewer failed to output a response."
            );
        }
    }
}

const REVIEW_FALLBACK_MESSAGE: &str = "Reviewer failed to output a response.";

/// Format a full review findings block as plain text lines.
///
/// - When `selection` is `Some`, each item line includes a checkbox marker:
///   "[x]" for selected items and "[ ]" for unselected. Missing indices
///   default to selected.
/// - When `selection` is `None`, the marker is omitted and a simple bullet is
///   rendered ("- Title — path:start-end").
pub fn format_review_findings_block(
    findings: &[ReviewFinding],
    selection: Option<&[bool]>,
) -> String {
    let mut lines: Vec<String> = Vec::new();
    lines.push(String::new());

    // Header
    if findings.len() > 1 {
        lines.push("Full review comments:".to_string());
    } else {
        lines.push("Review comment:".to_string());
    }

    for (idx, item) in findings.iter().enumerate() {
        lines.push(String::new());

        let title = &item.title;
        let location = format_location(item);

        if let Some(flags) = selection {
            // Default to selected if index is out of bounds.
            let checked = flags.get(idx).copied().unwrap_or(true);
            let marker = if checked { "[x]" } else { "[ ]" };
            lines.push(format!("- {marker} {title} — {location}"));
        } else {
            lines.push(format!("- {title} — {location}"));
        }

        for body_line in item.body.lines() {
            lines.push(format!("  {body_line}"));
        }
    }

    lines.join("\n")
}

/// Render a human-readable review summary suitable for a user-facing message.
///
/// Returns either the explanation, the formatted findings block, or both
/// separated by a blank line. If neither is present, emits a fallback message.
pub fn render_review_output_text(output: &ReviewOutputEvent) -> String {
    let mut sections = Vec::new();
    let explanation = output.overall_explanation.trim();
    if !explanation.is_empty() {
        sections.push(explanation.to_string());
    }
    if !output.findings.is_empty() {
        let findings = format_review_findings_block(&output.findings, /*selection*/ None);
        let trimmed = findings.trim();
        if !trimmed.is_empty() {
            sections.push(trimmed.to_string());
        }
    }
    if sections.is_empty() {
        REVIEW_FALLBACK_MESSAGE.to_string()
    } else {
        sections.join("\n\n")
    }
}
