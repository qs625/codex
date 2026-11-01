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

## Round 8 Installed Addendum

- Electron export narrowing: `561a935ab` removes the zero-caller public
  `CHAT_PLACEHOLDER_NAME` export while preserving the private constant and its
  internal placeholder comparison.
- Independent Rust test repairs: `b2aa4fcc6` aligns six WebSocket stale-retry
  stream calls with the current prepared-tools argument; `089860546` restores
  the model-service lib test target by fully qualifying the fake result type.
- Root Worker test-debt closure: `ed9c3246c`, `b122be9ea`, `8b4c33d9a`, and
  `872dff379` align compact identity, generic Init Context, compact-tools, and
  child-lifecycle expectations with the durable-state/zero-row Conversation
  contract. The full canonical `thread.test.ts` suite passes 348/348.
- Installed release:
  `sha256:cda83fe70bb9824aa5bf586795f14da2c317c413d17da48cb40b60aa6225371d`
- Source commit: `bd1d63edcffa83b4f773dd0c9eaee57ab9bc0d73`
- Restart: `call_e9fbdc97ab6f4aeea64ef21ec7c92d87` →
  `committed_active`; activation
  `bfc75e65-8e31-4b25-9913-7040940ec6aa`
- Installed payload/app-server PIDs: 46999 / 47003
- Renderer: final artifact URL, Electron 37.10.3, document complete, zero
  console errors or warnings; Projects, `/self`, active Goal, conversation,
  cwd file tree, and RightPanel restored.
- Launcher supervision still retains historical `degraded` evidence observed
  at `2026-10-13T17:09:25.041Z` from old Computer Use helper/process-group
  residue; this delivery does not claim it is clean.

## Final Completion Audit

At `2026-10-31 10:00 Asia/Shanghai`, every fixed owner and reviewer was final,
all three clean development checkouts matched canonical commit `8d9b9d551`,
and no command, merge, Capsule build, restart, or installed acceptance remained
in flight. Canonical retained only the explicitly protected user-owned
`generated_images/01a166ef-42a9-7a00-b0c1-981baefbcdb3/` untracked directory.
The installed Round 8 payload and app-server were still running from the
recorded release. Historical Launcher supervision remained `degraded` and was
reported as retained risk rather than misrepresented as clean.

## November Goal Round 1 Installed Addendum

- User-requested product removal: `0f852ec7d` removes host-owned
  `codex_apps` tools from native new-turn direct, deferred, and tool-search
  exposure and rejects new `codex_app` dynamic namespaces. Backend
  plugin/connector auth infrastructure, generic MCP, Computer Use, old history,
  and external `codex_cli` remain.
- Frontend cleanup: `7aba2ab9e` deletes the zero-caller `MoreIcon`.
- Rust cleanup: `a5cff9dc3` deletes the zero-caller
  `AppCommand::shutdown()` wrapper while retaining replay semantics.
- Installed release:
  `sha256:046097712421a7823f953299c09730e10bbe3f72604e51e4d4b155e7cad098fb`
- Source commit: `3e777cc468c37d65cb94466ceb908d9de32d66b5`
- Restart: `call_2838288aba5d4aad8b5e0adc8c44765b` →
  `committed_active`; activation
  `9cf99a3f-9700-4f47-9de4-74e0f42f4759`
- Installed payload/app-server PIDs: 35143 / 35469
- Renderer: new artifact URL, Electron 37.10.3, document complete, zero
  console errors or warnings; Projects, `/self`, active Goal, conversation,
  cwd file tree, and RightPanel restored.
- Installed deferred discovery: a `tool_search` query for Codex Apps/Gmail/
  Calendar returned no `mcp__codex_apps__*` tools; generic Computer Use
  remained discoverable.
- Launcher supervision still retains historical `degraded` evidence observed
  at `2026-10-13T17:09:25.041Z`.

## November Goal Round 2 and Round 3 Installed Addendum

- Round 2: `7b3afb9cc` removes three test-only app-server client
  re-exports, `bcc77b99d` makes the voice transcript helper module-private,
  and `29154ee47` removes the zero-caller TUI line-ending builder.
- Round 3: `a8ea60d15` makes two Electron environment implementation details
  private, `f946e3b35` removes the test-only run-config snapshot helper, and
  `15fc8b522` narrows the plugin marketplace parser to its parent module.
- All six tranches received independent fixed-reviewer PASS. Canonical
  Electron tests pass 66/66, frontend focused tests pass 9/9, TUI wrapping and
  plugin-service marketplace tests pass, and the production frontend plus
  debug/release app-server builds pass.
- Installed release:
  `sha256:069deb3c418c9090d43d7144b507819ffb14e510fe5a9f39746939efcf989c72`
- Source commit: `2d6527530ce9f91b37a734eccb97dcad54005edd`
- Restart: `call_a69641bf28a3477c907b6a706b8edbd3` →
  `committed_active`; activation
  `52b47762-b526-4712-a68b-47c0c7e39073`
- Installed payload/app-server PIDs: 46460 / 46470
- Renderer: new artifact URL, Electron 37.10.3, document complete, zero
  console errors or warnings; Projects, `/self`, active Goal, conversation,
  and RightPanel restored.
- Launcher supervision still retains historical `degraded` evidence observed
  at `2026-10-13T17:09:25.041Z` from old Computer Use helper/process-group
  residue; this delivery does not claim it is clean.

## November Goal Round 4 and Round 5 Installed Addendum

- Round 4: `f799b8afd` makes the Electron git diff size limit private, while
  retaining both internal guards; `34fb6ef94` narrows the legacy feature
  lookup to its parent module.
- Round 5: `6de34b684` makes two terminal replay primitives private while
  retaining all internal replay behavior; `a6755a0fe` narrows four git-info
  operation helpers to their parent module.
- Terminal test debt: `798b4a8f4` updates the routing source-contract test
  from the removed notification-based relaunch path to the current request
  listener, preserves cache/filter/global-delivery ordering coverage, and
  prevents missing-marker false passes.
- Frontend and leaf-Rust inventories returned reviewer-confirmed clean NO-GO
  rather than reopening recent ownership hotspots, public APIs, or
  platform-specific gates.
- Canonical gitPanel and terminalPanel suites, codex-features and
  codex-git-info tests, Electron entry gate, production frontend build, and
  the authoritative release packaging chain pass.
- Installed release:
  `sha256:488c0df6f5cae403ecee6439de9fc54778e056b439d203e33cd90aed73b3cfda`
- Source commit: `3f86f1c6cebf5ccb084b4d2d1dcf700c83fa3ea1`
- Restart: `call_bc5b6b2bf96d40b9a841f428a3a39b5e` →
  `committed_active`; activation
  `f2d96c44-5767-497e-8c86-e9d4de8de6cb`
- Installed payload/app-server PIDs: 59368 / 59372
- Renderer: new artifact URL, Electron 37.10.3, document complete, zero
  console errors or warnings; Projects, `/self`, active Goal, conversation,
  and RightPanel restored.
- Launcher supervision still retains historical `degraded` evidence observed
  at `2026-10-13T17:09:25.041Z` from old Computer Use helper/process-group
  residue; this delivery does not claim it is clean.

## November Goal Round 6 through Round 8 Installed Addendum

- Electron surface narrowing: `948eb8e4c` privatizes the Browser URL
  comparator, `0f7bc783f` privatizes attached-tab synchronization, and
  `7b158e7d0` privatizes the Computer Use target mismatch helper. All
  definitions and internal calls remain unchanged.
- Rust surface narrowing: `e08b9c298` restricts the file-subscription
  unsubscribe tool and fields to their parent module; `ebe5bbd4c` makes the
  feedback capacity constructor private.
- Six bounded Rust inventory groups returned clean NO-GO rather than changing
  public DTO, serde/wire, platform, auth/storage, lifecycle, or history
  contracts.
- Canonical Browser, Computer Use, MCP bridge, file-subscription, and feedback
  suites pass; Electron entry gate, production frontend build, and the
  authoritative release packaging chain pass.
- Installed release:
  `sha256:ebfe45318c64af8bb4aacd348efc78882bc151f148228e99f8f3506f36aa9951`
- Source commit: `07c0981515c71561b757c31fa225d6d10f4a3b5d`
- Restart: `call_521699a92ad04348a1a8f529c4a6de41` →
  `committed_active`; activation
  `be09c541-1546-43be-b1e8-6ecdc258d695`
- Installed payload/app-server PIDs: 70557 / 70565
- Renderer: new artifact URL, Electron 37.10.3, document complete, zero
  console errors or warnings; Projects, `/self`, active Goal, conversation,
  and RightPanel restored.
- Launcher supervision still retains historical `degraded` evidence observed
  at `2026-10-13T17:09:25.041Z` from old Computer Use helper/process-group
  residue; this delivery does not claim it is clean.

## November Goal Round 9 and Round 10 Installed Addendum

- Round 9: `a762b51cc` makes the three OTEL Statsig configuration constants
  module-private; `8b5dc71ac` makes the Electron overlay socket-path validator
  module-private. Values, exporter behavior, validation, filesystem checks,
  error projection, and logging remain unchanged.
- Round 10: `907174142` makes the login API-key exchange helper
  module-private; `99bc0f3b2` makes the local-HTML root-containment helper
  module-private while preserving both canonical and symlink containment
  gates.
- Independent login test debt: `91ffa3da5` updates the keyring store-key
  golden for the `~/.morpheus` fixture and asserts separation from the legacy
  `~/.codex` key. Production key derivation is unchanged.
- Requirements and hooks/templates inventories returned reviewer-confirmed
  clean NO-GO rather than narrowing live private helpers or public config,
  policy, serde, platform, hook, event, schema, or template contracts.
- All production tranches and the test repair received fixed-reviewer PASS.
  Canonical codex-login and codex-otel tests, Electron overlay/local-HTML/MCP
  suites, Electron entry gate, production frontend build, and the
  authoritative release packaging chain pass.
- Installed release:
  `sha256:eb91752d2f05cb83f6bd2d43128fb416a16e50e1ddefa07411ce8baec2906382`
- Source commit: `aead8795220c53acad927a5ab76bb47272b28e38`
- Restart: `call_80f1989fa0bf40b382e1a1ffb55714e4` →
  `committed_active`; activation
  `31a4434a-6ecd-4bf3-b350-5961ebbe603b`
- Installed payload/app-server PIDs: 83337 / 83350
- Renderer: new artifact URL, Electron 37.10.3, document complete, zero
  console errors or warnings; Projects, `/self`, active Goal, conversation,
  and RightPanel restored.
- Launcher supervision still retains historical `degraded` evidence observed
  at `2026-10-13T17:09:25.041Z` from old Computer Use helper/process-group
  residue; this delivery does not claim it is clean.

## November Goal Round 11 and Round 12 Installed Addendum

- `d8632489b5` makes the exec-server pending-request count test helper private;
  `28b9b2fb2` makes the shell-utils PowerShell parser implementation private;
  `c86ccda6f0` makes the Linux/Android process-hardening implementation helper
  private. Function bodies, cfg gates, callers, process safety, parser, and
  runtime behavior are unchanged.
- All three changes received fixed-reviewer PASS. Canonical target-crate tests
  and production checks pass.
- Canonical candidate source: `981dc29d02910b42984bd580fdd2233294173571`.
  Packaging produced the same content-addressed release
  `sha256:eb91752d2f05cb83f6bd2d43128fb416a16e50e1ddefa07411ce8baec2906382`
  as the installed Round9/Round10 artifact because these visibility-only
  changes do not alter Runtime bytes. The installed artifact manifest therefore
  retains its original source provenance `aead8795220c53acad927a5ab76bb47272b28e38`.
- Restart: `call_dc9a20538b4a4077a4103643432ee791` →
  `committed_active`; activation
  `228c63c8-1698-469f-94b9-f1b6270ce2b8`
- Installed payload/app-server PIDs: 93883 / 93887
- Renderer: artifact URL, Electron 37.10.3, document complete, zero console
  errors or warnings; Projects, `/self`, active Goal, conversation, and
  RightPanel restored.
- Launcher supervision still retains historical `degraded` evidence observed
  at `2026-10-13T17:09:25.041Z`; this delivery does not claim it is clean.

## November Goal Round 13 and Round 14 Installed Addendum

- `83e8406988` makes the Windows UDS listener wrapper module-private;
  `ce30268e8b` makes the private apply-patch CLI helper module-private.
  Function bodies, callers, UDS behavior, patch grammar, filesystem mutation,
  exit codes, and public APIs are unchanged.
- Both changes received fixed-reviewer PASS. Canonical UDS and apply-patch
  suites pass, including a Windows MSVC UDS cross-check.
- Canonical candidate source: `78e768143ae2766293b7fa8180f39f6c42219aa7`.
  Packaging again produced the existing content-addressed release
  `sha256:eb91752d2f05cb83f6bd2d43128fb416a16e50e1ddefa07411ce8baec2906382`;
  the installed artifact retains original source provenance
  `aead8795220c53acad927a5ab76bb47272b28e38`.
- Restart: `call_5427b281f78248e39090f93c0c37c5da` →
  `committed_active`; activation
  `7f40cf67-078b-4357-8943-343b07274b6c`
- Installed payload/app-server PIDs: 99937 / 99941
- Renderer: artifact URL, Electron 37.10.3, document complete, zero console
  errors or warnings; Projects, `/self`, active Goal, conversation, and
  RightPanel restored.
- Launcher supervision still retains historical `degraded` evidence observed
  at `2026-10-13T17:09:25.041Z`; this delivery does not claim it is clean.

## November Goal Round 15 and Round 16 Installed Addendum

- `c77c545de8` makes the Windows sandbox spawn-ready read helper
  module-private without changing transport, timeout, process, cleanup, or
  error behavior.
- `2adb8161d` deletes the zero-production-caller Browser preload API mirror and
  its mirror-only test (106 lines). The real self-contained `preload.cjs` is
  unchanged and remains protected by the sandbox VM test.
- Both changes received fixed-reviewer PASS. Canonical Windows sandbox tests,
  real preload VM tests 7/7, Electron entry gate, and production build pass.
  Windows cross-target compilation is environment-blocked in third-party
  dependencies by missing C SDK headers before crate code.
- Installed release:
  `sha256:d9d91f93902d80672becebb00e103cb7d3b66256944612c05ebac13a5594f31a`
- Source commit: `42a72f749aafd8264177a5e44327dff7918e105e`
- Restart: `call_4d21d52b881446e3887bb6b24ad456c5` →
  `committed_active`; activation
  `bb8c57f5-b026-4137-9fe9-ce3e74077339`
- Installed payload/app-server PIDs: 4566 / 4575
- Renderer: new artifact URL, Electron 37.10.3, document complete, zero
  console errors or warnings; Projects, `/self`, active Goal, conversation,
  and RightPanel restored.
- Launcher supervision still retains historical `degraded` evidence observed
  at `2026-10-13T17:09:25.041Z`; this delivery does not claim it is clean.

## November Goal Round 17 and Round 18 Installed Addendum

- `a6422224b7` makes the path-utils `env` module private while preserving the
  public `is_wsl` re-export and all cross-crate callers.
- `11f020e82b` makes Browser tab close-selection private and moves the unique
  previous-neighbor branch coverage from a white-box helper test to the public
  tab lifecycle API. Production logic is unchanged.
- Both changes received fixed-reviewer PASS. Canonical path-utils tests 6/6,
  Browser tabs tests 11/11, Electron entry gate, and production build pass.
- Installed release:
  `sha256:e9ed08d58f9168a3f923bbcc59ea96216bcf6d5dfa79c4482fcc3aa0d4c17647`
- Source commit: `1ee31f2add43fea01ad49723611450c1b056406c`
- Restart: `call_f7f09287c68147faa84336907f8f9d10` →
  `committed_active`; activation
  `cc92a737-2063-4239-8a31-06addd35cf32`
- Installed payload/app-server PIDs: 9601 / 9606
- Renderer: new artifact URL, Electron 37.10.3, document complete, zero
  console errors or warnings; Projects, `/self`, active Goal, conversation,
  and RightPanel restored.
- Launcher supervision still retains historical `degraded` evidence observed
  at `2026-10-13T17:09:25.041Z`; this delivery does not claim it is clean.

## November Goal Round 22 and Round 23 Installed Addendum

- `c1cabd535` narrows the Linux sleep-inhibitor backend alias from crate-wide
  to direct-parent visibility; the public wrapper and lifecycle are unchanged.
- `399f69973` privatizes the Markdown-image Windows absolute-path helper and
  removes redundant white-box assertions while retaining public resolver
  coverage for drive, UNC, and Windows-base paths.
- Both changes received fixed-reviewer PASS. Canonical sleep-inhibitor tests
  4/4, all-target host check, Markdown-image tests 6/6, Electron entry gate,
  and production build pass. The local toolchain lacks a Linux std target, so
  the cfg-gated alias-only change has no direct Linux cross-check.
- Installed release:
  `sha256:651913562806aae5850b1c1a4c94a0613d4888ea815055601995e8a5970bee27`
- Source commit: `225af604b740cb4cfcb2bc9f34b61e356af20ea3`
- Restart: `call_e5f11b31006c4066862b742ddd33c680` →
  `committed_active`; activation
  `ea55b2e7-44ba-4c8a-8023-509eb02970eb`
- Installed payload/app-server PIDs: 15710 / 15714
- Renderer: new artifact URL, Electron 37.10.3, document complete, zero
  console errors or warnings; Projects, `/self`, active Goal, conversation,
  and RightPanel restored.
- Launcher supervision still retains historical `degraded` evidence observed
  at `2026-10-13T17:09:25.041Z`; this delivery does not claim it is clean.

## November Goal Round 24 and Round 25 Installed Addendum

- `05a7b73da` narrows the internal PTY handle bundle to crate visibility;
  `b9cd69bae` privatizes the persisted-thread-parent helper.
- `581310e31` privatizes the CLI env-display module while retaining its public
  function re-export; `44e001ee8` privatizes the review-image error class.
- All four changes received fixed-reviewer PASS. Canonical PTY and CLI suites
  pass 32/32 with checks; local HTML and review-image suites pass 17/17;
  Electron entry gate and production build pass. Windows PTY runtime tests were
  not run locally, but no Windows logic changed.
- Installed release:
  `sha256:6d4995187d87e4fd0047aaed8089ba4722eb062a56f4527b00fb18e485104a8b`
- Source commit: `1383f3b6ed434a418677a58dc7b20c02d24a1d0d`
- Restart: `call_166960882ead4ed68c31c86321715820` →
  `committed_active`; activation
  `c7102d7f-4f27-4fc3-8715-18f57b2f9936`
- Installed payload/app-server PIDs: 21584 / 21590
- Renderer: new artifact URL, Electron 37.10.3, document complete, zero
  console errors or warnings; Projects, `/self`, active Goal, conversation,
  and RightPanel restored.
- Launcher supervision still retains historical `degraded` evidence observed
  at `2026-10-13T17:09:25.041Z`; this delivery does not claim it is clean.

## November Goal Round 26 and Round 27 Installed Addendum

- `6294d43ee` removes the Electron-side CommonJS export of the chat-compat cwd
  basename while retaining the internal constant, production caller, and
  stable path behavior.
- Round27 audited environment, home-defaults, and source-assertions leaves.
  All three are caller-complete clean NO-GO results with no code change.
- Round26 received fixed-reviewer PASS. Canonical thread-config tests pass
  11/11; Electron entry gate, production build, packaging, manifest,
  executable, and deep strict code-sign checks pass.
- Installed release:
  `sha256:8ceeeb5917f02d47aca4561f351633fd53a035a08d91689aeb5c2296c222bcfb`
- Source commit: `57a7329a3de90b9b27ec76eb0346cca6cbd45ac0`
- Restart: `call_6e95b2fd510d443ea68060b937ec2fa9` →
  `committed_active`; activation
  `d004e662-1fa3-4832-b3bc-b272b3838e89`
- Installed payload/app-server PIDs: 25002 / 25006
- Renderer: new artifact URL, Electron 37.10.3, document complete, zero
  console errors or warnings; Projects, `/self`, active Goal, conversation,
  and RightPanel restored.
- Launcher supervision still retains historical `degraded` evidence observed
  at `2026-10-13T17:09:25.041Z`; this delivery does not claim it is clean.

## November Goal Round 32 and Round 33 Installed Addendum

- `5c281a980` deletes the dead Electron `readTurnStartResponse` helper/export,
  its stale main import, and the helper-only test. Typed turn input construction
  and ordering are unchanged.
- Round33 audited Browser panel surface, Browser navigation state, and local
  file preview. All three are caller-complete clean NO-GO results.
- Round32 received fixed-reviewer PASS. Canonical turn-input tests pass 7/7;
  syntax, Electron entry gate, production build, packaging, manifest,
  executable, and deep strict code-sign checks pass.
- Installed release:
  `sha256:f7486c2ccf1261ab68a33327c7f15b74dc4876666561cf3b56599540364cdb92`
- Source commit: `203c6b48283f7988b5a0f4ab1d1575c2d9db6d46`
- Restart: `call_8c29066794bd4b64a9d798c0c423cb38` →
  `committed_active`; activation
  `5712399a-a6ac-42f2-9f4e-cd48f208b928`
- Installed payload/app-server PIDs: 31330 / 31336
- Renderer: new artifact URL, Electron 37.10.3, document complete, zero
  console errors or warnings; Projects, `/self`, active Goal, conversation,
  and RightPanel restored.
- Launcher supervision still retains historical `degraded` evidence observed
  at `2026-10-13T17:09:25.041Z`; this delivery does not claim it is clean.

## November Goal Round 34 and Round 35 Installed Addendum

- `479e9cc93` deletes the zero-caller Electron
  `ensureDefaultWorkspaceSync` helper/export while preserving environment,
  packaged-source, fallback, `/self`, and instruction lifecycle behavior.
- `5b1d04553` removes only the zero-caller CommonJS export of
  `invokeLauncherRequest`; its function body and both internal launcher
  selection/arming callers remain unchanged.
- Round34 terminal replay and Round35 local Markdown image, thread snapshots,
  and Git panel parsing are caller-complete clean NO-GO audits.
- Both Round34 changes received fixed-reviewer PASS. Canonical focused suites,
  syntax, Electron entry gate, app-server debug/release builds, production
  build, packaging, manifest, executable, and deep strict code-sign checks
  pass.
