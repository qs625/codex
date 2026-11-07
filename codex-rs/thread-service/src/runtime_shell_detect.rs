use crate::runtime_shell_model::ShellType;
use std::path::PathBuf;

pub(crate) fn detect_shell_type(shell_path: &PathBuf) -> Option<ShellType> {
    codex_shell_utils::detect_shell_type(shell_path).map(|shell_type| match shell_type {
        codex_shell_utils::ShellType::Zsh => ShellType::Zsh,
        codex_shell_utils::ShellType::Bash => ShellType::Bash,
        codex_shell_utils::ShellType::PowerShell => ShellType::PowerShell,
        codex_shell_utils::ShellType::Sh => ShellType::Sh,
        codex_shell_utils::ShellType::Cmd => ShellType::Cmd,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn maps_detected_shells_to_runtime_types() {
        for (path, expected) in [
            ("zsh", Some(ShellType::Zsh)),
            ("bash", Some(ShellType::Bash)),
            ("pwsh", Some(ShellType::PowerShell)),
            ("sh", Some(ShellType::Sh)),
            ("cmd", Some(ShellType::Cmd)),
            ("fish", None),
        ] {
            assert_eq!(detect_shell_type(&PathBuf::from(path)), expected, "{path}");
        }
    }
}
