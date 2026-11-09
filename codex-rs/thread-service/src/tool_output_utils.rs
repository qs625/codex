use codex_utils_output_truncation::TruncationPolicy;
use codex_utils_output_truncation::formatted_truncate_text;
use protocol::exec_output::ExecToolCallOutput;

pub(crate) fn format_exec_output_str(
    exec_output: &ExecToolCallOutput,
    truncation_policy: TruncationPolicy,
) -> String {
    if exec_output.timed_out {
        let content = format!(
            "command timed out after {} milliseconds\n{}",
            exec_output.duration.as_millis(),
            exec_output.aggregated_output.text
        );
        formatted_truncate_text(&content, truncation_policy)
    } else {
        formatted_truncate_text(&exec_output.aggregated_output.text, truncation_policy)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use protocol::exec_output::StreamOutput;
    use std::time::Duration;

    #[test]
    fn formats_exec_output_and_preserves_input() {
        // Independent full-string expectations, including the truncation header.
        let cases = [
            (false, "", TruncationPolicy::Bytes(0), ""),
            (false, " \n\tλ🙂", TruncationPolicy::Bytes(32), " \n\tλ🙂"),
            (false, "abcd", TruncationPolicy::Bytes(8), "abcd"),
            (false, "abcd", TruncationPolicy::Bytes(4), "abcd"),
            (
                false,
                "abcd",
                TruncationPolicy::Bytes(2),
                "Total output lines: 1\n\na…2 chars truncated…d",
            ),
            (false, "abcd", TruncationPolicy::Tokens(2), "abcd"),
            (false, "abcd", TruncationPolicy::Tokens(1), "abcd"),
            (
                false,
                "abcdef",
                TruncationPolicy::Tokens(1),
                "Total output lines: 1\n\nab…1 tokens truncated…ef",
            ),
            (
                false,
                "a\nb\nc",
                TruncationPolicy::Bytes(2),
                "Total output lines: 3\n\na…3 chars truncated…c",
            ),
            (
                true,
                "",
                TruncationPolicy::Bytes(1000),
                "command timed out after 1000 milliseconds\n",
            ),
            (
                true,
                "λ🙂",
                TruncationPolicy::Tokens(1000),
                "command timed out after 1000 milliseconds\nλ🙂",
            ),
            (
                true,
                "x",
                TruncationPolicy::Bytes(0),
                "Total output lines: 2\n\n…43 chars truncated…",
            ),
        ];
        for (timed_out, text, policy, expected) in cases {
            let mut output = ExecToolCallOutput {
                exit_code: 17,
                stdout: StreamOutput {
                    text: "stdout".into(),
                    truncated_after_lines: Some(1),
                },
                stderr: StreamOutput {
                    text: "stderr".into(),
                    truncated_after_lines: Some(2),
                },
                aggregated_output: StreamOutput {
                    text: text.into(),
                    truncated_after_lines: Some(3),
                },
                duration: Duration::from_millis(1000),
                timed_out,
            };
            for stream in [
                &mut output.stdout,
                &mut output.stderr,
                &mut output.aggregated_output,
            ] {
                stream.text.reserve(31);
            }
            let capacities = (
                (output.stdout.text.len(), output.stdout.text.capacity()),
                (output.stderr.text.len(), output.stderr.text.capacity()),
                (
                    output.aggregated_output.text.len(),
                    output.aggregated_output.text.capacity(),
                ),
            );

            assert_eq!(format_exec_output_str(&output, policy), expected);
            assert_eq!(output.stdout.text, "stdout");
            assert_eq!(output.stderr.text, "stderr");
            assert_eq!(output.aggregated_output.text, text);
            assert_eq!(output.stdout.truncated_after_lines, Some(1));
            assert_eq!(output.stderr.truncated_after_lines, Some(2));
            assert_eq!(output.aggregated_output.truncated_after_lines, Some(3));
            assert_eq!(output.exit_code, 17);
            assert_eq!(output.duration, Duration::from_millis(1000));
            assert_eq!(output.timed_out, timed_out);
            assert_eq!(
                (
                    (output.stdout.text.len(), output.stdout.text.capacity()),
                    (output.stderr.text.len(), output.stderr.text.capacity()),
                    (
                        output.aggregated_output.text.len(),
                        output.aggregated_output.text.capacity(),
                    ),
                ),
                capacities,
            );
        }
    }
}
