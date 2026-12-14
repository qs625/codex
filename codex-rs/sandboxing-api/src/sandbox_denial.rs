use protocol::exec_output::ExecToolCallOutput;

use crate::SandboxType;

const LINUX_SIGSYS_CODE: i32 = 31;
const EXIT_CODE_SIGNAL_BASE: i32 = 128;

/// Conservatively detects output patterns that usually mean the sandbox blocked
/// a command rather than the command itself failing.
pub fn is_likely_sandbox_denied(
    sandbox_type: SandboxType,
    exec_output: &ExecToolCallOutput,
) -> bool {
    if sandbox_type == SandboxType::None || exec_output.exit_code == 0 {
        return false;
    }

    const SANDBOX_DENIED_KEYWORDS: [&str; 7] = [
        "operation not permitted",
        "permission denied",
        "read-only file system",
        "seccomp",
        "sandbox",
        "landlock",
        "failed to write file",
    ];

    let has_sandbox_keyword = [
        &exec_output.stderr.text,
        &exec_output.stdout.text,
        &exec_output.aggregated_output.text,
    ]
    .into_iter()
    .any(|section| {
        let lower = section.to_lowercase();
        SANDBOX_DENIED_KEYWORDS
            .iter()
            .any(|needle| lower.contains(needle))
    });

    if has_sandbox_keyword {
        return true;
    }

    const QUICK_REJECT_EXIT_CODES: [i32; 3] = [2, 126, 127];
    if QUICK_REJECT_EXIT_CODES.contains(&exec_output.exit_code) {
        return false;
    }

    sandbox_type == SandboxType::LinuxSeccomp
        && exec_output.exit_code == EXIT_CODE_SIGNAL_BASE + LINUX_SIGSYS_CODE
}

#[cfg(test)]
mod tests {
    use protocol::exec_output::ExecToolCallOutput;
    use protocol::exec_output::StreamOutput;

    use super::is_likely_sandbox_denied;
    use crate::SandboxType;

    fn output(exit_code: i32, stderr: &str) -> ExecToolCallOutput {
        ExecToolCallOutput {
            exit_code,
            stderr: StreamOutput::new(stderr.to_string()),
            aggregated_output: StreamOutput::new(stderr.to_string()),
            ..Default::default()
        }
    }

    #[test]
    fn no_sandbox_and_clean_exit_are_never_denials() {
        assert!(!is_likely_sandbox_denied(
            SandboxType::None,
            &output(1, "operation not permitted")
        ));
        assert!(!is_likely_sandbox_denied(
            SandboxType::LinuxSeccomp,
            &output(0, "permission denied")
        ));
    }

    #[test]
    fn sandbox_keyword_matches_case_insensitively() {
        assert!(is_likely_sandbox_denied(
            SandboxType::LinuxSeccomp,
            &output(1, "Read-Only File System")
        ));
    }

    #[test]
    fn quick_reject_exit_codes_are_not_denials_without_keywords() {
        for code in [2, 126, 127] {
            assert!(!is_likely_sandbox_denied(
                SandboxType::LinuxSeccomp,
                &output(code, "command failed")
            ));
        }
    }

    #[test]
    fn seccomp_sigsys_exit_is_a_denial() {
        assert!(is_likely_sandbox_denied(
            SandboxType::LinuxSeccomp,
            &output(128 + 31, "command failed")
        ));
        assert!(!is_likely_sandbox_denied(
            SandboxType::MacosSeatbelt,
            &output(128 + 31, "command failed")
        ));
    }
}