- Installed release:
  `sha256:88b9fe28b37cf95ec67bf62a618e4916eeb33e8464ff0c140a02ebc95ee21f28`
- Source commit: `38e403bd0f224814b622cd04acc41cfc07d415b2`
- Restart: `call_056c542139834d81b28430f979186936` →
  `committed_active`; activation
  `bf7955d5-849c-4d58-b333-76e95375a3e7`
- Installed payload/app-server PIDs: 34277 / 34284
- Manifest: schema 2, exact source commit, `darwin-arm64`,
  `cooperative-observed-v1`, 293 entries, and prohibited
  daemonize/double-fork/setsid/process-group-escape behavior.
- Renderer: new artifact URL, Electron 37.10.3, document complete, zero
  console errors or warnings; Projects, `/self`, active Goal, conversation,
  and RightPanel restored.
- Launcher supervision still retains historical `degraded` evidence observed
  at `2026-10-13T17:09:25.041Z`; this delivery does not claim it is clean.

## November Goal Round 36 and Round 37 Installed Addendum

- `6557c7b62` removes the unused CommonJS export of
  `readLauncherFailureEvidence`; its implementation and three internal callers
  remain.
- `0b8d2340d` removes the unused CommonJS export of
  `recoverPendingRuntimeRestarts`; both internal recovery paths remain.
- `535c382d2` deletes the zero-caller `isActiveLifecycleStatus` helper/export;
  the actual auto-resume target gate and recovery state machine are unchanged.
- `2cd16c293` deletes the zero-caller main-process review-image marker/export;
  the independent guest-preload marker and all security paths remain live.
- Round37 LSP status and file-target audits are caller-complete clean NO-GO
  results.
- All four code changes received fixed-reviewer PASS. Canonical recovery and
  review-image suites, syntax, Electron entry gate, app-server debug/release
  builds, production build, packaging, manifest, executable, and deep strict
  code-sign checks pass.
- Installed release:
  `sha256:18429d174d2ee73e1f7200c149e8210271baa5c07ccca21dd45895717cbb865c`
- Source commit: `4c39cd3e8da038458a1940bb05023bf150c89b23`
- Restart: `call_1fde9998d38e4d668e8491a2dc675af2` →
  `committed_active`; activation
  `531997d6-77c4-4888-92e6-5486c13bb0eb`
- Installed payload/app-server PIDs: 40025 / 40029
- Manifest: schema 2, exact source commit, `darwin-arm64`,
  `cooperative-observed-v1`, 293 entries, and prohibited
  daemonize/double-fork/setsid/process-group-escape behavior.
- Renderer: new artifact URL, Electron 37.10.3, document complete, zero
  console errors or warnings; Projects, `/self`, active Goal, conversation,
  and RightPanel restored.
- Launcher supervision still retains historical `degraded` evidence observed
  at `2026-10-13T17:09:25.041Z`; this delivery does not claim it is clean.

## November Goal Round 38 and Round 39 Installed Addendum

- `b729a06c2` removes the unused CommonJS export of the Computer Use native
  helper executable filename; its definition and internal path construction
  remain.
- `4bfb883ea` removes the unused CommonJS export of the Capsule declared-path
  resolver; symlink containment validation keeps its internal caller.
- `ad5992928` removes the unused CommonJS export of the overlay socket-path
  helper; the server keeps the same private default path.
- `6f13727d5` removes the unused CommonJS export of the Cargo workspace-root
  helper; the Rust adapter injection and workspace/crate fallback remain.
- Round38 remote-debugging proxy and Browser page annotation audits are
  caller-complete clean NO-GO results.
- All four code changes received fixed-reviewer PASS. Canonical
  artifact/worker/lifecycle, Capsule/packager, overlay/MCP, and LSP suites;
  syntax; Electron entry gate; app-server debug/release builds; production
  build; packaging; manifest; executable; and deep strict code-sign checks
  pass.
- Installed release:
  `sha256:d0633bfc18511747e4513b5f480bfa3c30f0d607cc18679173db3a6cfb1b8d2e`
- Source commit: `79df27129a22f3d1ace5169faeb20e7388c8418c`
- Restart: `call_e2da42372c274b60b82df4890e07810c` →
  `committed_active`; activation
  `cb64e835-f6ab-4ed4-92fc-22b9913e3943`
- Installed payload/app-server PIDs: 46463 / 46467
- Manifest: schema 2, exact source commit, `darwin-arm64`,
  `cooperative-observed-v1`, 293 entries, and prohibited
  daemonize/double-fork/setsid/process-group-escape behavior.
- Renderer: new artifact URL, Electron 37.10.3, document complete, zero
  console errors or warnings; Projects, `/self`, active Goal, conversation,
  and RightPanel restored.
- Launcher supervision still retains historical `degraded` evidence observed
  at `2026-10-13T17:09:25.041Z`; this delivery does not claim it is clean.

## November Goal Round 40 and Round 41 Installed Addendum

- `390657705` removes the unused CommonJS export of the packaged Computer Use
  native-resource path; its definition and resolver use remain unchanged.
- `096a02de3` deletes the zero-caller private overlay `errorMessage` helper;
  no export, controller surface, renderer global, or behavior path changed.
- Round40 LSP adapters and local HTML document, plus Round41 LSP client and
  Browser page preload, are caller-complete clean NO-GO audits.
- Both code changes received fixed-reviewer PASS. Canonical Computer Use,
  overlay, native, and MCP suites; syntax; Electron entry gate; release
  app-server build; production build; packaging; manifest; executable; and
  deep strict code-sign checks pass.
- Installed release:
  `sha256:50c2e3ed965b0b2f318904ef6c5207362f5b21dc91d16a36b8bf7a43c34948fb`
- Source commit: `8df5786e100e93d0908095e853f989827aae6206`
- Restart: `call_a4232732a7ce445a9aacf0f1ec053d46` →
  `committed_active`; activation
  `33421633-b3d8-4ad0-b7a5-2b67f8cb3d21`
- Installed payload/app-server PIDs: 49758 / 49763
- Manifest: schema 2, exact source commit, `darwin-arm64`,
  `cooperative-observed-v1`, 293 entries, and prohibited
  daemonize/double-fork/setsid/process-group-escape behavior.
- Renderer: new artifact URL, Electron 37.10.3, document complete, zero
  console errors or warnings; Projects, `/self`, active Goal, conversation,
  and RightPanel restored.
- Launcher supervision still retains historical `degraded` evidence observed
  at `2026-10-13T17:09:25.041Z`; this delivery does not claim it is clean.
## Round42 installed-effective addendum

- `69b5f7011` removed the zero-caller native Swift `currentCursor()` helper; fixed reviewer PASS.
- `electron/lsp/manager.cjs` and `installedArtifactUpdateWorker.cjs` completed caller-complete clean NO-GO audits.
- Focused native, Computer Use, installed artifact, mac packaging, Electron entry, and production build validation passed.
- Canonical source `709a137749d3c41756376ee94422e291712f3453` activated as `sha256:0d534d809f631b8c1db842c9de73175c7d0a302a7f3863f19d0d6ed829919838`.
- Launcher committed activation `e6e37448-40c5-4eee-aa87-8c5ac272ab89`; payload PID 54392 and app-server PID 54401 run from the new artifact.
- Manifest schema 2 has 293 entries, exact source identity, `darwin-arm64`, and `cooperative-observed-v1`; deep strict signature verification passed.
- Installed renderer loaded from the new artifact with Electron 37.10.3, complete DOM, restored Projects, `/self`, active Goal, conversation, and RightPanel, with zero console errors or warnings.
- Historical Launcher supervision remains degraded from `2026-10-13T17:09:25.041Z`; this tranche does not claim it is clean.
## Round51 installed-effective addendum

- `3072ce639` privatized the zero-caller config seed lookup export; `670213fb6` removed the zero-caller payload generation key export. Both fixed reviewers passed.
- `turnStart.cjs` completed a caller-complete clean NO-GO audit.
- Home defaults 60/60, payload launch 6/6, runtime launcher 4/4, syntax, Electron entry, and production build validation passed.
- Canonical source `af0ce02a4cf33f4b0ac733cf1a4db2eecbbe9231` activated as `sha256:14cf5d8511bfa59161d3dd006b3e7f4069e89a3a9c807fcf3a68b2812d3dff5c`.
- Launcher committed activation `4077a689-191d-49cc-937d-f8030ab19bdb`; payload PID 62033 and app-server PID 62042 run from the new artifact.
- Manifest schema 2 has 293 entries, exact source identity, `darwin-arm64`, and `cooperative-observed-v1`; deep strict signature verification passed.
- Installed renderer loaded from the new artifact with Electron 37.10.3, complete DOM, restored `/self`, active Goal and RightPanel, with zero console errors or warnings.
- Historical Launcher supervision remains degraded from `2026-10-13T17:09:25.041Z`; this tranche does not claim it is clean.
## Round52–Round53 installed-effective addendum

- `103ed913d` privatized the zero-caller compact prompt seed lookup export; `651d7e321` privatized the zero-caller self-thread-name export. Both fixed reviewers passed.
- `environment.cjs`, `preloadSubscriptions.cjs`, `selfProject.cjs`, and `mainEntryGuard.cjs` completed caller-complete clean NO-GO audits.
- Focused tests 60/60 and 23/23, CJS syntax, Electron entry, production build, manifest, executable, and deep strict signature validation passed.
- Canonical source `e55e3207ca9b13fc52906d3b237b20568f92e657` activated as `sha256:6927a1388cff7f2ba4f3ec217d88f30cbd42611a8ef8079890c17cc4a06c66e4`.
- Restart `call_cd0ae6d6a611432ca8fe68513aae7f0d` committed activation `dfc55907-8109-405d-a714-8e1987766583`; payload PID 65249 and app-server PID 65288 run from the new artifact.
- Manifest schema 2 has 293 entries, exact source identity, `darwin-arm64`, and `cooperative-observed-v1`; prohibited daemonize, double-fork, setsid, and process-group escape behavior remains declared.
- Installed renderer loaded from the new artifact with Electron 37.10.3, complete DOM, restored Projects, `/self`, active Goal, conversation, and RightPanel, with zero console errors or warnings.
- Historical Launcher supervision remains degraded from `2026-10-13T17:09:25.041Z`; this tranche does not claim it is clean.
## Round55 installed-effective addendum

- `52d489c75` privatized the zero-caller Runtime Capsule manifest filename export; the fixed reviewer passed.
- `terminalReplay.cjs` and `computerUseOverlayBridge.cjs` completed caller-complete clean NO-GO audits.
- Runtime Capsule 2/2, Runtime Launcher 4/4, syntax, Electron entry, production build, manifest, executable, and deep strict signature validation passed.
- Canonical source `1766816d3a0e424d659051ead4df9027a9f9fa95` activated as `sha256:6082180e900c54c5bb0bb6d4e7d2180a270318b4651af48e9fc1bd10d81114f1`.
- Restart `call_5e089258c48a46879a0ef3bad8874830` committed activation `30f348e1-34ed-4c40-9db1-42fd17c6a750`; payload PID 69091 and app-server PID 69096 run from the new artifact.
- Manifest schema 2 has 293 entries, exact source identity, `darwin-arm64`, and `cooperative-observed-v1`; all four prohibited process behaviors remain declared.
- Installed renderer loaded from the new artifact with Electron 37.10.3, complete DOM, restored `/self`, active Goal, sidebars and Tools, with zero console errors or warnings.
- Historical Launcher supervision remains degraded from `2026-10-13T17:09:25.041Z`; this tranche does not claim it is clean.
## Round57 installed-effective addendum

- `a4ba8659b` removed the zero-caller auto-resume completed-final lifecycle helper and export; the fixed reviewer passed.
- `gitPanel.cjs` and `runtimeLaunchState.cjs` completed caller-complete clean NO-GO audits.
- Recovery tests 77/77, syntax, CommonJS export gate, production build, manifest, executable, and deep strict signature validation passed.
- Canonical source `1f024c9bd7453999a09d94aff687c507101e9702` activated as `sha256:973b4753ccc575764f96f6b59c14f1d337d72b28e9a3d7fa1c920d4c0e181d91`.
- Restart `call_88ed96158720468197b66ef88d634231` committed activation `aa88f07f-158d-49bf-8a72-778d885bbe96`; payload PID 71345 and app-server PID 71349 run from the new artifact.
- Manifest schema 2 has 293 entries, exact source identity, `darwin-arm64`, and `cooperative-observed-v1`; all four prohibited process behaviors remain declared.
- Installed renderer loaded from the new artifact with Electron 37.10.3, complete DOM, restored `/self`, active Goal, sidebars and Tools, with zero console errors or warnings.
- Historical Launcher supervision remains degraded from `2026-10-13T17:09:25.041Z`; this tranche does not claim it is clean.
## Round59 installed-effective addendum

- `a7d7dc373` removed the zero-caller installed updater helper payload relative path constant/export; `54f279882` removed the zero-caller derived Computer Use policy export. Both fixed reviewers passed.
- `appServerClient.cjs` completed a caller-complete clean NO-GO audit.
- Updater 40/40, Capsule 2/2, focused Computer Use/MCP/overlay/native suites, CJS syntax, Swift parse, Electron entry, production builds, manifest, executable, and deep strict signature validation passed.
- Canonical source `aedc206478020b8d51d0effac94c9d86cf3098ed` activated as `sha256:a6c649d76b724204c126e4250e94728deb217d9eb7afd369e373cf01302a29a5`.
- Restart `call_f55d8834f4ec4d1cac307efe1a2778b7` committed activation `1bb9671b-8b0c-481f-b7f8-8936248df4eb`; payload PID 75530 and app-server PID 75534 run from the new artifact.
- Manifest schema 2 has 293 entries, exact source identity, `darwin-arm64`, and `cooperative-observed-v1`; all four prohibited process behaviors remain declared.
- Installed renderer loaded from the new artifact with Electron 37.10.3, complete DOM, restored `/self`, active Goal, sidebars and Tools, with zero console errors or warnings.
- Historical Launcher supervision remains degraded from `2026-10-13T17:09:25.041Z`; this tranche does not claim it is clean.

## Round60 installed-effective addendum

- `8d76739f2` privatized the zero-caller Runtime Capsule schema-version export; `eacd5f485` privatized the zero-caller source-workspace instruction filename export. Both fixed reviewers passed.
- `terminalPanel.cjs` completed a caller-complete clean NO-GO audit.
- Runtime Capsule 2/2, Runtime Launcher Cargo 79, workspace/self/LSP focused tests, CJS syntax, Electron entry, production build, manifest, executable, and deep strict signature validation passed.
- Canonical source `4c2ea3433f371b1ed84fb4df8a348ddbfcf622f1` activated as `sha256:f08ba911e1eae3f65780ab7f67d34855375d2ba900339b29d26130dd46a8bb5c`.
- Restart `call_48a16eaf6920454e8947effe57a46b3a` committed activation `2b7f3334-a0b5-48c9-a980-f21344874afb`; payload PID 77619 and app-server PID 77623 run from the new artifact.
- Manifest schema 2 has 293 entries, exact source identity, `darwin-arm64`, and `cooperative-observed-v1`; all four prohibited process behaviors remain declared.
- Installed renderer loaded from the new artifact with Electron 37.10.3, complete DOM, restored Projects, `/self`, active Goal, sidebars and Tools, with zero console errors or warnings.
- Historical Launcher supervision remains degraded from `2026-10-13T17:09:25.041Z`; this tranche does not claim it is clean.

## Round61 installed-effective addendum

- `f0f11249c` privatized the zero-caller legacy prohibited-process-behaviors export; the fixed reviewer passed.
- `requestClientRelaunch` closed as a stale-candidate clean NO-GO because ancestor `6606860c5a` had already removed it.
- Runtime Capsule 2/2, related CJS syntax, Electron entry, production build, manifest, executable, and deep strict signature validation passed.
- Canonical source `ef64471e079fa35f6f58e5f2c4e7e4dbea3a65b0` activated as `sha256:61f59b8e811eb7cdb8954d7dfe5fabcb89e8417d4f4d4b7ca9a13d6262af01ca`.
- Restart `call_8a435647b04046c1b8d923c6776f1a54` committed activation `6fc5ed99-d68a-41d8-83e5-9ed9d2a25c8e`; payload PID 81146 and app-server PID 81150 run from the new artifact.
- Manifest schema 2 has 293 entries, exact source identity, `darwin-arm64`, and `cooperative-observed-v1`; all four prohibited process behaviors remain declared.
- Installed renderer loaded from the new artifact with Electron 37.10.3, complete DOM, restored `/self`, active Goal, sidebars and Tools, with zero console errors or warnings.
- Historical Launcher supervision remains degraded from `2026-10-13T17:09:25.041Z`; this tranche does not claim it is clean.

## Round62 installed-effective addendum

- `150e00876` privatized the zero-caller Runtime Capsule preimage export; `cd1bcd9fc` privatized the zero-caller Morpheus-home instructions-directory export. Both fixed reviewers passed.
- Runtime Capsule 2/2, workspace/self 28/28, related CJS syntax and path assertions, Electron entry, production builds, manifest, executable, and deep strict signature validation passed.
- Canonical source `c5623c94f336444546ac453cae4066baeed0c275` activated as `sha256:5ea1d9ba26ba0ab1eea8f911543d555b64b2ffd2b7a4b29b731eb37647976254`.
- Restart `call_c03bb9c8e18a441894a1488e6b5a5e9d` committed activation `985cac95-ec9b-45d8-a3ae-86fe0f3d7e06`; payload PID 82805 and app-server PID 82809 run from the new artifact.
- Manifest schema 2 has 293 entries, exact source identity, `darwin-arm64`, and `cooperative-observed-v1`; all four prohibited process behaviors remain declared.
- Installed renderer loaded from the new artifact with Electron 37.10.3, complete DOM, restored `/self`, active Goal, sidebars and Tools, with zero console errors or warnings.
- Historical Launcher supervision remains degraded from `2026-10-13T17:09:25.041Z`; this tranche does not claim it is clean.

## Round63 installed-effective addendum

- `b5269397c` privatized the zero-caller Runtime Capsule portable-symlink resolver export; `bb30c9c59` privatized the zero-caller source-instruction-content export. Both fixed reviewers passed.
- Runtime Capsule 2/2, workspace/self 28/28, related CJS syntax and content assertions, Electron entry, production builds, manifest, executable, and deep strict signature validation passed.
- Canonical source `b2994aa22bc6e4e3c99efc8ceaa764a97fa54da5` activated as `sha256:5f309116d369b10fa990acefe00578dd804d6f7e752be69bf2a2155b0c4f0f23`.
- Restart `call_10790f5f9b56487586576da38bd26717` committed activation `7c14068a-331c-42cd-b92e-ded6d17c969d`; payload PID 84615 and app-server PID 84619 run from the new artifact.
- Manifest schema 2 has 293 entries, exact source identity, `darwin-arm64`, and `cooperative-observed-v1`; all four prohibited process behaviors remain declared.
- Installed renderer loaded from the new artifact with Electron 37.10.3, complete DOM, restored `/self`, active Goal, sidebars and Tools, with zero console errors or warnings.
- Historical Launcher supervision remains degraded from `2026-10-13T17:09:25.041Z`; this tranche does not claim it is clean.

## Round64 installed-effective addendum

- `5762ad27d` privatized the zero-caller async workspace-ensure export; the fixed reviewer passed.
- `browserPanelSecurity.cjs` completed a caller-complete clean NO-GO audit.
- Workspace/self 28/28, related CJS syntax and behavior assertions, Electron entry, production build, manifest, executable, and deep strict signature validation passed.
- Canonical source `d132bb9853ea0f61e646abed0d0c00efc7e8a46b` activated as `sha256:ec372f5de89f46ce7e2dceb521b724fdc386c0e28f68776ebfba514bb678bf74`.
- Restart `call_b7db1d6da28c4028a72ea0be017b36fe` committed activation `2167f003-db71-41cd-a50f-e560ef989378`; payload PID 86157 and app-server PID 86173 run from the new artifact.
- Manifest schema 2 has 293 entries, exact source identity, `darwin-arm64`, and `cooperative-observed-v1`; all four prohibited process behaviors remain declared.
- Installed renderer loaded from the new artifact with Electron 37.10.3, complete DOM, restored `/self`, active Goal, sidebars and Tools, with zero console errors or warnings.
- Historical Launcher supervision remains degraded from `2026-10-13T17:09:25.041Z`; this tranche does not claim it is clean.

## Round65 installed-effective addendum

- `3c213b89c` privatized the zero-caller source-workspace predicate export; the fixed reviewer passed.
- `runtimeCapsule.cjs` completed its final caller-complete clean NO-GO audit; remaining exports and private helpers are all live.
- Workspace/self 28/28, related CJS syntax and source-eligibility assertions, Electron entry, production build, manifest, executable, and deep strict signature validation passed.
- Canonical source `e75e836682f18e05850036720482b2944b1b3d8e` activated as `sha256:0e9eaff2de574a9888aff6e08d642d9a1e12bfeb765d30a54886d3f9f7638282`.
- Restart `call_a75be947e3d140268a03aca1a62fdffa` committed activation `c7631db1-c83c-489d-b183-fb75d5031a07`; payload PID 89366 and app-server PID 89372 run from the new artifact.
- Manifest schema 2 has 293 entries, exact source identity, `darwin-arm64`, and `cooperative-observed-v1`; all four prohibited process behaviors remain declared.
- Installed renderer loaded from the new artifact with Electron 37.10.3, complete DOM, restored `/self`, active Goal, sidebars and Tools, with zero console errors or warnings.
- Historical Launcher supervision remains degraded from `2026-10-13T17:09:25.041Z`; this tranche does not claim it is clean.

## Round66 installed-effective addendum

