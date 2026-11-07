# Round98: memory-service unused features dependency

Owner: `/self/owner_dev_2`, fixed dev2 checkout.
Base: `70ffbb5e5abd1836010032b4ace64093fa784d5f`.
Commit: `d12b9ecd3987ed814bdc0bb150a63d28100b6cc1`, merged through Git.

## Scope and evidence

Exactly two deletions: normal `codex-features` in memory-service/Cargo.toml
and its entry in the memory-service Cargo.lock dependency array.
Complete source/tests/templates/include and alias inventory found no direct
`codex_features` consumer. No build script, crate feature, target-specific
dependency, generated injection, initialization or registration responsibility.
Archive and exclusions were checked; prior memory startup/lease work is a
different closure.

Real features supply remains on mandatory normal paths through tool-service-api
to thread-service-api and tool-config. The real tool-service-api imports in
mcp/extension_tools.rs remain. No startup snapshot, lease, metrics, retry,
recovery, source, API or Bazel behavior changes.

## Review and validation

Fixed independent reviewer audited GO, then inspected the actual complete diff
and issued Final PASS before Rust/cache inspection. No later source edits.
From dev2, serially with CARGO_INCREMENTAL=0:

- `cargo check --manifest-path codex-rs/Cargo.toml -p memory-service --lib --locked`:
  exit0, 1m00s; `/tmp/round98-dev2-lib.log`.
- `cargo build --manifest-path codex-rs/Cargo.toml -p app-server --bin app-server --locked`:
  exit0, 1m44s; `/tmp/round98-dev2-app-server.log`.
- `git diff --check` passed; committed checkout clean.

Only existing linker __eh_frame and proc-macro-error2 future compatibility
warnings. No tests/all-target/metadata/fmt or release build.
Compilation does not prove startup, snapshot, lease, retry or recovery E2E.

## Cache and delivery

`cargo cow hydrate --help` and read-only implementation inspection showed no
profile selector and whole-target APFS cloning. Canonical source held about
21.58GiB debug and 7.89GiB release. PM chose cold debug construction from absent
dev2 target; no hydrate, manual copy, or empty-target clean was performed.
Two-second lock hash and 10GiB disk guards did not trigger. Available space
started about143.49GiB and ended about136.54GiB.

Low-risk cleanup is pending_capsule_delivery. Current installed release remains
`7dfb5866253acc1fc3d1bed0cf779c0e11435b8541085f6aa650295d270c8879`,
actual manifest source `7f70a4f8b13f3b6062751f1f0c55721078a327f3`.
This round has no installed-state claim or runtime performance claim.

## Delivery closeout

Round100 complete Capsule installed source c34013c9c, release fe27b083.
Actual manifest/signature/hash/process/control and six Done snapshots PASS.
Round98 is now installed-effective; pending cleared. See round100-capsule-delivery.md.
