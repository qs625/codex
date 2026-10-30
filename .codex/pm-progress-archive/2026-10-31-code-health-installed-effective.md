# 2026-10-31 Code Health Installed-Effective Archive

This archive records the completed tranche compacted from `pm-progress.md`
after Runtime Capsule installation.

## Merged Product Changes

- App controllers: File Preview `2018c93c0`, Thread Goal `671e551fd`, Run Config `9b1daa4dc`, Approval Request `acf828c68`.
- RightPanel controllers: Git diff `adf90c9cd`, Git snapshot/commit-files `e781a82ca`, File Preview edit/save `291a2222d`, LSP definition `3cc7cb5eb`.
- Rust narrowing/deletion: thread status `ade5c4733`, compact facade `c81112c82`, EventCommand controls `92a0d2eb4`, spawn policy `ed9fe05f4`, inert exec copies `e86a84a8d`.
- Electron dead residual deletion: `6606860c5`.
- Independent test repairs: external close `f25e0e048`, guardian compact display `f7fa5eb0f`, Conversation compact context `6a2dda51d`.

Every product change received fixed-reviewer PASS before validation. The final
canonical merge is `4ec7105e11da33a3f37631c9a8b5bac3422839a3`.

## Delivery

- Runtime Capsule: `sha256:40d76c56607cd416ea2a555b80539b2256b97705dc8860e5f34bfa6676df4d6d`
- Source commit: `4ec7105e11da33a3f37631c9a8b5bac3422839a3`
- Restart request: `call_8d96920a6ecb4b9da6fea8e8cef09072`
- Launcher activation: `committed_active`
- Installed payload/app-server PIDs: 67892 / 67896
- Installed renderer: new artifact URL, Electron 37.10.3, zero console errors or warnings

## Closed NO-GO

- Browser preload deduplication requires a separate self-contained bundling or codegen design.
- Pure `latestPlansByThreadId` deletion can lose plan-before-thread updates.
- Broad UI/runtime refactors lacked a bounded ownership improvement.

## Retained Debt

- `RightPanel.test.tsx` has 30 pre-existing render-harness/Init Context failures.
- Launcher supervision retains historical degraded evidence from old Computer Use process-group residue.

## Round 5 Installed Addendum

- Notification surface: `5813fa46b` — only `maybeNotifyProjectThreadCompleted` remains public; internal payload/sender helpers are private and the single-call body wrapper is removed.
- Agent-job runtime surface: `e27f3dc38` — two zero-caller SQL mutators are removed; the atomic running-with-thread claim remains the sole claim path and has direct claim/requeue/reclaim coverage.
- Agent-job status surface: `7468c1c27` — zero-caller `AgentJobStatus::is_final` is removed without changing variants, serialization, persistence, or lifecycle helpers on other types.
- Installed release: `sha256:b996b0ab4245b3472596802c6c5f4cf1119df8157eeba1526a706fb19d08e93f`
- Source commit: `85dd53f32709426925ccceaab1be13ce600bc0f6`
- Restart: `call_22be51b80b664b4496a9169e32f52552` → `committed_active`
- Installed payload/app-server PIDs: 77016 / 77020
- Renderer: new artifact URL, Electron 37.10.3, zero console errors or warnings

## Round 6 Installed Addendum

- Electron surface narrowing: `57b906200` removes only the test-only capsule exit-code export while preserving all four runtime uses; `08bd01aad` removes the ignored derived `runMainEntry()` result while preserving load, evidence, logging, and exit effects.
- State ownership narrowing: `f6c96ead0` makes the state-api enrollment record the single DTO authority while retaining the state re-export path; `4c145c584` deletes the zero-caller single-log wrapper while preserving batch transaction and retention behavior.
- RightPanel test debt closure: `fb26f626b`, `79efb0452`, and `87479107c` repair fixture ordering and the scoped Electron git-diff bridge harness; the full canonical suite now passes 125/125.
- Installed release: `sha256:08f8589ae969ae91648e6b7fb158d8d52ae5a2676ca9918c76cc27d6b13c284d`
- Source commit: `c7cbd1c32d3f5857cdf8865a3c99b89255afc544`
- Restart: `call_fb4ff25da0f64cbe974ca733b098076b` → `committed_active`
- Installed payload/app-server PIDs: 86902 / 86906
- Renderer: new artifact URL, Electron 37.10.3, zero console errors or warnings
- Launcher supervision still retains historical `degraded` evidence from old Computer Use process-group residue; this delivery does not claim it is clean.

## Round 7 Installed Addendum

- Frontend dead-surface deletion: `485809b1c` removes two zero-caller config catalog wrappers; `5a9ebcbcb` removes the stale conversation JSON parser; `3500fa218` removes two stale RunConfig label helpers after display ownership moved to `resolveRunConfigDisplaySummary`.
- Electron surface narrowing: `b49b24a3a` removes the zero-caller subscribe resume params helper and its dead test; `0ef34133c` keeps the self-project filename constant private to its real internal caller.
- App-server adapter narrowing: `564871503` inlines the single-caller auth refresh reason mapping at the DTO construction site with the same exhaustive enum match.
- Installed release: `sha256:5ed4e0b13b6fd0cc8f4c8b662e57b432568eacf16a7339afc680673fcd3b699b`
- Source commit: `30b062d0e9a31938404e405887a35972e6e75206`
- Restart: `call_1a8ac8fb9ab6415eadd1c1018aaa3a3a` → `committed_active`
- Installed payload/app-server PIDs: 25370 / 25383
- Renderer: new artifact URL, Electron 37.10.3, zero console errors or warnings
- Independent debt discovered during validation: 34 canonical `thread.test.ts` failures. An apparent stale-token refresh failure was A/B-proven independent of the Round7 deletion and then reclassified as a cross-workspace success-fixture contract error; the follow-up also exposed a real permanent-error liveness bug, closed below.

## External Auth Liveness Fix Addendum

- Test contract repair: `c7c5b9385` keeps successful refresh within the same workspace while rotating the access token and verifies completed status, refreshed Authorization, and stable account ownership.
- Production fix: `10e8947cf` introduces typed permanent/transient external refresh errors and preserves `RefreshTokenFailed` through the model-service request error roundtrip. Workspace mismatch, invalid refreshed credentials, client rejection, and decode failures terminate the turn; genuine transport/channel/timeout failures remain retryable.
- Installed release: `sha256:dd889da2938294b7b823e9271996554f733dc763c8e5651a8f9ab68500c0445f`
- Source commit: `db3c6901d59a1e063df0e5f8dd704f3b4d8806a6`
- Restart: `call_3ad0345e4ed94c5a9405ecb231348147` → `committed_active`
- Installed payload/app-server PIDs: 37770 / 37774
- Renderer: new artifact URL, Electron 37.10.3, zero console errors or warnings
- Launcher supervision still retains historical `degraded` evidence from old Computer Use process-group residue.