- `9d2aac61c` privatized the zero-caller updater `buildRuntimeSources` export; the fixed reviewer passed.
- `installedArtifactUpdate.cjs` and `workspace.cjs` completed final caller-complete audits; remaining surfaces are live and should not be re-audited absent contract changes.
- Updater/worker/package/native-helper/codesign suites, related CJS syntax, Electron entry, production build, manifest, executable, and deep strict signature validation passed.
- Canonical source `b598d2aff924f264b4d086318b678af91277de30` activated as `sha256:c70b2abb8980f046d3c88b0b53659cc0f988d96d0107444b9d606e4e0cfa6b29`.
- Restart `call_1c833b62cb624bd49c612e3a7ffa0166` committed activation `5bd8c7ad-5912-4749-989b-3701bf71bc96`; payload PID 91326 and app-server PID 91333 run from the new artifact.
- Manifest schema 2 has 293 entries, exact source identity, `darwin-arm64`, and `cooperative-observed-v1`; all four prohibited process behaviors remain declared.
- Installed renderer loaded from the new artifact with Electron 37.10.3, complete DOM, restored `/self`, active Goal, sidebars and Tools, with zero console errors or warnings.
- Historical Launcher supervision remains degraded from `2026-10-13T17:09:25.041Z`; this tranche does not claim it is clean.

## Round67 installed-effective addendum

- `4830ec8c8` privatized the zero-caller Computer Use modifier-normalization export; the fixed reviewer passed.
- `computerUse.cjs` completed its final caller-complete audit; remaining exports, manager methods, callbacks, private helpers, and constants are live.
- Computer Use/MCP/native/service suites, related JS syntax, Swift parse, Electron entry, production build, manifest, executable, and deep strict signature validation passed.
- Canonical source `3096f62e9181e25150b47075eb970545a978cfb4` activated as `sha256:2c8c4f7e4649cf90ad109f417def95c609a444f1016d8601dfe23ca13f74e004`.
- Restart `call_85c3e2a37a9b4ae0bac0b3bf49eb2fc0` committed activation `ffaf1d1f-6f54-4511-9787-a407653c4684`; payload PID 92795 and app-server PID 92799 run from the new artifact.
- Manifest schema 2 has 293 entries, exact source identity, `darwin-arm64`, and `cooperative-observed-v1`; all four prohibited process behaviors remain declared.
- Installed renderer loaded from the new artifact with Electron 37.10.3, complete DOM, restored `/self`, active Goal, sidebars and Tools, with zero console errors or warnings.
- Historical Launcher supervision remains degraded from `2026-10-13T17:09:25.041Z`; this tranche does not claim it is clean.

## Round68 installed-effective addendum

- `c78954043` privatized the zero-external-caller `PendingVoiceStop` type; `b92266304` privatized the zero-external-caller `ThreadTreeExpansionPreference` type. Both fixed reviewers passed, and runtime output/behavior is unchanged.
- Voice 13/13, preferences/AgentTree 21/21, target strict typecheck, production builds, and diff checks passed. Full project typecheck remains blocked by pre-existing unrelated App/annotation/fixture errors.
- Canonical source `3e67264a0e916b79209148065b90eeb20cfa56dc` activated as `sha256:e911e42bfd2ef423d0a0ad58c4bf058ecb7e36bd980edbf386cd9ba6b9c3eed9`.
- Restart `call_fbc98daed82d4212bedf5401ee23856e` committed activation `bd6fadec-5b2d-4e5c-a4b9-78a586c1c78b`; payload PID 96790 and app-server PID 96799 run from the new artifact.
- Manifest schema 2 has 293 entries, exact source identity, `darwin-arm64`, and `cooperative-observed-v1`; all four prohibited process behaviors remain declared. Deep strict code-sign validation passed.
- Installed renderer loaded from the new artifact with Electron 37.10.3, complete DOM, restored `/self`, active Goal, Tools, and both asides, with zero console errors or warnings.
- Historical Launcher supervision remains degraded from `2026-10-13T17:09:25.041Z`; this tranche does not claim it is clean.

## Round69 installed-effective addendum

- `0f9e5327a` privatized the zero-external-caller `OpenAiAuthState` type; `c86e94751` privatized `ContextUsageCategorySummary`; `738335154` privatized `ScheduleOccurrenceOptions`. All fixed reviewers passed, and runtime output/behavior is unchanged.
- Account settings 5/5, context usage 15/15, schedule display 8/8, schedule target strict typecheck, production builds, formatting/diff checks passed. Full project typecheck remains blocked by pre-existing unrelated App/annotation/fixture errors.
- Canonical source `5d36bef330e38dc3e9662b8385328f5d73b8701b` activated as `sha256:c43fab8e41e05f2cba206ea108fb51b57f74d665fd40e2d27bd9e281857a4ac0`.
- Restart `call_55f919d2aac446af8fe8f9155b067d54` committed activation `e53074bb-cb4a-4f3c-ac3f-89609d905f66`; payload PID 99475 and app-server PID 99484 run from the new artifact.
- Manifest schema 2 has 293 entries, exact source identity, `darwin-arm64`, and `cooperative-observed-v1`; all four prohibited process behaviors remain declared. Deep strict code-sign validation passed.
- Installed renderer loaded from the new artifact with Electron 37.10.3, complete DOM, restored `/self`, active Goal, Tools, and both asides, with zero console errors or warnings.
- Historical Launcher supervision remains degraded from `2026-10-13T17:09:25.041Z`; this tranche does not claim it is clean.

## Round70 installed-effective addendum

- `194c6a441` privatized the zero-external-caller `ConfigFieldKind` type; `7368febfb` privatized `WorkflowStageStatus`. Fixed reviewers passed and runtime behavior is unchanged. Panel sizing closed as a caller-complete clean NO-GO.
- Config settings 22/22, workflow progress 8/8, workflow target strict typecheck, formatting, production builds, and diff checks passed. Full project typecheck remains blocked by pre-existing unrelated App/annotation/fixture errors.
- Canonical source `f26dc844e1dd8c84570ad132a503571af7d83b44` activated as `sha256:1318cf9b87d910822b923701364771603fe5b5bfc9b5923c65e1a1561bc57ec4`.
- Restart `call_8c276b9d2e6345e994a0e69bcfb75f3a` committed activation `6e9a675c-c5ca-4cbe-bb4c-c372a6ef5e78`; payload PID 1495 and app-server PID 1499 run from the new artifact.
- Manifest schema 2 has 293 entries, exact source identity, `darwin-arm64`, and `cooperative-observed-v1`; all four prohibited process behaviors remain declared. Deep strict code-sign validation passed.
- Installed renderer loaded from the new artifact with Electron 37.10.3, complete DOM, restored `/self`, active Goal, Tools, and both asides, with zero console errors or warnings.
- Historical Launcher supervision remains degraded from `2026-10-13T17:09:25.041Z`; this tranche does not claim it is clean.

## Round71 installed-effective addendum

- `56e719cc6` privatized the zero-external-caller `TerminalFontFamilyId` type; the fixed reviewer passed and runtime behavior is unchanged. Related-thread context and run-config update closed as caller-complete clean NO-GOs.
- Terminal preferences/TerminalPanel 29/29, formatting, production build, and diff checks passed. Full project typecheck remains blocked by pre-existing unrelated App/annotation/fixture errors.
- Canonical source `4e24601eaa11febb3b0b791459f1c79d1f53b559` activated as `sha256:c7ab8b4c507bb41b2cf883ce0098baac417221756a327ffb2a024cc5e9291989`.
- Restart `call_f4f26f6b847244b383c7fdc79ef9844f` committed activation `ba72705d-1333-41dc-9cb7-70376cbaaa34`; payload PID 4445 and app-server PID 4454 run from the new artifact.
- Manifest schema 2 has 293 entries, exact source identity, `darwin-arm64`, and `cooperative-observed-v1`; all four prohibited process behaviors remain declared. Deep strict code-sign validation passed.
- Installed renderer loaded from the new artifact with Electron 37.10.3, complete DOM, restored `/self`, active Goal, Tools, and both asides, with zero console errors or warnings.
- Historical Launcher supervision remains degraded from `2026-10-13T17:09:25.041Z`; this tranche does not claim it is clean.

## Round72 installed-effective addendum

- `68015995f` privatized the zero-production-caller renderer retry parser and strengthened selected-thread precedence coverage after a reviewer P3; approval requests and file-preview memory closed as caller-complete clean NO-GOs.
- Renderer recovery 4/4, target strict typecheck, production build, and diff checks passed. Full project typecheck remains blocked by pre-existing unrelated App/annotation/fixture errors.
- Canonical source `30ebe4c74144a8b2cbd5ab9dba74fec8ce046508` activated as `sha256:a3049fa564999ab23ca58a836d8778178c2c2561b230f129e0fcac3171fc6dd6`.
- Restart `call_6f8bbb304e774b8f8a54fb74fc5ccf27` committed activation `0c1ef5ac-641c-409d-a4cb-bf536a0a5af1`; payload PID 6804 and app-server PID 6816 run from the new artifact.
- Manifest schema 2 has 293 entries, exact source identity, `darwin-arm64`, and `cooperative-observed-v1`; all four prohibited process behaviors remain declared. Deep strict code-sign validation passed.
- Installed renderer loaded from the new artifact with Electron 37.10.3, complete DOM, restored `/self`, active Goal, Tools, and both asides, with zero console errors or warnings.
- Historical Launcher supervision remains degraded from `2026-10-13T17:09:25.041Z`; this tranche does not claim it is clean.

## Round73 installed-effective addendum

- `c31ceb1a5` privatized the zero-external-caller command-status normalizer; `fd09b29d6` privatized the workspace tab kind alias; `f87f15e97` privatized the built-in slash command catalog. All fixed reviewers passed and runtime behavior is unchanged.
- Active commands 5/5, workspace tabs 11/11, slash menu 16/16, target strict checks, formatting, production builds, and diff checks passed. Full project typecheck remains blocked by pre-existing unrelated App/annotation/fixture errors.
- Canonical source `173c3db7dc11559900232eb89bac59df45ee7279` activated as `sha256:85075df8653f4d6b03d565fff0e03054c50b0c43f7cc639bf611573aaaccc68b`.
- Restart `call_9c28bfe0afb14635beb9f9295b267401` committed activation `486f9da1-6242-480f-9e59-88c134582bd4`; payload PID 9116 and app-server PID 9122 run from the new artifact.
- Manifest schema 2 has 293 entries, exact source identity, `darwin-arm64`, and `cooperative-observed-v1`; all four prohibited process behaviors remain declared. Deep strict code-sign validation passed.
- Installed renderer loaded from the new artifact with Electron 37.10.3, complete DOM, restored `/self`, active Goal, Tools, and both asides, with zero console errors or warnings.
- Historical Launcher supervision remains degraded from `2026-10-13T17:09:25.041Z`; this tranche does not claim it is clean.

## Round74 installed-effective addendum

- `4f80854bd` privatized the zero-external-caller Android endpoint normalizer; `cfff2804f` privatized the Browser URL result alias; `e42ac6d57` privatized the conversation scroll threshold. All fixed reviewers passed and runtime behavior is unchanged.
- Android payload 6/6, browser URL 5/5, conversation scroll 8/8, target strict checks, formatting, production builds, and diff checks passed. Full project typecheck remains blocked by pre-existing unrelated App/annotation/fixture errors.
- Canonical source `a84cb077a0e757a3329efbac384978209071beac` activated as `sha256:7b8c975c6d3a9f6bba72937d4cc0a0b705bb40f41a800931beb8a26f51ef9a43`.
- Restart `call_91bb8490c80649bdbd8bbacc04bb50d2` committed activation `62800ab9-a49b-479a-8cae-7472f73d60dc`; payload PID 12669 and app-server PID 12673 run from the new artifact.
- Manifest schema 2 has 293 entries, exact source identity, `darwin-arm64`, and `cooperative-observed-v1`; all four prohibited process behaviors remain declared. Deep strict code-sign validation passed.
- Installed renderer loaded from the new artifact with Electron 37.10.3, complete DOM, restored `/self`, active Goal, Tools, and both asides, with zero console errors or warnings.
- Historical Launcher supervision remains degraded from `2026-10-13T17:09:25.041Z`; this tranche does not claim it is clean.

## Round75 installed-effective addendum

- `b53b43176` privatized the zero-external-caller `FileTreeLoadTracker` type; `7c530ab37` privatized `RunConfigOverride`; `002080f12` privatized `MAX_PENDING_TERMINAL_REPLAY_BYTES`. All fixed reviewers passed, including incremental re-review after mechanical Prettier wrapping, and runtime behavior is unchanged.
- File-tree/controller 11/11, send payload/wire 35/35, terminal replay 7/7, target strict checks, changed-file formatting, production builds, and diff checks passed. Full project typecheck remains blocked by pre-existing unrelated App/annotation/fixture errors; unchanged direct test/wire files retain pre-existing formatting drift.
- Canonical source `2a94ead61eaf5faa257a4e5447cddd6f58f67e6e` activated as `sha256:ef662036e67eb766c83a7ad0f867274bcb89b9cecccefecab0f1c49d73261765`.
- Restart `call_1bd655ad691c4ee3ae42312005bec2fe` committed activation `7e972b37-70f4-45f6-8a14-31cf13f7ce72`; payload PID 15549 and app-server PID 15559 run from the new artifact.
- Manifest schema 2 has 293 entries, exact source identity, `darwin-arm64`, and `cooperative-observed-v1`; all four prohibited process behaviors remain declared. Incoming and installed deep strict code-sign validation passed.
- Installed renderer loaded from the new artifact with Electron 37.10.3, complete DOM, restored `/self`, active Goal, Tools, and both asides, with zero console errors or warnings.
- Historical Launcher supervision remains degraded from `2026-10-13T17:09:25.041Z`; this tranche does not claim it is clean.

## Round76 clean-audit addendum

- Terminal command focus, thread-analysis command focus, and thread selection policy completed caller-complete audits as clean NO-GOs. Their production/type callers, direct contract tests, ownership, and state invariants leave no evidence-backed single export narrowing or dead-path deletion.
- A repeated client lifecycle status screen found no source or caller change since its prior closure and was stopped without code changes; it is not added as a new retained decision.
- All four audits ended with clean worktrees and no commits. No product diff, review/build requirement, Runtime Capsule delivery, or installed-state change resulted.

## Rounds77-78 installed-effective addendum

- Round77 `388daff4f` deleted the zero-caller `appAnnotationTargetFromPoint`; `8c2d6b3e6` privatized the module-owned composer consumption result types. Synchronous conversation search closed as a caller-complete clean NO-GO because it is the async parity oracle and a direct search/compaction contract.
- Round78 `9a90b3105` privatized `AnnotationRect` and `AnnotationEditorPlacement`; `b34b53cbd` privatized `ToolInspectorViewModel`; `7fa5add06` privatized `RunConfigDisplaySummary`. Fixed reviewers passed, including incremental review after mechanical annotation-geometry formatting.
- Canonical Round77 tests 40/40, Round78 tests 114/114, annotation browser regression 1/1, target strict checks, production builds, formatting/diff checks, manifest, executable, and deep strict signature validation passed. Full project typecheck remains blocked by pre-existing unrelated App/annotation/fixture errors; the unchanged tool-inspector file retains pre-existing formatting drift outside its modifier change.
- Canonical source `00bfe431759ae4cf06145add7331661a4fc95e4d` activated as `sha256:74b36e3581260788c3c09775c0b41a7da7d29d9f41e43540a6f10317f94d4dbb`.
- Restart `call_47fac5894245457eabaabafbf0b9d073` committed activation `e6c03760-2e4c-4028-9e02-894853ec1b9c`; payload PID 26017 and app-server PID 26031 run from the new artifact.
- Manifest schema 2 has 293 entries, exact source identity, `darwin-arm64`, and `cooperative-observed-v1`; all four prohibited process behaviors remain declared.
- Installed renderer loaded from the new artifact with Electron 37.10.3, complete DOM, restored `/self`, active Goal, Tools, and both asides, with zero console errors or warnings.
- Historical Launcher supervision remains degraded from `2026-10-13T17:09:25.041Z`; this delivery does not claim it is clean.

## Rounds79-80 installed-effective addendum

- Round79 `2c9302b70` privatized `GitPanelViewModel`; `9009fe910` privatized the two conversation-scroll planner result types; `63b0ad5cf` privatized `WorkflowPanelViewModel`. Fixed reviewers passed, including incremental review after mechanical Git guard formatting.
- Round80 `dd6d78114` privatized the context-usage tool-breakdown and trend detail types; `d056cc311` privatized thread-analysis monitor/schedule detail types; `cf4257e03` privatized the context-inspector UI-action type. Outer public structural contracts and runtime behavior remain unchanged.
- Canonical Round79 tests 224/224, Round80 tests 184/184, context-inspector browser regression 1/1, target checks, production builds, formatting/diff checks, manifest, executable, and deep strict signature validation passed. Full project typecheck remains blocked by pre-existing unrelated App/annotation/fixture errors.
- Canonical source `fb066001225c1956b01e06d89122156ec26338bf` activated as `sha256:7b720b187898373efc5b045e91e45f7fa37f7d0af78b01f33323c51fa34defdb`.
- Restart `call_894a82b469d4412ba921cde254ee215d` committed activation `cd034533-0cb7-4d71-8ebe-0bd5ce20a61f`; payload PID 32136 and app-server PID 32140 run from the new artifact.
- Manifest schema 2 has 293 entries, exact source identity, `darwin-arm64`, and `cooperative-observed-v1`; all four prohibited process behaviors remain declared.
- Installed renderer loaded from the new artifact with Electron 37.10.3, complete DOM, restored `/self`, active Goal, Tools, and both asides, with zero console errors or warnings.
- Historical Launcher supervision remains degraded from `2026-10-13T17:09:25.041Z`; this delivery does not claim it is clean.

## Round81 installed-effective addendum

- `7bed0cdc3` privatized `BoundedText`; `56f2517cd` privatized the skill/workflow slash suggestion detail types; `369fc40a1` privatized four Browser/App annotation source/key/event detail types. All fixed reviewers passed, including re-review after mechanical Prettier wrapping in conversation formatting.
- Canonical combined focused tests 217/217, App annotation browser regression 1/1, target strict checks, production build, formatting/diff checks, manifest, executable, and deep strict signature validation passed. Full project typecheck remains blocked by pre-existing unrelated App/annotation/fixture errors.
- Canonical source `5ad9d42e0eddc3a9d7f8ef849a937728426e41ae` activated as `sha256:f209db43b28c0fb52dd815ea834140b284972ddbcfb53f596fa370d81f394c66`.
- Restart `call_087db80767234aa7be8168c87680c5cf` committed activation `613270d4-8ce4-4681-bc76-f6bf2962723a`; payload PID 37738 and app-server PID 37860 run from the new artifact.
- Manifest schema 2 has 293 entries, exact source identity, `darwin-arm64`, and `cooperative-observed-v1`; all four prohibited process behaviors remain declared. Installed deep strict code-sign validation passed.
- Installed renderer loaded from the new artifact with Electron 37.10.3, complete DOM, restored `/self`, active Goal, Tools, and both asides, with zero console errors or warnings.
- Historical Launcher supervision remains degraded from `2026-10-13T17:09:25.041Z`; this delivery does not claim it is clean.

## Round82 installed-effective addendum

- `b26efbea2` privatized `ThreadMessageSubmissionAttempt`; `c8cce8d41` privatized `FilePreviewBrowserResult`; `50606ac8d` privatized `VoiceRealtimeNotification`. All fixed reviewers passed and outer inferred structural contracts plus runtime behavior remain unchanged.
- Canonical combined focused tests 193/193, production build, applicable changed-file formatting, base/current formatting-equivalence for the pre-existing voice-controller drift, diff checks, manifest, executable, and deep strict signature validation passed. Full project typecheck remains blocked by pre-existing unrelated App/annotation/fixture errors.
- Canonical source `7128d866f04422b61622a9f1c55377a16c6b9f1e` activated as `sha256:082b88525ecb665ab697e73e604488da348fa8f6fe18597a9e044469bc0818b8`.
- Restart `call_ea36ec8123cc49baa7599abb7f586c99` committed activation `e5fa2d69-b525-47c4-b4be-5ecd218325b1`; payload PID 42913 and app-server PID 42949 run from the new artifact.
- Manifest schema 2 has 293 entries, exact source identity, `darwin-arm64`, and `cooperative-observed-v1`; all four prohibited process behaviors remain declared. Installed deep strict code-sign validation passed.
- Installed renderer loaded from the new artifact with Electron 37.10.3, complete DOM, restored `/self`, active Goal, Tools, and both asides, with zero console errors or warnings.
- Historical Launcher supervision remains degraded from `2026-10-13T17:09:25.041Z`; this delivery does not claim it is clean.

## Round83 installed-effective addendum

- `4af5b8a04` privatized `SelfCommandDesktopApi`; `18297cb9e` privatized the App error diagnostic context and record aliases. Fixed reviewers passed and preload/IPC, error-reporting, outer inferred structural contracts, and runtime behavior remain unchanged.
- The `requestClientRelaunch` candidate closed as a clean stale NO-GO: ancestor `6606860c5a` had already deleted it, current/base product searches have zero matches, and live relaunch/recovery wiring remains intact.
- Canonical combined tests 39/39, production build, applicable changed-file formatting, base/current formatting-equivalence for the pre-existing error-boundary drift, diff checks, manifest, executable, and deep strict signature validation passed. Full project typecheck remains blocked by pre-existing unrelated App/annotation/fixture errors.
- Canonical source `d92c1269d75c2e8bcff9428d0b89b98d19ff330b` activated as `sha256:93ec98a90e643a2850df7e5a9081614ae70042c4708ed1cc1b0dc091428c17b5`.
- Restart `call_b166596405544359b5a95ced64cc7897` committed activation `b8cabe69-e7c8-4d16-943a-69300a8b10e3`; payload PID 46694 and app-server PID 46700 run from the new artifact.
- Manifest schema 2 has 293 entries, exact source identity, `darwin-arm64`, and `cooperative-observed-v1`; all four prohibited process behaviors remain declared. Installed deep strict code-sign validation passed.
- Installed renderer loaded from the new artifact with Electron 37.10.3, complete DOM, restored `/self`, active Goal, Tools, and both asides, with zero console errors or warnings.
- Historical Launcher supervision remains degraded from `2026-10-13T17:09:25.041Z`; this delivery does not claim it is clean.

## Round84 installed-effective addendum

