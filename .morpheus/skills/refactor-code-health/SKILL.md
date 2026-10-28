---
name: refactor-code-health
description: "Plan, implement, review, and validate bounded behavior-preserving refactors and code-health improvements. Use for dependency cleanup, ownership or module-boundary repair, duplication removal, large-function decomposition, dead-path deletion, and API surface narrowing."
---

# Refactor and Code Health

Deliver a minimal coherent refactor with explicit behavior-preservation evidence.

## Workflow

1. Define the refactor goal, non-goals, and behavior that must remain unchanged.
2. Inventory dependencies, callers, tests, ownership boundaries, and rollback risk.
3. Separate mechanical movement from any required behavior change; move behavior changes into a distinct task unless explicitly authorized.
4. Choose the smallest coherent file and API surface.
5. Prefer deleting, merging, or narrowing old paths over adding another abstraction layer.
6. Implement without unrelated cleanup.
7. Obtain independent code review before running Rust/Cargo tests, builds, formatting, or lint.
8. Address findings through the same reviewer until no blocking issue remains.
9. Run focused validation and confirm callers, tests, and public behavior remain consistent.

## Constraints

- Introduce an abstraction only when the current tranche proves a net reduction in complexity or duplication and it matches an existing boundary.
- Pause when file count, behavior scope, public API, schema, persistence, or state-machine changes exceed the brief.
- Do not disguise behavior changes as refactoring.
- Use broad exploration only for genuinely cross-module discovery; inspect known local callers directly.
- Preserve unrelated worktree changes and stay within the assigned checkout and branch.

## Validation

After review passes, run the smallest relevant test/build set. For app-server, runtime, protocol, or Root Worker backend paths, include:

```bash
cargo build --manifest-path codex-rs/Cargo.toml -p app-server --bin app-server
```

## Delivery

Report:

- refactor goal, non-goals, and preserved behavior;
- module/API boundary changes;
- dependency, caller, and test inventory;
- abstraction, deletion, or deduplication rationale;
- file scope and focused validation;
- independent review outcome;
- unrelated-churn check;
- commit, rollback risk, and merge recommendation.
