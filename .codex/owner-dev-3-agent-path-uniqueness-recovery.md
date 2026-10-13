# owner_dev_3: agent path uniqueness and recovery

- Checkout: `/Users/bytedance/.morpheus/source_workspace-dev-3`
- Branch: `fix/agent-path-uniqueness-recovery`
- Base: `6a97455299ee1edf76f9b4dbe6ca28d3da6e4a76`
- Priority: high

## Problem

Multiple persisted threads can claim the same canonical agent path. The duplicate
directory entries make descendants visible in listings while followup and close
cannot restore a unique target and may instead fail while trying to materialize a
conflicting thread.

## Required outcome

- Establish one provider-neutral canonical-path ownership fact before thread
  materialization.
- Reject concurrent or sequential duplicate-path spawn atomically before a new
  thread is created.
- Restore a uniquely owned persisted target after restart without creating a
  second path owner.
- Treat historical duplicate candidates as explicit typed ambiguity unless an
  existing durable ownership fact uniquely identifies the authority.
- Preserve every thread ID, turn, and audit record.
- Keep absolute/relative resolution, raw ThreadId visibility, final-thread
  resume, and native/external parity intact.

## Non-goals

- No UI-only deduplication, path suffixing, hard-coded paths, time/order-based
  winner selection, history deletion, provider-specific workaround, or broad
  registry restoration.
- No canonical checkout changes, release build, Runtime Capsule, restart, or
  installed-state self-debug in the owner phase.

## Verification

- Focused tests for concurrent and sequential spawn, restart recovery, persisted
  duplicates, live+cold duplicates, resolver operations, provider parity, and
  same-label/different-path behavior.
- Fixed reviewer `/self/owner_dev_3/reviewer` must report P0/P1/P2 = 0.
- Focused Rust tests, debug app-server build, targeted rustfmt, and
  `git diff --check`.

## Implementation summary

- Added tokenized canonical-path reservations in the provider-neutral agent
  registry. Ordinary metadata registration cannot overwrite a reservation, and
  only the matching reservation can commit or release it.
- Made path ownership and Thread ID materialization claims independent admission
  gates. Fresh starts, forks, native/external restores, and direct root resumes
  all reject conflicts before creating a new live thread.
- Added typed `AgentPathAmbiguous` recovery errors containing the canonical path
  and every conflicting Thread ID. Path-only operations never choose a winner by
  age, status, or storage order.
- Explicit Thread ID resume can reconcile a historical duplicate by claiming
  the live path, while other persisted generations remain intact for audit.
- Made spawn commits report unavailable/skipped outcomes so failed admission
  releases both the spawn slot and path reservation and cannot persist edges or
  emit resume notifications.
- Kept winning materialization metadata consistent across the live registry and
  durable store, including role, canonical path, and resolved cwd.
- Preserved the global `/` directory contract: no-prefix listing spans roots,
  relative prefixes resolve from the current canonical root, and absolute
  prefixes can cross roots.

## Review

- Reused the fixed reviewer `/self/owner_dev_3/reviewer` for ten main review
  rounds and subsequent narrow reviews.
- Review findings covered reservation identity, placeholder overwrite,
  pathful-spawn fail-closed behavior, spawn-slot release, same-Thread-ID
  materialization races, test timeout bounds, durable cwd consistency, and
  directory/list lifecycle contracts.
- All findings were fixed and re-reviewed. Final result: P0/P1/P2 = 0.
- Reviewer performed static code review only and did not run tests or builds.

## Verification results

- `cargo test --manifest-path codex-rs/Cargo.toml -p codex-agent-runtime registry::tests::`
  -> 27 passed.
- `cargo test --manifest-path codex-rs/Cargo.toml -p thread-service restored_agent_path_resolution_rejects_ambiguous_persisted_duplicates`
  -> 1 passed with the default environment and stack.
