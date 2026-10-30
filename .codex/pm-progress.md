# PM Progress

## Current Goal

Continue bounded, behavior-preserving Morpheus code-health work through
`2026-10-31 10:00 Asia/Shanghai`. Start another bounded tranche only when no
merge, Capsule, restart, or installed acceptance work is in flight. At 10:00,
stop new work and complete the final audit and report.

## Active Work

- id: `fix-external-auth-mismatch-terminal-turn`
  owner: `/self/owner_dev_3`
  checkout: `~/.morpheus/source_workspace-dev-3`
  branch: `fix/external-auth-mismatch-terminal-turn`
  task_type: complex_bugfix
  depends_on: tests-only refresh fixture repair `c7c5b9385` proved same-owner rotation succeeds and exposed mismatch-path terminal liveness failure
  files: narrow unauthorized-recovery Fatal propagation/turn terminal-completion owner plus focused tests
  base_commit: latest canonical after synchronizing the merged fixture repair
  status: in_progress
  next_action: Locate the first boundary that drops owner-mismatch Fatal before terminal turn completion, implement the smallest general fix, fixed-review it, and run success/mismatch regression coverage.
  validation: Same-owner refresh success E2E passes after correcting the invalid cross-workspace success fixture; mismatch E2E currently times out waiting for terminal turn.
  commit: pending

- id: `code-health-2026-10-31-close`
  owner: `/self`
  checkout: `~/.morpheus/source_workspace`
  branch: `main`
  task_type: scheduled_goal_close
  depends_on: installed Runtime Capsule `sha256:5ed4e0b13b6fd0cc8f4c8b662e57b432568eacf16a7339afc680673fcd3b699b`
  files: `.codex/pm-progress.md`
  base_commit: `30b062d0e9a31938404e405887a35972e6e75206`
  status: awaiting_10am_close
  next_action: At 10:00 stop all new code-health work, confirm no active owner or delivery work remains, report residual debt and risk, then complete the Goal if its contract is satisfied.
  validation: The full merged tranche passed fixed reviews, focused frontend/controller and Rust tests, Electron tests, production frontend build, debug app-server build, canonical release build, Launcher activation, and installed Electron smoke validation.
  commit: none

## Installed Runtime Slice

- release: `sha256:5ed4e0b13b6fd0cc8f4c8b662e57b432568eacf16a7339afc680673fcd3b699b`
  source_commit: `30b062d0e9a31938404e405887a35972e6e75206`
  status: installed_effective
  committed_at: `2026-10-31T06:46:57+08:00`
  restart_request: `call_1a8ac8fb9ab6415eadd1c1018aaa3a3a`
  activation: Launcher result `committed_active`; control activation ID `88f26fca-0ff4-4744-bd27-908b22915697`.
  included_changes: All Round6 changes, plus five bounded frontend/Electron dead-surface deletions or export narrowings and one app-server single-caller mapping inlining.
  build_validation: Fixed reviewers PASS before validation. Canonical frontend suites 261/261, Electron suites 15/15, syntax/entry gates, production frontend build, debug and release app-server builds, Electron packaging, and manifest generation pass. The auth-refresh reason mapping assertion passes; a separate A/B diagnosis proves the later stale-token retry failure predates Round7.
  manifest: Schema 2, source commit exact, target `darwin-arm64`, cooperative-observed-v1 supervision contract, 293 entries, executable `payload/Root Worker Runtime.app/Contents/MacOS/Root Worker Runtime`.
  launcher: `externalCurrent`, `selected`, `activeLaunch`, payload registration, and committed candidate all match this release; previous is `sha256:08f8589ae969ae91648e6b7fb158d8d52ae5a2676ca9918c76cc27d6b13c284d`. Payload PID 25370 and app-server PID 25383 run from the new artifact with PGID 25370. Deep strict code-sign verification passes.
  installed_validation: Renderer URL resolves inside the new artifact; UA contains Electron 37.10.3; document is complete; console has 0 errors and 0 warnings. Projects, `/self`, active Goal, conversation, cwd file tree, and RightPanel views restored.
  known_launcher_state: Historical control-state supervision remains `degraded`, observed at `2026-10-13T17:09:25.041Z`, because of old Computer Use helper/process-group residue. This delivery does not claim supervision is clean.

## Retained Decisions and Debt

- Browser preload handshake deduplication is closed NO-GO in the current scope. `preload.cjs` is a sandbox-loadable self-contained artifact; local `require()` extraction broke four preload sandbox tests. Revisit only with an explicit bundling/codegen design and packaged sandbox validation.
- Pure deletion of `latestPlansByThreadId` is NO-GO because plan-before-thread followed by an authoritative snapshot without a plan can lose the update.
- Broad Workspace-tabs, hydration, composer/send, Browser/Terminal/workspace, main, and RightPanel refactors remain NO-GO without a smaller evidence-backed boundary.
- Terminal standalone raw 8-bit C1 compatibility remains NO-GO without a concrete legacy producer and byte contract.
- `thread.test.ts` has 34 canonical baseline failures in Init Context/compact/child-completion cases. Restoring the deleted RunConfig label helpers produces the identical failure set, so they are independent debt.
- External ChatGPT same-owner token refresh is healthy after correcting the invalid cross-workspace success fixture. The remaining defect is owner-mismatch liveness: the identity gate rejects the retry, but the turn does not reach observable terminal failure before the test timeout.
- Canonical has the user-owned untracked path `generated_images/01a166ef-42a9-7a00-b0c1-981baefbcdb3/`; do not delete, overwrite, or commit it.

## Archive

Detailed owner-by-owner records for the completed tranche were compacted after
installed-effective validation. Their commits, reviews, and focused validation
remain available in Git history and in the `/self` conversation. Earlier
delivery history is indexed under `.codex/pm-progress-archive/`.
