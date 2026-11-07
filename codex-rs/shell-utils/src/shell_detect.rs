use std::path::Path;
use std::path::PathBuf;

#[derive(Debug, PartialEq, Eq, Clone, Copy)]
pub enum ShellType {
    Zsh,
    Bash,
    PowerShell,
    Sh,
    Cmd,
}

pub fn detect_shell_type(shell_path: &PathBuf) -> Option<ShellType> {
    match shell_path.as_os_str().to_str() {
        Some("zsh") => Some(ShellType::Zsh),
        Some("sh") => Some(ShellType::Sh),
        Some("cmd") => Some(ShellType::Cmd),
        Some("bash") => Some(ShellType::Bash),
        Some("pwsh") => Some(ShellType::PowerShell),
        Some("powershell") => Some(ShellType::PowerShell),
        _ => {
            let shell_name = shell_path.file_stem();
            if let Some(shell_name) = shell_name {
                let shell_name_path = Path::new(shell_name);
                if shell_name_path != Path::new(shell_path) {
                    return detect_shell_type(&shell_name_path.to_path_buf());
                }
            }
            None
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn detects_shell_names_and_path_boundaries() {
        for (path, expected) in [
            ("zsh", Some(ShellType::Zsh)),
            ("bash", Some(ShellType::Bash)),
            ("sh", Some(ShellType::Sh)),
            ("cmd", Some(ShellType::Cmd)),
            ("pwsh", Some(ShellType::PowerShell)),
            ("powershell", Some(ShellType::PowerShell)),
            ("fish", None),
            ("BASH", None),
            ("", None),
            ("/", None),
            (".", None),
            ("/bin/bash", Some(ShellType::Bash)),
            ("powershell.exe", Some(ShellType::PowerShell)),
            ("bash.backup.exe", Some(ShellType::Bash)),
            ("unknown.backup.exe", None),
        ] {
            assert_eq!(detect_shell_type(&PathBuf::from(path)), expected, "{path}");
        }
        #[cfg(windows)]
        assert_eq!(
            detect_shell_type(&PathBuf::from(r"C:\Windows\System32\cmd.exe")),
            Some(ShellType::Cmd)
        );
    }

    #[cfg(unix)]
    #[test]
    fn non_utf8_paths_preserve_file_stem_detection() {
        use std::ffi::OsString;
        use std::os::unix::ffi::OsStringExt;

        assert_eq!(
            detect_shell_type(&PathBuf::from(OsString::from_vec(b"/\xff/bash".to_vec()))),
            Some(ShellType::Bash)
        );
        assert_eq!(
            detect_shell_type(&PathBuf::from(OsString::from_vec(b"ba\xffsh".to_vec()))),
            None
        );
    }
}
