---
name: build-morpheus
description: Build, compile, or check Morpheus; build a Runtime Capsule; prepare Cargo caches; or synchronize Cargo build artifacts between Morpheus worktrees. Use when a task requests a Morpheus build, compile, check, Runtime Capsule build, Cargo cache seeding, cargo-cow hydration, or worktree build-artifact synchronization.
---

# Build Morpheus

Choose the workflow that matches the requested artifact. Keep Git synchronization, Cargo cache hydration, and installed Runtime delivery as separate operations.

## Build in an owner checkout

Run focused tests for the changed area, then use a debug build by default. For app-server changes, run:

```bash
cargo build --manifest-path codex-rs/Cargo.toml -p app-server --bin app-server
```

Add broader debug builds only when the changed surface requires them. Do not run
`cargo build --release` in a development/owner checkout. Release app-server
builds belong only to the canonical Runtime Capsule workflow below. Do not use a
debug binary as Runtime Capsule payload.

## Build a Runtime Capsule

Build an authoritative Runtime Capsule only from the canonical main checkout, `/Users/bytedance/.morpheus/source_workspace`, and only when the PM decides installed-state delivery is required.

Use `apps/root-worker-prototype/electron/installedArtifactUpdate.cjs`. Its build path runs frontend `pnpm build` and:

```bash
cargo build --manifest-path codex-rs/Cargo.toml -p app-server --bin app-server --release
```

The assigned build owner executes this canonical producer and reports the
completed artifact to PM. PM handles installation, restart and installed-state
acceptance. Ordinary worktree tests/builds, including Cargo, are owner-autonomous
after independent review; do not add routine PM slot/permission gates.

Use Cargo metadata's `target_directory`, then select `release/app-server` as the payload. Never substitute `debug/app-server`.

Complete the relevant tests and build before calling `request_runtime_restart`. Do not restart for debug-only builds or cache preparation.

## Hydrate a Cargo worktree cache

Use the separate cargo-cow project at `/Users/bytedance/Projects/cargo-cow` through the `cargo cow` command.

Hydrate only after the source target contains the profile needed by the
destination workflow. A development/owner checkout needs debug artifacts only;
it does not require release artifacts in either the source or destination.
Release artifacts are relevant only when preparing the canonical Runtime Capsule
build. Target hydration must not overlay an existing target:

1. In the destination checkout, run:

   ```bash
   cargo clean --manifest-path codex-rs/Cargo.toml
   ```

2. Run with both Cargo workspace paths explicit:

   ```bash
   cargo cow hydrate \
     --source /Users/bytedance/.morpheus/source_workspace/codex-rs \
     --destination <dev-checkout>/codex-rs
   ```

The source and destination must be the `codex-rs` Cargo workspaces, not their outer Git roots. Omitting `--destination` while running from the outer checkout root makes cargo-cow look for a nonexistent root Cargo.toml. For example:

```bash
cargo cow hydrate \
  --source /Users/bytedance/.morpheus/source_workspace/codex-rs \
  --destination <dev-checkout>/codex-rs
```

Do not hydrate merely because Git commits were synchronized; let Cargo invalidate stale artifacts normally.

After hydration, build only the profile required by the destination workflow.
For a development/owner checkout, run the debug command from **Build in an owner
checkout** and do not build release merely to test or materialize the hydrated
cache.

## Synchronize Git worktrees

Fast-forward only idle development worktrees that are clean and can fast-forward. When a worktree is dirty or contains unarchived assets, do not overwrite it. Immediately inventory each change's source, value, whether main already replaces it, and the cost to finish and validate it. Classify and resolve every change through one of these paths:

1. Complete valuable finished work, test and review it, then merge it.
2. Return valuable, bounded unfinished work to an owner to complete, test, review, and merge.
3. Precisely discard duplicate, obsolete, or non-unique content only with evidence and authorization.

After resolution, make the worktree clean without a broad reset or overwrite, verify that it can fast-forward, and synchronize it immediately.

Use `pending_sync` only as a short-lived transition with an explicit `next_action` and owner. Enter a blocked state only when user authorization, an external condition, or safe attribution is missing; do not leave synchronization pending indefinitely.

Never use a broad reset or overwrite to synchronize a worktree. Treat Git synchronization and target hydration as independent decisions and report their outcomes separately.
