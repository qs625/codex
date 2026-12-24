#[cfg(unix)]
mod supported {
    use clap::Parser;
    use clap::Subcommand;
    use runtime_launcher::CapsuleTarget;
    use runtime_launcher::LauncherPaths;
    use runtime_launcher::RunOutcome;
    use serde::Serialize;
    use serde_json::json;
    use std::io::IsTerminal;
    use std::io::Write;
    use std::path::PathBuf;

    #[derive(Debug, Parser)]
    #[command(name = "RuntimeCapsuleLauncher")]
    struct Cli {
        #[arg(long, global = true)]
        state_root: Option<PathBuf>,
        #[command(subcommand)]
        command: Option<Command>,
    }

    #[derive(Debug, Subcommand)]
    enum Command {
        Run {
            #[arg(long)]
            outer_bundle: PathBuf,
            #[arg(long)]
            target_os: String,
            #[arg(long)]
            target_arch: String,
        },
        SelectCandidate {
            #[arg(long)]
            request: PathBuf,
        },
        Status,
    }

    #[derive(Serialize)]
    struct Success<T: Serialize> {
        ok: bool,
        result: T,
    }

    pub(super) fn main() {
        let cli = Cli::parse();
        let explicit_state_root = cli.state_root.clone();
        let default_launch = cli.command.is_none();
        let gui_launch = runtime_launcher::is_gui_launch(
            default_launch,
            std::io::stdin().is_terminal(),
            std::io::stdout().is_terminal(),
        );
        let exit_code = match execute(cli) {
            Ok(Some(code)) => code,
            Ok(None) => 0,
            Err(error) => {
                report_failure(
                    &error,
                    explicit_state_root.as_deref(),
                    default_launch,
                    gui_launch,
                );
                1
            }
        };
        std::process::exit(exit_code);
    }

    /// The launcher is an LSUIElement bundle: a Finder/LaunchServices launch has
    /// no terminal to read the JSON error line, so the failure must also be
    /// persisted and surfaced in a system dialog. CLI subcommands keep their
    /// existing stdout-only behavior.
    fn report_failure(
        error: &runtime_launcher::LauncherError,
        explicit_state_root: Option<&std::path::Path>,
        default_launch: bool,
        gui_launch: bool,
    ) {
        let message = error.to_string();
        let line = serde_json::to_string(&json!({
            "ok": false,
            "error": {"message": message}
        }))
        .unwrap_or_else(|_| {
            "{\"ok\":false,\"error\":{\"message\":\"launcher error\"}}".to_string()
        });
        // A closed or unattached stdout must never skip the failure record or
        // the dialog: write the CLI line best-effort.
        let _ = writeln!(std::io::stdout(), "{line}");
        if !default_launch {
            return;
        }
        let _ = persist_failure(&message, explicit_state_root);
        if gui_launch {
            show_failure_alert(&message);
        }
    }

    fn persist_failure(
        message: &str,
        explicit_state_root: Option<&std::path::Path>,
    ) -> Option<PathBuf> {
        let record = runtime_launcher::LauncherFailureRecord::now(message);
        let state_root = match explicit_state_root {
            Some(root) => Some(root.to_path_buf()),
            None => runtime_launcher::state_root(None).ok(),
        };
        let home = std::env::var_os("HOME").map(PathBuf::from);
        let temp = std::env::temp_dir();
        let candidates = runtime_launcher::failure_record_candidates(
            state_root.as_deref(),
            home.as_deref(),
            &temp,
        );
        runtime_launcher::write_launcher_failure(&candidates, &record)
    }

    #[cfg(target_os = "macos")]
    fn show_failure_alert(message: &str) {
        let arguments = runtime_launcher::failure_alert_arguments(message);
        let _ = std::process::Command::new("/usr/bin/osascript")
            .args(&arguments)
            .status();
    }

    #[cfg(not(target_os = "macos"))]
    fn show_failure_alert(_message: &str) {}

    fn execute(cli: Cli) -> runtime_launcher::Result<Option<i32>> {
        let root = runtime_launcher::state_root(cli.state_root)?;
        let paths = LauncherPaths::new(root);
        let launcher_path =
            std::env::current_exe().map_err(|error| runtime_launcher::LauncherError::Io {
                context: "resolve launcher executable".to_string(),
                source: error,
            })?;
        match cli.command {
            None => {
                let outer_bundle = std::env::var_os("RUNTIME_CAPSULE_OUTER_BUNDLE")
                    .map(PathBuf::from)
                    .map(Ok)
                    .unwrap_or_else(infer_outer_bundle)?;
                let target = host_target();
                match runtime_launcher::run(&paths, &outer_bundle, target, &launcher_path)? {
                    RunOutcome::Exited(code) => Ok(Some(code)),
                }
            }
            Some(Command::Run {
                outer_bundle,
                target_os,
                target_arch,
            }) => match runtime_launcher::run(
                &paths,
                &outer_bundle,
                CapsuleTarget {
                    os: target_os,
                    arch: target_arch,
                },
                &launcher_path,
            )? {
                RunOutcome::Exited(code) => Ok(Some(code)),
            },
            Some(Command::SelectCandidate { request }) => {
                print_success(runtime_launcher::select_candidate(&paths, &request)?)?;
                Ok(None)
            }
            Some(Command::Status) => {
                print_success(runtime_launcher::status(&paths)?)?;
                Ok(None)
            }
        }
    }

