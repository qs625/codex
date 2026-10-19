#[cfg(unix)]
mod supported {
    use clap::Parser;
    use clap::Subcommand;
    use runtime_launcher::ActivationRequests;
    use runtime_launcher::CapsuleTarget;
    use runtime_launcher::LauncherPaths;
    use runtime_launcher::RunOutcome;
    use serde::Serialize;
    use serde_json::json;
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
        ArmCandidate {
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
        #[cfg(target_os = "macos")]
        if cli.command.is_none() {
            macos_app::run(move |activation_requests| {
                exit_code(execute(cli, Some(activation_requests)))
            });
        }
        let exit_code = exit_code(execute(cli, None));
        std::process::exit(exit_code);
    }

    fn exit_code(result: runtime_launcher::Result<Option<i32>>) -> i32 {
        match result {
            Ok(Some(code)) => code,
            Ok(None) => 0,
            Err(error) => {
                println!(
                    "{}",
                    serde_json::to_string(&json!({
                        "ok": false,
                        "error": {"message": error.to_string()}
                    }))
                    .unwrap_or_else(|_| {
                        "{\"ok\":false,\"error\":{\"message\":\"launcher error\"}}".to_string()
                    })
                );
                1
            }
        }
    }

    fn execute(
        cli: Cli,
        activation_requests: Option<ActivationRequests>,
    ) -> runtime_launcher::Result<Option<i32>> {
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
                let outcome = if let Some(activation_requests) = activation_requests {
                    runtime_launcher::run_with_activation(
                        &paths,
                        &outer_bundle,
                        target,
                        &launcher_path,
                        activation_requests,
                    )?
                } else {
                    runtime_launcher::run(&paths, &outer_bundle, target, &launcher_path)?
                };
                match outcome {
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
            Some(Command::ArmCandidate { request }) => {
                print_success(runtime_launcher::arm_candidate(&paths, &request)?)?;
                Ok(None)
            }
            Some(Command::Status) => {
                print_success(runtime_launcher::status(&paths)?)?;
                Ok(None)
            }
        }
    }

    #[cfg(target_os = "macos")]
    mod macos_app {
        use objc2::DefinedClass;
        use objc2::MainThreadOnly;
        use objc2::define_class;
        use objc2::msg_send;
        use objc2::rc::Retained;
        use objc2::runtime::ProtocolObject;
        use objc2_app_kit::NSApplication;
        use objc2_app_kit::NSApplicationActivationPolicy;
        use objc2_app_kit::NSApplicationDelegate;
        use objc2_app_kit::NSApplicationTerminateReply;
        use objc2_foundation::MainThreadMarker;
        use objc2_foundation::NSNotification;
        use objc2_foundation::NSObject;
        use objc2_foundation::NSObjectProtocol;
        use runtime_launcher::ActivationRequests;

        #[derive(Debug)]
        struct AppDelegateIvars {
            activation_requests: ActivationRequests,
        }

        define_class!(
            // SAFETY: NSObject has no subclassing requirements and the
            // delegate is confined to the AppKit main thread.
            #[unsafe(super = NSObject)]
            #[thread_kind = MainThreadOnly]
            #[ivars = AppDelegateIvars]
            struct AppDelegate;

            // SAFETY: NSObjectProtocol has no additional safety requirements.
            unsafe impl NSObjectProtocol for AppDelegate {}

            // SAFETY: Method signatures match NSApplicationDelegate.
            unsafe impl NSApplicationDelegate for AppDelegate {
                #[unsafe(method(applicationDidFinishLaunching:))]
                fn did_finish_launching(&self, _notification: &NSNotification) {
                    request_activation(&self.ivars().activation_requests);
                }

                #[unsafe(method(applicationDidBecomeActive:))]
                fn did_become_active(&self, _notification: &NSNotification) {
                    request_activation(&self.ivars().activation_requests);
                }

                #[unsafe(method(applicationShouldHandleReopen:hasVisibleWindows:))]
                fn should_handle_reopen(
                    &self,
                    _application: &NSApplication,
                    _has_visible_windows: bool,
                ) -> bool {
                    request_activation(&self.ivars().activation_requests);
                    false
                }

                #[unsafe(method(applicationShouldTerminate:))]
                fn should_terminate(
                    &self,
                    _application: &NSApplication,
                ) -> NSApplicationTerminateReply {
                    // The supervised payload owns the user-facing quit flow.
                    // Letting the windowless outer app terminate independently
                    // would orphan that payload outside Launcher supervision.
                    NSApplicationTerminateReply::TerminateCancel
                }
            }
        );

        fn request_activation(activation_requests: &ActivationRequests) -> u64 {
            activation_requests.request_activation()
        }

        impl AppDelegate {
            fn new(
                mtm: MainThreadMarker,
                activation_requests: ActivationRequests,
            ) -> Retained<Self> {
                let this = Self::alloc(mtm).set_ivars(AppDelegateIvars {
                    activation_requests,
                });
                // SAFETY: NSObject's init signature is correct.
                unsafe { msg_send![super(this), init] }
            }
        }

        pub(super) fn run(work: impl FnOnce(ActivationRequests) -> i32 + Send + 'static) -> ! {
            let mtm =
                MainThreadMarker::new().expect("installed launcher must start on the main thread");
            let app = NSApplication::sharedApplication(mtm);
            let activation_requests = ActivationRequests::default();
            let delegate = AppDelegate::new(mtm, activation_requests.clone());
            app.setDelegate(Some(ProtocolObject::from_ref(&*delegate)));
            app.setActivationPolicy(NSApplicationActivationPolicy::Regular);

            std::thread::spawn(move || {
                let code = work(activation_requests);
                std::process::exit(code);
            });
            app.run();

            // `applicationShouldTerminate:` keeps normal quit attempts under
            // Launcher supervision. If AppKit nevertheless returns, keep the
            // main thread idle while the supervisor remains the sole owner of
            // payload cleanup and process exit. Never re-enter the event loop.
            loop {
                std::thread::park();
            }
        }

        #[cfg(test)]
        mod tests {
            use super::*;

            #[test]
            fn delegate_activation_routes_share_one_request_sequence() {
                let requests = ActivationRequests::default();

                // Each delegate callback routes its event through this helper;
                // activation.rs separately verifies pending-request coalescing.
                assert_eq!(request_activation(&requests), 1);
                assert_eq!(request_activation(&requests), 2);
                assert_eq!(request_activation(&requests), 3);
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