- `bcb164cfa` privatized `ThreadGoalActionKind`; `5cd3267a2` privatized `ConversationBuildState`; `bf44924bb` privatized `SidebarNavigationIndex`. All fixed reviewers passed, and controller, conversation projection, navigation, inferred structural, and runtime contracts remain unchanged.
- Canonical combined focused tests 665/665, production build (435 modules; only the existing >500 kB chunk warning), diff checks, manifest, executable, and incoming/installed deep strict signature validation passed. Full project typecheck remains blocked by pre-existing unrelated App/annotation/fixture errors.
- Canonical source `72179b8fdc7b6dc30f4400cc0aaa88fdaa71fb00` activated as `sha256:ff05ec1c62a22a11dd8ee33f4797377294d55192b432ad5ad8ae409dce188c81`.
- Restart `call_39f5f203b6b6401684cbc6b97f37a1a5` committed activation `65108a52-2079-4743-9a3d-ece3bd8751ea`; payload PID 49302 and app-server PID 49308 run from the new artifact.
- Manifest schema 2 has 293 entries, exact source identity, `darwin-arm64`, and `cooperative-observed-v1`; all four prohibited process behaviors remain declared.
- Installed renderer loaded from the new artifact with Electron 37.10.3, complete DOM, restored `/self`, active Goal, Tools, and both asides, with zero console errors or warnings.
- Historical Launcher supervision remains degraded from `2026-10-13T17:09:25.041Z`; this delivery does not claim it is clean.

## Round85 installed-effective addendum

- `8392f0afe` privatized `RuntimeRestartProgressStatus`; `de7a48f25` privatized `WorkflowStatusTone`; `d7b1b128f` privatized `ConversationVirtualLayout`. All fixed reviewers passed, and outer structural contracts, restart/workflow projections, virtualization algorithms, performance, UI, and runtime behavior remain unchanged.
- Canonical combined focused tests 346/346, production build (435 modules; only the existing >500 kB chunk warning), diff checks, manifest, executable, and incoming/installed deep strict signature validation passed. Full project typecheck remains blocked by pre-existing unrelated App/annotation/fixture errors.
- Canonical source `9f565b954be3347b0187fffce44552c93d774a79` activated as `sha256:51c123aca7eb9ae30941801109287a9ac73a29fa592c3b2dd12ddc78dc4633ba`.
- Restart `call_3ca218dd500546d38c068bc5b89f81e6` committed activation `860be544-1a68-444a-ad46-5108d599e5c6`; payload PID 54232 and app-server PID 54236 run from the new artifact.
- Manifest schema 2 has 293 entries, exact source identity, `darwin-arm64`, and `cooperative-observed-v1`; all four prohibited process behaviors remain declared.
- Installed renderer loaded from the new artifact with Electron 37.10.3, complete DOM, restored `/self`, active Goal, Tools, and both asides, with zero console errors or warnings.
- Historical Launcher supervision remains degraded from `2026-10-13T17:09:25.041Z`; this delivery does not claim it is clean.

## Round86 installed-effective addendum

- `7f452cf3e` privatized `TreeThreadLifecycleStatusClass`; `ed60f1c1a` privatized `ThreadTreeSelectionRevealState`; `e9edab5a6` privatized `ConversationSearchQueryIssue`. All fixed reviewers passed, and outer structural contracts, lifecycle aggregation, reveal ownership, search parity, compaction, performance, UI, and runtime behavior remain unchanged.
- Canonical combined focused tests 620/620, production build (435 modules; only the existing >500 kB chunk warning), diff checks, manifest, executable, and incoming/installed deep strict signature validation passed. Full project typecheck remains blocked by pre-existing unrelated App/annotation/fixture errors.
- Canonical source `f2aa8fd2c96ecf284fdfb804430019160c2df1f8` activated as `sha256:74a9601d0ebf972576c33dc3322ecdc34dfbea9c3f63ad0be4f7a6d659e1c77c`.
- Restart `call_8c4d1c84efc04721ba15457269144db8` committed activation `d1a49470-0c2a-4f40-92a4-ca2006bcda18`; payload PID 56932 and app-server PID 56936 run from the new artifact.
- Manifest schema 2 has 293 entries, exact source identity, `darwin-arm64`, and `cooperative-observed-v1`; all four prohibited process behaviors remain declared.
- Installed renderer loaded from the new artifact with Electron 37.10.3, complete DOM, restored `/self`, active Goal, Tools, and both asides, with zero console errors or warnings.
- Historical Launcher supervision remains degraded from `2026-10-13T17:09:25.041Z`; this delivery does not claim it is clean.

## Round87 installed-effective addendum

- `be6f3ba9f` privatized `ThreadAnalysisOptions`; `c4196c9e8` privatized `ContextInspectorUiState`; `2a9f233f4` privatized `ConversationBottomFollowUpdate`. All fixed reviewers passed, and outer inferred structural contracts, analysis, inspector, scroll, UI, and runtime behavior remain unchanged.
- Canonical combined focused tests 395/395, production build (435 modules; only the existing >500 kB chunk warning), diff checks, manifest, executable, and incoming/installed deep strict signature validation passed. Full project typecheck remains blocked by pre-existing unrelated App/annotation/fixture errors.
- Canonical source `86ee0540c3760151a52d47383315450f3fccedee` activated as `sha256:8a9a10704409f1d8b3dfb898d339581b721d3816edf36bb3dd4316d005d88869`.
- Restart `call_73db4d3d45fe451aa424f2b31096612b` committed activation `13d453a7-f42c-494b-a636-c4e481ed4d19`; payload PID 61548 and app-server PID 61559 run from the new artifact.
- Manifest schema 2 has 293 entries, exact source identity, `darwin-arm64`, and `cooperative-observed-v1`; all four prohibited process behaviors remain declared. Installed deep strict code-sign validation passed.
- Installed renderer loaded from the new artifact with Electron 37.10.3, complete DOM, restored `/self`, active Goal, Tools, and both asides, with zero console errors or warnings.
- Historical Launcher supervision remains degraded from `2026-10-13T17:09:25.041Z`; this delivery does not claim it is clean.

## Round88 installed-effective addendum

- `784597bb1` privatized `AppAnnotationController` while preserving the hook's inferred return shape and all renderer/UI/runtime behavior. The `ActiveVoiceSession` candidate and Electron helper screening closed as caller-complete clean NO-GOs because the remaining surfaces have live module, IPC, test, compatibility, dynamic, package, or security contracts.
- The fixed reviewer passed. Canonical AppAnnotation tests 11/11, browser regression 1/1, production build (435 modules; only the existing >500 kB chunk warning), diff checks, manifest, executable, and incoming/installed deep strict signature validation passed. Full project typecheck remains blocked by pre-existing unrelated App/annotation/fixture errors.
- Canonical source `e73f0a4bcd5d61d6248aa6c4b7b918d2b9f56148` activated as `sha256:5ab175708803037eb729a250771623a5ac745355f5950b1374ca981f357adb87`.
- Restart `call_87428c8471fc468ea80faf30de23dc74` committed activation `ffc86fa4-cd23-4e4b-9e64-7f33a4546269`; payload PID 70200 and app-server PID 70210 run from the new artifact.
- Manifest schema 2 has 293 entries, exact source identity, `darwin-arm64`, and `cooperative-observed-v1`; all four prohibited process behaviors remain declared. Installed deep strict code-sign validation passed.
- Installed renderer loaded from the new artifact with Electron 37.10.3, complete DOM, restored `/self`, active Goal, Tools, and both asides, with zero console errors or warnings.
- Historical Launcher supervision remains degraded from `2026-10-13T17:09:25.041Z`; this delivery does not claim it is clean.

## Round89 installed-effective addendum

- `6dc7e35b1` privatized the OTLP timeout resolver; `3ffaa085c` privatized `UserLinkDisposition`; `08a0ea6df` removed the zero-consumer `waitForFileExists` CommonJS export while retaining its function and internal DMG call. All fixed reviewers passed, and public structural contracts, function bodies, DMG behavior, UI, and runtime behavior remain unchanged.
- Canonical codex-otel tests (2 unit + 5 integration), crate check, Markdown tests 5/5, DMG tooling tests 14/14, browser regression 1/1 without retry, production build (435 modules; only the existing >500 kB chunk warning), diff checks, manifest, executable, and incoming/installed deep strict signature validation passed. The owner browser run had one pre-existing timing flake before a passing retry; canonical validation passed on its first run. Full project typecheck remains blocked by pre-existing unrelated App/annotation/fixture errors.
- Canonical source `6ca340d78956f1499c506592d0effbf32e3a1a39` activated as `sha256:5e005f0ebe122c2729fb89c5b18ea9bc28a4f7f58bb821f7bfb4471f1e3bbd5f`.
- Restart `call_26e692d1308e412bb25849d7f23b5812` committed activation `16f02f9d-2115-4b92-b822-18d401415bb5`; payload PID 78249 and app-server PID 78260 run from the new artifact.
- Manifest schema 2 has 293 entries, exact source identity, `darwin-arm64`, and `cooperative-observed-v1`; all four prohibited process behaviors remain declared. Installed deep strict code-sign validation passed.
- Installed renderer loaded from the new artifact with Electron 37.10.3, complete DOM, restored `/self`, active Goal, Tools, and both asides, with zero console errors or warnings.
- Historical Launcher supervision remains degraded from `2026-10-13T17:09:25.041Z`; this delivery does not claim it is clean.

## Round90 installed-effective addendum

- `085e85c0b` narrowed `Tasks::task_text` from crate visibility to its direct parent module; `786f1ce33` privatized the module-owned `LoadedSkillSummary` alias; `7e72b0a2a` removed the zero-consumer `preparePlatformPackageResources` CommonJS export while retaining the function and internal package call. All fixed reviewers passed, and structural contracts, function bodies, packaging behavior, UI, and runtime behavior remain unchanged.
- Canonical cloud-tasks tests/client check, ContextUsage/RightPanel suites, Node tooling 8/8, syntax check, production build (435 modules; only the existing >500 kB chunk warning), diff checks, manifest, executable, and incoming/installed deep strict signature validation passed. A no-space interruption was environmental and recovered by cleaning 57.4 GiB of idle dev-2 Cargo cache. Full project typecheck remains blocked by pre-existing unrelated App/new-thread/annotation/browser/AgentTree fixture errors; the existing V8/WebRTC duplicate-symbol linker stderr warning remains.
- Canonical source `f8fc0f672e4bb1f5a8a1f56b86ea67287565e777` activated as `sha256:c5a9271ef134f62b4bf166227b999fd9712fe169802370e6acc0a05b54378aae`.
- Restart `call_6d8bca8f80944324a0a4bcaa45a73219` committed activation `7b57ca2e-f30f-4098-912c-8feb619dd94a`; payload PID 34375 and app-server PID 34441 run from the new artifact.
- Manifest schema 2 has 293 entries, exact source identity, `darwin-arm64`, and `cooperative-observed-v1`; all four prohibited process behaviors remain declared. Installed deep strict code-sign validation passed.
- Installed renderer loaded from the new artifact with Electron 37.10.3, complete DOM, restored `/self`, active Goal, Tools, and both asides, with zero console errors or warnings.
- Historical Launcher supervision remains degraded from `2026-10-13T17:09:25.041Z`; this delivery does not claim it is clean.

## Round91 merged code-health addendum

- `6291b32ee` makes the `#[cfg(test)]` file-watcher event-loop helper private to its defining module; its sole caller is a direct child test module. `f6a065c91` privatizes the zero-external-caller `AndroidConnectionPayload` type. Both fixed reviewers passed, and production runtime bytes, payload shape/version, watcher behavior, UI, IPC, schema, and serialization remain unchanged.
- Canonical file-watcher focused test and crate check, Android payload tests 6/6, target formatting, production build (435 modules; only the existing >500 kB chunk warning), and diff checks pass. Full project typecheck remains blocked by pre-existing unrelated App annotation, NewThreadDraft, and fixture errors.
- Electron-independent Node/tooling screening closed as a caller-complete clean NO-GO: every in-scope low-reference export has a production, file-entry, direct-test, dynamic, or retained integration contract.
- No Runtime Capsule delivery is required for this round: the Rust helper is compiled only under `#[cfg(test)]`, and the TypeScript change removes only a type export with zero runtime emit. The installed Round90 release remains the current effective Runtime.

## Round92 merged code-health addendum

- `0f870abdf` narrows `EventProcessorWithHumanOutput::create_with_ansi` from crate visibility to its unique direct-parent caller; `80663e394` privatizes the zero-external-caller `ConversationUserInputContent` type. Fixed reviewers passed, and constructor behavior, conversation payloads, runtime emit, UI, IPC, schema, and serialization remain unchanged.
- `625caeab1` binds the complete `BLANK_THREAD_DRAFT` test fixture to the production `NewThreadDraft` type without casts, `any`, suppression, value changes, or weakened assertions. The prior `Panels.test.tsx` strict-type error is gone and future required/excess-property drift now fails at the fixture definition.
- Canonical exec focused tests 20/20 and crate check, frontend focused tests 156/156, production build (435 modules; only the existing >500 kB chunk warning), and diff checks pass. Full project typecheck still reports the known App/NewThreadDraft, annotation, browser-regression, AgentTree, and other fixture debt, but no longer reports the repaired Panels fixture.
- No Runtime Capsule delivery is required for this round: the production Rust change only narrows an internal compile-time visibility boundary, while the remaining changes are a zero-emit TypeScript type modifier and a test-only type annotation. The installed Round90 release remains the current effective Runtime.

## Round93 merged code-health addendum

- `01a56cc049` privatizes `MitmState::inspect_enabled` to the module containing its sole production caller. Its fixed reviewer passed, and MITM policy, network behavior, I/O, error, concurrency, and telemetry semantics remain unchanged.
- `0608e9e49` completes the AgentTree direct-child fixture with the production-required depth, nickname, and role metadata. `e07c20789` adds explicit runtime null proofs before the three existing AppAnnotation editor-text regex assertions. Neither test change uses casts, `any`, suppression, fallback text, or weakened assertions.
- Canonical MITM tests 3/3, network-proxy check, debug app-server build, AgentTree tests 11/11, and AppAnnotation browser regression 1/1 pass. Full project typecheck no longer reports either target file; remaining failures are the known App/NewThreadDraft and production annotation debts.
- No Runtime Capsule delivery is required for this round: the only production change narrows an internal Rust visibility boundary without changing generated behavior, while both frontend changes are test-only. The installed Round90 release remains the current effective Runtime.

## Round94 installed-effective addendum

- `d04efe339` narrows `DenialLogger::on_child_spawn` to its unique direct-parent caller; `52143305d` replaces the stale inline clear-project replacement draft with the canonical blank chat-draft builder; `d48b77241` expresses the existing App DOM annotation discriminant gate as a private type predicate. All fixed reviewers passed. Sandbox behavior, replacement naming and archive ordering, IPC normalization, annotation selection/session state, UI, and runtime behavior remain unchanged.
- Canonical CLI focused tests/check/build, Panels plus AppAnnotation tests 50/50, AppAnnotation browser regression 1/1, Electron thread-create/config tests 14/14, production frontend build (435 modules; only the existing >500 kB chunk warning), Capsule build, diff checks, manifest, executable, and incoming/installed deep strict signature validation passed. The existing V8/WebRTC duplicate-symbol linker stderr warning remains. Full project typecheck is still not clean, although the target stale NewThreadDraft and AppAnnotation nested-union errors are gone.
- Canonical source `4377a52651c55b23bf8e4709023e67c5484e0e3f` activated as `sha256:87ee71332549f405725e549e412dbc8b22125b7f3b89b6e1d77e059abd618bd5`.
- Restart `call_5785ca8aa7d14e5ba0e78bb403670d1f` committed activation `81c160b8-77e8-4d4b-aed7-706e83a157a9` at `2026-11-01T04:40:02.490Z`; payload PID 85940 and app-server PID 85953 run from the new artifact. External previous remains Round90 `sha256:c5a9271ef134f62b4bf166227b999fd9712fe169802370e6acc0a05b54378aae`.
- Manifest schema 2 has 293 entries, exact source identity, `darwin-arm64`, and `cooperative-observed-v1`; all four prohibited process behaviors remain declared. Installed deep strict code-sign validation passed.
- Installed renderer loaded from the new artifact with Electron 37.10.3, complete DOM, restored `/self`, active Goal, Tools, and both asides, with zero console errors or warnings.
- A pre-build disk shortage was recovered by removing 100.4 GiB of idle dev-1 Cargo cache only. Source and user assets were untouched, and Git synchronization does not require immediate cache hydration.
- Historical Launcher supervision remains degraded from `2026-10-13T17:09:25.041Z`; this delivery does not claim it is clean.

## Round95 installed-effective addendum

- `5d9bd6edb` normalizes omitted BrowserPanel tab identity to `null`, gives Blob an ArrayBuffer-backed exact byte view with copying only for SharedArrayBuffer, and removes a stale annotation event fixture field. `2a3890fd9` separates required and nullable diagnostic truncation while preserving every emitted value. `114aab4e7` gives App annotation reopen a sound outer-union predicate. All fixed reviewers passed; annotation state ordering, persisted diagnostics, Browser selection, image bytes/MIME/lifecycle, IPC, schema, and security behavior remain unchanged.
- Canonical combined focused tests 192/192, AppAnnotation browser regression 1/1, production frontend build (435 modules; only the existing >500 kB chunk warning), Capsule build, diff checks, manifest, executable, and incoming/installed deep strict signature validation passed. Full project typecheck is still not clean, but every Round95 target error is gone; remaining errors are known App callback implicit-any and Conversation/Panels/virtual-list fixture debts.
- Canonical source `9fd38ee1cf195d63b4810053bfaa0234b74e8a27` activated as `sha256:5305c39537ac51d1083c10ebd5d9add6af6894f1db4f8d6308d117d2a2f337ef`.
- Restart `call_c51b1f36932948d9bbd624c13205078f` committed activation `c6c44729-d4c1-460d-a09f-0a493b86573e` at `2026-11-01T04:56:53.718Z`; payload PID 89161 and app-server PID 89165 run from the new artifact. External previous is Round94 `sha256:87ee71332549f405725e549e412dbc8b22125b7f3b89b6e1d77e059abd618bd5`.
- Manifest schema 2 has 293 entries, exact source identity, `darwin-arm64`, and `cooperative-observed-v1`; all four prohibited process behaviors remain declared. Installed deep strict code-sign validation passed.
- Installed renderer loaded from the new artifact with Electron 37.10.3, complete DOM, restored `/self`, active Goal, Tools, and both asides, with zero console errors or warnings.
- Historical Launcher supervision remains degraded from `2026-10-13T17:09:25.041Z`; this delivery does not claim it is clean.

## Round96 installed-effective addendum

- `6e371b6f0` replaces the unsafe lazy RightPanel export cast with a sound literal-key overload and produces byte-identical TypeScript output. `c09ead655` makes the existing optional-open/collapsed truthiness explicit at the required-boolean tool-ID boundary. `88015c60d` gives ConversationVirtualList children the same render-initialized measurement batcher through a proven non-null local owner. All fixed reviewers passed; dynamic import/chunking, component props, tool-row display, batcher identity, RAF/ResizeObserver/cleanup ordering, and virtualization behavior remain unchanged.
- Canonical combined focused tests 238/238, production frontend build (435 modules; only the existing >500 kB chunk warning), Capsule build, diff checks, manifest, executable, and incoming/installed deep strict signature validation passed. Full project typecheck remains non-clean, but App.tsx now has no errors and both Round96 Conversation target errors are gone; remaining failures are known Conversation/Panels fixture and Panels production union debts.
- Canonical source `1638001aee7e9bffab1a28f4aa687549883d2079` activated as `sha256:66994630563bbc3ec87ac1058cbc0515a80d09320a7b6469646ee6ad2c881100`.
- Restart `call_7b6a19189b814f27917fab6aa23c03a1` committed activation `45395011-6829-4beb-a539-a65be9b2b3b8` at `2026-11-01T05:12:02.375Z`; payload PID 94191 and app-server PID 94215 run from the new artifact. External previous is Round95 `sha256:5305c39537ac51d1083c10ebd5d9add6af6894f1db4f8d6308d117d2a2f337ef`.
- Manifest schema 2 has 293 entries, exact source identity, `darwin-arm64`, and `cooperative-observed-v1`; all four prohibited process behaviors remain declared. Installed deep strict code-sign validation passed.
- Installed renderer loaded from the new artifact with Electron 37.10.3, complete DOM, restored `/self`, active Goal, Tools, and both asides, with zero console errors or warnings.
- Historical Launcher supervision remains degraded from `2026-10-13T17:09:25.041Z`; this delivery does not claim it is clean.

## Round97 installed-effective addendum

- `49df2781f` aligns Panels test fixtures with current subagent, annotation, tool-inspector, and project-selection contracts. `252932ab4` constructs required artifact source data and a complete active-command Thread fixture without casts. `6c1f92d45` gives the composer App DOM annotation branch a sound file-private outer-union predicate. All fixed reviewers passed; fixture values and assertions, ordinal sorting, comment fallback, DOM, and remove/reopen behavior remain unchanged.
- Canonical combined focused tests 121/121, AppAnnotation browser regression 1/1, production frontend build (435 modules; only the existing >500 kB chunk warning), Capsule build, diff checks, manifest, executable, and incoming/installed deep strict signature validation passed. Full project typecheck remains non-clean, but all Round97 target diagnostics are gone; remaining diagnostics are confined to known `RightPanel.test.tsx` fixture debt.
- Canonical source `b064b4cb90578929b658127b5e440cf25256b27f` activated as `sha256:92e7f103aacacc4478f5332f38d165aedb7e86acecbe9edc14c529c2d0520468`.
- Restart `call_3d97e5e82249469eb5b5d8ec8e984421` committed activation `1914271e-22c1-4bc1-bf65-172894f306cb` at `2026-11-01T05:27:32.082Z`; payload PID 97034 and app-server PID 97040 run from the new artifact. External previous is Round96 `sha256:66994630563bbc3ec87ac1058cbc0515a80d09320a7b6469646ee6ad2c881100`.
- Manifest schema 2 has 293 entries, exact source identity, `darwin-arm64`, and `cooperative-observed-v1`; all four prohibited process behaviors remain declared. Installed deep strict code-sign validation passed.
- Installed renderer loaded from the new artifact with Electron 37.10.3, complete DOM, restored `/self`, active Goal, Tools, and both asides, with zero console errors or warnings.
- Historical Launcher supervision remains degraded from `2026-10-13T17:09:25.041Z`; this delivery does not claim it is clean.

## Round98 installed-effective addendum