    fn host_target() -> CapsuleTarget {
        CapsuleTarget {
            os: protocol_os(std::env::consts::OS).to_string(),
            arch: protocol_arch(std::env::consts::ARCH).to_string(),
        }
    }

    fn protocol_arch(host_arch: &str) -> &str {
        match host_arch {
            "aarch64" => "arm64",
            "x86_64" => "x64",
            other => other,
        }
    }

    fn protocol_os(host_os: &str) -> &str {
        match host_os {
            "macos" => "darwin",
            other => other,
        }
    }

    fn infer_outer_bundle() -> runtime_launcher::Result<PathBuf> {
        infer_outer_bundle_from_executable(&std::env::current_exe().map_err(|error| {
            runtime_launcher::LauncherError::Io {
                context: "resolve launcher executable".to_string(),
                source: error,
            }
        })?)
    }

    fn infer_outer_bundle_from_executable(
        executable: &std::path::Path,
    ) -> runtime_launcher::Result<PathBuf> {
        let macos = executable.parent().filter(|path| {
            path.file_name()
                .is_some_and(|name| name == std::ffi::OsStr::new("MacOS"))
        });
        let contents = macos.and_then(std::path::Path::parent).filter(|path| {
            path.file_name()
                .is_some_and(|name| name == std::ffi::OsStr::new("Contents"))
        });
        let bundle = contents.and_then(std::path::Path::parent).filter(|path| {
            path.extension()
                .is_some_and(|extension| extension == std::ffi::OsStr::new("app"))
        });
        bundle.map(PathBuf::from).ok_or_else(|| {
            runtime_launcher::LauncherError::InvalidRequest(format!(
                "launcher executable is not inside <bundle>.app/Contents/MacOS: {}",
                executable.display()
            ))
        })
    }

    fn print_success<T: Serialize>(result: T) -> runtime_launcher::Result<()> {
        let json = serde_json::to_string(&Success { ok: true, result }).map_err(|error| {
            runtime_launcher::LauncherError::Json {
                context: "serialize command result".to_string(),
                source: error,
            }
        })?;
        println!("{json}");
        Ok(())
    }

    #[cfg(test)]
    mod tests {
        use super::*;
        use runtime_launcher::LAUNCHER_FAILURE_FILE;
        use runtime_launcher::LauncherFailureRecord;

        #[test]
        fn macos_uses_manifest_darwin_vocabulary() {
            assert_eq!(protocol_os("macos"), "darwin");
            assert_eq!(protocol_os("linux"), "linux");
            assert_eq!(protocol_arch("aarch64"), "arm64");
            assert_eq!(protocol_arch("x86_64"), "x64");
        }

        #[test]
        fn installed_launcher_path_resolves_outer_bundle() {
            assert_eq!(
                infer_outer_bundle_from_executable(std::path::Path::new(
                    "/Applications/Runtime.app/Contents/MacOS/runtime-capsule-launcher"
                ))
                .expect("outer bundle"),
                PathBuf::from("/Applications/Runtime.app")
            );
            assert!(
                infer_outer_bundle_from_executable(std::path::Path::new(
                    "/tmp/runtime-capsule-launcher"
                ))
                .is_err()
            );
        }

        #[test]
        fn early_failure_is_persisted_under_the_explicit_state_root() {
            let temp = tempfile::tempdir().expect("tempdir");
            let state_root = temp.path().join("state");
            let written = persist_failure("seed capsule rejected", Some(&state_root))
                .expect("persisted failure");
            assert_eq!(written, state_root.join(LAUNCHER_FAILURE_FILE));
            let record: LauncherFailureRecord =
                serde_json::from_slice(&std::fs::read(&written).expect("read failure record"))
                    .expect("parse failure record");
            assert_eq!(record.message, "seed capsule rejected");
            assert!(!record.occurred_at.is_empty());
        }
    }
}

#[cfg(unix)]
fn main() {
    supported::main();
}

#[cfg(not(unix))]
fn main() {
    eprintln!("Runtime Capsule Launcher is unsupported on this platform");
    std::process::exit(1);
}
