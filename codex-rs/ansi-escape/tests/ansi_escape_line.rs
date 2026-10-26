use codex_ansi_escape::ansi_escape_line;
use ratatui::style::Color;
use ratatui::style::Modifier;
use ratatui::style::Style;
use ratatui::text::Line;
use ratatui::text::Span;

fn content(line: &Line<'_>) -> String {
    line.spans
        .iter()
        .map(|span| span.content.as_ref())
        .collect()
}

#[test]
fn preserves_empty_and_plain_lines() {
    assert_eq!(ansi_escape_line(""), Line::from(""));
    assert_eq!(ansi_escape_line("plain"), Line::from("plain"));
}

#[test]
fn preserves_styled_spans() {
    let line = ansi_escape_line("plain \x1b[31mred \x1b[1mbold\x1b[0m done");
    assert_eq!(
        line,
        Line::from(vec![
            Span::raw("plain "),
            Span::styled("red ", Style::default().fg(Color::Red)),
            Span::styled(
                "bold",
                Style::default()
                    .fg(Color::Red)
                    .add_modifier(Modifier::BOLD),
            ),
            Span::styled(" done", Style::reset()),
        ]),
    );
    assert_eq!(content(&line), "plain red bold done");
}

#[test]
fn expands_tabs_without_changing_unicode() {
    assert_eq!(
        ansi_escape_line("α\t🙂\tomega"),
        Line::from("α    🙂    omega"),
    );
}

#[test]
fn returns_the_first_line_and_preserves_carriage_returns() {
    assert_eq!(
        ansi_escape_line("first\r\nsecond"),
        Line::from("first\r"),
    );
    assert_eq!(ansi_escape_line("第一行\n第二行"), Line::from("第一行"));
}

#[test]
fn ignores_unsupported_ansi_sequences() {
    let line = ansi_escape_line("before\x1b[999mafter");
    assert_eq!(
        line,
        Line::from(vec![Span::raw("before"), Span::raw("after")]),
    );
    assert_eq!(content(&line), "beforeafter");
}