- `8714a3bf0` preserves the optional RightPanel public prop while normalizing omitted context items to `null` at the nullable-only child boundary. `ab7b8fc76` derives TerminalPanel tab state from the authoritative terminal state, adds explicit null guards, and adapts JSX clicks without changing programmatic creation. `655b68548` and `b35a22836` align RightPanel fixtures with current injected-context, lifecycle, file-write, drag/drop, Browser, preview, and Git callback contracts. All fixed reviewers passed; terminal replay/focus/IPC/async ordering, UI branches, fixture values, and all 708 assertions remain unchanged.
- Canonical combined focused tests 153/153, production frontend build (435 modules; only the existing >500 kB chunk warning), Capsule build, diff checks, manifest, executable, and incoming/installed deep strict signature validation passed. Full project typecheck remains non-clean at an authoritative 100 diagnostics across 22 files; all three Round98 target files have zero diagnostics, and the fixture tranche introduced no non-target diagnostic delta.
- Canonical source `b35a228364a6de5979b8c20e88107cd2d4310af2` activated as `sha256:ac5e5fcd3191d3379d82e8cfd3f05badb0c739af74e6e972dfc28c187d3bf728`.
- Restart `call_957bd9c5dd7046b4a30520005dc0fb81` committed activation `2b8ea71c-9887-48e0-8545-f79b0340065d` at `2026-11-01T06:00:57.250Z`; payload PID 4352 and app-server PID 4426 run from the new artifact. External previous is Round97 `sha256:92e7f103aacacc4478f5332f38d165aedb7e86acecbe9edc14c529c2d0520468`.
- Manifest schema 2 has 293 entries, exact source identity, `darwin-arm64`, and `cooperative-observed-v1`; all four prohibited process behaviors remain declared. Installed deep strict code-sign validation passed.
- Installed renderer loaded from the new artifact with Electron 37.10.3, complete DOM, restored `/self`, active Goal, Tools, and both asides, with zero console errors or warnings.
- Historical Launcher supervision remains degraded from `2026-10-13T17:09:25.041Z`; a separate older app-server process also remains outside the current launch. This delivery does not claim supervision or host process state is clean.

## Round99 installed-effective addendum

- `88ece4a01` derives the Browser annotation payload from the authoritative subscribe callback without copying its shape. `0128d8286` snapshots project-resource request identity after proving a non-null cwd while retaining generation, cwd, and selection-key fencing. `4213cb466` adds explicit number proofs for nullable timestamps and durable compaction counts. All fixed reviewers passed; event buffering/delivery, async publication/error ordering, refresh retention, numeric clamping, durable precedence, and visible-turn fallback remain unchanged.
- Canonical combined focused tests 60/60, production frontend build (435 modules; only the existing >500 kB chunk warning), Capsule build, diff checks, manifest release/file verification, executable, and incoming/installed deep strict signature validation passed. Full project typecheck improved from 100 diagnostics across 22 files to 90 diagnostics across 19 files; all three Round99 production target files have zero diagnostics.
- Canonical source `6b86cf2eb209f0c2715a3ae63c955940bb0418bc` activated as `sha256:823bc42d20f06e8967d309f62b0d75fe3f8c49a16bafaee80fc1cec00a1b889f`.
- Restart `call_1034b21920c24669ab62061ed7a4ff08` committed activation `37026a25-35d1-4241-bb13-b4e67d5b8575` at `2026-11-01T06:18:36.687Z`; payload PID 9166 and app-server PID 9170 run from the new artifact. External previous is Round98 `sha256:ac5e5fcd3191d3379d82e8cfd3f05badb0c739af74e6e972dfc28c187d3bf728`.
- Manifest schema 2 has 293 entries, exact source identity, `darwin-arm64`, and `cooperative-observed-v1`; all four prohibited process behaviors remain declared. Installed deep strict code-sign validation passed.
- Installed renderer loaded from the new artifact with Electron 37.10.3, complete DOM, restored `/self`, active Goal, Tools, and both asides, with zero console errors or warnings.
- Historical Launcher supervision remains degraded from `2026-10-13T17:09:25.041Z`; a separate older app-server PID 90266 also remains outside the current launch. This delivery does not claim supervision or host process state is clean.

## Round100 installed-effective addendum

- `40872e375` removes the stale `collabAgentStatusUpdate.status` read while retaining the exact fixed 24-unit context-usage contribution. `4f3f05952` explicitly returns prior restart progress for legal `unobserved` supervision instead of synthesizing observed or degraded evidence. `8e7403c11` binds voice final-transcript timers to the Electron renderer's numeric DOM timer authority; its TypeScript emit is byte-identical. All fixed reviewers passed; usage values, restart proof/phase/UI, voice delay/races/cleanup, APIs, schemas, and wire behavior remain unchanged.
- The single-file send-message candidate closed as a caller-complete NO-GO: `Thread.modelProvider` requires `string`, while production run-config/send behavior and tests require explicit provider-neutral `null`. A sound future repair needs a coherent cross-file decision between nullable authoritative Thread identity and a distinct transient run-config/send snapshot type.
- Canonical combined focused tests 198/198, production frontend build (435 modules; only the existing >500 kB chunk warning), Capsule build, diff checks, manifest release/file verification, executable, and incoming/installed deep strict signature validation passed. Full project typecheck improved from 90 diagnostics across 19 files to 84 diagnostics across 16 files; all three Round100 GO production targets have zero diagnostics.
- Canonical source `8ab44ee307ac750c87e39f2e291849fbdb7893a6` activated as `sha256:c785008d5ba0bc501da59bc88dee17289be31956029975251c884b6595c0b857`.
- Restart `call_06498b8d545a4a4e99ceb5ebd86007b7` committed activation `8c7cc4b1-42db-4438-be9a-15e6bd92a4f1` at `2026-11-01T06:37:04.698Z`; payload PID 14170 and app-server PID 14180 run from the new artifact. External previous is Round99 `sha256:823bc42d20f06e8967d309f62b0d75fe3f8c49a16bafaee80fc1cec00a1b889f`.
- Manifest schema 2 has 293 entries, exact source identity, `darwin-arm64`, and `cooperative-observed-v1`; all four prohibited process behaviors remain declared. Installed deep strict code-sign validation passed.
- Installed renderer loaded from the new artifact with Electron 37.10.3, complete DOM, restored `/self`, active Goal, Tools, and both asides, with zero console errors or warnings.
- Historical Launcher supervision remains degraded from `2026-10-13T17:09:25.041Z`; a separate older app-server PID 90266 also remains outside the current launch. This delivery does not claim supervision or host process state is clean.

## Round101 installed-effective addendum

- `354c96ec7` makes the already non-empty artifact-summary fallback explicit without changing display text or truncation. `41b588196` plus narrowing commit `53b3eefba` preserve the image-generation terminal rollback truth table with explicit nullable guards; PM rejected and removed unrelated whole-file Prettier churn before merge. `b3adb4eae` narrows voice transport cleanup to the real getTracks/stop capability and removes timer/track test type escapes; production voice emit is byte-identical. All fixed reviewers passed.
- Workspace-object drag closed as a caller-complete single-file NO-GO because legacy kind-only browser/terminal payloads drive unbound routing while the authoritative union requires identities. Conversation model-stream recovery category also closed as a single-file NO-GO because runtime honestly emits `toolCategory: "system"` but the ConversationEntry/ToolRow contract does not own that category. Neither debt was hidden with casts, fallback identities, or false category mapping.
- Canonical combined focused tests 554/554, production frontend build (435 modules; only the existing >500 kB chunk warning), Capsule build, diff checks, manifest release/file verification, executable, and incoming/installed deep strict signature validation passed. Full project typecheck improved from 84 diagnostics across 16 files to 77 diagnostics across 14 files; all Round101 GO targets have zero diagnostics.
- Canonical source `c925e100b1c90506acc49f8feae4d24ac4047f49` activated as `sha256:3d79629e196210d2f2d8ae0522e9a5bcb82b6fca8a9c6ef5e9653d708400acbd`.
- Restart `call_24eeaffbed954d7e85c967d853f38964` committed activation `f0860206-4af4-4c60-aca8-e2da9b10722c` at `2026-11-01T06:55:39.765Z`; payload PID 18127 and app-server PID 18132 run from the new artifact. External previous is Round100 `sha256:c785008d5ba0bc501da59bc88dee17289be31956029975251c884b6595c0b857`.
- Manifest schema 2 has 293 entries, exact source identity, `darwin-arm64`, and `cooperative-observed-v1`; all four prohibited process behaviors remain declared. Installed deep strict code-sign validation passed.
- Installed renderer loaded from the new artifact with Electron 37.10.3, complete DOM, restored `/self`, active Goal, Tools, and both asides, with zero console errors or warnings.
- Historical Launcher supervision remains degraded from `2026-10-13T17:09:25.041Z`; a separate older app-server PID 90266 also remains outside the current launch. This delivery does not claim supervision or host process state is clean.

## Round102 merged code-health addendum

- `47d8797b07` aligns conversation annotation, agent-message, lifecycle, injected-context, and active-command fixtures with existing authoritative frontend contracts. `362e126d51` imports the existing `ThreadUpdate` contract, contextually types two Thread fixtures, narrows terminal status literals from the existing helper parameter, and removes one stale command field. `f31d1f6736` removes ten stale command fields and maps the legacy event-subscription idle fixture to the authoritative `waiting/eventSubscription` lifecycle. All three fixed reviewers passed; fixture business values, assertions, state-machine behavior, and production code remain unchanged.
- Canonical combined focused tests pass 584/584. Production frontend build passes with 435 modules and only the existing >500 kB chunk warning. `git diff --check` and scope checks pass. Full project typecheck improves exactly from 77 diagnostics across 14 files to 30 diagnostics across 11 files; all three Round102 target files have zero diagnostics and no new diagnostic file appears.
- The reviewers identified pre-existing drift between generated `app-server-protocol/schema/typescript/ThreadItem.ts`, which still declares `commandActions`, and the current frontend `ThreadItem.commandExecution` contract and consumers. Round102 does not alter either production boundary; a separate schema ownership/generation audit is required before changing that contract.
- No Runtime Capsule or restart is required: the merged product diff changes only three test source files, so production emit is unchanged. The installed Round101 release `sha256:3d79629e196210d2f2d8ae0522e9a5bcb82b6fca8a9c6ef5e9653d708400acbd` remains current.
- Historical Launcher supervision remains degraded from `2026-10-13T17:09:25.041Z`; a separate older app-server PID 90266 also remains outside the current launch. This round does not claim supervision or host process state is clean.

## Round103 merged code-health addendum

- `8ee2993f4` reads Browser tool-details and schema text once, proves both non-null at runtime, and retains all eight regex assertions. `0fd8ca97d` contextually types Browser and App annotation fixture builders with their existing authoritative draft variants. `0e8befaf2` moves four synchronously captured Promise resolvers into mutable cells and proves each required resolver before its unchanged single invocation. All fixed reviewers passed; DOM evidence, fixture values, send ordering, failure semantics, and assertions remain unchanged.
- Canonical Context Inspector browser regression passes 1/1, related focused suites pass 164/164, production frontend build passes with 435 modules and only the existing >500 kB chunk warning, and diff/scope checks pass. Full project typecheck improves exactly from 30 diagnostics across 11 files to 13 diagnostics across 8 files; all three Round103 target files have zero diagnostics.
- No Runtime Capsule or restart is required because the merged product diff changes only three test source files. The installed Round101 release `sha256:3d79629e196210d2f2d8ae0522e9a5bcb82b6fca8a9c6ef5e9653d708400acbd` remains current.
- Historical Launcher supervision remains degraded from `2026-10-13T17:09:25.041Z`; a separate older app-server PID 90266 also remains outside the current launch. This round does not claim supervision or host process state is clean.

## Round104 merged code-health addendum

- `3dca031ce` proves four required file-tree load generations non-null at their sources while preserving generation and refresh ordering. `0f91c7710` exhaustively narrows command, skill, and workflow slash suggestions before reading variant-owned labels. `35b356f2d` reuses the authoritative App DOM draft discriminant guard for App-only selection fields while retaining the Browser branch and exact harness output. All fixed reviewers passed.
- Canonical App annotation browser regression passes 1/1, focused suites pass 34/34, production frontend build passes with 435 modules and only the existing >500 kB chunk warning, and diff/scope checks pass. Full project typecheck improves exactly from 13 diagnostics across 8 files to 6 diagnostics across 5 files; all three Round104 target files have zero diagnostics.
- No Runtime Capsule or restart is required because the merged product diff changes only test and browser-regression fixture sources. The installed Round101 release `sha256:3d79629e196210d2f2d8ae0522e9a5bcb82b6fca8a9c6ef5e9653d708400acbd` remains current.
- Historical Launcher supervision remains degraded from `2026-10-13T17:09:25.041Z`; a separate older app-server PID 90266 also remains outside the current launch. This round does not claim supervision or host process state is clean.

## Round105 merged code-health addendum

- `192deffe4` removes the sole test-only `artifact: null` from an ordinary ConversationEntry fixture, aligning it with the authoritative optional-field omission semantics and existing production entries. `d7a885326` migrates a typed workflow fixture from the removed legacy `"complete"` lifecycle to the authoritative `final/completed` success state. Both fixed reviewers passed; presentation filtering, workflow records, status classification, fixture values, and assertions remain unchanged.
- Canonical focused suites pass 16/16, production frontend build passes with 435 modules and only the existing >500 kB chunk warning, and diff/scope checks pass. Full project typecheck improves exactly from 6 diagnostics across 5 files to 4 diagnostics across 3 files; both Round105 target files have zero diagnostics.
- The four remaining diagnostics are the retained coherent-contract NO-GOs: conversation `"system"` tool category ownership, provider-neutral send snapshot nullability, and the two legacy kind-only workspace drag payload conflicts. They are not hidden with casts, fallback identities, false category mappings, or production type widening.
- No Runtime Capsule or restart is required because the merged product diff changes only two test source files. The installed Round101 release `sha256:3d79629e196210d2f2d8ae0522e9a5bcb82b6fca8a9c6ef5e9653d708400acbd` remains current.
- Historical Launcher supervision remains degraded from `2026-10-13T17:09:25.041Z`; a separate older app-server PID 90266 also remains outside the current launch. This round does not claim supervision or host process state is clean.

## Round106 merged code-health addendum

- `834112fc6` deletes the zero-consumer `pickInitialRootThread`, `buildTodoItems`, and `getTreeRootThreadId` wrappers while retaining their live project-aware selection, current-thread todo, indexed tree-session, and private helper replacements. `d409de3cc` deletes the zero-consumer `formatRawJson`, `previewCompactSummaryText`, and `stringOrNumberId` helpers plus two constants owned only by the dead compact-preview chain. `f08e90116` deletes the zero-consumer `hasActiveMonitors` wrapper while retaining the live monitor-section path. All fixed reviewers passed, and all nine deleted symbols have zero remaining product-source references.
- Canonical focused suites pass 647/647, production frontend build passes with 435 modules and only the existing >500 kB chunk warning, full project typecheck remains at the authoritative 4 diagnostics across 3 retained contract files, and diff checks pass. A SHA-256 inventory of every `dist` file is byte-identical before and after the canonical build.
- No Runtime Capsule or restart is required because the complete production dist is byte-identical; the deleted exports were unreachable and tree-shaken. The installed Round101 release `sha256:3d79629e196210d2f2d8ae0522e9a5bcb82b6fca8a9c6ef5e9653d708400acbd` remains current.
- Historical Launcher supervision remains degraded from `2026-10-13T17:09:25.041Z`; a separate older app-server PID 90266 also remains outside the current launch. This round does not claim supervision or host process state is clean.

## Round107 merged code-health addendum

- `b9b8124f3` makes `browserAnnotationElementSummary` module-private while preserving its sole selection-mapper caller and fallback/truncation behavior. `52d47f316` makes `formatUnknownValue` and `formatDurationNumber` module-private while preserving their sole formatter callers. `c86dbf8a0` makes `isCommandExecutionItem` and `dedupeCommandExecutionItems` module-private while preserving classification, latest-by-id dedupe, and selector behavior. All fixed reviewers passed; each function remains live with exactly one same-module caller and has zero remaining exported bindings.
- Canonical focused suites pass 187/187, full project typecheck remains at 4 diagnostics across 3 retained contract files, production frontend build passes with 435 modules and only the existing >500 kB chunk warning, and diff checks pass. The complete production dist is byte-identical before and after the canonical build.
- No Runtime Capsule or restart is required because the complete production dist is byte-identical. The installed Round101 release `sha256:3d79629e196210d2f2d8ae0522e9a5bcb82b6fca8a9c6ef5e9653d708400acbd` remains current.
- Historical Launcher supervision remains degraded from `2026-10-13T17:09:25.041Z`; a separate older app-server PID 90266 also remains outside the current launch. This round does not claim supervision or host process state is clean.

## Round108 merged code-health addendum

- `38920c92d0` makes `SUPPORTED_CONFIG_FIELDS` and `CONFIG_SECTION_LABELS` module-private while preserving their builder consumers, contents, ordering, identity, and initialization. `f68bd17c3` makes `formatThreadLifetime` module-private while preserving its runtime-summary caller and all fallback/time formatting behavior. `1657233143` makes `CONVERSATION_OVERSCAN_PX` module-private while preserving value `640`, the default parameter, and virtualization behavior. All fixed reviewers passed; caller-complete inventories found no external imports, re-exports, dynamic/property/string consumers, direct test seams, or public package contracts.
- Canonical focused suites pass 65/65. Full project typecheck remains at the authoritative 4 diagnostics across 3 retained contract files. Production frontend build passes with 435 modules and only the existing >500 kB chunk warning. All four bindings remain live with only same-module consumers and have zero remaining exported declarations.
- The complete seven-file production dist SHA-256 inventory is byte-identical to Round107. No Runtime Capsule or restart is required; the installed Round101 release `sha256:3d79629e196210d2f2d8ae0522e9a5bcb82b6fca8a9c6ef5e9653d708400acbd` remains current.
- Historical Launcher supervision remains degraded from `2026-10-13T17:09:25.041Z`; a separate older app-server PID 90266 also remains outside the current launch. This round does not claim supervision or host process state is clean.

## Round109 merged code-health addendum

- `04b5da7866` deletes the zero-consumer `SparkleIcon`, `PaperclipIcon`, `FilterIcon`, and `ClockIcon` SVG components after caller, import, re-export, dynamic lookup, CSS, story, snapshot, package-entry, and history inventories confirmed they were leftovers from removed UI callers. `c9a7d91b0b` makes `terminalReplaySequence` module-private while preserving both same-module callers, safe-integer guards, fallback order, and terminal replay reconciliation behavior. Both fixed reviewers passed.
- `previewBlockText` is an explicit NO-GO: `conversationToolPresentation.ts` has a real named production import and uses it with fixed command-output bounds. Removing the export would require moving, duplicating, or inlining the bounded formatter without reducing coupling, so the necessary internal module API remains unchanged.
- Canonical focused suites pass 143/143. Full project typecheck remains at 4 diagnostics across the 3 retained contract files. Production frontend build passes with 435 modules and only the existing >500 kB chunk warning. The four deleted icon symbols have zero remaining references; `terminalReplaySequence` has only its definition and two same-module callers.
- The complete seven-file production dist SHA-256 inventory is byte-identical to Round108. No Runtime Capsule or restart is required; the installed Round101 release `sha256:3d79629e196210d2f2d8ae0522e9a5bcb82b6fca8a9c6ef5e9653d708400acbd` remains current.
- Historical Launcher supervision remains degraded from `2026-10-13T17:09:25.041Z`; a separate older app-server PID 90266 also remains outside the current launch. This round does not claim supervision or host process state is clean.

## Round110 merged code-health addendum

- `03af622ee7` deletes the zero-consumer hand-written frontend `ResponseItem`, `LoginAccountParams`, and `CancelLoginAccountResponse` aliases. Inventory proved they were not generated-schema inputs, IPC authorities, imports, or declaration-entry contracts; the distinct Rust/generated DTOs and actual Electron IPC declarations remain unchanged. `4481d01211` deletes four zero-consumer `thread-service` test helpers: `thread_auth_runtimes_from_auth`, `thread_service_with_models_provider`, `thread_service_with_models_provider_home_and_state`, and `models_manager_with_provider_auth`. The helpers had no source, test, bench, example, doctest, or documented external caller; the workspace-owned `test-support` surface has no crate publication contract. Both fixed reviewers passed.
- `bounded_json_for_external_display_output` is an explicit NO-GO: sibling `agent/control.rs` has a real production caller, and its `pub(crate)` visibility is the narrowest boundary that keeps private `bounded_json_value` and the 12,000-character output policy encapsulated. Moving, duplicating, or exposing lower-level implementation would increase coupling.
- Canonical frontend focused suites pass 11/11; full frontend typecheck remains at 4 diagnostics across the 3 retained contract files; production frontend build passes with 435 modules and only the existing >500 kB chunk warning. `thread-service --features test-support --lib` check and the required non-release app-server build pass. All seven deleted identifiers have zero remaining definitions or callers.
- The complete seven-file frontend dist SHA-256 inventory is byte-identical to Round109. The Rust deletion is confined to `cfg(test)` / `test-support` code and does not enter the default production app-server build. No Runtime Capsule or restart is required; the installed Round101 release `sha256:3d79629e196210d2f2d8ae0522e9a5bcb82b6fca8a9c6ef5e9653d708400acbd` remains current.
- Historical Launcher supervision remains degraded from `2026-10-13T17:09:25.041Z`; a separate older app-server PID 90266 also remains outside the current launch. This round does not claim supervision or host process state is clean.

## Round111 installed-effective addendum

