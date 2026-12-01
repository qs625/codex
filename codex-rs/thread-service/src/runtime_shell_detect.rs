use crate::runtime_shell_model::ShellType;
use std::path::PathBuf;

pub(crate) fn detect_shell_type(shell_path: &PathBuf) -> Option<ShellType> {
    shell_utils::detect_shell_type(shell_path).map(|shell_type| match shell_type {
        shell_utils::ShellType::Zsh => ShellType::Zsh,
        shell_utils::ShellType::Bash => ShellType::Bash,
        shell_utils::ShellType::PowerShell => ShellType::PowerShell,
        shell_utils::ShellType::Sh => ShellType::Sh,
        shell_utils::ShellType::Cmd => ShellType::Cmd,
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
