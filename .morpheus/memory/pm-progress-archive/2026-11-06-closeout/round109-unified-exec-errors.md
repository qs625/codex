# Round109: unified exec typed failures retained

Owner dev3 at60a0b933c, clean. Fixed reviewer independently agreed limited
NO-GO, not deletion PASS. No edits/Rust/tests/cache operations.
Full archive/exclusions exact-path/symbol and generalized error-contract gate
found no complete previous audit; orphan process test retirement not reopened.

All8 variants have real producers:
CreateProcess via helper in process manager startup; ProcessFailed via helper
in manager failure paths and process write/resize; UnknownProcessId in manager
lookup; WriteToStdin in process input; EmptyStdin and StdinClosed in manager;
MissingCommandLine in spawn; SandboxDenied via helper in manager/process.
All3 convenience constructors have real production calls. No removable closure.

Command API private module/root reexport, concrete crate reexport, parent imports,
session result types and tool consumers checked, including alias/group/glob/
hidden/macro forms. No serde or typed source field; default Error source is None.
Debug derive, handwritten Display and sandbox output payload are distinct:

- tool-service exec_command:387 projects SandboxDenied output; :403–405 formats
  other errors with Debug into RespondToModel.
- process_manager:588 maps sandbox output into CodexErr::Sandbox, otherwise
  Display into rejection; stdin/wait adapters also use Display.

Do not interchange Debug/Display, drop payload or refactor thin constructors
for syntax. Preserve startup/stdin/pty/run failure timing and recovery.
This is a live failure→model-visible/command diagnostic boundary, not a persisted
schema or durable data authority audit.

API EmptyStdin text test and process WriteToStdin assertions are connected;
manager/unified_exec/tool test modules also connected. Inventory is not full
variant/lifecycle/recovery coverage. No validation needed without changes.
Future authorized changes need actual review and direct affected variant/
payload/Debug/Display regression checks plus app debug build.