- `b88aecbc26` makes eight aggregate-only frontend subtypes module-private while preserving their exported aggregate owners and exact shapes. `8364540a4a` makes `isInspectableToolItem` module-private while preserving its two finder calls, type predicate, six variants, search order, and selection behavior. `f5ac43df66` deletes the zero-consumer `ThreadService::with_models_provider_for_tests` constructor and the temporary-home guard, field, import, and constant-`None` initialization owned only by it; the three live test constructor layers remain unchanged. All fixed reviewers passed.
- Canonical frontend focused tests pass 466/466; full frontend typecheck remains at the four known diagnostics across three retained contract files; production frontend build passes with 435 modules and only the existing >500 kB chunk warning. `thread-service --features test-support --lib` check, all 39 manager tests with `RUST_MIN_STACK=8388608`, non-release app-server build, diff checks, Capsule build, and installed deep strict code-sign verification pass. The complete seven-file frontend dist is byte-identical to Round110.
- Canonical source `6458a649274e3424e262d14cc99e3adf79d50df5` activated as `sha256:d88d258340d9bb6511ab8034b508742a5af7d957b1924bfbe36a2104ef0488ea`. A full Capsule was required because the removed private field was compiled into the production `ThreadService` layout even though behavior is unchanged.
- Restart `call_4444b1df5c3245d89c6350b4f7d3681a` committed activation `fd4f1449-9019-4778-83dd-f92f10c8ea5a` at `2026-11-01T09:04:30.000Z`; launch instance `34361-1793523872277` is running with payload PID 76391, process group 76391, and app-server PID 76397 from the new artifact. External previous is Round101 `sha256:3d79629e196210d2f2d8ae0522e9a5bcb82b6fca8a9c6ef5e9653d708400acbd`.
- Manifest schema 2 has 293 entries, exact source identity, `darwin-arm64`, executable payload and app-server entries, and `cooperative-observed-v1` with all four prohibited process behaviors. PID 76391 owns the `127.0.0.1:9222` CDP listener.
- Installed renderer loaded from the new artifact with Electron 37.10.3 and complete DOM. `/self`, the active Goal, project navigation, composer, and both asides restored; console has zero errors and zero warnings.
- Historical Launcher supervision remains degraded from `2026-10-13T17:09:25.041Z`; the separate older app-server PID 90266 remains outside the current launch in artifact `a0622163...`. This delivery does not claim supervision or host process state is clean.

## Round112 merged code-health addendum

- `c7f5cff2ab` makes `ThreadLifecycleWaitReason` and `ThreadLifecycleFinalStatus` module-private while preserving the exported `ThreadLifecycleStatus` union and every field, variant, and optional/null semantic. `ThreadLifecycleActiveFlag` correctly remains exported because `src/lib/thread.ts` directly imports it. `88149923fe` makes `ContextUsageToolBreakdownId` module-private while preserving its private summary/order consumers and all context-usage calculations and output values. Both fixed reviewers passed.
- The remaining `thread-service/src/test_support.rs` surface closed as a caller-complete NO-GO. All eighteen public symbols have real consumers; the module is explicit feature-gated cross-crate test support, is glob re-exported by `app-server-client`, and lacks a non-publication guarantee. No Rust diff, review, validation, or empty commit was produced.
- Canonical combined focused tests pass 648/648. Full frontend typecheck remains exactly at the four known diagnostics across the three retained contract files. Production frontend build passes with 435 modules and only the existing >500 kB chunk warning. Diff and symbol checks pass; all three narrowed types now have only module-private definitions and their proven local consumers.
- Both changes are type-only. Exact TypeScript transpilation is unchanged, and each owner independently verified all seven production dist files are byte-identical to the exact Round111 base. No Runtime Capsule or restart is required; installed Round111 release `sha256:d88d258340d9bb6511ab8034b508742a5af7d957b1924bfbe36a2104ef0488ea` remains current.
- Historical Launcher supervision remains degraded from `2026-10-13T17:09:25.041Z`; the separate older app-server PID 90266 remains outside the current launch. This round does not claim supervision or host process state is clean.

## Round113 merged code-health addendum

- `b00eb82dd8` makes `MonitorKind` module-private while preserving the exported `MonitorSummary.kind` shape as the exact `"command" | "schedule"` union. All other `threadAnalysis.ts` exports remain because they have production, cross-module type, or direct-test consumers. The fixed reviewer passed; the diff is a single type-only visibility keyword with no unrelated churn.
- `ThreadOrigin` and deprecated `SessionSource` closed as explicit NO-GOs because canonical naming history, generated schema alignment, and the compatibility alias establish intentional public contracts. The residual `thread-service/src/thread/manager.rs` surface also closed as a caller-complete NO-GO because every helper and state field participates in production, concurrency, Drop, or test-support semantics. Neither audit produced a diff, review, validation run, or empty commit.
- Canonical focused tests pass 507/507. Full frontend typecheck remains exactly at the four known diagnostics across the three retained contract files. Production frontend build passes with 435 modules and only the existing >500 kB chunk warning. Diff and symbol checks pass.
- The merged change is type-only; exact TypeScript transpilation and all seven production dist files are byte-identical to the exact Round112 base. No Runtime Capsule or restart is required; installed Round111 release `sha256:d88d258340d9bb6511ab8034b508742a5af7d957b1924bfbe36a2104ef0488ea` remains current.
- Historical Launcher supervision remains degraded from `2026-10-13T17:09:25.041Z`; the separate older app-server PID 90266 remains outside the current launch. This round does not claim supervision or host process state is clean.

## Round114 merged code-health addendum

- `46deed7f90` makes `WorkflowSource` and `WorkflowInputSpec` module-private while preserving the exported `WorkflowSummary` aggregate, source values, input shape, and optional/null semantics. `867c18920e` makes `ScheduleOccurrence` module-private while preserving `buildScheduleOccurrences` and its exact `{ startsAt: string }[]` return structure. Both fixed reviewers passed; all remaining exports have production, cross-module, or direct-test consumers.
- `thread-service/src/agent/control.rs` closed as a caller-complete NO-GO. Every helper participates in external dispatch/history, native lifecycle, directory/security resolution, or live test instrumentation. The cross-file compatibility no-op also remains a contract surface. No Rust diff, review, validation run, or empty commit was produced.
- Canonical combined focused tests pass 149/149. Full frontend typecheck remains exactly at the four known diagnostics across the three retained contract files. Production frontend build passes with 435 modules and only the existing >500 kB chunk warning. Diff and target-symbol checks pass.
- Both merged changes are type-only. Exact TypeScript transpilation is unchanged, and each owner independently verified all seven production dist files are byte-identical to the exact Round113 base. No Runtime Capsule or restart is required; installed Round111 release `sha256:d88d258340d9bb6511ab8034b508742a5af7d957b1924bfbe36a2104ef0488ea` remains current.
- Historical Launcher supervision remains degraded from `2026-10-13T17:09:25.041Z`; the separate older app-server PID 90266 remains outside the current launch. This round does not claim supervision or host process state is clean.

## Round115 merged code-health addendum

- `94363974c7` makes `ThreadSkillKind` module-private while preserving exported `ThreadSkill`, private context-usage aggregation, the exact `explicit | implicit | all` values, and indexed-access precision. The fixed reviewer passed; the diff is one type-only visibility keyword with no unrelated churn.
- `thread-service/src/agent/external.rs` closed as a caller-complete NO-GO because registry state, provider transports, wire/parsers, ordering, cancellation, restore facts, and test seams are all live. `browserUrl.ts` also closed NO-GO because its sole export and every private helper participate in production navigation, direct/source tests, or URL security decisions. Neither audit produced a diff, review, validation run, or empty commit.
- Canonical focused tests pass 37/37. Full frontend typecheck remains exactly at the four known diagnostics across the three retained contract files. Production frontend build passes with 435 modules and only the existing >500 kB chunk warning. Diff and target-symbol checks pass.
- The merged change is type-only and exact TypeScript transpilation is unchanged. No Runtime Capsule or restart is required; installed Round111 release `sha256:d88d258340d9bb6511ab8034b508742a5af7d957b1924bfbe36a2104ef0488ea` remains current.
- Historical Launcher supervision remains degraded from `2026-10-13T17:09:25.041Z`; the separate older app-server PID 90266 remains outside the current launch. This round does not claim supervision or host process state is clean.

## Round116 merged code-health addendum

- `5fff70eb60` makes `TokenUsageBreakdown` module-private while preserving exported `ThreadTokenUsage` and `ThreadUsage`, every token field, indexed-access precision, and all optional/null semantics. The fixed reviewer passed; the diff is one type-only visibility keyword with no unrelated churn.
- `thread-service/src/agent/job_tools.rs` closed NO-GO because all seven dynamic trait methods and the sole private capability helper are live in durable job state, worker lifecycle, result attribution, concurrency, cancellation, and status subscription. `clientLifecycleStatus.ts` also closed NO-GO because its only export is the production and direct-tested Runtime Capsule failure projection. Neither audit produced a diff, review, validation run, or empty commit.
- Canonical focused tests pass 488/488. Full frontend typecheck remains exactly at the four known diagnostics across the three retained contract files. Production frontend build passes with 435 modules and only the existing >500 kB chunk warning. Diff and target-symbol checks pass.
- The merged change is type-only and exact TypeScript transpilation is unchanged. No Runtime Capsule or restart is required; installed Round111 release `sha256:d88d258340d9bb6511ab8034b508742a5af7d957b1924bfbe36a2104ef0488ea` remains current.
- Historical Launcher supervision remains degraded from `2026-10-13T17:09:25.041Z`; the separate older app-server PID 90266 remains outside the current launch. This round does not claim supervision or host process state is clean.

## Round117 merged code-health addendum

- `c8d6de74be` makes `ApprovalRequestKind` module-private while preserving the
  exported `ApprovalRequest` aggregate, exact `commandExecution | fileChange |
  permissions` union, indexed-access precision, and all IPC/runtime semantics.
  The fixed reviewer passed twice, including a focused re-review of the
  Prettier-canonical single-line layout.
- `thread-service/src/agent/role.rs` closed NO-GO because its crate-local
  role-application re-export serves next-turn mutation, native spawn, and
  integration callers, and its private test module owns cross-component
  role-to-skill discovery coverage. `runtimeRestartProgress.ts` also closed
  NO-GO because every export/helper is live and the separate runtime,
  lifecycle, bootstrap-proof, and supervision projections preserve distinct
  installation safety semantics. Neither audit produced a diff, review,
  validation run, or empty commit.
- Focused frontend tests pass 84/84. Full frontend typecheck remains exactly at
  the four known diagnostics across the three retained contract files.
  Production frontend build passes with 435 modules and only the existing
  >500 kB chunk warning. Diff and schema/protocol guards pass.
- The merged change is type-only and exact TypeScript transpilation is
  unchanged. No Runtime Capsule or restart is required; installed Round111
  release
  `sha256:d88d258340d9bb6511ab8034b508742a5af7d957b1924bfbe36a2104ef0488ea`
  remains current.
- Historical Launcher supervision remains degraded from
  `2026-10-13T17:09:25.041Z`; the separate older app-server PID 90266 remains
  outside the current launch. This round does not claim supervision or host
  process state is clean.

## Round118 installed-effective addendum

- `daf472ea35` makes `RunReasoningEffortOption`, `RunModelServiceTier`, and
  `ThreadProviderModelSelectionMode` module-private while preserving exported
  run-model/provider aggregates, exact structures, literal unions, and
  optional semantics. `6ed57cdc21` makes the two annotation geometry constants
  module-private while preserving their values and every placement calculation.
  Both fixed reviewers passed.
- `4fabfe3fd6` extracts one private `agent_target_error` helper for the two
  identical agent-target resolver projections. UUID precedence, reference
  fallback, root registration, await ordering, raw `UnsupportedOperation`
  messages, and all other error strings remain unchanged. The fixed reviewer
  passed.
- Frontend focused suites pass 98/98. Full typecheck remains exactly at four
  diagnostics across the three retained contract files. Production build
  passes with 435 modules and only the existing >500 kB chunk warning. Six
  focused resolver tests pass with `RUST_MIN_STACK=16777216`, and the
  non-release app-server build passes. Diff, symbol, package, schema, and
  protocol guards pass. The frontend changes preserve exact runtime emit or
  complete production dist bytes.
- Because the resolver cleanup changes the production Rust binary identity,
  canonical source `a29cc4fc6240cca2ef6bbafcf6c2de61ab2ed1fc` produced a
  complete Runtime Capsule:
  `sha256:c78fa14a1a0917a0cc2197b89c09a5a778c28817e817cdf367ab1d31dedbdc3f`.
  Manifest schema 2 has 293 entries, exact source identity, target
  `darwin-arm64`, executable payload/app-server, and the
  `cooperative-observed-v1` contract with all four prohibited behaviors.
  Installed deep strict code-sign verification passes.
- Restart `call_54271d6a327a4962bdbee1a0d4835311` committed activation
  `74398643-f8c4-4a30-ac2c-a1504bea5c76` at
  `2026-11-01T10:21:57.348Z`. The new release is external current, selected,
  committed, and active; Round111 is external previous. Launch instance
  `34361-1793528519625` runs payload PID 97126, PGID 97126, and app-server PID
  97130 from the new artifact.
- PID 97126 owns the CDP listener. The attached renderer loads from the new
  artifact, reports Electron 37.10.3 and complete DOM, and has zero console
  errors or warnings. `/self`, the active Goal, project navigation, composer,
  and Browser/Terminal surfaces restored.
- Historical Launcher supervision remains degraded from
  `2026-10-13T17:09:25.041Z`; the separate older app-server PID 90266 remains
  outside the current launch. This delivery does not claim supervision or host
  process state is clean.

## Round119 merged code-health addendum

- `67cd0b2a0f` makes `ThreadContextUsageToolBucket`,
  `ThreadPlanStepStatus`, `SidebarStatusClass`, `SidebarChatGroup`, and
  `ConfigLayerSource` module-private while preserving all exported context
  usage, plan, sidebar, and config aggregates, exact literals, optional/null
  semantics, and indexed-access precision. The fixed reviewer passed twice,
  including the canonical single-line plan-status layout.
- `818f34f863` makes `ANDROID_CONNECTION_PAYLOAD_VERSION` module-private while
  preserving the exported payload type constant and all public build/parse/
  validation functions. The Android wire remains exactly
  `{ type: "morpheus.androidConnection", version: 1, ... }`; JSON, URI,
  endpoint, token, and error semantics are unchanged. The fixed reviewer
  passed.
- The collab error projector audit closed NO-GO. Spawn and existing-agent
  projectors differ in special variants, ID sources, UnsupportedOperation
  handling, and fallback prefixes. Sharing them would require an extra mode,
  enum, or closure without reducing decision complexity. No Rust diff, review,
  validation run, or empty commit was produced.
- Frontend focused suites pass 561/561. Full typecheck remains exactly at four
  diagnostics across the three retained contract files. Production build
  passes with 435 modules and only the existing >500 kB chunk warning. Diff,
  symbol, package, schema, and protocol guards pass.
- Both merged changes are source-visibility-only. Exact TypeScript runtime
  emit is unchanged for the subtype group, and the Android change preserves
  every production dist file byte-for-byte. No Runtime Capsule or restart is
  required; installed Round118 release
  `sha256:c78fa14a1a0917a0cc2197b89c09a5a778c28817e817cdf367ab1d31dedbdc3f`
  remains current.
- Historical Launcher supervision remains degraded from
  `2026-10-13T17:09:25.041Z`; the separate older app-server PID 90266 remains
  outside the current launch. This round does not claim supervision or host
  process state is clean.

## Round120 installed-effective addendum

- `9e658705d` makes `ThreadGoalUpdateAction` and `ThreadGoalUpdateSource`
  module-private while preserving the exported `ThreadItem` aggregate and all
  goal-update fields and literals. `af3e6f820` narrows `agent_resolver`,
  `job_tools`, and `spawn_support` from crate-visible child modules to private
  child modules while preserving access from their parent and descendants and
  unconditional compilation of the job caller implementation. `646a4e222`
  makes `EMPTY_COMPOSER_DRAFT` module-private while preserving the singleton
  object, nested array identity, and both null/missing fallback paths. All
  fixed reviewers passed.
- Goal-update focused tests pass 540/540; composer/send focused tests pass
  43/43. Full frontend typecheck remains exactly at four diagnostics across
  the three retained contract files, and production frontend builds pass with
  435 modules and only the existing >500 kB chunk warning. The respective
  runtime emit and complete production dist are unchanged. `cargo check -p
  thread-service`, the focused spawn-support test with
  `RUST_MIN_STACK=16777216`, and the non-release app-server build pass.
- Canonical source `646a4e2228e3475238151c3c275401c6033e0707` produced complete
  Runtime Capsule
  `sha256:00d3b0901d3d7e5dbfee834c00607645533862ef87fea38e2d3b7b0cc55207f7`.
  Manifest schema 2 has 293 entries, exact source identity, target
  `darwin-arm64`, executable payload/app-server entries, and the
  `cooperative-observed-v1` contract with all four prohibited behaviors.
  Installed deep strict code-sign verification passes. The release app-server
  hash is unchanged from Round118:
  `92f4759b95f018b4989e3dcff242fc72e2edd29941566f30088927aa288da519`.
- Restart `call_ab1c9f4faa6249c9bd42d4464f642217` committed activation
  `1997c62f-3981-4c7e-b227-85ed9b4ad34c` at
  `2026-11-01T10:49:45.741Z`. The new release is external current, selected,
  committed, and active; Round118 is external previous. Launch instance
  `34361-1793530187968` runs payload PID 4284, PGID 4284, and app-server PID
  4289 from the new artifact.
- PID 4284 owns the CDP listener. The attached renderer loads from the new
  artifact, reports Electron 37.10.3 and complete DOM, and has zero console
  errors or warnings. `/self`, the active Goal, project navigation, composer,
  and Browser/Terminal surfaces restored.
- Historical Launcher supervision remains degraded from
  `2026-10-13T17:09:25.041Z`; the separate older app-server PID 90266 remains
  outside the current launch. This delivery does not claim supervision or host
  process state is clean.

## Round121 installed-effective addendum

- `daeabb30f9` makes `ContextSectionPresentation`, `InitContextSnapshot`,
  `InitContextThreadPreference`, and `InitContextPreferencesByThread`
  module-private while preserving exported function structural inference,
  `ReturnType`/indexed access, preference JSON and validation, snapshot
  ordering, modes, byte counts, and optional/null semantics. `ade50f5d4c`
  makes `mcp_session_impl` a private child module while preserving its
  unconditional inclusion and inherent `Session` method registration. Both
  fixed reviewers passed.
- Three workflow-progress view types closed as NO-GO because `RightPanel.tsx`
  imports them by name for component props and indexed-access status typing.
  Three approval implementation modules also closed as NO-GO because parent
  and crate-sibling approval, guardian, state, capability, and test consumers
  explicitly name them.
- Context-inspector focused tests pass 135/135 and the browser regression
  passes 1/1. Full frontend typecheck remains at four diagnostics across the
  three retained contract files; production frontend build passes with 435
  modules and only the existing >500 kB chunk warning; exact runtime emit is
  unchanged. `cargo check -p thread-service`, two focused MCP tests, and the
  non-release app-server build pass.
- Canonical source `b1ebdd875d690ca1e899477a9fe22af646741ec9` produced complete
  Runtime Capsule
  `sha256:58f2bd2b3b79fa318b3c81eaf9f86e28c56e284632506ffd04977e804a9ee76e`.
  Manifest schema 2 has 293 entries, exact source identity, target
  `darwin-arm64`, executable payload/app-server entries, and the
  `cooperative-observed-v1` contract with all four prohibited behaviors.
  Installed deep strict code-sign verification passes. The release app-server
  hash remains
  `92f4759b95f018b4989e3dcff242fc72e2edd29941566f30088927aa288da519`.
- Restart `call_d7f9cb519cbb4393986b6fdec1ae6fe8` committed activation
  `ba13afb0-a82b-4780-8ed4-34748482386c` at
  `2026-11-01T11:07:51.826Z`. The new release is external current, selected,
  committed, and active; Round120 is external previous. Launch instance
  `34361-1793531274085` runs payload PID 8654, PGID 8654, and app-server PID
  8662 from the new artifact.
- PID 8654 owns the CDP listener. The attached renderer loads from the new
  artifact, reports Electron 37.10.3 and complete DOM, and has zero console
  errors or warnings. `/self`, the active Goal, project navigation, composer,
  Init Context, and Browser/Terminal surfaces restored.
- Historical Launcher supervision remains degraded from
  `2026-10-13T17:09:25.041Z`; the separate older app-server PID 90266 remains
  outside the current launch. This delivery does not claim supervision or host
  process state is clean.

## Round122 installed-effective addendum

- `e763a4cdab` makes `TerminalDisplayPreferences` module-private while
  preserving function/React inference, `ReturnType`/`Parameters` precision,
  font stacks, defaults, bounds, storage, normalization, reset, update, and
  store behavior. `1590660a42` makes `code_mode_turn_bridge`,
  `mention_syntax`, and `prompt_debug` private crate-root child modules while
  preserving crate-descendant access, `#[doc(hidden)]`, and the public mention
  sigil and prompt-input re-exports. Both fixed reviewers passed.
- `DEFAULT_TERMINAL_DISPLAY_PREFERENCES` closed NO-GO because its direct
  focused-test runtime imports lock fallback, font, numeric, update, store, and
  reset behavior. `ThreadTreeExpansionPreferences` and
  `MAX_THREAD_TREE_EXPANSION_PREFERENCES` closed NO-GO because their direct
  focused-test imports lock fixture shape and exact 512-entry bounded pruning.
- Terminal preference/TerminalPanel focused tests pass 29/29. Full frontend
  typecheck remains at four diagnostics across the three retained contract
  files; production frontend build passes with 435 modules and only the
  existing >500 kB chunk warning; exact runtime emit is unchanged. `cargo
  check -p thread-service`, two focused code-mode tests, one prompt-manager
  test, and the non-release app-server build pass. Rustfmt recursively reports
  existing module-tree/import-order drift, while the three changed declaration
  lines have no formatting delta; no broad format churn was introduced.
- Canonical source `f3486c0ad6c9fa3db3367c4f27e90f68a31778da` produced complete
  Runtime Capsule
  `sha256:707ba8779905671b02ee21ab9e63a4aa23815cea972806c155e1050c98ee40ad`.
  Manifest schema 2 has 293 entries, exact source identity, target
  `darwin-arm64`, executable payload/app-server entries, and the
  `cooperative-observed-v1` contract with all four prohibited behaviors.
  Installed deep strict code-sign verification passes. The release app-server
  hash remains
  `92f4759b95f018b4989e3dcff242fc72e2edd29941566f30088927aa288da519`.
- Restart `call_98f8cd49128b4b66a791fc49830e482d` committed activation
  `81064b81-99b0-4097-b0cc-d3285e0f82f8` at
  `2026-11-01T11:25:02.078Z`. The new release is external current, selected,
  committed, and active; Round121 is external previous. Launch instance
  `34361-1793532304307` runs payload PID 11870, PGID 11870, and app-server PID
  11883 from the new artifact.