- `cargo test --manifest-path codex-rs/Cargo.toml -p thread-service start_thread_rejects_duplicate_root_scope_agent_path`
  -> 1 passed with the default environment and stack.
- `cargo test --manifest-path codex-rs/Cargo.toml -p thread-service ordinary_project_root_without_agent_path_is_listed_by_cwd_basename`
  -> 1 passed with the default environment and stack.
- `cargo test --manifest-path codex-rs/Cargo.toml -p thread-service agent_path`
  -> 19 passed.
- `RUST_MIN_STACK=16777216 cargo test --manifest-path codex-rs/Cargo.toml -p thread-service concurrent_cold_resume_of_same_thread_id_cannot_materialize_two_paths`
  -> 1 passed.
- Additional focused thread-service coverage passed for concurrent explicit and
  cwd-derived roots, direct root reservation conflicts, deletion-before-
  registration cleanup, persisted metadata rollback, duplicate reconciliation,
  final-thread restore, detached review paths, spawn-slot reuse, and durable cwd
  claims.
- `cargo test --manifest-path codex-rs/Cargo.toml -p app-server --lib ambiguous_agent_path_create_error_is_invalid_request`
  -> 1 passed.
- `cargo build --manifest-path codex-rs/Cargo.toml -p app-server --bin app-server`
  -> passed.
- `git diff --check` -> passed.
- A package-level app-server test invocation remains blocked by two pre-existing
  integration-test `CollabAgentToolCall` patterns missing `content_parts`.
  This task does not modify those fixtures; the focused `--lib` mapper test and
  required debug app-server build both pass.

## Delivery boundary

- No release build, Runtime Capsule generation, full restart, or installed-state
  self-debug was performed in this owner checkout.
- After merge to canonical main, PM owns complete Runtime Capsule delivery,
  restart, and installed-state verification.

## Default-stack validation follow-up

- Canonical integration found that
  `restored_agent_path_resolution_rejects_ambiguous_persisted_duplicates`
  overflowed the default tokio test-thread stack, although the same scenario
  passed with a larger `RUST_MIN_STACK`.
- The ambiguity test first exposed the default-stack failure. LLDB and the
  adjacent single-start regression then localized the root cause to oversized
  production session-bootstrap async frames, not recursive path traversal.
- LLDB located the overflow in the root `start_thread` setup chain
  (`Session::new` through initial-history/default-turn creation and thread-store
  access), before duplicate-path resolution began. Boxing and a Tokio task
  boundary could not reduce that production initialization poll chain.
- The ambiguity test now uses the existing cold external-thread persistence
  fixture to create two real persisted children with the same canonical path,
  parent edge, and terminal status. This avoids starting an unrelated full root
  session while preserving the restarted cold-candidate ambiguity exercised by
  resolver, directory listing, and blocked native materialization.
- A second default-stack failure in the root materialization tests showed that a
  single `start_thread` could also overflow in the production session bootstrap
  chain. `Session::new` now boxes the initial-history recording future, and
  initial-history recording boxes default-turn creation. These are narrow async
  frame boundaries only; initialization ordering and behavior are unchanged.
- The longer cwd-derived root listing test also boxes its two root-start awaits
  so its large assertion/setup state is not combined inline with session
  bootstrap futures, and its tokio test entrypoint heap-pins an inner helper
  containing the complete long scenario. The smaller single-start regression
  passes with only the production boundaries, confirming this additional
  boxing is test-local.
- LLDB then localized the remaining stack pressure to per-turn config refresh,
  with synchronous `ConfigToml` deserialization at the top of the stack.
  Default-turn creation, fresh per-turn config construction, and agent-role
  refresh now use narrow boxed child futures so the deserializer has normal
  runtime stack headroom without changing await ordering or task scheduling.
- The persisted duplicate contract and typed ambiguity assertions remain
  unchanged.
- The fixed reviewer completed nine incremental follow-up review rounds while
  the default-stack failure was localized and corrected. The final code and
  documentation review result is P0/P1/P2 = 0.
