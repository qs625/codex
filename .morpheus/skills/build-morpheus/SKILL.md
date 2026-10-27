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

Add broader builds only when the changed surface requires them. Do not use a debug binary as Runtime Capsule payload.

## Build a Runtime Capsule

Build an authoritative Runtime Capsule only from the canonical main checkout, `/Users/bytedance/.morpheus/source_workspace`, and only when the PM decides installed-state delivery is required.

Use `apps/root-worker-prototype/electron/installedArtifactUpdate.cjs`. Its build path runs frontend `pnpm build` and:

```bash
cargo build --manifest-path codex-rs/Cargo.toml -p app-server --bin app-server --release
```

Use Cargo metadata's `target_directory`, then select `release/app-server` as the payload. Never substitute `debug/app-server`.

Complete the relevant tests and build before calling `request_runtime_restart`. Do not restart for debug-only builds or cache preparation.

## Hydrate a Cargo worktree cache

Use the separate cargo-cow project at `/Users/bytedance/Projects/cargo-cow` through the `cargo cow` command.

Hydrate only after the canonical target contains the required debug and release artifacts. Target hydration must not overlay an existing target:

1. In the destination checkout, run:

   ```bash
   cargo clean --manifest-path codex-rs/Cargo.toml
   ```

2. From the destination checkout root, run:

   ```bash
   cargo cow hydrate --source /Users/bytedance/.morpheus/source_workspace/codex-rs
   ```

The source and destination must be the `codex-rs` Cargo workspaces, not their outer Git roots. When specifying the destination explicitly, use:

```bash
cargo cow hydrate \
  --source /Users/bytedance/.morpheus/source_workspace/codex-rs \
  --destination <dev-checkout>/codex-rs
```

Do not hydrate merely because Git commits were synchronized; let Cargo invalidate stale artifacts normally.

## Synchronize Git worktrees

Fast-forward only idle development worktrees that are clean and can fast-forward. Archiving assets does not make a dirty checkout eligible: first restore it to a clean state without reset or overwrite, then recheck it. If a worktree contains uncommitted or unarchived assets, mark it `pending_sync`, report the blocker, and leave it unchanged.

Never reset or overwrite a worktree to synchronize it. Treat Git synchronization and target hydration as independent decisions and report their outcomes separately.