- PID 11870 owns the CDP listener. The attached renderer loads from the new
  artifact, reports Electron 37.10.3 and complete DOM, and has zero console
  errors or warnings. `/self`, the active Goal, project navigation, composer,
  Init Context, and Browser/Terminal surfaces restored.
- Historical Launcher supervision remains degraded from
  `2026-10-13T17:09:25.041Z`; the separate older app-server PID 90266 remains
  outside the current launch. This delivery does not claim supervision or host
  process state is clean.

## Round123 installed-effective addendum

- `26600a7aa7` makes `ConfigFieldDefinition` module-private while preserving
  the exported `ConfigFieldState` intersection, builders, field catalog,
  literal and optional precision, ordering, filtering, Settings UI, and config
  wire. `6d73383612` makes `ConversationScrollMetrics` module-private while
  preserving the 24-pixel threshold, metrics shape, auto-follow/unread
  transitions, exported function inference, and controller/UI behavior.
- `71f7df17d3` makes `utils`, inline `mentions`, and
  `runtime_shell_snapshot` private crate-root children while preserving
  crate-descendant access, the public `path_utils` re-export, internal mention
  re-exports and collection, and ShellSnapshot model/session/state/manager/
  agent-control semantics. All three fixed reviewers passed.
- Config settings/SettingsPanel focused tests pass 28/28; conversation
  scroll/controller focused tests pass. Full frontend typecheck remains at
  four diagnostics across the three retained contract files; production
  frontend builds pass with 435 modules and only the existing >500 kB chunk
  warning; both exact runtime emits are unchanged. Six path-utils tests, two
  mention/skill-count tests, one shell-snapshot test, the thread-service Cargo
  check, and the non-release app-server build pass. Full lib.rs
  rustfmt still reports existing recursive module-tree/import-order drift,
  while the three target declarations pass isolated formatting and no broad
  format churn was introduced.
- Canonical source `a800e6a9c1c0c6f7f93fa86befbc2522ad1af245` produced complete
  Runtime Capsule
  `sha256:3b29b0389ea7f7bc5c3f1f794c9efb84a20f9776d1f79bd86b1d152d6ce7f2a8`.
  Manifest schema 2 has 293 entries, exact source identity, target
  `darwin-arm64`, executable payload/app-server entries, and the
  `cooperative-observed-v1` contract with all four prohibited behaviors.
  Installed deep strict code-sign verification passes. The release app-server
  hash remains
  `92f4759b95f018b4989e3dcff242fc72e2edd29941566f30088927aa288da519`.
- Restart `call_1d937381317945b9a0adb61966c61d59` committed activation
  `c91d8e74-0b44-41bd-b6ed-d6015e1b9531` at
  `2026-11-01T11:42:10.082Z`. The new release is external current, selected,
  committed, and active; Round122 is external previous. Launch instance
  `34361-1793533332310` runs payload PID 16841, PGID 16841, and app-server PID
  16846 from the new artifact.
- PID 16841 owns the CDP listener. The attached renderer loads from the new
  artifact, reports Electron 37.10.3 and complete DOM, and has zero console
  errors or warnings. `/self`, the active Goal, project navigation, composer,
  Init Context, and Browser/Terminal surfaces restored.
- Historical Launcher supervision remains degraded from
  `2026-10-13T17:09:25.041Z`; the separate older app-server PID 90266 remains
  outside the current launch. This delivery does not claim supervision or host
  process state is clean.

## Round124 installed-effective addendum

- `7cb4aed8c9` makes `ContextUsageCategoryId` module-private while preserving
  the exported analysis shape, category literals/order/labels/colors,
  aggregation, tooltip and RightPanel behavior. `762045818f` makes
  `PendingTerminalReplay` module-private while preserving factory inference,
  object identity, tab switching, the 1 MiB bound, tail truncation, cache
  lifecycle, stale-result protection, and Terminal behavior.
- `db3aeb9c74` makes `web_search`, `agents_md`, and `state_db_bridge` private
  crate-root children while preserving crate-descendant access, the public
  web-search and AGENTS manager/constants re-exports, and the crate-local
  `StateDbHandle` re-export. No module contents, item visibility, cfg, API,
  schema, state, persistence, or runtime behavior changed. All three fixed
  reviewers passed.
- Context usage/RightPanel focused tests pass 140/140; terminal replay/
  TerminalPanel focused tests pass 28/28. Full frontend typecheck remains at
  four diagnostics across the three retained contract files; production
  frontend builds pass with 435 modules and only the existing >500 kB chunk
  warning; both exact runtime emits are unchanged. The thread-service Cargo
  check, focused web-search, AGENTS, instruction shared-budget/order, StateDB
  init and feedback lookup tests, and the non-release app-server build pass.
  Full lib.rs rustfmt still reports existing stable/nightly and recursive
  import-order drift, while the three target declarations pass isolated
  formatting and no broad format churn was introduced.
- Canonical source `9c0548c624521abce0330f0513d9511fe9d83170` produced complete
  Runtime Capsule
  `sha256:cb49542d9a4a1e0b4d1e3dd95a4754cffdbbc29faadfc951d7f728450b146657`.
  Manifest schema 2 has 293 entries, exact build source identity, target
  `darwin-arm64`, executable payload/app-server entries, and the
  `cooperative-observed-v1` contract with all four prohibited behaviors.
  Installed deep strict code-sign verification passes. The release app-server
  hash remains
  `92f4759b95f018b4989e3dcff242fc72e2edd29941566f30088927aa288da519`.
- Restart `call_7a7fd05372e44c3eab89b5c24f570d48` committed activation
  `6e104fd3-e65e-4f55-b705-1730eb0e726c` at
  `2026-11-01T12:02:00.633Z`. The new release is external current, selected,
  committed, and active; Round123 is external previous. Launch instance
  `34361-1793534522865` runs payload PID 21200, PGID 21200, and app-server PID
  21213 from the new artifact.
- PID 21200 owns the CDP listener. The attached renderer loads from the new
  artifact, reports Electron 37.10.3 and complete DOM, and has zero console
  errors or warnings. `/self`, the active Goal, project navigation, composer,
  Init Context, and Browser/Terminal surfaces restored.
- Historical Launcher supervision remains degraded from
  `2026-10-13T17:09:25.041Z`; the separate older app-server PID 90266 remains
  outside the current launch. This delivery does not claim supervision or host
  process state is clean.

## Round125 installed-effective addendum

- `5dde5e9984` deletes the zero-caller `countDirtySettingsFields` export after
  confirming no production, test, source-assertion, dynamic, package,
  declaration, generated, schema, or protocol seam. Its original introduction
  had no later caller and its deletion removes no initialization side effect.
- `493a1756ce` makes the module-only `capitalize` helper private while
  preserving its implementation, status-label caller, sidebar/project/thread
  ordering, and UI. `e07d192765` makes
  `MAX_FOCUSED_ITEM_SCROLL_ATTEMPTS` private while preserving value 3, its
  planner default, bounded retry, measurement completion, priority-scroll
  suppression, and conversation UI. All three fixed reviewers passed before
  validation.
- Settings/config focused tests pass 28/28; thread/sidebar focused tests pass
  359/359; Conversation/scroll/virtualization focused tests pass. Full
  frontend typecheck remains at four diagnostics across the three retained
  contract files; production frontend builds pass with 435 modules and only
  the existing >500 kB chunk warning. Exact-base builds prove the two export
  narrowings produce byte-identical dist. Removing the dead Settings export
  changes the SettingsPanel chunk and its hashed references, so the merged
  tranche was delivered rather than recorded as runtime-zero-diff. Target
  formatting passes where the base is clean; SettingsPanel and thread retain
  exact-base Prettier drift without broad formatting churn.
- Canonical source `608f7c33149945321ea8dd621382844198ca7c36` produced complete
  Runtime Capsule
  `sha256:a1c710e20a4efa974a22c5d3c8bd8d9618c548058a2f7859a5a8963427c81aa7`.
  Manifest schema 2 has 293 entries, exact build source identity, target
  `darwin-arm64`, executable payload/app-server entries, and the
  `cooperative-observed-v1` contract with all four prohibited behaviors.
  Installed deep strict code-sign verification passes. The release app-server
  hash remains
  `92f4759b95f018b4989e3dcff242fc72e2edd29941566f30088927aa288da519`.
- Restart `call_8f2d5daac9de4d7d8d70620182b5fd05` committed activation
  `584fae03-00ba-406b-9c54-6989e8df0190` at
  `2026-11-01T12:20:48.240Z`. The new release is external current, selected,
  committed, and active; Round124 is external previous. Launch instance
  `34361-1793535650460` runs payload PID 26379, PGID 26379, and app-server PID
  26384 from the new artifact.
- PID 26379 owns the CDP listener. The attached renderer loads from the new
  artifact, reports Electron 37.10.3 and complete DOM, and has zero console
  errors or warnings. `/self`, the active Goal, project navigation, composer,
  Browser, and Terminal surfaces restored.
- Historical Launcher supervision remains degraded from
  `2026-10-13T17:09:25.041Z`; the separate older app-server PID 90266 remains
  outside the current launch. This delivery does not claim supervision or host
  process state is clean.

## Round126 merged-only runtime-zero-diff addendum

- `da370d57ea` makes `isProtectedAnnotationNode` and `isAnnotatableElement`
  module-private while preserving their implementations, composed-path
  protected-node prefilter, protected/document/body rejection order,
  visibility and rectangle checks, annotation resolution, and UI behavior.
  `557227fb66` makes `getTreeNodeLabel` and `getTreeNodeSubtitle`
  module-private while preserving label/subtitle text, role/status/path
  projection, tree/sidebar ordering, and UI. `8e80a8e29e` makes
  `BuiltInSlashCommand` module-private while preserving the public slash
  suggestion union, catalog literals/order/filtering, selection, dispatch,
  and function inference. All fixed reviewers passed before validation.
- App annotation focused tests pass 12/12; thread/AgentTree/sidebar focused
  tests pass 359/359; slash menu/composer focused tests pass 38/38. Full
  frontend typecheck remains at the same four diagnostics across
  `conversation.ts`, `sendMessagePayload.ts`, and `workspaceObjectDrag.ts`.
  Production frontend builds pass with 435 modules and only the existing
  >500 kB chunk warning. Target formatting, isolated formatting where the
  exact base already drifts, diff, symbol, file-scope, package, schema, and
  protocol guards pass.
- The three owner commits were merged on canonical main. A canonical
  production build and an exact `d8fa347eb` base build produce identical dist
  trees. Round126 therefore changes no shipped runtime bytes and is recorded
  as merged-only/runtime-zero-diff; no Runtime Capsule or restart was needed.
  The installed-effective release remains Round125
  `sha256:a1c710e20a4efa974a22c5d3c8bd8d9618c548058a2f7859a5a8963427c81aa7`
  from source `608f7c33149945321ea8dd621382844198ca7c36`.

## Round127 installed-effective addendum

- `9809455fce` makes `ThreadMessageSubmissionGate` module-private while
  preserving the public factory's inferred return shape, WeakSet identity,
  pending-attempt single-flight gate, accepted/failed draft ownership,
  send/apply/consume ordering, error recovery, and UI. `0d5952486` makes
  `pickInitialThread` and `isProjectRootThread` module-private while preserving
  updated-at ordering, empty fallback, normalized project cwd and chat-compat
  exclusion, bootstrap/sidebar selection, completion notification, and UI.
- `e4d78b9c9e` deletes the unreachable `unsupportedTargetBoundPolicy` helper.
  The symbol had only its definition, no call, registration, export, object
  property, dynamic/string access, test, source assertion, or initialization
  side effect. Historical evidence shows its two policy-entry calls were
  removed earlier. Adjacent unsupported-action detection, classification,
  evidence, target-bound enforcement, risk confirmation, native dispatch,
  trace, error and UI paths remain unchanged. All three fixed reviewers passed
  before validation.
- Send-message focused tests pass 10/10; thread/AgentTree/sidebar focused tests
  pass 364/364; canonical combined coverage passes 369/369. Computer Use and
  macOS native focused suites and syntax checks pass. Full frontend typecheck
  remains at the same four diagnostics across `conversation.ts`,
  `sendMessagePayload.ts`, and `workspaceObjectDrag.ts`; production build
  passes with 435 modules and only the existing >500 kB warning. Exact-base
  builds prove all three TypeScript export narrowings are runtime/dist
  byte-identical. The Electron helper deletion changes shipped
  `computerUse.cjs`, so full Capsule delivery was required.
- Canonical source `9076e887f43ebfd75e99beeb7e33acbedfbe7b5e` produced complete
  Runtime Capsule
  `sha256:1e0e025890169f5f3ab309070214074c85b1741744c9bfef0f4f9743e3d0ed8c`.
  Manifest schema 2 has 293 entries, exact source identity, target
  `darwin-arm64`, executable payload/app-server entries, and the
  `cooperative-observed-v1` contract with all four prohibited behaviors.
  Installed deep strict code-sign verification passes. The release app-server
  hash remains
  `92f4759b95f018b4989e3dcff242fc72e2edd29941566f30088927aa288da519`.
- Restart `call_02a8d3c95eb54ac8b891ae234b1e327e` committed activation
  `f8bf1455-b0cd-41b9-9235-076250d67b8e` at
  `2026-11-01T12:51:45.842Z`. The new release is external current, selected,
  committed, and active; Round125 is external previous. Launch instance
  `34361-1793537508075` runs payload PID 46368, PGID 46368, and app-server PID
  46372 from the new artifact.
- PID 46368 owns the CDP listener. The attached renderer loads from the new
  artifact, reports Electron 37.10.3 and complete DOM, and has zero console
  errors or warnings. `/self`, the active Goal, project navigation, composer,
  Browser, and Terminal surfaces restored. Installed
  `computer.permissions_status` returns `ok: true`, stable helper identity,
  Accessibility trusted, and Screen Recording granted.
- Historical Launcher supervision remains degraded from
  `2026-10-13T17:09:25.041Z`; the separate older app-server PID 90266 remains
  outside the current launch. This delivery does not claim supervision or host
  process state is clean.

## Round128 installed-effective addendum

- `00076734d1` makes the module-only
  `METHOD_NOT_FOUND_ERROR_CODE` constant private while preserving exact
  JSON-RPC code `-32601`, message/data projection, request-processor behavior,
  protocol, and API. `5196712e47` makes
  `FsWatchManager::new_with_file_watcher` private while preserving production
  watcher creation/noop fallback, injected watcher identity, subscriber and
  registration ownership, task lifecycle, connection cleanup, errors, and
  tests. Its only callers are the same impl and a same-file child test module,
  which retains Rust ancestor-private access.
- `3ef053c31` makes `mergeTurn`, `normalizeThreadCompactionState`, and
  `isTurnInFlight` module-private while preserving item merge/deduplication,
  live/completed preference, compaction state, in-flight classification,
  snapshot/replay, thinking/interrupt, and UI behavior. The same-named
  Electron helpers are independent private implementations, not consumers.
  All three fixed reviewers passed before validation.
- Thread snapshot/merge/lifecycle/recovery focused tests pass 429/429.
  App-server filesystem-watch and exact method-not-found focused tests pass;
  app-server Cargo check and non-release build pass. Rust target formatting
  passes with only the stable-toolchain notice for a nightly-only repository
  option. Exact-base and current method-not-found executable text and symbol
  projections match. Full frontend typecheck remains at the same four known
  diagnostics; production builds pass with 435 modules and only the existing
  >500 kB warning. Exact-base production dist is identical for all three
  TypeScript export narrowings.
- Canonical source `6b9d9dcb3fe181a9dc5d4213522f2ac03bf99776` produced complete
  Runtime Capsule
  `sha256:1811c4a7e648a40e46162e34ad39858abbae90ece9adf59bd29e92d1902110da`.
  Manifest schema 2 has 293 entries, exact source identity, target
  `darwin-arm64`, executable payload/app-server entries, and the
  `cooperative-observed-v1` contract with all four prohibited behaviors.
  Installed deep strict code-sign verification passes. The release app-server
  hash remains
  `92f4759b95f018b4989e3dcff242fc72e2edd29941566f30088927aa288da519`,
  as expected for visibility-only Rust changes.
- Restart `call_2eb0780f117d40439ade501ff2c97293` committed activation
  `9c53f99b-6b2c-426b-839c-0b37c6305c25` at
  `2026-11-01T13:27:10.756Z`. The new release is external current, selected,
  committed, and active; Round127 is external previous. Launch instance
  `34361-1793539633001` runs payload PID 81639, PGID 81639, and app-server PID
  81644 from the new artifact.
- PID 81639 owns the CDP listener. The attached renderer loads from the new
  artifact, reports Electron 37.10.3 and complete DOM, and has zero console
  errors or warnings. `/self`, the active Goal, project navigation, composer,
  Browser, and Terminal surfaces restored.
- Historical Launcher supervision remains degraded from
  `2026-10-13T17:09:25.041Z`; the separate older app-server PID 90266 remains
  outside the current launch. This delivery does not claim supervision or host
  process state is clean.

## Round129 installed-effective addendum

- `b1dcb37f93` makes
  `ConfigManager::current_cloud_requirements` private;
  `ea9d789a5c` makes `is_exec_tool_name` private; and `5f89d27629` makes
  `Session::thread_wait_current_window` private. Each symbol has only same-file
  callers, and all three diffs are single-file 1+/1− visibility changes.
  Cloud-requirement locking/clone/poison fallback and config-layer wiring,
  nested code-mode exec guarding, and poll-event timeout/backoff/wakeup/routing
  behavior remain unchanged. All fixed reviewers passed before validation.
- Canonical poll-event backoff coverage passes 1/1, cloud-requirement
  start/fork/resume coverage passes 3/3, feature-requirement conflict coverage
  passes 2/2, combined thread-service/app-server Cargo check passes, and the
  non-release app-server build passes. Owner formatting, caller, exact-diff,
  symbol, API/schema/protocol/generated guards pass. Four wider user-input wake
  tests retain an existing `NoActiveTurn` runtime race; the directly affected
  helper/backoff test passes.
- Canonical source `cf83fa07e4d846239edd6625913b9b2878ae18eb` produced incoming
  candidate `capsule-1793542593105-1ea59ac1dc74bb21`. Production frontend
  build passes with 435 modules and only the existing >500 kB warning; release
  app-server build and deep strict code-sign verification pass. The visibility
  changes are runtime-byte-identical, so content-addressed release identity
  remains
  `sha256:1811c4a7e648a40e46162e34ad39858abbae90ece9adf59bd29e92d1902110da`
  and app-server hash remains
  `92f4759b95f018b4989e3dcff242fc72e2edd29941566f30088927aa288da519`.
  The incoming manifest records the exact Round129 source commit.
- Restart `call_70a871aac53b4084893e3cd57cbde948` committed activation
  `acba64a1-5ad5-442f-a8b4-6ee2fd4fd042` at
  `2026-11-01T14:17:32.988Z`. Launch instance
  `34361-1793542655238` runs payload PID/PGID 97350 and app-server PID 97354.
  PID 97350 owns the CDP listener. The attached renderer loads from the active
  artifact, reports Electron 37.10.3 and complete DOM, and has zero console
  errors or warnings. `/self`, the active Goal, project navigation, composer,
  Browser, and Terminal surfaces restored.
- Historical Launcher supervision remains degraded from
  `2026-10-13T17:09:25.041Z`; the separate older app-server PID 90266 remains
  outside the current launch. This delivery does not claim supervision or host
  process state is clean.

## Round130 installed-effective addendum

- `4a94ec1e67` makes the module-only
  `code_mode_turn_bridge::PUBLIC_TOOL_NAME` constant private. Its four reads
  remain in the defining file; the private module has no import, re-export,
  cfg, macro, string, test-support, schema, protocol, generated, or
  cross-language consumer. The constant still delegates to
  `codex_code_mode_api::PUBLIC_TOOL_NAME`; exec matching, notify naming,
  self-invocation error text, nested call IDs, and nested-tool behavior remain
  unchanged. The fixed reviewer passed before validation.
- Canonical bridge focused tests pass 2/2, thread-service Cargo check passes,
  the non-release app-server build passes, and formatting/caller/diff/API/
  schema/protocol/generated guards pass. A wider `code_mode` filter selects an
  unrelated trace test whose disabled test tool does not dispatch `get_goal`;
  the exact target module passes. Frontend production build passes with 435
  modules and the existing chunk-size warning; release app-server build and
  deep strict code-sign verification pass.
- Frontend/Electron screening found no fresh eligible candidate after retained
  decisions; its only same-file export hits are the Round76 thread-selection
  types already closed as public/state-machine ambiguous. App-server screening
  could not complete caller inventory because its audit command surface
  stalled, so it closed as NO-GO without code changes rather than relying on
  incomplete evidence.
- Canonical source `d9677fbfe6b1df7976ef3d9f7aa0e5b6fbda6133` produced incoming
  candidate `capsule-1793544155566-3ffa45c5b1f75188`. The visibility-only Rust
  change is runtime-byte-identical, so content-addressed release identity
  remains
  `sha256:1811c4a7e648a40e46162e34ad39858abbae90ece9adf59bd29e92d1902110da`
  and app-server hash remains
  `92f4759b95f018b4989e3dcff242fc72e2edd29941566f30088927aa288da519`.
  The incoming manifest records the exact Round130 source commit.
- Restart `call_eb9f85f61231422c93ac5987c8354f66` committed activation
  `fe190468-9f09-4808-81ad-d924c6ddbeb3` at
  `2026-11-01T14:43:41.611Z`. Launch instance
  `34361-1793544223810` runs payload PID/PGID 40778 and app-server PID 40782.
  PID 40778 owns the CDP listener. The attached renderer loads from the active
  artifact, reports Electron 37.10.3 and complete DOM, and has zero console
  errors or warnings. `/self`, the active Goal, project navigation, composer,
  Browser, and Terminal surfaces restored.
- Historical Launcher supervision remains degraded from
  `2026-10-13T17:09:25.041Z`; the separate older app-server PID 90266 remains
  outside the current launch. This delivery does not claim supervision or host
  process state is clean.

## Round131 installed-effective addendum

- `491906faf1` makes `StateRuntime::delete_logs_before` private. Its only
  caller remains same-file startup log maintenance. The 10-day cutoff,
  `DELETE FROM logs WHERE ts < ?`, logs pool, sqlx error propagation,
  rows-affected handling, and subsequent PASSIVE WAL checkpoint ordering remain
  unchanged. `5ffad3957a` makes `map_legacy_response_event` private. Both
  same-file legacy response streams still use the identical mapper; event
  variants, payload ownership, stream ordering, and error mapping remain
  unchanged. Both fixed reviewers passed before validation.
- Canonical state logs tests pass 23/23; the complete model-service suite
  passes; state/model-service Cargo checks and the non-release app-server build
  pass. Formatting, caller, exact-diff, SQL/schema/migration/API/protocol/
  generated guards pass. Production frontend build passes with 435 modules and
  the existing chunk-size warning; release app-server build and deep strict
  code-sign verification pass.
- The requested `codex-rs/core/src` audit scope does not exist in the current
  filesystem or Git tree. It closed as explicit NO-GO without substituting a
  different crate or changing code.
- Canonical source `4a5b9c6cdf00c23a8722053408475081d0877ecf` produced complete
  Runtime Capsule
  `sha256:1b01af2d35f699a9031c1b7b09a4a3443fb9d5dc3d8c75b5281999b41dce0232`
  through incoming candidate `capsule-1793545645983-217629c5d9c9b166`.
  Its manifest records the exact source commit. Installed app-server hash is
  `879ce0e774834f0388d2cb19eb685ccb53a80f890dab78e15de2c132a8fcf231`.
- Restart `call_c43b12bd89874701a589d9fbf6825e4e` committed activation
  `8166f2d8-c2dd-4600-be5f-71ba6d3b4e70` at
  `2026-11-01T15:08:46.440Z`. The new release is external current, selected,
  committed, and active; Round130 is external previous. Launch instance
  `34361-1793545728671` runs payload PID/PGID 62334 and app-server PID 62338.
  PID 62334 owns the CDP listener. The attached renderer loads from the new
  artifact, reports Electron 37.10.3 and complete DOM, and has zero console
  errors or warnings. `/self`, the active Goal, project navigation, composer,
  Browser, and Terminal surfaces restored.
- Historical Launcher supervision remains degraded from
  `2026-10-13T17:09:25.041Z`; the separate older app-server PID 90266 remains
  outside the current launch. This delivery does not claim supervision or host
  process state is clean.

## Round132 installed-effective addendum

- `999b2a53c0` makes
  `rollout::metadata::builder_from_session_meta` private. Its production caller
  remains in the defining module, while the direct test caller is in that
  module's child test module and retains ancestor-private access.
  `4111f5e6f` narrows
  `memory-service::phase1::job::result::failed` from `pub(crate)` to
  `pub(super)`, exactly covering its sole parent-module caller. Session
  metadata fields and fallback precedence, plus phase-one failure logging,
  state-DB update, ownership token, retry delay, and error-discard behavior,
  remain unchanged. Both fixed reviewers passed before validation.
- Canonical rollout metadata tests pass 7/7; the complete memory-service suite,
  both Cargo checks, the non-release app-server build, formatting, exact-diff,
  durability/schema/generated guards, and packaging validation pass. The full
  rollout suite is 89 passed/1 failed:
  `list_threads_search_repairs_stale_state_db_hits_before_returning` expects 0
  and observes 1. Restoring the exact-base `pub(crate)` visibility and rerunning
  reproduces the same failure, so this remains baseline test debt rather than a
  Round132 regression.
- The thread-store audit closed as caller-complete NO-GO.
  `InMemoryThreadStore::fail_next_metadata_updates` is a real cross-sibling
  test seam used from `live_thread.rs`; private visibility would break that
  caller, while `pub(super)` at the crate-root child boundary would not
  materially narrow access.
- Canonical source `5cddd2fab3f839f4deb28afc678994f187214c0c` produced incoming
  candidate `capsule-1793547201583-6667f810896ccfa1`. Production frontend
  build passes with 435 modules and only the existing >500 kB warning; release
  app-server build and deep strict code-sign verification pass. The
  visibility-only changes are runtime-byte-identical to Round131, so release
  identity remains
  `sha256:1b01af2d35f699a9031c1b7b09a4a3443fb9d5dc3d8c75b5281999b41dce0232`
  and the app-server hash remains
  `879ce0e774834f0388d2cb19eb685ccb53a80f890dab78e15de2c132a8fcf231`.
  The incoming manifest records the exact Round132 source commit.
- Restart `call_b5a54e2d1c6b4fef9de207eaf5c94166` committed activation
  `5b0b6012-7871-448b-a8f5-d6d57eb747a2` at
  `2026-11-01T15:34:26.544Z`. Launch instance
  `34361-1793547268797` runs payload PID/PGID 80886 and app-server PID 80890
  from the active artifact. PID 80886 owns the CDP listener. The attached
  renderer loads from the active artifact, reports Electron 37.10.3 and
  complete DOM, and has zero console errors or warnings. `/self`, the active
  Goal, project navigation, composer, Browser, and Terminal surfaces restored.
- Historical Launcher supervision remains degraded from
  `2026-10-13T17:09:25.041Z`; the separate older app-server PID 90266 remains
  outside the current launch. This delivery does not claim supervision or host
  process state is clean.

## Round133 installed-effective addendum

- `b98dcc560` makes
  `shell-utils::powershell_parser::PowershellParseOutcome` private. All 18
  exact references remain in `powershell_parser.rs`; production users are in
  the defining module, and Windows tests are its child module and retain
  ancestor-private access. The private crate-root module exposes only a parser
  function to its sibling, not the outcome type. Variants, derive, parser
  process cache/retry, request/response validation, outcome mapping, command
  tokens, classification, approval, and security behavior remain unchanged.
  The fixed reviewer passed before validation.
- Canonical shell-utils tests pass 138/138; shell-utils Cargo check, the
  non-release app-server build, formatting, caller/API/schema/generated/diff
  guards pass. Windows-only PowerShell parser-process tests are cfg-gated and
  were not executed on macOS; this delivery does not claim native Windows
  runtime evidence.
- The initial auth and shell audit targets closed as exact-path NO-GOs because
  `codex-rs/auth` and `codex-rs/shell` do not exist in the filesystem, HEAD
  tree, or history. Adjacent real crates were not substituted without a new
  scope. File-search closed as caller-complete NO-GO: all private items are
  live or direct test seams, its public comparator has app-server callers, and
  the earlier tranche already removed its sole zero-consumer helper.
  Ansi-escape and install-context also closed as retained structural NO-GOs:
  their private items are live, while the remaining low-reference public
  helpers are documented or intentional injectable crate APIs.
- Canonical source `6faf4ab04149ad72e407194e618a8c95675ba345` produced incoming
  candidate `capsule-1793548664947-db51db19b115bfbf`, schema 2, target
  `darwin-arm64`, with 293 entries and exact source identity. Production
  frontend build passes with 435 modules and only the existing >500 kB
  warning; release app-server build and deep strict code-sign verification
  pass. The visibility-only change is runtime-byte-identical to Round132, so
  release identity remains
  `sha256:1b01af2d35f699a9031c1b7b09a4a3443fb9d5dc3d8c75b5281999b41dce0232`
  and the app-server hash remains
  `879ce0e774834f0388d2cb19eb685ccb53a80f890dab78e15de2c132a8fcf231`.
- Restart `call_f109b05d6ee34bf3b7ed8654bb4b6c07` committed activation
  `e2b23ec5-5a6c-4ff6-ba5b-2eed11051a62` at
  `2026-11-01T15:59:07.170Z`. Launch instance
  `34361-1793548749396` runs payload PID/PGID 85993 and app-server PID 85997
  from the active artifact. PID 85993 owns the CDP listener. The attached
  renderer loads from the active artifact, reports Electron 37.10.3 and
  complete DOM, and has zero console errors or warnings. `/self`, the active
  Goal, project navigation, composer, Browser, and Terminal surfaces restored.
- Historical Launcher supervision remains degraded from
  `2026-10-13T17:09:25.041Z`; the separate older app-server PID 90266 remains
  outside the current launch. This delivery does not claim supervision or host
  process state is clean.

## Round134 installed-effective addendum

- `10dd8c8b6` narrows
  `cloud-tasks-client::http::api::Attempts::list` from `pub(crate)` to
  `pub(super)`. Its sole caller is the direct parent `http` façade; bare
  private would be too narrow, while parent-only visibility is sufficient.
  The nested module remains private and has no re-export, qualified external,
  trait/UFCS, macro, test-support, schema, generated, or cross-language seam.
  HTTP request, auth, headers, error mapping, attempt/status/diff/message/time
  projection, sorting, public API, wire, and security behavior remain
  unchanged. The fixed reviewer passed before validation.
- Canonical cloud-tasks-client, cloud-tasks, and mock-client checks pass; the
  focused `collect_attempt_diffs_includes_sibling_attempts` test and
  non-release app-server build pass. Caller/API/schema/generated/diff guards
  pass. Target rustfmt reports only an import-order difference reproduced on
  exact-base source, so the tranche correctly avoided unrelated formatting.
- The first owner app-server link attempt completed Rust compilation but failed
  with ENOSPC when only about 561 MiB remained. PM used the documented
  build-cache procedure to clean only the idle dev and dev-2 Cargo targets,
  reclaiming 17.2 GiB and 22.6 GiB respectively. Source, Git files, the active
  dev-3 target, user assets, node_modules, dist, and Runtime artifacts were not
  touched. The exact app-server build rerun then passed.
- Message-history closed as caller-complete NO-GO: it has no crate/super
  visibility items, every private helper is live in persistence, locking,
  permissions, identity, trimming, or direct tests, and its public entrypoints
  have TUI consumers. Realtime-webrtc also closed as structural NO-GO:
  `native` is a direct crate-root child, so `pub(crate)` to `pub(super)` would
  not narrow access, while private would break the parent wrapper; real
  narrowing would require forbidden state-machine/module restructuring.
- Canonical source `8ab0bfc963db4a2cda025aed222c4098affd4d41` produced incoming
  candidate `capsule-1793550587266-cb9fcd957cfa8610`, schema 2, target
  `darwin-arm64`, with 293 entries and exact source identity. Production
  frontend build passes with 435 modules and only the existing >500 kB
  warning; release app-server build and deep strict code-sign verification
  pass. The visibility-only change is runtime-byte-identical to Round133, so
  release identity remains
  `sha256:1b01af2d35f699a9031c1b7b09a4a3443fb9d5dc3d8c75b5281999b41dce0232`
  and the app-server hash remains
  `879ce0e774834f0388d2cb19eb685ccb53a80f890dab78e15de2c132a8fcf231`.
- Restart `call_878b942f95f241a5aa23ed3354e4df19` committed activation
  `6172d606-88e9-430a-b75e-cc3cb96c7fba` at
  `2026-11-01T16:31:08.892Z`. Launch instance
  `34361-1793550671218` runs payload PID/PGID 99081 and app-server PID 99085
  from the active artifact. PID 99081 owns the CDP listener. The attached
  renderer loads from the active artifact, reports Electron 37.10.3 and
  complete DOM, and has zero console errors or warnings. `/self`, the active
  Goal, project navigation, composer, Browser, and Terminal surfaces restored.
- Historical Launcher supervision remains degraded from
  `2026-10-13T17:09:25.041Z`; the separate older app-server PID 90266 remains
  outside the current launch. This delivery does not claim supervision or host
  process state is clean.

## Round135 installed-effective addendum

- `b271136bb` narrows `PidBackend::new` and
  `PidBackend::new_update_loop` from `pub(crate)` to `pub(super)`.
  `backend::pid` is nested below private `backend`; the only production callers
  are its direct-parent factories, while direct tests are a child of `pid`.
  Parent-only visibility is therefore the narrowest sufficient boundary.
  `PidBackend` itself and its lifecycle methods remain crate-visible because
  crate-root daemon logic consumes them. PID reservation, ownership, stale
  cleanup, start/stop/wait, daemon probe/restart/update loop, command arguments,
  managed executable identity/path/version, reexec ordering, errors, public
  API, and platform behavior remain unchanged. The fixed reviewer passed before
  validation.
- Canonical daemon focused/full tests pass 22/22; all-targets daemon check, CLI
  check and debug build, non-release app-server build, package formatting, and
  caller/API/cfg/schema/generated/diff guards pass. Validation ran on the
  macOS/Unix host; no separate Windows runtime evidence is claimed. The owner
  hydrated its empty debug target from canonical using cargo-cow only after
  review; no release build ran in the owner checkout.
- AWS auth closed as caller-complete NO-GO. Its config/signing modules are
  direct crate-root children: all restricted helpers have real parent or test
  callers, `pub(crate)` to `pub(super)` would have equivalent reach, and
  private would break callers. Sleep-inhibitor also closed as caller-complete
  NO-GO across dummy/Linux/macOS/Windows backends and generated IOKit bindings.
  All resource/Drop paths are live; direct-child visibility rewrites would be
  equivalent or break the root wrapper. This corrects the interpretation of
  the earlier Linux alias spelling change: it should not be repeated as a
  genuine ownership narrowing.
- Canonical source `e1a9d9ec96d15bc1f74d125df9c877cc54bd6989` produced incoming
  candidate `capsule-1793552365721-b3f08c77aa6b810e`, schema 2, target
  `darwin-arm64`, with 293 entries and exact source identity. Production
  frontend build passes with 435 modules and only the existing >500 kB
  warning; release app-server build and deep strict code-sign verification
  pass. The visibility-only change is runtime-byte-identical to Round134, so
  release identity remains
  `sha256:1b01af2d35f699a9031c1b7b09a4a3443fb9d5dc3d8c75b5281999b41dce0232`
  and the app-server hash remains
  `879ce0e774834f0388d2cb19eb685ccb53a80f890dab78e15de2c132a8fcf231`.
- Restart `call_1a8d1fbb1c1649c9a536c85efd03bfc9` committed activation
  `cb2b1812-508e-4982-a656-544e8fec19eb` at
  `2026-11-01T17:00:45.616Z`. Launch instance
  `34361-1793552447891` runs payload PID/PGID 5775 and app-server PID 5779
  from the active artifact. PID 5775 owns the CDP listener. The attached
  renderer loads from the active artifact, reports Electron 37.10.3 and
  complete DOM, and has zero console errors or warnings. `/self`, the active
  Goal, project navigation, composer, Browser, and Terminal surfaces restored.
- Historical Launcher supervision remains degraded from
  `2026-10-13T17:09:25.041Z`; the separate older app-server PID 90266 remains
  outside the current launch. This delivery does not claim supervision or host
  process state is clean.

## Round136 installed-effective addendum

- `2007fcfdb` narrows
  `CONNECTOR_DIRECTORY_DISK_CACHE_SCHEMA_VERSION` from `pub(crate)` to private.
  Its only callers are the same-module load validation and write
  serialization paths, so private is the narrowest sufficient visibility.
  The value remains `1`; cache schema, persisted JSON, path, serialization,
  direct write, fallback, stale deletion, errors, ordering, public API, and
  generated/wire behavior remain unchanged. The fixed reviewer passed before
  validation, and canonical merge commit is `fa7210847`.
- Connectors-api tests pass 8/8. Four exact cache focused tests, connectors-api
  and connectors checks, target formatting, non-release app-server build, and
  caller/schema/generated/Cargo/diff guards pass. External-agent-sessions and
  stream-parser closed as caller-complete NO-GOs because their restricted
  seams have live sibling callers or direct-child equivalent visibility.
- Canonical source `fa7210847044cc68682f1cd6697d372463966d4d` produced incoming
  activation `cdacb72a-f0f3-4bec-a6a4-138bbf4bebb0`, schema 2, target
  `darwin-arm64`, with 293 entries and exact source identity. Production
  frontend build, release app-server build, packaging, and deep strict
  code-sign verification pass. The visibility-only change is byte-identical to
  Round135, so release identity remains
  `sha256:1b01af2d35f699a9031c1b7b09a4a3443fb9d5dc3d8c75b5281999b41dce0232`
  and the app-server hash remains
  `879ce0e774834f0388d2cb19eb685ccb53a80f890dab78e15de2c132a8fcf231`.
- Restart `call_1409637cf9b647a48da0f478856eb761` committed activation
  `f7cb594b-17bc-4e8b-8bed-97e8f89283f6` at
  `2026-11-01T17:30:12.500Z`. Launch instance
  `34361-1793554215034` runs payload PID/PGID 15686 and app-server PID 15690
  from the active artifact. PID 15686 owns the CDP listener. The attached
  renderer loads from the active artifact, reports Electron 37.10.3 and
  complete DOM, and has zero console errors or warnings. `/self`, the active
  Goal, project navigation, composer, Browser, and Terminal surfaces restored.
- Historical Launcher supervision remains degraded from
  `2026-10-13T17:09:25.041Z`; the separate older app-server PID 90266 remains
  outside the current launch. This delivery does not claim supervision or host
  process state is clean.

## Round138 installed-effective addendum

- `c3ad971f4` narrows Windows-only `WindowsUnixStream` from `pub(super)` to
  module-private. All constructors, references, and `From`, `Deref`,
  `AsSocket`, `Read`, `Write`, and `IoSafe` implementations remain in the same
  Windows platform module; the parent only owns opaque `platform::Stream`.
  This matches the retained private ownership of the symmetric
  `WindowsUnixListener`. Canonical merge commit is `3c3b45316`.
- The fixed reviewer passed before validation. A real installed
  `aarch64-pc-windows-msvc` target check passes; native UDS tests pass 5/5;
  UDS plus app-server-transport, app-server-client, app-server-daemon, and
  stdio-to-uds checks pass; target formatting and caller/cfg/Cargo/Bazel/diff
  guards pass. No Windows runtime execution is claimed. Secrets and state-cli
  closed as caller-complete NO-GOs because their restricted helpers are live
  and already have equivalent or minimum required visibility.
- Canonical source `3c3b453161a5eacda214515c882a5c6b25acddf0` produced incoming
  activation `20ac1237-97d3-4d38-b850-503e6cd7eb84`, schema 2, target
  `darwin-arm64`, with 293 entries and exact source identity. Production
  frontend, release app-server, packaging, and deep strict code-sign
  verification pass. The Windows-cfg-only change is byte-identical on macOS,
  so release identity remains
  `sha256:1b01af2d35f699a9031c1b7b09a4a3443fb9d5dc3d8c75b5281999b41dce0232`
  and the app-server hash remains
  `879ce0e774834f0388d2cb19eb685ccb53a80f890dab78e15de2c132a8fcf231`.
- Restart `call_52b36bd1d07647de8525630484af72e8` committed activation
  `1d2f205c-98f5-4767-a6f1-9731e6e73f3b` at
  `2026-11-01T17:56:26.716Z`. Launch instance
  `34361-1793555788945` runs payload PID/PGID 25691 and app-server PID 25695
  from the active artifact. PID 25691 owns the CDP listener. The attached
  renderer loads from the active artifact, reports Electron 37.10.3 and
  complete DOM, and has zero console errors or warnings. `/self`, the active
  Goal, project navigation, composer, Browser, and Terminal surfaces restored.
- Historical Launcher supervision remains degraded from
  `2026-10-13T17:09:25.041Z`; the separate older app-server PID 90266 remains
  outside the current launch. This delivery does not claim supervision or host
  process state is clean.

## Round139 installed-effective addendum

- `c489d66d5` makes seven realtime startup-context header/tag/section-budget
  constants module-private; values, callers, model-visible prompt bytes, public
  budgets, truncation, ordering, history, and wire behavior are unchanged.
  `42942b0aa` removes Ollama's immutable unread empty `VecDeque` local and sole
  import without changing NDJSON framing, event order, progress, success/error,
  endpoints, provider routing, or public API.
- `ceb6afeb7` deletes compact-service's obsolete replacement-history builder,
  forwarding method, dedicated self-tests, and now-unused protocol dependency.
  The original production caller was removed historically; current summary
  checkpoint, fresh initial context, retained suffix, quarantine/tool
  reconciliation, persisted compact item, reload reconstruction, token
  accounting, trigger, retry, and error paths remain owned by thread-service.
  The memory-bundle slice, API input type, and thread-service manifest edge
  remain untouched. Canonical merge commits are `3e5cf647d`, `f82d61f12`, and
  `21b6dbe65`.
- Each fixed reviewer passed before validation. Realtime tests pass 24/24 and
  its exact app-server wire test passes 1/1; Ollama passes 11/11 and utils/oss
  3/3; compact-service passes 2/2. Six exact live compaction regressions each
  pass 1/1 for final summary, fresh context, retained suffix, quarantine/tool
  transaction, persisted replacement history, and reload reconstruction.
  Relevant checks, target formatting, non-release app-server builds, and
  caller/Cargo/Bazel/schema/generated/diff guards pass. Realtime package-wide
  rustfmt remains blocked only by pre-existing unmodified conversation import
  ordering; the changed file passes targeted rustfmt.
- Canonical source `21b6dbe65bae3a808c04e96f59f650673d5933bb` produced incoming
  activation `c46db73c-3484-4963-a970-53866eca42ef`, schema 2, target
  `darwin-arm64`, with 293 entries. Production frontend, release app-server,
  packaging, and deep strict code-sign verification pass. New release identity
  is `sha256:2923c7993183b1c42f8f60cf357cea87705fd0388347c83291bfb51ccdb61ea3`;
  app-server hash is
  `9fd93ffcd49665c988b342b7b2e8d68aa3819517fac48756e1f1ddb2e9612204`.
- Restart `call_d6dd6759bdf64fdcaddcfcb47ca6e29d` committed activation
  `49d5a769-6f02-4997-8dc8-3ed86afd39a0` at
  `2026-11-01T18:30:40.964Z`. Launch instance
  `34361-1793557843283` runs payload PID/PGID 53724 and app-server PID 53762
  from the new active artifact. PID 53724 owns the CDP listener. The attached
  renderer loads from the new artifact, reports Electron 37.10.3 and complete
  DOM, and has zero console errors or warnings. `/self`, the active Goal,
  project navigation, composer, Browser, and Terminal surfaces restored.
- Historical Launcher supervision remains degraded from
  `2026-10-13T17:09:25.041Z`; the separate older app-server PID 90266 remains
  outside the current launch. This delivery does not claim supervision or host
  process state is clean.
