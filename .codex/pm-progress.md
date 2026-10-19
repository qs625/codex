# PM Progress

## Index

- [Current Goal](#current-goal)
- [Active Work](#active-work)
- [Installed Runtime Slice](#installed-runtime-slice)
- [PM Progress Archive](pm-progress-archive/index.md)
- [Known Issues](#known-issues)

## Current Goal

Release `sha256:bdac3acbb21ee6ca5dd4b0394c46292d5e4ea1429a0f83740f93015475c60b78` from canonical `0d83972551e99648b3900a9596898dd9acb8d928` is installed and running. Launcher selected/current/active agree, previous is `fc312a13…`, pending selection and last failure are empty. Project full-path labels and serialized lifecycle projection are installed. The current delivery blocker is an expected Runtime restart requester message that was consumed without typed delivery; owner repair `37e38dbfc` is under PM validation. `/telebot` was proven to have completed before the restart, so its current Done state is correct and is not evidence of this regression.

## Active Work

- id: browser-tab-devtools-button
  owner: /self/owner_dev_2
  reviewer: /self/owner_dev_2/reviewer
  checkout: /Users/bytedance/.morpheus/source_workspace-dev-2
  branch: `feature/browser-tab-devtools-button`
  task_type: browser_panel_ui_and_electron_feature
  depends_on: canonical `90406fe07`; existing Browser panel WebContentsView and remote debugging target publication
  files: Browser panel toolbar component/styles/tests; Electron Browser-tab IPC/preload/types/main lifecycle and focused tests
  base_commit: `90406fe07`
  status: installed_complete
  product_contract: Add a compact toolbar button that opens detached Chromium DevTools for the currently active Browser panel tab. The action must resolve the exact active Browser tab and never open DevTools for the Morpheus renderer or another tab. Disabled/unavailable states and target-destroyed failures remain visible in the Browser status/error surface; retry is a normal second click.
  design_intent: Reuse the existing Browser toolbar icon-button language and native Electron `webContents.openDevTools({mode:"detach"})` boundary. Give users a direct debugging entry without requiring chrome://inspect or manual CDP target discovery.
  invariants: current-tab identity and surface ownership remain authoritative; no new page/tab navigation; no forced reload; ordinary browsing continues if DevTools publication/opening fails; manager/workspace Browser variants behave consistently where an active native tab exists.
  prohibited_paths: no renderer `window.open` to a DevTools frontend URL; no hard-coded target id or backend CDP port; no opening the main renderer DevTools; no broad toolbar redesign; no image-generation requirement for this established small control.
  regression_matrix: active tab opens its own detached DevTools; switching tabs changes target; no active tab/unsupported API disables or fails clearly; destroyed/stale tab returns typed failure without retargeting; manager and workspace toolbar placement; existing back/forward/reload/address actions remain unchanged; accessible label/title and narrow-toolbar layout.
  next_action: None; merged, installed and verified in manager and workspace Browser surfaces.
  validation: Fixed reviewer found one P1 workspace-error visibility gap and one P2 renderer timing coverage gap; owner fixed both, and two subsequent rounds reported P0/P1/P2=0. Owner reports Electron Browser surface/tab/preload suites 23/23, RightPanel 79/79, production frontend build and diff check pass. Full `tsc --noEmit` remains blocked by pre-existing repository diagnostics; touched-file diagnostics are clear. PM inspected exact surface/tab ownership and fail-closed behavior, merged by Git, then repeated Electron 23/23, RightPanel 79/79, production frontend build and diff check successfully; only the existing Vite large-chunk warning remains. Runtime restart `call_dacb2ef24f814518a7a6290d85b5a76b` committed release `sha256:09eaae260cf7afc0397748aafbbe24a089d261f59e588d7ca7ecf3c64dce464e` from source commit `74f6525c68b3b4bf16bd8ac8b9b94231185f7151`; selected/current/active agree, phase is running, payload PID is 18302, previous is `94ed2028…`, and pending selection/last failure are empty. Installed Playwright smoke opened `https://example.com/` in the manager Browser surface, clicked the visible Open DevTools button, and Computer Use inventory proved an exact `Developer Tools - https://example.com/` detached window while CDP retained distinct Example Domain and Root Worker targets. The same tab was moved into a workspace surface, where the workspace Open DevTools button remained visible, clickable, error-free and bound to the same URL.
  commit: owner `4db6e9a68fda8dfd35c0981a26f5ee4705d199f4`; canonical merge `c84753f170`

- id: computer-use-app-interface
  owner: /self/owner_dev_3
  reviewer: /self/owner_dev_3/reviewer
  checkout: /Users/bytedance/.morpheus/source_workspace-dev-3
  branch: `feature/computer-use-app-interface`
  task_type: computer_use_typed_high_level_interface
  depends_on: canonical `90406fe07`; installed P0/P1/P2 Computer Use capability parity
  files: `apps/root-worker-prototype/electron/computerUse.cjs`; `scripts/morpheus-computer-use-mcp.mjs`; focused manager/MCP tests; native helper only if evidence proves the interface cannot be implemented over existing facts
  base_commit: `90406fe07`
  status: installed_complete
  product_contract: Add a typed app-bound high-level interface over the existing Computer Use session/action primitives. It must support binding an exact app/window and producing observation-scoped element references that existing single-step actions can consume. Per the user's scope correction, this slice does not add `perform` or any other batch-execution API.
  design_intent: Expose the existing safe Computer Use capabilities in an App-handle-shaped contract without arbitrary JavaScript execution, batch semantics or duplicated native dispatch logic. Observation identity should protect element/coordinate references from stale window, rebind and geometry changes while actions that need no observation can remain app/window bound.
  invariants: Preserve exact-window ownership, existing confirmation policy, action-level dispatch validation/audit, fail-closed behavior, no fake success, no implicit activation/raise and no new native authority. Existing single-step actions remain the only execution path.
  prohibited_paths: No batch/macro API, arbitrary JS/Node eval, filesystem/network access, new native input route, bypass of per-action confirmation or recipient proof, hidden retries, broad persisted state machine, or large catalogue of task-specific helpers.
  regression_matrix: exact app/window binding and ambiguous/not-found cases; observation ID creation and element-index resolution; stale ID after stop/restart/rebind/window replacement/move/resize where geometry matters; foreground drift and dispatch failure propagation; audit/dispatchMode preservation; direct legacy actions remain compatible; coordinate step requires a valid observation; bounded cleanup.
  next_action: None; merged, installed and verified with an exact background Firefox binding.
  validation: Owner reports typed `computer.bind_app` parity across Node dev/test and installed Swift MCP, opaque exact PID+bundle+window tokens capped at 16, bounded cleanup/invalidation, observation generation and indexed AX property selectors capped at 80, single-step act integration, pre-action/pre-dispatch fingerprint checks, coordinate target PID/geometry guard, and compact-budget preservation. Fixed reviewer completed twelve rounds and finally approved with no blockers after a Swift invalid-action ordering regression was repaired. Owner reports manager, MCP, compiled Swift helper/probes 16/16, overlay 53/53, syntax/typecheck/diff checks all pass, and production search proves no perform/batch/JS/eval entry point. PM inspected the narrowed contract and accepted the implementation complexity as Node/Swift authority parity plus regression coverage rather than speculative abstraction. Canonical merge repeated manager, MCP, compiled Swift helper/probes 16/16, overlay 53/53, node syntax, diff check, no-batch production search and production frontend build successfully; only the existing Vite large-chunk warning remains. Runtime restart `call_2f08739668ab4b23970b40d70fe84b04` committed release `sha256:6a01af6cb2311af2db07be5db4c78998a973c630749384760754e93db8fcc24e` from source commit `9ba7dcc9835a2047b614e2ef030c28013326e7bf`; selected/current/active agree, phase is running, payload PID is 28732, previous is `09eaae26…`, and pending selection/last failure are empty. Installed acceptance bound exact background Firefox PID 8004/bundle `org.mozilla.firefox`/window 299068, returned an opaque token plus observation generation and indexed AX selectors, used `elementIndex=14` to set the unique address-bar AXComboBox through `dispatchMode=target-bound-background`, restored the original address value without navigation, stopped the binding and overlay, then proved the same token was rejected as `Unknown or expired` on the next observe.
  commit: owner `d8cfd9f938ed49842bdf4a45cb01c94d61e7066e`; canonical merge `035dbd88da`

- id: computer-use-capability-parity
  owner: /self/owner_dev_3
  reviewer: /self/owner_dev_3/reviewer
  checkout: /Users/bytedance/.morpheus/source_workspace-dev-3
  branch: `feature/computer-use-capability-parity`
  task_type: computer_use_feature_and_security_state_machine
  depends_on: canonical `ed1748999`; completed read-only API gap audit
  files: `apps/root-worker-prototype/electron/computerUseMacNative.swift`; `computerUse.cjs`; `computerUseOverlay.cjs`; `scripts/morpheus-computer-use-mcp.mjs`; focused Computer Use tests and only directly required bridge/schema files
  base_commit: `ed1748999`
  status: installed_complete
  product_contract: Deliver three serial slices: P0 start_session immediately establishes a persistent exact-window virtual cursor/overlay until normal stop, with lifecycle safety exceptions; P1 exposes app/window inventory and read-only AX/screenshot/select-text capabilities over existing trusted facts; P2 prioritizes exact-window background target-bound click/drag/scroll/key/type/paste without implicit activation, raise, or system-cursor movement, and uses verified-foreground dispatch only as an explicit typed fallback where macOS cannot safely route an action to a background window.
  invariants: preserve stable helper permission subject, exact-window ownership, owner lease/generation ordering, normal z-order occlusion, click-through overlay, typed fail-closed evidence, confirmation policy and audit trail; never silently retarget another window or send input after focus drift.
  prohibited_paths: no AppleScript/System Events/temporary global-input bypass; no unverified CGEvent post; no implicit app activation; no global always-on-top overlay; no mixing all phases into one unreviewable commit.
  next_action: None; all three slices are merged, installed and verified.
  validation: P0 commit `1ce06c106` passed fixed reviewer multi-round review and focused suites. P1 commit `c04e362f5` passed fixed reviewer multi-round review and focused suites. P2 commit `18c1d0fdf` passed three safety review rounds and manager 146/146, MCP 42/42, Swift compiled helper/probes 15/15 and overlay 53/53, plus syntax and diff checks. Canonical merge `f788bb6db` repeated all four suites successfully and completed the production frontend build; only the existing Vite large-chunk warning remains. Runtime restart `call_b2e9274bd79d49f6a4444d81eae4fbc9` committed release `sha256:94ed2028577f89cc9a69419db9c842ee291eb8027f2e1290abd1b8cfe97885f6`; selected/current/active agree, phase is running, payload PID is 6252, and pending selection/last failure are empty. Installed Computer Use validation proved sessionless Firefox inventory, start-session immediate `overlay.visible=true`, full-AX observation, background exact-window new-tab/AXValue/search-suggestion flow with `dispatchMode=target-bound-background`, Google Search result title, and a later raw Return only after Firefox became verified frontmost with `dispatchMode=verified-foreground-fallback`; stop removed the overlay.
  commit: P0 `1ce06c106`; P1 `c04e362f5`; P2 `18c1d0fdf`; merge `f788bb6db`

- id: agent-tree-local-path-segments
  owner: /self/owner_dev_2
  reviewer: /self/owner_dev_2/reviewer
  checkout: /Users/bytedance/.morpheus/source_workspace-dev-2
  branch: `fix/agent-tree-local-path-segments`
  task_type: frontend_display_bugfix
  depends_on: canonical `568272ddd`; delivered from merged canonical `7b53c81f3`
  files: `apps/root-worker-prototype/src/components/AgentTree.tsx`; focused AgentTree tests and only directly required display helper
  base_commit: `568272ddd`
  status: installed_complete
  evidence: Agent Tree currently renders `node.label` directly; canonical nodes can therefore show full paths such as `/self/owner_dev/reviewer` even though the tree indentation already communicates ancestry.
  product_contract: Each visible tree row shows only its own local agent-path segment: `/self` -> `self`, `/self/owner_dev` -> `owner_dev`, `/self/owner_dev/reviewer` -> `reviewer`. Canonical full paths remain unchanged for identity, selection, actions, accessibility context and optional title/tooltip evidence.
  invariants: no backend/path/schema mutation; no change to tree hierarchy, indentation, role, lifecycle status, count, selection, collapse persistence or placeholder rows; duplicate local segments under different parents remain distinct through thread identity and ancestry.
  prohibited_paths: no rewriting `agentPath`, `TreeNode.label` globally, persisted data or resolver semantics; no basename heuristic applied to ordinary non-agent placeholder labels; no unrelated tree visual redesign.
  next_action: None; merged, installed and verified in the running desktop client.
  validation: Owner added a presentation-only formatter at the AgentTree row boundary: only slash-prefixed labels are trimmed to their final path segment; root `/`, ordinary labels and placeholders remain unchanged. Visible strong text uses the local segment while title, aria, threadId/key and all actions retain canonical identity. Tests cover root/child/grandchild, duplicate leaf segments under distinct parents, trailing slash, root slash, ordinary labels, placeholders, status/count and collapsed behavior. Fixed reviewer completed two rounds with P0/P1/P2=0. Owner reports AgentTree 11/11, Prettier, production build and diff check pass. PM canonical validation repeated AgentTree 11/11, Prettier, production build and diff check. Runtime restart request `call_bf20ff161d424c6fb15d4f5659a3ebb5` committed release `sha256:e0744185618867cffaa20615eb71d7ce05ceaac728c1c5103dc43e1ae7404e51`; selected/current/active agree with no pending selection or last failure. Playwright attached to the existing Electron renderer at `127.0.0.1:9222` and verified `/self` remains visible as `/self`, `/self/owner_dev_2` renders `owner_dev_2`, and `/self/owner_dev_2/reviewer` renders `reviewer`; corresponding title and aria retain full canonical paths. Renderer console reported 0 errors and 0 warnings, and `.app-error-boundary` count was 0.
  commit: owner `d9e92d6ce6acfeb2fe6310ae9d06fddd5f50e089`; acceptance `cdb5be310`; merge `7b53c81f3`

- id: runtime-restart-dock-double-client
  owner: /self/owner_dev
  reviewer: /self/owner_dev/reviewer
  checkout: /Users/bytedance/.morpheus/source_workspace-dev
  branch: `fix/macos-launcher-single-instance-activation`
  task_type: highest_priority_launcher_macos_single_instance_activation_race
  depends_on: canonical `9d288d7be7a606a2fb3704551b63b186eada7e03`; installed release `b2c78292…`
  files: macOS outer Launcher/payload launch ownership, Electron activation/single-instance handling, packaging identity and focused tests
  base_commit: `9d288d7be7a606a2fb3704551b63b186eada7e03`
  status: installed_basic_validation_complete
  evidence: User reports that clicking the app's Dock item while a full Runtime restart is starting launches two visible clients. After stabilization only one persistent outer `MorpheusLauncher` and one Launcher-owned Runtime remain, so the failure is a restart-window activation race. Current Electron main has an `activate` handler but no explicit `requestSingleInstanceLock`; the exact old/new payload and Dock relaunch ownership still require proof.
  product_contract: The installed app has one user-visible application instance across normal launch, Dock activation and complete Runtime replacement. Clicking the Dock item any number of times during old-payload shutdown, candidate startup, rollback or steady state must focus/reopen the Launcher-owned current Runtime window and must never directly create a second unmanaged payload. The selected/current/active Launcher generation remains authoritative.
  invariants: no second payload generation; no unmanaged process outside Launcher supervision; Dock activation remains responsive; normal close/reopen, candidate rollback, previous/Seed fallback, renderer one-reload recovery and cooperative observed-empty gating remain intact; activation cannot bypass selection, signature or supervision.
  prohibited_paths: no process-name kill, broad killall, fixed sleeps, hiding the duplicate window, renderer-only cosmetic dedupe, allowing direct payload launch then adopting it without identity proof, global always-running polling, App Bundle mutation during Capsule activation or weakening codesign.
  next_action: Retain recoverable old bundle backup and perform additional Dock/Cmd+Tab/menu interaction checks only if the user requests them.
  validation: Initial install proved the dual-AppKit-owner model structurally wrong: an LSUIElement/accessory payload has no menu bar, yet its key window makes it frontmost; a regular outer process cannot own Dock/Cmd+Tab/menu for another NSApplication's window. Rework `b8c07b048` restores the payload as the only regular UI owner and makes the outer bundle LSUIElement. It deletes the Rust AppKit proxy, objc2 dependencies, 852-line activation broker, UDS/token/env wiring and 277-line payload activation client; net change is +323/-1665. The remaining 86-line launch guard requires complete Launcher release/launch/spawn proof before any packaged lock/service/window side effect, exits direct unmanaged launches, applies Electron single-instance locking with generation-matched additionalData, and shares one startup window barrier for bootstrap/second-instance/native activate. Fixed reviewer closed two P1 findings and reports P0/P1/P2=0. Canonical Node/mac 26/26, runtime-launcher 77/77, production build, plist ownership, signing and artifact scans passed. Complete App Bundle/Seed and external release `sha256:c56d8a6b82b42dda0f653e26b7d882eadf3114be19968f31ea77e14f36418243` from canonical `7e964163073ae6040b74d542e530094ab6234c2b` are installed. The observed approximately ten-second restart loop was not a product-code or Launcher crash: PM had incorrectly used `launchctl submit` for `com.openai.morpheus.single-ui-relaunch.7e9641630`; launchd treated it as KeepAlive and repeatedly ran the quit/open script. The user removed that job and moved its temporary script/log to Trash; read-only verification confirms the service no longer exists. A subsequent user-requested formal Runtime restart `call_76b7d5e412524be081ed5852c290d233` completed with `committed_active` and no launchd helper. Across approximately 90 seconds of five-second samples, Launcher 60783, payload 62072 and app-server 62080 remained unchanged; launch instance stayed `60783-1792381939150`, phase remained running, and pending selection/last failure remained null. Do not reintroduce `launchctl submit` for one-shot relaunch.
  commit: owner `b8c07b048e071e4edc6ea4b559f5bbfa324cfade`; canonical merge `7e964163073ae6040b74d542e530094ab6234c2b`
  pending_capsule_delivery: complete; installed external/Seed `sha256:c56d8a6b82b42dda0f653e26b7d882eadf3114be19968f31ea77e14f36418243`

- id: expected-restart-requester-message-delivery
  owner: /self/owner_dev_3
  reviewer: /self/owner_dev_3/reviewer
  checkout: /Users/bytedance/.morpheus/source_workspace-dev-3
  branch: `fix/restart-active-thread-recovery`
  task_type: highest_priority_runtime_restart_recovery_delivery_bugfix
  depends_on: canonical `0d83972551e99648b3900a9596898dd9acb8d928`; installed release `bdac3acb…`
  files: Electron restart intent recovery, requester typed-input delivery/proof, restart prompts and focused Node tests
  base_commit: `0d83972551e99648b3900a9596898dd9acb8d928`
  status: canonical_validated_pending_capsule
  evidence: Restart request `call_2b2a7c1cc74146cd856afd2d5e14be13` for thread `01a08b3c-f5de-7ae3-99e3-b72f4f0a6c7b` reached terminal completed with `committed_active` proof and was marked consumed, but `/self` rollout contains no corresponding recovery user message. The exact root cause is `recoverPendingRuntimeRestarts -> recoverClaimedGroup -> main.recoverRuntimeRestartRecord`: the last function discarded `requestedByThreadId` and outcome, ran only Running-gated general fanout with an empty expected target list, returned success after the requester was skipped, and allowed the claim to be consumed.
  design_intent: Deliver one outcome-specific, typed, reloadable requester result independently of lifecycle, prove it through the exact typed completion notification and authoritative `thread/read` using the effective turn id, then record durable occurrence progress and permit intent consumption. Keep general restart continuation strictly limited to exact `Active([Running])`.
  invariants: Final, Waiting and Active requester each receive exactly one result; requester is excluded from general continuation; send/proof/progress failure releases the claim and remains retryable; retry reconciles the exact request-scoped persisted message; reload sees the input; non-requester Final/Waiting/approval/error do not auto-continue.
  prohibited_paths: no Running eligibility relaxation, UI fake, direct conversation-item fabrication, SQLite/intent mutation, backend listing scanner, polling/heartbeat, new Rust state machine or thread/text hardcoding.
  validation: Owner added an independent requester path using the existing coordinator/progress store. The sender observes the exact typed userMessage completion, uses its effective turn id including Active steer, and requires `thread/read` confirmation before marking progress. Fixed reviewer found one High around response id versus effective turn id; owner repaired it and reviewer approved. Owner reports focused Node tests 102/102, five changed files pass `node --check`, `git diff --check` passes, and worktree is clean. PM inspected the implementation and accepted the existing-state-store design, typed notification plus authoritative read-back proof, exact request-scoped crash reconciliation, failure-to-claim-release behavior and requester/general fanout separation. Git merge was conflict-free. Canonical focused Node suites passed 102/102; all five changed files passed `node --check`; `git diff --check` passed.
  commit: owner `37e38dbfc454334ce82b4eda1e592e531c68d60b`; canonical merge `c60576c441acc3a1e3379435ff3b75d45efe5ef0`
  next_action: Build one complete Capsule from canonical, execute one full restart, and prove `/self` receives exactly one reloadable requester result before the new intent is consumed.
  pending_capsule_delivery: canonical `c60576c441acc3a1e3379435ff3b75d45efe5ef0` or later

- id: project-label-full-agent-path
  owner: /self/owner_dev
  reviewer: /self/owner_dev/reviewer
  checkout: /Users/bytedance/.morpheus/source_workspace-dev
  branch: `fix/project-label-full-agent-path`
  task_type: frontend_project_label_contract_correction
  depends_on: canonical `d1b464f50`; follow-up to `58743284b`
  files: shared Project/Chat thread label resolver and focused Workspace/sidebar/Todo/notification tests
  base_commit: `d1b464f50`
  status: canonical_validated_pending_capsule
  next_action: Include in the same complete Runtime Capsule and verify installed `/telebot`, `/self`, multi-segment Project paths and Chat titles.
  product_contract: Project labels are full canonical paths including the leading slash (`/self`, `/telebot`, `/project/worker`). Only Chat roots use persisted titles.
  prohibited_paths: no path hardcoding, DB/schema changes, last-segment truncation for Project labels, identity changes or speaker-name changes.
  validation: Owner reports thread 315/315, systemNotification 4/4, RightPanel 77/77, production build and diff check pass. Fixed reviewer found and repaired secondary subagent and long-notification truncation; final review has no blocking findings. PM inspected and merged the four-file diff, then canonical combined focused suites passed 396/396, production build and diff check passed.
  commit: owner `07a07deece1d672dd243f33dca0e430d025f82a1`; canonical merge `95ca955fc`
  pending_capsule_delivery: canonical current HEAD or later

- id: restart-active-thread-recovery
  owner: /self/owner_dev_3
  reviewer: /self/owner_dev_3/reviewer
  checkout: /Users/bytedance/.morpheus/source_workspace-dev-3
  branch: `fix/restart-active-thread-recovery`
  task_type: high_priority_runtime_lifecycle_recovery_bugfix
  depends_on: canonical `d1b464f50`; preserve TurnComplete stale-active filtering and metadata-only thread list
  files: state DB lifecycle durability, startup active-thread selection/resume, typed continuation input, focused app-server/runtime tests
  base_commit: `d1b464f50`
  status: canonical_validated_pending_capsule
  next_action: Build and activate a complete Runtime Capsule, then verify `/telebot` full-path label, immediate Final→Active update, both persisted status columns, completion back to Final, and exactly-once restart continuation.
  evidence: User confirms `/telebot` was active before restart. After release `fc312a13…` activation, global lifecycle was Final(Completed), state row `01a0c7ae-efa9-7ae1-af27-5b2becb39b0c` had `agent_path=/telebot`, restart-time `updated_at=1792138919`, and NULL `last_run_status`; no startup continuation user message existed. After the user sent a new message, global `list_agents` immediately/independently reported live Active and the row preview/updated_at advanced, but `last_run_status` remained NULL and legacy `thread_status` remained Final(Completed). The client initially stayed done and only corrected much later, proving delayed event propagation or refresh-based convergence rather than a permanent UI failure. Current source no longer contains the historical startup restore helpers recorded for commit `2936e03aa`.
  design_intent: Persist the real active/running lifecycle before the old Host exits, then on startup load only those persisted active threads and submit exactly one normal typed user-input continuation from durable history. Keep completed facts, drop unprovable in-flight intermediates, and do not fake client state.
  invariants: Final/waiting/approval/user-input/cancel/error do not auto-continue; duplicate startup/list is idempotent; continuation is visible and reloadable; TurnComplete remains authoritative; thread/list metadata-only does not eager-read rollout; provider-neutral narrow runtime boundaries remain.
  prohibited_paths: no `/telebot` special case, UI-only active flag, raw marker parsing, blanket non-final recovery, fake conversation item, broad registry restoration or unnecessary new schema/state machine.
  regression_matrix: persisted Final -> new turn -> event-driven live, DB and client Active without list refresh; completion -> all Final; active restart and cold startup; final/waiting/approval/cancel/error; exactly-once continuation; live/cold projection; shutdown durability; duplicate restore calls; TurnComplete stale-active; corrupt/missing state; metadata-only listing.
  validation: Initial owner delivery passed Electron/client/build checks but failed PM canonical app-server end-to-end validation repeatedly: after `TurnStarted`, state-db-only list returned previous Final instead of Active. Follow-up owner root cause found three competing lifecycle/publication owners (global LiveEvent bridge, turn request path, per-thread bespoke listener) plus late prior-turn Completed overwriting current Active. Follow-up `0606cb4cb` makes the existing ordered bespoke listener sole owner by suppressing global start/complete publication and removing request-side start mutation, fences only stale Completed when a real current active turn plus watch Active exist, preserves Errored/Interrupted/Shutdown terminals, and clears stale system_error before Final. Fixed reviewer approved with no blocking findings. PM inspected and merged the follow-up, then canonical Electron recovery 41/41, client thread 315/315, app-server debug build and the strict end-to-end filter passed with explicit `running 1 test` / `1 passed`; diff check clean.
  commit: owner `042003038fd16aa0abcffda13f75562753aef1db` plus follow-up `0606cb4cb70d197f475db093f7ead299655da4d1`; canonical merges `cd5acecab` and `91712eb1b`
  pending_capsule_delivery: canonical current HEAD or later

- id: compact-provisional-replaces-primary
  owner: /self/owner_dev_2
  reviewer: /self/owner_dev_2/reviewer
  checkout: /Users/bytedance/.morpheus/source_workspace-dev-2
  branch: `fix/compact-provisional-replaces-primary`
  task_type: high_priority_compact_primary_projection_regression
  depends_on: canonical `4fe499701`; correct the live-summary slice without reverting committed Compact boundary fixes
  files: Compact conversation primary projection and focused thread/conversation/search/virtualization tests
  base_commit: `4fe499701`
  status: canonical_validated_pending_capsule
  next_action: Include in the next complete Runtime Capsule after the `/telebot` title repair is merged and canonical-validated.
  evidence: Installed live summary fix makes provisional deltas visible, but keeps the entire old primary conversation visible above them because primary pruning only recognizes committed boundaries. User explicitly rejected this regression after previously requiring old Compact content to clear.
  product_contract: As soon as the typed `contextCompaction` marker starts, primary Conversation immediately begins a new round with that provisional marker. Its summary item follows and grows with live deltas; after completion, true subsequent tool/message/items continue below the marker and summary. Pre-Compact content, including an older committed boundary, is hidden from primary but remains durable for audit and typed rollback. Failure/cancel removes the provisional attempt and atomically restores the old committed primary view.
  invariants: no old or late pre-Compact item leaks under provisional; cells and entries/search/virtualization agree; retract restores the full old view; final preserves true post-Compact continuation; stable IDs, bounded memory and durable/model history remain unchanged.
  prohibited_paths: no final-only pruning, CSS hiding, durable deletion, text/hash/timestamp inference, duplicated backend events, new schema or state machine.
  regression_matrix: marker-start alone; summary-start and multi-delta; final plus post items; old committed plus second marker-start; failure/cancel; hydration; late old item; final reload/cold read; repeated Compact/search/virtualization.
  validation: Owner reports thread tests 314/314; combined thread/conversation/search/virtualization/presentation/Conversation component suites pass; production Vite build and diff check pass. Fixed reviewer completed four rounds, repaired three P1 findings (untimed late-old leak, interleaved marker/summary loss, prior provisional late-summary leak), and reports final P0/P1/P2=0. Worktree clean. PM inspected the three-file diff and accepted the single presentation-boundary change: latest typed marker owns primary projection immediately, exact summary identity avoids interleaving ambiguity, typed injectedContext is the conservative continuation anchor, and no durable/schema/backend state was added. PM merged with Git and repeated the combined focused suites plus production build successfully.
  commit: owner `012a23917a0af9b3b133a34ede2e3be55edf0174`; canonical merge `21ea9f440`
  pending_capsule_delivery: canonical `6a36e0555` or later

- id: renderer-startup-crash-rollback
  owner: /self/owner_dev
  reviewer: /self/owner_dev/reviewer
  checkout: /Users/bytedance/.morpheus/source_workspace-dev
  branch: `fix/renderer-startup-crash-rollback`
  task_type: high_priority_launcher_electron_recovery_bugfix
  depends_on: canonical `4fe499701`; installed fixed release `sha256:bb7cd83c333079cbf5084ba5d745d6035c95dd2c32d567a29d1224655206c2a9`; reuse existing previous/Seed rollback
  files: renderer fatal/crash boundary IPC, Electron webContents lifecycle, Launcher candidate failure/rollback bridge and focused tests
  base_commit: `4fe499701`
  status: canonical_validated_pending_capsule
  next_action: Include in the next complete Runtime Capsule after the `/telebot` title repair is merged and canonical-validated.
  evidence: Installed release `8835e699…` committed after payload registration but its renderer first frame entered the global crash boundary with a null-thread TypeError. Launcher did not mark the candidate failed or return to previous, leaving the client unusable. A later fixed release restored the UI, proving process registration/ready alone cannot cover renderer startup fatal.
  design_intent: Globally catch renderer fatal at Electron main. For any current-generation startup or steady-state fatal, first perform one controlled reload of the same release; a renderer healthy/mounted acknowledgement keeps the release, while a second fatal/load failure or failure to reach the existing bounded readiness deadline marks the release bad and feeds the existing previous-or-Seed rollback path. Use one generation-bound in-memory retry latch; do not introduce a health framework, schema, watchdog, polling or parallel selection state machine.
  invariants: stale/duplicate fatal cannot affect a newer launch; a successful one-shot reload does not rollback; a failed reload does rollback even after prior steady state; expected navigation/quit/restart is not failure; existing cooperative supervision, durable failure evidence, previous and Seed fallback semantics remain authoritative.
  prohibited_paths: no console-error rollback, error-text/component hardcoding, fixed sleeps, heartbeat/watchdog, manual control-file mutation, broad process kill or duplicated release rotation.
  regression_matrix: startup and steady-state React fatal/render-process-gone/did-fail-load; first reload success; reload fatal/load failure/readiness failure then previous or Seed rollback; stale and duplicate fatal; navigation/quit/restart; rollback failure/Blocked; normal startup.
  validation: Owner reports Electron/React focused tests 32/32, production Vite build, Node syntax, diff check, and Launcher previous/Seed fallback tests pass. Fixed reviewer reports final findings closed. Worktree clean. PM inspected the seven-file diff and accepted the minimal launch-identity-bound in-memory reload budget, typed fatal/healthy IPC, startup/steady-state fatal sources, readiness deadline, and existing requestFatalPayloadExit handoff; no release-selection schema or parallel rollback state machine was introduced. PM merged with Git; canonical Electron lifecycle tests 26/26, Node syntax checks, production build, and the two actual Launcher previous/Seed fallback tests pass.
  commit: owner `587502ac266bb761a0af3c249e6bb0f498cdbe9c`; canonical merge `6a36e0555`
  pending_capsule_delivery: canonical `6a36e0555` or later

- id: full-context-window-display
  owner: /self/owner_dev_2
  checkout: /Users/bytedance/.morpheus/source_workspace-dev-2
  branch: `fix/full-context-window-display`
  task_type: frontend_context_window_display_correctness
  depends_on: installed release `sha256:707451320cc821a06ebec4fcfe29b41ff27b418d7ba5d5da94505d45057d5969`; preserve raw-window Auto Compact trigger
  files: selected model/run-config context-window resolution, App-to-RightPanel wiring, context-usage focused tests
  base_commit: `6017a02761945f2755ffb08f6f4e496c1790a0da`
  status: installed_effective
  next_action: none
  validation: PM confirmed Auto Compact already calls `trigger(auto_compact_token_limit, model_info.resolved_context_window())`; its fallback 90% uses the full raw window. The 258.4K display is the runtime 95%-effective usage window reached when the client lacks a selected-model raw override after restart. Owner added raw catalog loading plus a pure resolver with explicit override > persisted exact model/provider catalog match > null runtime fallback. Fixed reviewer found one P2 where UI normalization dropped a hidden persisted model; owner retained raw catalog for resolution without changing picker filtering and added coverage. Final P0/P1/P2=0. Owner passed focused runConfig/contextUsage/RightPanel 115/115, production build and diff check. PM inspected the four-file diff, accepted the raw-catalog/picker separation, merged with Git, and repeated canonical focused tests 115/115, production build and diff check successfully.
  commit: owner `03a6ecff6b9985f5c88ae775898da5e8b58cd882`; canonical merge `ba1495370067f44c00a4f039ae7ca891fafa8fff`
  installed_failure: release `sha256:8835e6994ac2bf1b946ed4a7b40005f8dfebede941904c4924ea6dde13f68739` starts from source `4b3736578`; Launcher running with no pending selection/last failure, but renderer first frame throws `TypeError: Cannot read properties of null (reading 'model')` and enters the Root Worker crash boundary because `resolveModelContextWindow(null, ...)` reaches a non-null display-model helper.
  repair_validation: Owner added only an early null-thread return plus a populated-catalog/bootstrap-null regression. Fixed reviewer reports P0/P1/P2=0 and confirms no default-model guess or precedence change. Focused runConfig/contextUsage/RightPanel passes 116/116; production build and diff check pass.
  repair_commit: `285ce8dfd19d3c102bb49401e2e01041628e7a77`
  installed_delivery: release `sha256:bb7cd83c333079cbf5084ba5d745d6035c95dd2c32d567a29d1224655206c2a9`; source commit `9a5b3ceaac43a1f63ad76121aa699dd2641c369d`; Launcher selected/current/active running; renderer ready with console 0 errors/0 warnings; installed DOM shows `197.2K / 272K`.
  pending_capsule_delivery: none

- id: telebot-workspace-tab-title-repair
  owner: /self/owner_dev
  checkout: /Users/bytedance/.morpheus/source_workspace-dev
  branch: existing clean branch at `fcde2ee19`
  task_type: project_vs_chat_thread_label_contract_fix
  depends_on: merge and sync canonical Compact/crash commits first; installed `0feb6725…`
  files: authoritative project-vs-chat classification and shared Workspace/navigation thread label projection
  base_commit: pending post-merge canonical
  status: canonical_validated_pending_capsule
  next_action: Include canonical merge in the next complete Runtime Capsule and verify the installed `/telebot` Workspace tab displays the agent-path-derived label while Chat titles remain unchanged.
  validation: Owner confirmed thread 01a0c7ae-efa9-7ae1-af27-5b2becb39b0c has canonical agent_path /telebot but initialized SQLite title equals restart recovery prompt. Legacy extractor selected compact-segment first UserMessage; newer extraction restrictions do not clear an already initialized title. Workspace currently prioritizes thread.name, while localStorage stores only tab ID order. A proposed provenance repair was superseded by the user's authoritative product clarification: Project threads do not have title semantics at all, so persisted name contamination is irrelevant to display; Chat threads alone use title.
  product_contract: Every Project thread, including roots and subagents, displays the canonical agentPath-derived task label and ignores persisted thread.name. Chat threads continue to display title and preserve rename behavior. Cold load, live hydration and restart converge on the same label.
  prohibited_paths: no hardcoded `/telebot` or thread id, no title-text heuristic, no SQLite/schema/provenance migration, no clearing stored names, no localStorage-only patch, and no regression to Chat title/rename behavior.
  owner_validation: thread 315/315, systemNotification 3/3, RightPanel 77/77, production build and diff check pass; fixed reviewer reports no blocking findings; worktree clean.
  pm_validation: PM inspected the six-file diff and accepted reuse of `isProjectRootThread`/`isSubagentThread`, a single path-derived label resolver, full-path identity preservation, Chat title preservation, and no schema/data changes. Canonical combined focused suites pass 395/395; production build and diff check pass.
  commit: owner `826b29c7b9f53650254692aec31495d005ddca70`; canonical merge `58743284b`
  pending_capsule_delivery: canonical `58743284b` or later

- id: compact-summary-live-output-fix
  owner: /self/owner_dev_3
  checkout: /Users/bytedance/.morpheus/source_workspace-dev-3
  branch: `fix/startup-thread-list-recovery-latency` synced to canonical `fe63ddd21`
  task_type: high_priority_compact_live_projection_bugfix
  depends_on: canonical `fe63ddd21`; preserve committed Compact boundary ownership and typed failure/cancel rollback
  files: `apps/root-worker-prototype/src/lib/conversation.ts` and focused Compact live/reload projection tests; widen only with evidence
  base_commit: `fe63ddd21`
  status: installed_regression_followup_active
  next_action: The live delta fix remains installed, but its provisional primary-boundary regression is now tracked by `compact-provisional-replaces-primary`; do not declare the slice effective until that follow-up is installed.
  design_intent: Render the already-typed provisional summary as its deltas arrive, while allowing only committed Compact markers to supersede an older summary. Keep the existing producer/event accumulation path and repair the narrow client projection regression instead of adding protocol or persistence state.
  invariants: A provisional summary grows in real time; completion converges to one canonical marker+summary; an older committed boundary cannot hide the new provisional summary; failure/cancel retracts the provisional summary; reload/cold committed projection remains unchanged; repeated Compact stays bounded without duplicates.
  prohibited_paths: No fake timer/typewriter animation, polling, text parsing, raw marker inference, durable history mutation, new schema/state machine, or backend event duplication.
  regression_matrix: first Compact start/multiple deltas/final; second Compact while an older committed boundary exists; failure and cancellation after partial deltas; committed reload/cold read; repeated Compact without duplicate summary.
  validation: Prior read-only diagnosis traced installed source to cccba5b86. Backend typed summary start/delta/final and renderer accumulation remain wired; conversation.ts hid provisional summaries and let uncommitted markers enter the superseded set. User reconfirmed the installed failure on 2026-10-16. Owner made the bounded two-condition correction and added first-Compact multi-delta/final, old-committed plus new-provisional multi-delta/retract, and hydration/retract regressions. Fixed reviewer completed three rounds; after a stale hydration assertion repair, final P0/P1/P2=0 including the seven explicit prior-Compact semantic gates. Owner validation passed thread 313/313, conversation 88/88, production frontend build and diff check. PM inspected the two-file diff, merged with Git, and repeated canonical thread 313/313, conversation 88/88, production frontend build and diff check successfully.
  commit: owner `8471d08dadd291eb5bc982b9c04bdae28e6c36f2`; canonical merge `355e2b501e850cae0016d88e3a27e886ab344cfa`
  installed_delivery: release `sha256:707451320cc821a06ebec4fcfe29b41ff27b418d7ba5d5da94505d45057d5969`; source commit `6017a02761945f2755ffb08f6f4e496c1790a0da`; active launch `23943-1792132814642`; pending selection and last failure null; renderer/app-server paths inside artifact; Electron 37.10.3; console 0 errors/0 warnings.
  pending_capsule_delivery: none

- id: computer-use-window-bound-continuous-interaction
  owner: /self/owner_dev_2
  reviewer: /self/owner_dev_2/reviewer
  checkout: /Users/bytedance/.morpheus/source_workspace-dev-2
  branch: `fix/computer-use-window-bound-continuous-interaction`
  task_type: complex_computer_use_runtime_semantics_bugfix
  depends_on: canonical `6385abf5f0acedd37f30183aa928be9a3ead9726`; installed release `sha256:e200c0f4e505cb16d0b4b6cb8aae4d00cabad35c8fe33485f8c02efe85712d34`; preserve concise facts, stable helper identity and exact-window persistent-cursor work
  files: Swift Computer Use helper session/overlay lifecycle, target-window hit testing and input dispatch, JS/Electron manager only where installed/helper parity requires it, focused helper/overlay/MCP tests
  base_commit: `6385abf5f0acedd37f30183aa928be9a3ead9726`
  status: canonical_validated_pending_capsule
  evidence: Installed Firefox test showed logical `move` publishes a window-bound cursor, but raw coordinate `click` is rejected even while Firefox is frontmost; semantic AX press succeeds. User reports cursor is visible only during operations instead of continuously for the active session and that entering text for a background target can affect the foreground app.
  product_contract: While a Computer Use session targets a valid exact window, its virtual cursor/overlay remains continuously bound immediately above that window from session start/first established cursor until stop, target invalidation, minimization or explicit target switch. Foreground/background is observation and ordinary z-order only: it must not gate, branch or retarget action semantics. The same target-bound action path operates whether the target is frontmost or occluded. Pointer movement, hit-tested click/press and text entry are delivered only to the exact target window/control; background actions must never inject into or mutate the current foreground app. When the user returns to the target app, the cursor appears at its last logical position without a new action.
  design_intent: Make target window identity—not workspace activation—the sole authority for cursor lifetime and action routing. Reuse the existing session-owned logical cursor, exact-window overlay host and Accessibility resolution. Replace or block any global native-input path that can follow the current keyboard recipient; add target-bound coordinate hit testing/AX dispatch where the user-visible pointer workflow requires it. Keep normal macOS window ordering rather than introducing a global overlay.
  invariants: Real system cursor remains untouched; overlay is click-through and scoped to one exact non-minimized target window; app switching neither destroys/recreates logical cursor state nor changes the action recipient; target validation, unique hit testing, writability/pressability and stale-window checks remain fail-closed; foreground app text/content remains byte-for-byte unchanged during background target input; stop/close/minimize/target switch cleans or rebinds deterministically; concise default facts and explicit diagnostics contract remain unchanged.
  prohibited_paths: No foreground/frontmost gate for action eligibility or overlay lifetime; no `NSWorkspace` activation as a dispatch prerequisite; no activating/raising the target to make an action work; no global `CGEvent` keyboard/mouse injection for a background target; no system cursor warping; no global always-on-top overlay; no coordinate fallback that bypasses exact-window AX ownership; no fake pointer animation disconnected from the dispatched target; no CSS/client-only concealment; no broad new state machine when existing session/window facts suffice.
  expected_implementation: First reproduce cursor disappearance and foreground-input leakage on the installed/helper-equivalent path. Trace move/click/type/setText and overlay reconciliation through Swift helper plus JS/Electron parity. Keep one session-owned cursor/host alive across idle periods and workspace activation changes. Resolve coordinate clicks by exact-window-local AX hit testing and dispatch only to a verified descendant/control; bind subsequent text entry to the verified writable target or use direct AX value mutation, never the ambient focused application. If a general key action cannot be made target-bound safely, return a typed unsupported result consistently in foreground and background instead of injecting globally.
  regression_matrix: session start before/after first move; idle persistence without new action; Firefox foreground→Morpheus→Firefox and inverse transitions; same move/click/text sequence in both visibility states; coordinate hit on button, writable input and non-actionable area; text into background Firefox while a sentinel field in Morpheus is focused; foreground sentinel remains unchanged; target window move/resize; occluded/minimized/closed/stale/switched target; ambiguous hit/writable/pressable failures; stop/restart; concurrent sessions; real system cursor unchanged; concise/diagnostic facts; stable helper installed-path equivalence.
  next_action: Build a complete Runtime Capsule from canonical main, full restart, then repeat installed activation/minimize/deminimize/close/stop and exact-window dispatch acceptance.
  validation: Original dispatch/identity implementation remains intact. Follow-up adds one desktopCapturer zero-thumbnail WindowServer barrier for activation/deminimize, a per-session exact AXWindow lifecycle observer for minimize/deminimize/move/resize/destroy, and O(1) owner leases preventing stale stop/replacement/switch/EOF callbacks from mutating the current host. Independent fixed-reviewer result P0/P1/P2=0. Owner real WindowServer harness: activation 10/10 with five consecutive above-target samples, minimize removes target/host, deminimize restores without a new action, close cleans only the exact test window, old stop is skipped after owner switch, EOF cleans, and system cursor is unchanged. Canonical main passes overlay 53/53, native/Swift 12/12, manager 133/133 and MCP 36/36.
  commit: original owner `e8bb435d3`; original canonical merge `8f9a1e1f64ff8b90e63413a0d5d64955cbab5c49`; lifecycle owner `5d08be653528f0d6b42dd48bb17d2f2661d02fd8`; lifecycle canonical merge `f5a403794a2a0fed80daec694b087f39fa903093`
  installed_recheck: Session pm-cursor-recheck background move(800,500), activation of Firefox, >1s delay: first desktop observation seq5 lacked cursor; second seq6 displayed cyan cursor without intervening action. Observation reconciliation currently repairs the missing overlay; activation alone is insufficient. A real WindowServer harness disproved one setImmediate as a sufficient barrier (2/10 correct ordering) and validated one desktopCapturer window-source enumeration round-trip followed by exact moveAbove (10/10). The same harness proved minimizing Firefox can leave the overlay on-screen, so PM requires this slice to add the smallest exact-target AXWindow lifecycle watcher for minimize/deminimize/destroy cleanup and rebind; deferring it would violate the original deterministic minimize/close invariant. Both test sessions stopped with visible=false; Morpheus returned to foreground.
  pending_capsule_delivery: required after activation/rebind follow-up is implemented, reviewed and merged

- id: run-config-thread-overrides-not-persisted
  owner: /self/owner_dev
  reviewer: /self/owner_dev/reviewer
  checkout: /Users/bytedance/.morpheus/source_workspace-dev
  branch: `fix/run-config-thread-persistence`
  task_type: frontend_backend_thread_configuration_persistence_bugfix
  depends_on: canonical `6385abf5f0acedd37f30183aa928be9a3ead9726`; installed Run Config output-speed slice `d86882946`; preserve existing typed model/provider/reasoning/serviceTier transport
  files: Run Config apply/read projection, thread/session durable configuration ownership and focused frontend/Electron/app-server/thread-service tests; schema only if owner proves no existing durable thread fact can represent the overrides
  base_commit: `6385abf5f0acedd37f30183aa928be9a3ead9726`
  status: installed_effective
  evidence: User reports that selected model, reasoning effort and output speed apply during the live session but revert to default after Runtime restart. The installed Run Config slice explicitly used a current-thread runtime overlay and did not establish restart persistence.
  product_contract: Applying Run Config atomically updates and durably persists the current thread's model identity/provider, reasoning effort and output-speed/service-tier override. Reload, cold thread reopen and full Runtime Capsule restart restore the exact supported selection before rendering the picker and before the next turn is submitted. New threads and other threads retain their own defaults/overrides.
  design_intent: Give one authoritative thread-scoped durable configuration fact to both live runtime and cold restore, reusing existing thread/session metadata or persisted config/events. Apply success must mean the durable write and live runtime update agree; read/hydration must not reconstruct selection from transient React state or global defaults.
  invariants: The three fields commit or roll back atomically; provider identity stays coupled to model; explicit default/null values remain distinguishable from missing/unknown state; the next turn after restart uses the restored values; cancel and failed apply do not mutate durable or live state; one thread cannot change another or global config; unsupported catalog changes are surfaced and reconciled without silently overwriting the durable selection; native/external provider capability boundaries remain valid.
  prohibited_paths: No localStorage-only persistence; no UI-only cache; no global config mutation for a thread override; no inference from last assistant/model text; no independent writes that can persist a mixed triple; no resetting to defaults while async thread/read or model/list is still loading; no new schema/state machine if an existing durable thread configuration boundary suffices.
  expected_implementation: Trace Run Config Apply through renderer/preload/Electron/app-server to the live turn configuration and trace thread/read/start/resume/cold restore. Reuse the narrowest existing durable thread metadata/config command, make its acknowledgement authoritative, then hydrate the picker/runtime from the same fact. Add a real restart/cold-read test, not only component remount coverage.
  regression_matrix: model-only, reasoning-only, tier-only and all-three Apply; explicit null/default; reload; thread switch away/back; cold app-server restore; full runtime restart-equivalent reconstruction; next turn request carries restored triple; concurrent Apply and stale response; cancel/failure rollback; model removed or tier unsupported after restart; two threads with different selections; new thread defaults; native/external provider paths.
  next_action: No further mutation of the user's Run Config. UI Apply at 2026-10-16T05:01:01Z persisted `gpt-6-astra/openai/high/priority` atomically; second complete restart restored picker and thread/read four fields, and next turn_context used gpt-6-astra/high. At 05:06:40Z a newer config `gpt-5.6-sol/openai/low/priority` appeared during PM restoration draft; PM stopped config manipulation to preserve latest selection. Explicit clear is covered by canonical regression tests, not additionally exercised on the user's latest installed selection. Thread is `01a08b3c-f5de-7ae3-99e3-b72f4f0a6c7b`.
  validation: Owner proved the old Apply path only updated renderer/Electron transient maps and next-turn overrides. The fix introduces one atomic `ThreadRunConfigUpdated` rollout fact, one `thread/runConfig/set` RPC, one nullable JSON SQLite projection and one session write path serialized with turn configuration changes. Rollout remains authority; three native resume/cold-materialization paths hydrate from latest history before live creation, and normal thread/read reuses that history scan. Apply acknowledgement follows durable append/flush and live commit; UI publishes committed selection only after acknowledgement and blocks all send paths while pending. Fixed reviewer found and owner repaired five initial P1s, stale live creation before rollout hydration, explicit reasoning clear, normal-read duplicate scan, exhaustive non-display consumers and mechanical wiring; final P0-P3=0. Owner and canonical main passed full app-server restart E2E 1/1 with deliberately stale SQLite, blocking-append concurrency, persistence failure, thread-store atomic patch, app-server resume merge, protocol display exclusion, rollout model-context exclusion, focused Electron/UI tests and a non-release app-server build. Task Rust files pass targeted rustfmt and diff check. State crate focused lib test remains blocked by 107 pre-existing unrelated compilation errors; production state code compiled through the app-server build.
  commit: owner `5e11bef8cbe1ad3ccf17cdeee493112b85cc025d`; canonical merge `784524905280ca0890b28ca0587004a68cd53578`
  pending_capsule_delivery: none

- id: init-context-instructions-source-separation
  owner: /self/owner_dev_2
  reviewer: /self/owner_dev_2/reviewer
  checkout: /Users/bytedance/.morpheus/source_workspace-dev-2
  branch: `feat/init-context-instructions-sources`
  task_type: runtime_initial_context_instruction_loading_change
  depends_on: canonical `4f926e628f044d59f10a8a0762ea2153405abc6a`; independent of active Compact boundary work in owner_dev
  files: thread-service instruction discovery/assembly, context-manager contextual user wrapper/parser, init-context snapshot and app-server/thread-service focused tests; frontend presentation only if typed section labels require it
  base_commit: `4f926e628f044d59f10a8a0762ea2153405abc6a`
  status: installed_effective
  evidence: Current `AgentsMdManager` merges `config.user_instructions`, configured `instruction_files`, and every direct regular file under `MORPHEUS_HOME/instructions` into one string, then `UserInstructions` renders the whole payload as `# AGENTS.md instructions for <cwd>`. Project `.morpheus/instructions/` is not an independent auto-discovered source group. This mislabels non-AGENTS instruction files and obscures source ownership.
  product_contract: Init context uses the generic visible name `instructions`, not `AGENTS.md`, for its aggregate instruction surface. Runtime independently discovers and reads three source classes: applicable hierarchical `AGENTS.md`/override files, direct regular non-hidden files under the user config directory `MORPHEUS_HOME/instructions/`, and direct regular non-hidden files under each relevant project config directory `.morpheus/instructions/`. The three classes retain deterministic order, clear precedence, source metadata and one bounded instruction budget.
  design_intent: Separate discovery/ownership before rendering instead of only renaming the old combined heading. Reuse existing config-layer project roots and AGENTS hierarchy semantics; add the smallest typed internal source grouping necessary for deterministic assembly and display. Keep one model-visible instruction contract and avoid duplicate inclusion when an auto-discovered file is also named in legacy `instruction_files`.
  invariants: Direct prompt instructions still outrank file instructions; deeper AGENTS files retain hierarchical precedence; user/project instruction directories load only direct ordinary non-hidden files in stable filename order; disabled/untrusted project layers cannot read outside their project config/root boundary; startup, resume, child spawn, fresh Compact and cold reload converge; persisted init context remains parseable and visible; existing total byte budget and truncation remain bounded.
  prohibited_paths: No heading-only rename while sources remain conflated; no recursive instruction-directory crawl; no arbitrary project filesystem scan; no duplicate file injection; no reading symlink escapes or disabled-layer out-of-repo paths; no client-side reconstruction of source groups; no breaking legacy persisted `# AGENTS.md instructions for` parsing without compatibility.
  regression_matrix: root and nested AGENTS/override precedence; user-only, project-only and all-three-source startup; stable filename order; hidden file/directory/nested directory skip; duplicate explicit/auto source; missing/empty dirs; budget truncation across groups; enabled and disabled project layers; symlink/path escape; resume/child spawn/fresh Compact/reload; legacy persisted marker compatibility; thread/start `instruction_sources` contains the exact loaded files without duplicates.
  next_action: none
  validation: PM rejected the initial roughly 40-file new typed-schema propagation. Owner narrowed to the existing `Option<String>` contract and loader/marker/refresh boundaries. Reviewer found and owner repaired logical-symlink cwd, target-filesystem path I/O, optional-directory local degradation, external native-only composer use, external idle-unload Running race and a fixture panic. Existing `session_layers` preserves SessionFlags instructions for external running resume without a new instruction snapshot schema. Fixed reviewer closed 1 Blocker, 1 High and 2 Medium findings, then reports no remaining findings. Owner reports agents_md 29/29, contextual marker 12/12, focused config/reload/Compact/external start-running tests and debug app-server build pass. PM required real lifecycle coverage; follow-up tests now exercise the production watcher loop with paused time and real ThreadStateManager, proving Running retries after a full delay, non-Running unloads once, pending dedupe and subscription-race preservation; 3/3 pass and debug build passes. PM accepted source ordering, canonical dedupe, one budget, generic+legacy marker compatibility, provider-neutral live authority and fail-safe external unload semantics. Git merge to canonical was conflict-free. Canonical rerun passed agents_md 29/29, contextual marker tests, config layer replacement 2/2, external idle-unload 3/3 and debug app-server build. Installed restart injected the generic `# Instructions for` marker with user-level `Inter-Agent Tool` and project instructions while the persisted legacy AGENTS section remained readable.
  commit: owner `ade7d9ffd940f5f8693e7ae5a267790fb9d7a860`; lifecycle tests `c69b87b6ac233e514cd281b03de753d1d27f7b9a`; canonical merge `1621ca0e1`
  pending_capsule_delivery: none; installed in `sha256:e200c0f4e505cb16d0b4b6cb8aae4d00cabad35c8fe33485f8c02efe85712d34`

- id: compact-post-summary-stale-previous-turn-item
  owner: /self/owner_dev
  reviewer: /self/owner_dev/reviewer
  checkout: /Users/bytedance/.morpheus/source_workspace-dev
  branch: `fix/compact-post-summary-stale-item`
  task_type: high_priority_compact_boundary_semantics_bugfix
  depends_on: canonical `9fee37b9fe`; preserve installed latest-Compact primary projection, stable marker/summary identity and bounded client memory
  files: Compact typed event/turn ownership and root-worker thread/conversation boundary projection; focused Rust/frontend live/reload tests
  base_commit: `9fee37b9fe`
  status: installed_effective
  evidence: User observed one item from the previous logical turn remaining directly below the new Compact summary. Current frontend `latestContextCompactionBoundary` and `pruneThreadToLatestCommittedCompaction` slice the marker-owning turn at the marker index and retain every later item. App-server `prune_turns_to_latest_compaction_boundary` does the same, and the regression `compact marker keeps same-turn and later-turn entries after the boundary` explicitly encodes this broad retention. Therefore an old item that real-time delivery or hydration merges after the marker is misclassified as post-Compact content.
  product_contract: A completed Compact replaces all content belonging to the pre-Compact logical history. The primary Conversation starts with exactly the latest marker and canonical summary, followed only by items definitively created by the post-Compact continuation or later user turns. No prior-turn message/tool/notification may remain below the summary merely because it shares the marker-owning turn or arrived later.
  design_intent: Repair logical boundary ownership at the narrowest typed runtime/projection layer. Prefer correcting authoritative ordering/provenance with existing turn/item facts so clients can slice deterministically; only add a typed fact if owner proves current facts cannot distinguish old late delivery from true post-Compact output. Live and reload must converge.
  invariants: Stable `<compact-id>` and `<compact-id>:summary` adjacency; provisional Compact rollback; bounded client state; true post-Compact tool/message output; active command tail; loaded live authority and cold persisted authority; provider parity; durable audit/model history remain intact.
  prohibited_paths: No CSS/DOM hiding; no text/hash/timestamp/index guess; no blanket removal of all same-turn suffix items; no deletion/mutation of durable history; no client merge of persisted and live truth; no new schema/state machine without evidence; do not conflate this with the already identified legacy duplicate-summary alias.
  regression_matrix: prior-turn assistant/tool item delivered before marker, late-delivered after marker and hydration-reordered after marker; true post-Compact assistant/tool item in the owning turn; later user turn; provisional start/multi-delta/completion/failure/retraction; live second Compact; reload/cold read; active command tail; repeated Compact; provider-neutral native/external paths.
  next_action: none
  validation: Original owner validation passed but PM rejected timestamp inference and unexplained three-state expansion. Rework removes timestamp proof, makes missing/same-turn-different-boundary cases fail closed, merges committed identity+tombstones into one atomic state plus one typed pending-attempt state, and adds later-timestamp, different-boundary, unknown/empty turn-ID/rebind regressions. Fixed reviewer found and owner repaired same-turn, unknown-turn and empty-ID issues, then reports final P0-P3=0. PM re-inspection confirmed no remaining timestamp ownership path and accepted the two-state typed design. Rework focused frontend passes; thread-history compaction 19/19; app-server compaction 22/22; production frontend build and debug app-server build pass; scoped formatting/diff check pass. Git merge to canonical was conflict-free. Canonical rerun passed thread-history compaction 19/19, app-server compaction 22/22 and the production frontend build. Installed live `thread/read` contains two projected turns; the Compact turn begins exactly with marker, canonical summary and typed `InjectedContext`, with no pre-Compact item between them.
  commit: owner base `cccba5b86`; threshold `1aa294d65`; boundary rework `fa3daca9dc`; canonical merge `6bf37a65e`
  pending_capsule_delivery: none; installed in `sha256:e200c0f4e505cb16d0b4b6cb8aae4d00cabad35c8fe33485f8c02efe85712d34`

- id: compact-model-context-ninety-percent-threshold
  owner: /self/owner_dev
  reviewer: /self/owner_dev/reviewer
  checkout: /Users/bytedance/.morpheus/source_workspace-dev
  branch: `fix/compact-context-window-threshold`
  task_type: compact_trigger_contract_correction
  depends_on: `compact-post-summary-stale-previous-turn-item` because both modify Compact turn/runtime tests in the same fixed checkout
  files: compact-service trigger policy, model/thread-service context resolution, config/schema cleanup as required, Context Window Used denominator and focused Rust/frontend tests
  base_commit: canonical `440abe598` plus the preceding owner_dev Compact boundary commit after merge
  status: installed_effective
  evidence: Canonical `AutoCompactPolicy::trigger` currently derives `ceil(auto_compact_token_limit × ratio)` and returns no trigger when that optional limit is absent. Installed `model/list` reports GPT-5.6-Sol `contextWindow=272000` and `autoCompactTokenLimit=null`, while the user repeatedly observes Compact around 70% in the client. This violates the requested visible single-threshold semantics.
  product_contract: Normal automatic Compact uses a positive model/provider/config `auto_compact_token_limit` directly as its absolute trigger when present. When absent, it triggers at `ceil(model context_window × model_auto_compact_ratio)`, whose default ratio is `0.90`. Manual Compact and typed context-window-exceeded recovery remain independent.
  design_intent: Give the model-supplied explicit threshold first-class precedence while making missing metadata deterministic. Preserve one resolved absolute trigger per turn: explicit absolute limit, otherwise context-derived threshold. Never multiply an explicit `auto_compact_token_limit` by the ratio a second time.
  invariants: Exact `>=` boundary; one ceil rounding; model override and run-config context selection propagate consistently; pre-turn and mid-turn checks reuse the same trigger; model downshift remains safe; manual Compact and provider context-window recovery remain available; no heuristic soft window, activity score or cooldown returns.
  prohibited_paths: No multiplying explicit `auto_compact_token_limit` by ratio; no UI-only relabeling; no hard-coded token count; no silent zero/negative limit acceptance; no removal of context-window-exceeded recovery.
  regression_matrix: explicit limit 200000 triggers at 200000, not 180000; missing limit plus context 272000 triggers at 244800 and not 244799; global/per-model override precedence; context override; model switch/downshift; pre-turn and mid-turn follow-up; no/invalid context metadata; manual Compact; provider ContextWindowExceeded recovery; native/external provider model metadata paths.
  next_action: none
  validation: Owner reports compact-service-api 6/6, config-service auto_compact 7/7, model-service precedence and thread-service auto_compact focused tests, debug app-server build, production frontend build, formatting and diff check pass. Reviewer required and received a real catalog→global→per-model precedence fixture, then reports final P0-P3=0. PM inspection confirmed `AutoCompactPolicy` uses a positive explicit limit directly, falls back to `ceil(resolved_context_window×ratio)`, preserves exact `>=`, validates nonpositive config limits, and leaves manual/ContextWindowExceeded paths intact. Git merge to canonical was conflict-free. Canonical compact-service-api rerun passed 6/6, including exact 200000 and 272000→244800 boundaries. Installed model/list reports GPT-5.6-Sol `contextWindow=272000` and `autoCompactTokenLimit=null`, selecting the verified fallback threshold `244800`.
  commit: owner `1aa294d65`; canonical merge `6bf37a65e`
  pending_capsule_delivery: none; installed in `sha256:e200c0f4e505cb16d0b4b6cb8aae4d00cabad35c8fe33485f8c02efe85712d34`

- id: run-config-output-speed-service-tier
  owner: /self/owner_dev
  reviewer: /self/owner_dev/reviewer
  checkout: /Users/bytedance/.morpheus/source_workspace-dev
  branch: `feature/run-config-output-speed`
  task_type: frontend_model_service_tier_selection
  depends_on: canonical `396b1f38a15638e8e6a8b45662d3f255375f5afa`; existing typed `model/list.serviceTiers`, thread/session `serviceTier` and provider request path
  files: Root Worker RunConfigPicker, run-config model normalization/types, current-thread runtime overlay/apply path, focused frontend/Electron tests; no new backend field
  base_commit: `396b1f38a15638e8e6a8b45662d3f255375f5afa`
  status: installed_effective
  product_contract: The existing Run Config picker lets the user choose output speed only when the selected model's `model/list.serviceTiers` advertises supported tiers. Each option uses server-provided name/description and applies to the current thread's subsequent turns. Models without tiers show no speed control.
  design_intent: Extend the existing model+reasoning picker and existing typed service-tier transport end to end. Treat `serviceTiers` as authoritative; deprecated `additionalSpeedTiers` may be accepted only as bounded compatibility input if needed, never as the primary UI contract. Do not hard-code provider-specific tier names.
  interaction_contract: Entry remains the Run Config trigger. Opening loads model/list; selecting a model updates reasoning and output-speed options. Preserve the current tier only when supported by the new model, otherwise fall back to standard/default (`null`) with concise feedback. Apply is one atomic model/reasoning/speed change, disabled while sending; cancel leaves runtime unchanged; load/apply errors preserve the prior selection. Trigger summary should expose the active tier when non-default.
  invariants: Explicit thread model/reasoning/tier overrides remain scoped to later turns; default/null tier remains representable; switching unsupported models never sends an invalid tier; model provider identity stays part of selection; current model fallback remains usable; new-thread serviceTier path is unchanged; backend/provider validation remains authoritative.
  prohibited_paths: No hard-coded `priority`/speed catalog; no new page or duplicate model picker; no use of deprecated `additionalSpeedTiers` when typed `serviceTiers` is present; no silent retention of an unsupported tier; no backend schema expansion; no global config mutation when applying to one thread.
  regression_matrix: model with multiple service tiers; model with none; server-provided name/description; current supported tier preserved; switch to unsupported tier resets to null with feedback; apply payload/runtime overlay/next turn includes tier; cancel/error rollback; current model missing from catalog; keyboard/ARIA; model/reasoning existing behavior.
  next_action: none for installed UI; optional real Apply/turn remains intentionally unsent to avoid mutating an unrelated thread
  validation: Owner commit uses typed `serviceTiers`, preserves unknown/null/non-null semantics, atomically applies model/provider/reasoning/tier with exact rollback, gates same-thread concurrent Apply, and passes focused TS/React, 35 Electron tests, Prettier, production build and diff check. Fixed reviewer found and owner repaired rollback and stale-failure concurrency bugs; final P0/P1/P2/P3=0. PM design acceptance passed and Git merge was conflict-free. Canonical combined validation: Electron 88/88, frontend 358/358, production build and diff check pass.
  commit: owner `06251b60fa9d75a927f87428d1b265eedbb6c52f`; canonical merge `d86882946`
  pending_capsule_delivery: none; installed in `749288c3...`

- id: startup-thread-list-blocked-by-restart-recovery-fanout
  owner: /self/owner_dev_3
  reviewer: /self/owner_dev_3/reviewer
  checkout: /Users/bytedance/.morpheus/source_workspace-dev-3
  branch: `fix/startup-thread-list-recovery-latency`
  task_type: urgent_installed_bootstrap_hydration_regression
  depends_on: canonical archive-removal merge `396b1f38a15638e8e6a8b45662d3f255375f5afa`; installed release `sha256:6518804c58b6695240db6461ec9898104a028acd11c554600f1a49770ec8b22f`; preserve durable restart recovery liveness and occurrence dedupe
  files: Electron bootstrap orchestration, restart recovery fanout scheduling/status delivery, backend-owned semantic thread/list lifecycle projection and focused Electron/frontend/Rust tests
  base_commit: `396b1f38a15638e8e6a8b45662d3f255375f5afa`
  status: installed_effective
  product_contract: Project/thread metadata must render promptly after app-server readiness and must not wait for full `thread/read` recovery scans. Restart recovery remains durable, automatic, observable and capable of focusing/resuming the eligible thread after the list is visible. A thread with authoritative unfinished work before restart must not be projected as Done merely because the new runtime has not loaded/recovered it yet. `thread/list` must never expose `NotLoaded`; load/cold/live selection is a backend implementation detail.
  design_intent: Keep `thread/list(useStateDbOnly=true)` as the lightweight first-paint authority and move expensive recovery reconciliation off the renderer bootstrap critical path. Make backend list projection return only semantic lifecycle state derived from durable facts plus live overlay, while thread read/resume transparently owns loading. Reuse the existing occurrence/state-store dedupe, persisted lifecycle facts and background retry machinery; do not invent a second recovery state machine. Preserve unfinished Active/Waiting/recovery-pending semantics across restart until recovery or an authoritative terminal transition.
  problem_model: Installed self-debug after restart `call_8b0b13388c2b413ca01549619a89bc8c` held the renderer at `0 projects · 0 chats` for roughly two minutes. Electron `codex:bootstrap` obtains an initial metadata list but then synchronously awaits loaded-only fanout, listed-thread fanout, a second list and another fanout. Each fanout can serially invoke `thread/read(includeTurns=true)` across candidates before returning the list to React. The user also observed that threads which were not Done before restart were projected as Done afterward, indicating that restart-loss of live runtime / `notLoaded` fallback is incorrectly erasing durable unfinished-work semantics before recovery.
  invariants: Metadata list remains state-DB-only plus live lifecycle overlay and emits zero `NotLoaded`; recovery occurrence is delivered at most once per eligible thread; retryable restart recovery is not dropped or converted to terminal/manual retry; completed/Done threads are not resumed; restart-pending unfinished threads do not become Done solely because backend has not loaded them; recovery focus/selection cannot overwrite a newer explicit user selection; current thread/read live authority remains unchanged; load/cold/live selection stays backend-owned.
  prohibited_paths: No weakening/removing restart recovery; no client-side persisted/live merge; no full-history work before first metadata paint; no arbitrary fixed sleep; no CSS/loading/status-text workaround; no frontend normalization that merely renames `NotLoaded`; no blanket mapping of all legacy NotLoaded threads to Active; no duplicate recovery prompts; no new broad schema/state machine without evidence.
  regression_matrix: cold normal launch without pending recovery; restart with Active and Waiting(command/child/event) threads plus many truly Done threads; loaded thread absent from persisted list; recovery read slow/failing while metadata list still appears and unfinished status remains non-Done; occurrence dedupe across immediate/background retries; user selects another thread before recovery focus arrives; systemError/retryable and user-cancelled threads; root/subagent lifecycle; legacy persisted missing/NotLoaded input compatibility with zero NotLoaded output; second list/refresh does not flash unfinished threads back to Done; app-server unavailable/error; installed self-debug timing/status sequence and console.
  next_action: none
  validation: Owner moved recovery off the bootstrap critical path, projects cold list/read to semantic lifecycle with no product NotLoaded, preserves durable Active/Waiting/SystemError across graceful restart, and skips Done recovery reads while retaining occurrence dedupe and retry. Focused Rust, Electron and 341 frontend tests, debug app-server build, production frontend build and diff check pass. Fixed reviewer final P0/P1/P2=0. PM design acceptance passed and Git merge auto-resolved the shared main/types files without conflict. Canonical combined validation: Electron 88/88, frontend 358/358, four targeted Rust lifecycle/list/restart tests, debug app-server build, production build and diff check pass. Broad `thread_list` has two unrelated pre-existing assumption failures (external root agent_path and retrying mock response exhaustion); the modified pagination and lifecycle cases pass individually.
  commit: owner `b2168ee1d49828ea86f92e5132528e4259627311`; canonical merge `09db17038`
  pending_capsule_delivery: none; installed in `749288c3...`

- id: computer-use-facts-default-result-too-verbose
  owner: /self/owner_dev_2
  reviewer: /self/owner_dev_2/reviewer
  checkout: /Users/bytedance/.morpheus/source_workspace-dev-2
  branch: `fix/computer-use-facts-default-compact`
  task_type: computer_use_user_visible_protocol_bugfix
  depends_on: canonical `396b1f38a15638e8e6a8b45662d3f255375f5afa`; preserve installed target-bound action, safety, audit and persistent-cursor semantics
  files: existing JS projection plus `apps/root-worker-prototype/electron/computerUseMacNative.swift`, native/helper tests, and the existing stable-helper installation/selection boundary
  base_commit: initial JS slice `396b1f38a15638e8e6a8b45662d3f255375f5afa`; Swift installed-path follow-up `d136ac2fddeb7cbf356b646e9c671c6122139f2e`
  status: installed_effective
  product_contract: Default `computer-use-facts-v1` results contain only the typed facts needed to understand and continue the operation. Full observation, helper, overlay and audit internals appear only with explicit `includeDiagnostics=true`; screenshot data remains explicit opt-in.
  design_intent: Make the default structured payload itself concise by tool kind instead of constructing a broad evidence tree and relying on an 1800-byte emergency trimmer. Keep one authoritative facts protocol and a small hard budget only as a final guard.
  invariants: Preserve actionable permission/policy/error reasons, target identity, bounded find matches, act execution/recipient proof, image opt-in, safety gates, background target behavior, internal audit and persistent cursor.
  prohibited_paths: No UI/CSS-only folding, no default fullResult, no removal of structuredContent, no action-semantics change, and no random byte trimming as the primary projection.
  regression_matrix: permissions/start/observe/find/act/stop; success/blocked/error/background; zero/one/many matches; diagnostics false/true; screenshot false/true; no duplicate app/window/rect/proof in default results; default byte-size assertions.
  next_action: none for concise facts; persistent cursor foreground visual acceptance remains tracked separately
  validation: The JS owner slice replaced the broad evidence tree with tool-specific whitelist projections and retained a 1200-byte UTF-8-aware emergency cap; canonical JS MCP 35/35 passed. Installed release `dee6b41d...` then disproved end-to-end effectiveness because app-server launches the stable Swift helper. Follow-up owner commit adds six tool-specific Swift projections, strict per-call screenshot opt-in, UTF-8-aware 1200-byte fallback, and makes helper equivalence include the current Capsule payload path so existing verified staging/signing/shutdown/atomic replacement/rollback runs when the stable helper still points at an old release. Fixed reviewer closed screenshot-state leakage, production-sequence fixture and fallback preservation/budget issues, then approved with no blockers. Owner and canonical runs pass native helper 9/9, artifact update 40/40 and app-server environment 58/58; debug app-server build and diff check pass. PM merged as canonical `6e2bc33f9`. Installed release `749288c3...` refreshed the stable helper without changing its bundle identifier; its payload marker points to the new Capsule and its MCP process is a child of the new app-server. Real default permissions/start/observe/find/act/stop results omit helper paths/PID/signing details/window bounds; diagnostics true exposes fullResult; screenshot true emits image and the next omitted/false call emits none; Accessibility remains trusted and Screen Recording granted.
  commit: initial owner `9cc89921c7`; canonical JS merge `c994a6553`; Swift/helper follow-up owner `9c1bca1999`; canonical merge `6e2bc33f9`
  pending_capsule_delivery: none; installed in `749288c3...`

- id: compact-client-memory-bounded-after-commit
  owner: /self/owner_dev_3
  reviewer: /self/owner_dev_3/reviewer
  checkout: /Users/bytedance/.morpheus/source_workspace-dev-3
  branch: `fix/compact-client-memory-bounded`
  task_type: frontend_compact_memory_and_lazy_history_semantics
  depends_on: canonical `16b4ca00e`; existing typed Compact start/commit/retraction semantics from `39f6c93fa`; no dependency on restart-recovery files
  files: frontend thread snapshot ownership, primary Conversation Compact projection, existing lazy Compact detail read path, focused frontend tests; backend API only if the existing segmented/history read cannot supply explicit audit details
  base_commit: `16b4ca00e0e8baddebd691caefca603f74459e6a`
  status: installed_effective_pending_live_cursor_acceptance
  product_contract: A provisional Compact marker immediately switches primary presentation but does not destroy rollback data. Only after the same Compact is authoritatively completed/durably committed may the client drop all pre-boundary turns/items from primary in-memory state. The primary Conversation shows only the latest Compact boundary and subsequent items; it must not expose an Archived conversation control, expansion, loading/error state or history replay.
  design_intent: Bound renderer memory with one small primary live snapshot. Preserve durable backend history as an internal durability/audit fact, but do not surface or load it through Conversation. Remove the now-unwanted lazy archived-history UI and request plumbing rather than hiding it with CSS or retaining dead state.
  invariants: Compact failure/cancel before commit restores the old Conversation; completed marker plus stable `<compact-id>:summary` remains visible; post-Compact live items and active commands remain ordered; repeated Compact keeps memory bounded to the latest boundary; loaded live authority and Chat hydration guards remain intact.
  prohibited_paths: No pruning on marker start; no deletion/rewrite of durable rollout/history; no text/hash/timestamp inference; no hidden full-history copy in React state/cache; no Archived conversation affordance hidden only by CSS; no unused lazy-history state/request IPC retained without another consumer.
  regression_matrix: provisional start and multi-delta summary; commit-time pruning; failure/cancel retraction; repeated Compact; same-turn pre-marker items; active command tail; tab switch/reselect; reload/cold read; absence of archived-history UI/request; large pre-Compact history memory/state cardinality; Chat/Project parity.
  next_action: Run canonical focused validation at merge `396b1f38a15638e8e6a8b45662d3f255375f5afa`, build/restart a complete Capsule and verify installed absence while retaining the bounded latest-Compact primary snapshot.
  validation: Initial delivery passed 512 focused tests, production frontend build, Prettier and diff check, but PM blocked merge on provisional live snapshots being pruned without a completion proof. Follow-up `115cc6587` removes generic marker-derived commit inference, gates destructive pruning/counting on matching typed completion with a monotonic timestamp, applies conversation-epoch rejection to initial/unloaded authoritative reads, and adds production Rust live-read projection coverage proving provisional started markers retain old items. Fixed reviewer final P0/P1/P2=0. PM design inspection accepted the existing-boundary implementation and canonical focused frontend/Rust/build validation passed after merge. Installed release `52f121ed...` proved primary memory bounding and exposed the now-cancelled archive UI. User then explicitly required deleting it and related code. Owner commit `f20495552c` removes Compact details/archive rendering, Panels lazy state/cache, helper/tests, Electron IPC/preload/type, archive search/virtualization/presentation recursion and CSS while retaining Rust/runtime durable replacement history. Fixed reviewer final P0/P1/P2/P3=0. Owner reports all affected frontend suites, preload 3/3, production build, targeted Prettier, diff check and zero target-symbol residue pass; worktree clean. PM design acceptance confirmed this is real capability deletion rather than CSS/flag hiding and merged it through Git as canonical `396b1f38a`.
  commit: owner base `ce46b1abd78367dc325374438419e17ed6f74106`; owner follow-up `115cc6587`; canonical Compact merge `6a8ed206d0f0c93e8336dfe7b62a9316ac63858a`; archive-removal owner `f20495552c`; canonical archive-removal merge `396b1f38a15638e8e6a8b45662d3f255375f5afa`
  installed_evidence: Release `52f121ed...` proves the primary snapshots are bounded (`/self/owner_dev` one turn/35 items after 14 compactions; `/self/owner_dev_3` one turn/131 items after 10 compactions). Installed UI still exposes `Archived conversation`; user explicitly removed that surface from the product contract.
  pending_capsule_delivery: required after archived-conversation removal merge

- id: installed-chat-selection-hydration-stuck-loading
  owner: /self/owner_dev_3
  reviewer: /self/owner_dev_3/reviewer
  checkout: /Users/bytedance/.morpheus/source_workspace-dev-3
  branch: `fix/chat-selection-hydration-stuck`
  task_type: urgent_installed_frontend_selection_hydration_regression
  depends_on: canonical `a33d045f5f4b6d0da200bff5d1057c5b5ccf657d`; installed release `sha256:b16605275ff4ed2d7610602d00e5cf22abf8805f5f1774d3a18c80fb4737d503`; preserve 10-minute subscription freshness and Compact projection
  files: Root Worker selection/hydration orchestration, request/generation/epoch finalization and focused frontend tests; no restart-recovery files
  base_commit: `a33d045f5f4b6d0da200bff5d1057c5b5ccf657d`
  status: installed_effective
  evidence: Installed self-debug selected Chat `01a13db3-8cd1-7d60-9f81-98b13cfc2c4d`; selected tab and right-side metadata changed, but Conversation remained indefinitely at `Loading thread…` with zero articles and console 0/0. Direct call through the same installed preload returned the authoritative thread with three turns in about one second, proving the app-server/read path and data are healthy and frontend hydration failed to apply/finalize.
  product_contract: Required stale/missing/unsubscribed hydration performs one authoritative live `thread/read` and atomically renders it; fresh loaded+subscribed+live-cache reselect performs no read. Every success, error, supersession and bounded retry path exits Loading or presents a retryable error.
  design_intent: Trace and repair the existing selection generation, request id, conversation epoch retry and finally cleanup state machine. Keep one hydration owner and a real terminal transition; do not add timers, unconditional refresh or stale-cache fallback.
  invariants: Live runtime remains authoritative; no persisted/live merge; no cross-thread cells; stale snapshots cannot overwrite newer selection; continuous events cannot leave permanent Loading; Compact projection and ten-minute freshness remain intact.
  prohibited_paths: No forced Loading timeout, swallowed error, every-selection read, guard removal, Chat/id/text special case, DOM workaround, or restart-recovery change.
  regression_matrix: fresh cache reselect; unsubscribed Chat success; first open/reload; explicit stale; read reject; superseded read; zero/one/continuous conversation epoch changes; retry exhaustion; rapid A-B-A; unsubscribe race; Compact streaming switch; Chat/Project parity.
  root_cause: Accepted authoritative reads marked the thread loaded and cleared stale state but did not add the thread to `liveThreadIds`. The selection effect immediately re-evaluated `hasLiveCache=false`, scheduled another required read and kept loading/stale refs continuously true; installed React fiber showed the Chat read counter reaching 7247 while the backend returned the same three-turn snapshot in about 46 ms.
  next_action: Include canonical merge `16b4ca00e` in the next complete Capsule with the restart-recovery fanout fix, then self-debug the installed Chat first-load and fresh-reselection paths.
  validation: PM confirmed `markThreadLive` occurs only after the authoritative snapshot passes generation/request/epoch guards; create Chat and self-command call sites also own authoritative snapshots. Fixed reviewer P0/P1/P2=0. Owner passed focused selection 31/31, Conversation+Panels 92/92, production build, Prettier and diff check. Canonical selection 31/31 and Conversation+Panels 124/124 pass; canonical diff check passes.
  commit: owner `0805ef99b7d143e086cd5b7e2f188eb567e77625`; canonical merge `16b4ca00e`
  pending_capsule_delivery: required after canonical merge

- id: restart-recovery-must-submit-model-visible-user-message
  owner: /self/owner_dev_2
  reviewer: /self/owner_dev_2/reviewer
  checkout: /Users/bytedance/.morpheus/source_workspace-dev-2
  branch: `fix/restart-recovery-user-turn-regression`
  task_type: high_priority_runtime_restart_model_liveness_regression
  depends_on: canonical `a33d045f5f4b6d0da200bff5d1057c5b5ccf657d`; installed release `sha256:b16605275ff4ed2d7610602d00e5cf22abf8805f5f1774d3a18c80fb4737d503`
  files: Electron restart recovery submission/dedupe/verification path and focused tests; app-server/runtime only if the existing turn-start path cannot preserve occurrence identity
  base_commit: `a33d045f5f4b6d0da200bff5d1057c5b5ccf657d`
  status: merged_pending_capsule_delivery
  evidence: User corrected the installed contract: restart recovery text previously started a real user turn and must still be sent to the model. PM history audit proved commit `eebb963ee` replaced `startThreadTurn(...)` in `submitRuntimeRestartRecoveryMessage` with display/audit-only `thread/clientRecovery/record`, and changed dedupe so a `clientRecovery` item suppresses the missing user turn. Installed authoritative `thread/read` consequently shows only typed `clientRecovery`, not `userMessage`.
  product_contract: After Runtime Capsule restart, every authoritative non-Done thread receives one ordinary durable recovery `userMessage`, starts its own model turn and automatically continues execution; Done threads receive nothing. Typed `clientRecovery` never substitutes for model-visible input.
  design_intent: Restore the ordinary fanout plus `turn/start`/`startThreadTurn` path and trace the normal typed event pipeline end to end. A recovery message is produced once and should naturally project once; any duplicate must be fixed at the event production/forwarding/subscription/snapshot/projection root cause, not hidden by a dedupe layer.
  invariants: Every eligible thread gets one ordinary user turn; different restart occurrences remain deliverable; partial fanout failure remains durably recoverable without repeating already confirmed submissions; userMessage survives reload/cold restore; thread identity/title/speaker and loaded live authority remain unchanged.
  prohibited_paths: No display-only item masquerading as user input; no direct model-context injection without a real user turn; no exact-`/self` restriction; no text/hash/timestamp/history-scan/DOM dedupe; no UI hiding/merge workaround; no clientRecovery suppression or dual-write-then-dedupe; no new schema, lock or broad recovery state machine without proof.
  regression_matrix: mixed Done/Active/Waiting threads across projects, roots and subagents; native/external providers; one fanout call, turn/start, userMessage history item, live projection and Conversation cell per eligible thread; Done skip; partial failure recovery; repeated bootstrap; clientRecovery-only legacy state; reload/cold read; title/speaker stability; captured model-visible inputs.
  root_cause: Owner reports restart candidate selection, durable progress, model input, history replay and frontend display diverged across path/text/legacy compatibility facts instead of one provider-neutral lifecycle and stable typed item identity. The current exact-`/self` clientRecovery path therefore neither fans out nor starts models, while external typed user persistence and native legacy alias replay also lacked identity convergence.
  next_action: Include canonical merge `40bae79d41fdd94e8bcd8ff5cf5ff78c4cad5eb1` in the next complete Capsule after the Compact memory fix is accepted, then verify ordinary recovery user turns and native/external cold reactivation in the installed runtime. PM explicitly retained the existing at-least-once send/mark crash window rather than adding receiver idempotency schema/state.
  validation: PM accepted the provider-neutral reactivation design, live-authoritative external read, visible Done eligibility (`completed`/`interrupted` skipped; `errored`/`systemError` recovered), optional native listener boundary, RAII quota/path rollback and atomic progress persistence. Owner reports persisted external failure/cold, root same-ThreadId/history, subagent tree identity/history and stored-thread classification tests pass; debug app-server build passes; diff check passes and dev worktree is clean. The added same-process failure→repair→retry-success E2E proves original ThreadId/provider/path/history, exactly-once recovery input and no reservation leakage. Fixed reviewer re-reviewed the final range with no blocking findings. After canonical merge, Electron recovery/lifecycle tests passed 44/44 and the focused Rust persisted-external retry test passed.
  commit: owner base `4d7f3deca`; owner follow-up `520e8d1bed549468277d1d598d132f3458b4cae4`; retry proof `dfa687c76dc854be521be83b4bbe15c25ba1cbb5`; canonical merge `40bae79d41fdd94e8bcd8ff5cf5ff78c4cad5eb1`
  decision: External parity uses live reactivation, not exclusion. Normal in-process delivery is single-send and send-success/mark-failure retries only the mark. The sole accepted residual is a process crash between send and durable mark; no text/history/UI dedupe or new receiver state machine is added for that window.
  pending_capsule_delivery: required after canonical merge

- id: compact-summary-streams-in-old-conversation-before-boundary
  owner: /self/owner_dev_3
  reviewer: /self/owner_dev_3/reviewer
  checkout: /Users/bytedance/.morpheus/source_workspace-dev-3
  branch: `fix/thread-selection-timeout-refresh`
  task_type: installed_compact_streaming_presentation_bugfix
  depends_on: current installed release `sha256:b82b3854e859262a066c40c879da13bc90c12b47f03ecb75f8254450a2d0fb41`; serialize with the active selection/hydration fix because both touch the same frontend projection/orchestration hotspot
  files: typed Compact lifecycle projection, primary Conversation boundary state and focused streaming/complete/reload tests; backend only if no existing typed Compact-start fact reaches the client
  base_commit: `dfa2c89887b8205be7bf426d82baa268cbcd5327`
  status: merged_pending_capsule_delivery
  evidence: User observed and self-debug confirmed the installed behavior: while Compact summary is streaming, the old Conversation remains visible and summary output appends at the old tail; only when the final typed `contextCompaction` marker arrives does the primary projection truncate and move the summary to the top. Read-only canonical audit found the nominal success path already emits typed `ContextCompaction started` before sampling and forwards events sequentially through app-server, mpsc, Electron, preload and App into immediate marker projection. Therefore the installed symptom must be traced at the real initialization/subscription boundary rather than solved with a duplicate start state. The audit also proved a separate correctness bug: Compact error/cancel does not retract its marker, while frontend state destructively prunes pre-marker items, so failure can permanently hide old history.
  product_contract: At typed Compact start, primary Conversation immediately switches to the new boundary view and withholds all pre-Compact messages. The summary streams from the top of that new view. Completion atomically commits the same summary as the durable Compact boundary in place, with no duplicate, relocation or second visual reset. Failure/cancellation must restore or reconcile from authoritative typed state without losing durable history.
  design_intent: Preserve and consume the existing typed Compact-start lifecycle; trace and close any initialization/subscription loss that prevents the installed client from seeing it before summary deltas. Keep authoritative old items in client thread state and apply marker truncation only in Conversation projection. Before commit, any Compact error/cancel atomically retracts the existing marker id and summary id through the existing durable `ItemRetracted` path so projection naturally restores the old Conversation.
  invariants: Durable/audit history is never deleted; only primary projection changes. Completed typed `contextCompaction + :summary` remains authoritative and reload/cold restore converges to it. Ordinary assistant streaming remains unchanged. Active commands after a completed Compact remain visible in order.
  prohibited_paths: No `Current Goal`/summary-text detection, content hash or timestamp sorting; no generic hiding of assistant messages; no deletion or rewrite of rollout history; no client persisted/live merge; no second Compact schema/state machine if an existing typed lifecycle fact suffices; no waiting until completion to clear the old primary view.
  regression_matrix: manual Compact start before first summary delta; multi-delta summary streaming; completion without relocation/duplicate; failure/cancel; auto Compact; repeated Compact; active command tail; tab switch during Compact; reload during and after Compact; real assistant text resembling a summary.
  next_action: Run canonical focused validation and include canonical merge `a33d045f5f` in the final complete Capsule.
  validation: Installed self-debug attached to Electron release `b82b3854...`, live read showed completed Compact as `contextCompaction` plus stable `<id>:summary`, while the user-observed provisional summary remained in the old active turn until completion. Console 0 errors/0 warnings. Canonical audit traced `compact.rs` pre-sampling start emission, sequential app-server forwarding, ordered Electron/preload delivery, App marker update and immediate projection; no nominal success-path reorder was found. Owner reports that the existing marker becomes primary before sampling, summary keeps stable `<compact-id>:summary`, commit-before failure/cancel/post-hook abort durably retract marker+summary, transient retraction durability failures retry three times and exhausted failures retain both original and cleanup errors, and client thread state no longer destructively prunes old items. Fixed reviewer final P0/P1/P2=0. Owner passed thread 287/287, conversation 91/91, Conversation.tsx 59/59, Rust Compact 62/62, production frontend build, debug app-server build, changed-file formatting and diff check. Real installed Compact trace remained blocked by isolated Chat provider `System error`, so no subscription-order reproduction is claimed.
  commit: owner `39f6c93fab`; canonical merge `a33d045f5f4b6d0da200bff5d1057c5b5ccf657d`

- id: thread-selection-refresh-only-after-idle-timeout-or-stale
  owner: /self/owner_dev_3
  reviewer: /self/owner_dev_3/reviewer
  checkout: /Users/bytedance/.morpheus/source_workspace-dev-3
  branch: `fix/thread-selection-timeout-refresh`
  task_type: frontend_live_thread_selection_policy_bugfix
  depends_on: canonical `dfa2c89887b8205be7bf426d82baa268cbcd5327`; preserve merged stale-cell withholding and live-authority guards
  files: Root Worker thread selection policy, activation/load orchestration and focused policy/Panels tests only
  base_commit: `dfa2c89887b8205be7bf426d82baa268cbcd5327`
  status: merged_pending_capsule_delivery
  evidence: Current `decideThreadSelectionAction` gives `selectionChanged` unconditional priority and therefore rereads every reactivated tab even when its live subscription/cache remain valid. The existing idle subscription timeout is ten minutes. User clarified the intended behavior: short switches reuse the still-authoritative subscribed live cache; reread occurs only after timeout/unsubscribe, explicit stale state, missing hydration/cache, reload or first open.
  product_contract: Tab activation is not itself staleness. A loaded thread with a continuous active subscription and non-stale live cache must reactivate without `thread/read`. Once the ten-minute idle unsubscribe fires, or hydration is explicitly stale/missing, activation must read the provider-neutral live authoritative snapshot. While a required read is pending, stale Conversation cells remain withheld.
  design_intent: Restore the existing subscription timeout as the freshness boundary instead of adding another timer or snapshot age. Keep selection generation/request/epoch guards for reads that are actually required.
  invariants: Loaded/running `thread/read` remains authoritative when reconciliation is required; no persisted/live merge; A→B→A cannot show B rows; stale snapshots cannot overwrite a newer selection; unsubscribe/reload/cold restore still read; active subscription events continue updating the local cache.
  prohibited_paths: No unconditional read on selection change; no new freshness timer or revision schema; no weakening stale-cell withholding; no preview/history merge; no suppressing read errors while a read is genuinely required.
  regression_matrix: reselect within ten minutes while loaded+subscribed+live-cache; reselect after idle unsubscribe; explicit stale hydration; missing local thread/cache; initial open/reload; in-flight read superseded by another selection; conversation epoch changes during required read; A→B→A row isolation.
  next_action: Run canonical focused validation and include canonical merge `a33d045f5f` in the final complete Capsule.
  validation: Owner reports short loaded+subscribed+live-cache reselection now reuses cache; explicit stale/missing/unsubscribed states read; idle unsubscribe marks the ref non-fresh before the async request to close the quick-reselection race and repairs subscription on failure. Fixed reviewer final P0/P1/P2=0. Owner passed focused frontend suites and production build as part of the combined validation.
  commit: owner `fc34495931`; canonical merge `a33d045f5f4b6d0da200bff5d1057c5b5ccf657d`

- id: chat-placeholder-blocks-first-message-title
  owner: /self/owner_dev_2
  reviewer: /self/owner_dev_2/reviewer
  checkout: /Users/bytedance/.morpheus/source_workspace-dev-2
  branch: `fix/chat-title-list-cold-projection-installed`
  task_type: installed_typed_chat_title_create_and_list_cold_projection_bugfix
  depends_on: installed release `sha256:b82b3854e859262a066c40c879da13bc90c12b47f03ecb75f8254450a2d0fb41`; canonical Chat identity merge `ca815903c`; placeholder follow-up merge `47b1547f48`
  files: completed Root Worker Chat placeholder create fix plus active app-server/thread-service/thread-store list/cold durable-title projection; no model-selection or Compact changes
  base_commit: create fix `3c08eecc361666f4a43637524fb6a11e3602850c`; list/cold follow-up `47b1547f4847a2b22268e7c70af3576667d8e226`
  status: merged_pending_capsule_delivery
  evidence: First installed reproducer `01a13b5d-be1d-71a0-a0b9-60f1b9c7732d` proved the client placeholder was persisted and consumed title initialization. The first follow-up release fixed that: new typed Chat `01a13d87-f228-7153-a88b-45e6b1f2e399` has createName null, stable generated path and a durable first-message title. However installed authoritative `thread/list` still returns name null while live `thread/read` returns the correct title; renderer reload therefore regresses both Chat navigation entries to `Chat`. The remaining bug is list/cold durable-title projection, not create or live read.
  product_contract: `Chat` is a client-only pre-message placeholder. Only typed Chat may derive a durable title from its first accepted real userMessage; Project, `/self` and untyped legacy roots never do. Later messages never overwrite the title, and title never becomes a Conversation speaker fallback.
  design_intent: Keep the existing Chat-only durable one-shot title transaction as the sole owner. The client placeholder stays non-durable, and list/cold/live projections consume the same typed/store `title_initialized` fact instead of guessing from `title != preview`.
  prohibited_paths: No preview-derived React/bootstrap fake title; no backend-wide text heuristic over historical `Chat`; no treating every title equal to preview as initialized without typed/store evidence; no second title lock/retry state machine; no Project-to-Chat inference; no model-selection changes.
  regression_matrix: quick-create Chat placeholder; first accepted message; list/read/reload/cold equality; second-message no overwrite; stable generated agentPath; empty Chat speaker; Project/self no rename; legacy uninitialized title/preview equality negative case; explicit non-placeholder Chat name semantics.
  next_action: Run canonical focused validation, then include canonical merge `dfa2c89887` in the final complete Capsule after the narrow tab-selection refresh follow-up.
  validation: Installed artifact, Electron 37.10.3, console 0/0 and no error boundary. Reproducer was created through installed preload using the same typed create/send IPC handlers; authoritative list/read supplied the evidence. The unrelated default `gpt-5.5` unsupported toast is excluded because config/read proved it is an explicit user config value. First follow-up kept placeholder suppression at the Electron/UI create boundary, preserved explicit non-placeholder Chat names and Project names, and did not change Rust title transactions or schema. Second follow-up exposes existing state DB `title_initialized` through `ThreadMetadata`, makes thread-store project initialized non-empty title as `name`, preserves legacy explicit-name index fallback, removes duplicate preview heuristics from app-server/thread-service, and leaves live read authority/title CAS/client unchanged. Fixed reviewer caught and closed SQLite-metadata overlay of legacy index names, then approved fixture re-review. Owner passed focused initialized/legacy/index/cold/archive/list/restart tests, debug app-server build and diff check. One state test remains blocked before execution by pre-existing missing `StateRuntime` import and memory-test macro ambiguity. PM design inspection confirmed initialized title precedence, legacy fallback only when absent, the uninitialized `title==preview` negative fixture, no schema migration, no second transaction and no client heuristic.
  commit: placeholder owner `6e1936af889c69db6896825c5aa4760bd85ec5f2`; canonical placeholder merge `47b1547f4847a2b22268e7c70af3576667d8e226`; list/cold owner `7f0138f3e464921767ad5cf0bc8c6e91e9957bdd`; canonical list/cold merge `dfa2c89887b8205be7bf426d82baa268cbcd5327`
  pending_capsule_delivery: required after list/cold follow-up merge; current installed release fixed placeholder persistence but still loses the title after renderer reload

- id: compact-post-boundary-stale-conversation-segment
  owner: /self/owner_dev_3
  reviewer: /self/owner_dev_3/reviewer
  checkout: /Users/bytedance/.morpheus/source_workspace-dev-3
  branch: `fix/live-thread-selection-authority-dev3`
  task_type: installed_loaded_thread_conversation_selection_hydration_bugfix
  depends_on: installed release `sha256:e9ecb2dc3664b6b14e00fd4c692e2bbef94d9571820f962c12c5423da9cd40c2`; active owner_dev_2 title/speaker fix remains isolated
  files: Conversation primary projection, workspace tab/thread selection, virtualizer/cache and Compact boundary tests; no production edits
  base_commit: `8e9a837b1007a9c08ad739dab5caf201d6a82804`
  status: merged_pending_capsule_delivery
  evidence: User reports `/self/owner_dev_2` still shows one old segment after Compact. Installed live `thread/read` for `01a1205b-7fae-7f03-bab2-36be72b07acf` contains two canonical Compact marker/summary pairs; the latest is turn 1 item 0 and approximately 296 subsequent live items. Primary projection code should begin at that latest boundary. UI selection changed concurrently while PM inspected tabs, so no conclusion may be drawn from the transient `/telebot` screen; further UI mutation is paused.
  product_contract: Loaded/running `thread/read` is the only authoritative snapshot. Primary Conversation shows the latest Compact boundary and subsequent items only. Older boundary/history remains available only through explicit archived/audit expansion. Tab switching and virtual-list cache reuse cannot surface prior-thread or pre-boundary rows.
  prohibited_paths: No persisted/live client merge; no content/timestamp/DOM filtering; no deletion of audit history; no assumption that explicit archived details were closed without evidence.
  root_cause: Re-selecting a local loaded+subscribed thread is explicitly mapped to `none` before `selectionChanged` is considered, so the client can permanently reuse a stale local Conversation cache even when live `thread/read` already contains the later Compact. When a read is requested, the first render still shows the stale Conversation because loading is overlaid rather than withholding stale hydration. Latest-Compact projection and virtualizer row keys correctly remove old rows once the authoritative snapshot actually enters state.
  next_action: Repeat focused canonical validation, then include canonical merge in the next complete Capsule with the title/speaker fix and self-debug A→B→A latest-Compact refresh.
  validation: Installed preload live read only; no persisted history was used. Read-only `/self/compact_client_audit` traced App selection, policy, projection, cell reuse and virtualizer keys. Owner implemented atomic live refresh, stale-cell withholding, pending-live replay and a three-attempt conversation-epoch retry bound. Fixed reviewer found and closed continuous-epoch permanent stale, retry-budget bypass, stale timer race and loading flicker; final P0/P1/P2=0. Owner passed policy 28/28, Panels 32/32, active-command 5/5, Conversation 59/59, production build, changed-file Prettier and diff check.
  commit: owner `670cd0d69e`; canonical merge `7ec145e9de`

- id: restart-recovery-notice-repeated-before-updates
  owner: /self/owner_dev_2
  reviewer: /self/owner_dev_2/reviewer
  checkout: /Users/bytedance/.morpheus/source_workspace-dev-2
  branch: `fix/restart-recovery-notice-duplicate-presentation`
  task_type: high_priority_installed_restart_recovery_live_presentation_bugfix
  depends_on: installed release `sha256:e9ecb2dc3664b6b14e00fd4c692e2bbef94d9571820f962c12c5423da9cd40c2`; preserve durable restart recovery, exact `/self` targeting and model liveness
  files: restart recovery notice submission/identity, live/persisted thread snapshot convergence and Conversation projection; focused Electron/frontend tests
  base_commit: `8e9a837b1007a9c08ad739dab5caf201d6a82804`
  status: merged_pending_capsule_delivery
  evidence: User screenshot and PM self-debug show the identical `call_9MKjHE7NhaNWDISElXX6Cg4X` recovery notice immediately before multiple later assistant/tool updates. Installed renderer is the new artifact, Electron 37.10.3, console 0 errors/0 warnings. Reading the notice's original source Thread ID through installed preload returned no matching durable row while the UI displayed repeated copies, so live/persisted/display ownership must be proven rather than assuming repeated database writes.
  product_contract: First-user-message persistent titles apply only to typed `threadMode=chat`. A thread title is navigation metadata for the Chat list/tab only; it is never used as the speaker name beside an LLM avatar. Conversation LLM speaker names use canonical `agentPath`; typed Chat may omit the speaker name entirely. Project threads, including system `/self`, retain their project identity/path display name and are never retitled by recovery prompts or ordinary user messages. One restart recovery occurrence produces at most one durable typed `/self` notice.
  design_intent: Restore the authoritative title-write eligibility boundary to Chat-only and decouple assistant speaker identity from navigation title/name at the existing Conversation projection boundary. Use canonical path identity for non-Chat speakers and no title fallback.
  invariants: Chat first-message title remains durable and one-shot; changing a Chat title never changes an LLM speaker label; Project and `/self` titles never derive from messages; recovery notice remains durable and reload-visible; exact `/self` targeting, automatic model continuation and different-occurrence delivery remain intact; loaded `thread/read` stays authoritative.
  prohibited_paths: No text/hash/timestamp/DOM dedupe; no React-only hiding; no historical deletion; no new schema, persistent lock or state machine without evidence; no new restart for reproduction.
  regression_matrix: Chat first real user message sets title once; changing Chat title does not create/change an assistant speaker header; ordinary Project messages never set title; `/self` recovery and ordinary messages never set title; Project/self title/name changes do not change canonical agentPath speaker identity; missing path never falls back to title; message item counts unchanged; first recovery delivery; repeated startup/bootstrap/live updates; reload; native/external and live/cold parity.
  next_action: Repeat focused canonical validation, then build one complete Capsule with the Compact hydration fix and perform installed-state self-debug.
  validation: PM attached to the installed Electron through CDP, confirmed the renderer URL is inside release `e9ecb2dc...`, listener PID is the current Root Worker Runtime, UA contains Electron 37.10.3, and console reports 0 errors/0 warnings. Owner implemented a stable typed clientRecovery occurrence, `/self` reconciliation before recovery, canonical `/self` name restoration, canonical-agentPath-only Conversation speaker names with Chat/no-path omission, typed Chat-only title/identity inference, legacy compatibility only for an existing generated Chat path, matching state rollout extraction and immutable recovery `occurredAt`. Fixed reviewer completed multiple rounds and explicitly approved final design. Owner passed frontend build, Conversation 91/91, Electron 70/70, app-server legacy resume/cold turn and client recovery, thread-service typed/untyped identity, protocol helper, legacy Chat resume, Project title, debug app-server build and diff check. State focused test remains blocked by a pre-existing missing `StateRuntime` import in test code; one external codex_cli error test fails an older init-context ID assertion before the new assertion.
  commit: owner `eebb963ee`; canonical merge `3c08eecc36`
  pending_capsule_delivery: blocking follow-up requires a new complete Capsule and a new restart request from canonical `3c08eecc361666f4a43637524fb6a11e3602850c`

- id: compact-summary-duplicate-agent-message-presentation
  owner: /self/owner_dev_3
  reviewer: /self/owner_dev_3/reviewer
  checkout: /Users/bytedance/.morpheus/source_workspace-dev-3
  branch: `fix/compact-summary-duplicate-presentation-dev3`
  task_type: installed_live_thread_history_and_conversation_presentation_bugfix
  depends_on: installed latest-Compact boundary presentation release `sha256:360bf2ba72ab28818f7ad59e7324d1e4e9d57355bbd7a24c8de2ec815b2fe38b`; canonical pending provider/cursor/Compact-ratio changes; avoid conflict with active Chat identity metadata work
  files: live ThreadItem projection/normalization and Conversation Compact-boundary presentation, focused thread-history/thread-service/frontend tests; no Chat identity/title files
  base_commit: `312e26ede46a7b9ee5cef9ae5ec9317e9c111edf`
  status: merged_pending_capsule_delivery
  evidence: Installed self-debug of `/self/owner_dev` thread `01a1334d-7c82-7a31-9b25-c024fa5ac3d5` showed each current Compact boundary as a typed `contextCompaction` plus canonical `<compact-id>:summary`, but the same summary text also exists as ordinary `agentMessage` items (`item-32`, `item-38`, `item-63`) inside the live in-progress turn. The screenshot shows a `12:36 PM` `Current Goal` card rendered after a `2:12 PM` tool group because an ordinary summary copy was appended during continuation/resume and escaped the typed Compact presentation filter. Console has zero errors/warnings.
  product_contract: Compact summaries are model-context replacement facts and bounded analysis evidence, not ordinary assistant conversation messages. The primary Conversation may show only the intended current Compact boundary representation; duplicate ordinary-message projections of the same Compact payload must not appear in the middle of user/tool chronology. Live and cold reads must converge to the same visible ordering without deleting audit history.
  design_intent: Fix the duplicate at the narrow typed history/projection ownership boundary. Preserve the raw durable Compact and any historical audit facts, but prevent one model-visible replacement summary from being projected twice as both Compact boundary and ordinary assistant message.
  invariants: Loaded/running `thread/read` remains one authoritative live snapshot; no UI text matching of `Current Goal`; no content-hash dedupe of unrelated assistant messages; actual assistant messages that intentionally resemble a summary remain visible; Compact marker/summary, replacement history, latest-boundary behavior, active command tail and reload remain intact.
  prohibited_paths: No timestamp sorting workaround; no hiding every assistant message beginning with `Current Goal`; no mutation/deletion of rollout history; no client-only heuristic based on time, text or item id prefix alone; no weakening live/cold authority; no changes to Chat path/title metadata.
  expected_implementation: Make typed `ItemCompleted(AgentMessage{id})` the durable/display authoritative event, preserving its stable item id, and treat the derived legacy `AgentMessageEvent` as compatibility delivery-only rather than persisting or appending it to live display history. Keep this generic at the typed-event/legacy-alias boundary rather than special-casing Compact. Confirm ordinary assistant/commentary/plan messages still project exactly once. If durable legacy replay is an actual external contract, add explicit typed origin/item id instead of content matching; do not choose the larger schema path without evidence.
  regression_matrix: active turn after one Compact; repeated Compact and continuation/resume; live read and cold reload; summary timestamp older than later tools; active command tail; real assistant message containing `Current Goal`; legacy rollout with duplicate typed provenance; latest boundary only; no console errors; owner_dev installed reproducer.
  next_action: Include canonical merge `9dbb05c49` in the next complete Runtime Capsule, then verify newly generated Compact boundaries contain exactly one typed marker and one canonical summary with no new synthetic `item-N` alias. Historical ambiguous aliases are not guessed or deleted.
  validation: PM self-debug attached to the installed Electron release through CDP, confirmed Electron 37.10.3 and zero console errors/warnings, and directly read the authoritative live owner_dev snapshot through preload `readThread`. The duplicate exists in live data before React rendering. Read-only audit traced the typed-to-legacy persistence duplication. Repeated attempts to resume completed fixed owner `/self/owner_dev_2` were rejected by the installed runtime, so clean fixed dev-3 was synchronized and used instead. Owner implemented a four-file fix: typed AgentMessage completion is now persisted; its derived legacy alias is realtime delivery-only and bypasses persistence/live display append; external-provider direct legacy AgentMessage durability remains covered. No text/hash/timestamp/client heuristic, schema or state machine was added. Fixed reviewer final P0/P1/P2=0. PM design inspection accepted the narrow ownership-boundary change and negative same-text coverage. Canonical rollout limited-mode tests, thread-service delivery-only test, cold Compact replay, auto Compact live-read regression, debug app-server build and `git diff --check` passed. One manual Compact fixture assertion fails identically on baseline `a32fa9c13` because `IGNORED_EXTRA` becomes the final summary; it is recorded as pre-existing rather than hidden.
  commit: owner `72dba9ea10419a57e72cf3bd81a53cc23ec252c9`; canonical merge `9dbb05c49`
  pending_capsule_delivery: pending after canonical merge; installed live-thread presentation bug requires complete Runtime Capsule delivery and owner_dev switch/reload verification

- id: computer-use-persistent-virtual-cursor
  owner: /self/owner_dev_2
  reviewer: /self/owner_dev_2/reviewer
  checkout: /Users/bytedance/.morpheus/source_workspace-dev-2
  branch: `feat/computer-use-persistent-virtual-cursor`
  task_type: installed_computer_use_interaction_and_overlay_feature
  depends_on: installed unified target-bound Computer Use release `sha256:360bf2ba72ab28818f7ad59e7324d1e4e9d57355bbd7a24c8de2ec815b2fe38b`; preserve the installed AX action, target-binding and fail-closed contracts
  files: Swift Computer Use helper session/overlay lifecycle, target-bound semantic action visualization, MCP action evidence and focused native/helper tests; Electron/README only where the installed contract requires it
  base_commit: `7db992dabc22e67d1eaae383eaa3a068334e9e71`
  status: merged_pending_capsule_delivery
  product_contract: Computer Use uses a persistent virtual agent cursor, never the real macOS system cursor. Every valid, non-minimized exact target window continuously owns a click-through overlay host ordered immediately above that window, regardless of frontmost state. Normal macOS z-order naturally occludes the overlay in the background; when the user returns to the target app/window, the cursor is visible at its last logical position without a new action or observation.
  interaction_contract: Before `setText`, `pressText`, `clickText` and supported `confirmText`, the logical cursor moves toward the uniquely resolved target control and the target-bound Accessibility action executes. Workspace activation reorders/rebinds the existing exact-window host only; it never activates or raises the target. Minimized, closed, stale or switched targets hide/destroy the host, and stop always cleans it up.
  design_intent: Make semantic AX automation legible as human-like pointer movement without stealing the user's physical mouse, synthesizing unsafe global input or weakening background target isolation. Cursor visualization is audit/feedback; native dispatch remains resolved target-bound Accessibility.
  invariants: Real system cursor position never changes; background apps are never activated; overlay never leaks across app/window boundaries; target uniqueness/writability/pressability and stale-target checks remain authoritative; ambiguous or truncated traversal remains fail-closed; unsupported key/hotkey/type/coordinate actions remain undispatched; policy/audit evidence and helper permission identity remain unchanged.
  prohibited_paths: No `CGWarpMouseCursorPosition`, system mouse events or background mouse injection; no automatic app activation/raise; no global always-on-top overlay; no cursor drawn over a different foreground app; no fixed 900ms destruction after every successful action; no dispatch before foreground movement animation completes; no coordinate fallback when semantic resolution fails; no fake success or UI-only cursor disconnected from the resolved control.
  expected_implementation: Promote agent cursor position and overlay host lifecycle to session-owned state. Reconcile the host against exact app/window identity and geometry, keep it window-bound while the target remains eligible, and use workspace activation notifications only to reapply `moveAbove(window:<exact-id>:0)`. Resolve semantic controls first, update/animate the virtual cursor toward the resolved control, then dispatch AXPress/AXSetValue/AXConfirm. Reuse the current target-bound overlay and audit facts rather than introducing a second visualization system.
  regression_matrix: Firefox foreground `setText` moves then writes and cursor persists; Firefox background `setText` succeeds without activation or overlay leakage and later restores at the logical target; press/click/confirm target movement; multiple sequential controls; target window move/resize; target frontmost/background transitions; occluded/minimized/closed/stale target; ambiguous and non-writable/non-pressable matches; unsupported global keyboard/coordinate actions; real system cursor unchanged; session stop/restart; concurrent sessions/target switch; overlay click-through and bounded to exact window; audit/visualProof consistency.
  next_action: none
  validation: Installed release `749288c3...` proved logical cursor persistence, target-bound AX dispatch, concise/full evidence and unchanged real cursor, but exposed the incorrect `background-hidden` frontmost gate. Follow-up owner removed that gate from Swift helper, JS manager and Electron host; keeps the overlay bound via exact-window `moveAbove`; adds activation-driven reorder with stale subscription protection; preserves foreground publication failure as dispatch-blocking while background publication failure only lowers visual proof. Fixed reviewer found and closed background dispatch blocking, audit reason divergence and stale assertions, then approved with no blockers. Owner passed overlay 43/43, native helper 9/9, Node Computer Use suite, syntax checks and diff check. PM design inspection found no activate/raise, global always-on-top, real mouse or coordinate fallback path. Canonical rerun passed overlay 43/43, native helper 9/9 and the complete Node Computer Use suite; `git diff --check` passed. Installed acceptance used background Firefox window `299068`: semantic `setText` published a window-bound overlay without activation, preserved logical cursor `(915.25,52)` across Firefox→Morpheus→Firefox transitions without another action, left the real system cursor at `(791.15,0)`, and stop cleared the binding with `visible=false`.
  commit: prior owner `c9b8fcd890bb0579a66e4cda833f7f1cc6161cf7`; prior canonical merge `46eac33e682696ae2ea9855fce2e2239bd941bd3`; window-bound follow-up owner `2166030a7efe713cc3d8eb8513af14fd6f58db98`; canonical merge `fdc16c63ae`
  pending_capsule_delivery: none; installed in `sha256:e200c0f4e505cb16d0b4b6cb8aae4d00cabad35c8fe33485f8c02efe85712d34`

- id: chat-thread-unique-agent-path
  owner: /self/owner_dev
  reviewer: /self/owner_dev/reviewer
  checkout: /Users/bytedance/.morpheus/source_workspace-dev
  branch: `fix/chat-thread-unique-agent-path`
  task_type: runtime_thread_identity_and_restore_bugfix
  depends_on: canonical `c21d5d1cbc8048bd06b04c5209bebc278b1cbda0`; explicit agent-path uniqueness and typed ambiguity behavior remain authoritative
  files: client Chat thread/start contract, app-server/thread-service root path assignment, persisted thread metadata and legacy restore/backfill, first-user-message title persistence, agent directory projection and focused start/read/restart tests
  base_commit: `c21d5d1cbc8048bd06b04c5209bebc278b1cbda0`
  status: merged_pending_capsule_delivery
  evidence: 38 historical user Chat threads shared the old `.my-codex-root-worker-chat-cwd` and had no explicit `agent_path`; cwd-derived virtual-root projection mapped all of them to `/my_codex_root_worker_chat_cwd`, so opening one old thread by ID failed with `agent path ... already exists`.
  product_contract: A user-created Chat thread receives one unique, persisted root agent path at creation. The path is independent of cwd and title, stable across reload/restart, and safe in the global `/` namespace. cwd remains an execution-directory fact only. The first real user message also establishes the Chat's persisted display title once, using the existing title normalization/truncation rule; reload, restart and cold restore must not fall back to the generic `Chat` placeholder. Explicit project/self roots and spawned child paths retain their existing semantics.
  design_intent: Separate thread identity from execution location. Ordinary Chat threads may share a cwd without competing for one agent path. Path generation should be opaque/stable enough for identity while human-facing title remains the UI label.
  invariants: Raw ThreadId read visibility remains enforced; explicit `/self` and project roots remain stable; spawned child path derivation and atomic reservation remain unchanged; live thread/read remains authoritative; cold restore reads persisted identity and title; native/external agents remain provider-neutral; close remains resumable and does not release persisted path; successful `agent/delete` removes the subtree and releases its paths. Title changes must not change agent identity.
  prohibited_paths: No cwd-derived path for new user Chat threads; no title-derived mutable identity; no random path regenerated on each load; no client-only title that disappears after restart; no deriving title from system/developer/injected/Compact content; no overwriting the established title on every later user message; no client-only fake dedupe; no newest/first duplicate guess; no weakening exact ambiguity for actual explicit duplicate agents; no changing `close_agent` into implicit deletion; no applying the random Chat rule to `/self`, explicit project roots or spawned children.
  expected_implementation: Generate a valid unique root path once during user Chat creation, persist it through the canonical session/thread metadata path, and use it during live and cold directory materialization. Prefer a UUID/ThreadId-derived collision-resistant segment with a stable product prefix rather than cwd/title. Define legacy behavior for user Chat metadata lacking `agent_path`: deterministically derive and persist a unique path from ThreadId during controlled restore/backfill, without changing cwd or deleting history. Keep the generic Chat title only as a pre-message placeholder; when the first non-empty real user message is accepted, derive the display title once through the existing title rule and persist it through the authoritative thread metadata write path.
  regression_matrix: two new Chats with same cwd; same title and different titles; first non-empty real user message persists title; later messages do not overwrite it; empty/system/developer/injected/Compact content does not establish title; reload/restart/cold restore retain title; path remains unchanged when title is established; opening cold legacy Chat; concurrent Chat creation/first-message race; `/self` and explicit project root unchanged; spawned children/reviewer paths unchanged; close then resume same path; delete subtree then reuse path; list/read/followup visibility; raw ThreadId access; native/external parity.
  next_action: Include canonical merge `ca815903c` in the complete Runtime Capsule, then verify new Chat paths are unique and stable, the first accepted non-empty user message establishes the durable title once, reload/full restart retain both, and Project/self/native/external semantics remain correct.
  validation: PM database audit proved all 38 conflicting legacy records were `source=vscode`, `thread_source=user`, null `agent_path`, and the same old Chat cwd. Owner commits `7a8bd0570` and `374901de0` passed focused validation but initially failed PM design acceptance because `turn_processor` added a second title transaction/retry state machine and the diff contained broad test formatting churn. Simplification commit `c448f0b56` removed every title-specific lock/reservation map/id/retry loop and reduced the final `turn_processor` delta to about 39 effective lines. The four bespoke-event test files now contain only two net semantic fixture lines rather than roughly 4400 formatting-churn lines. Store-level `title_initialized` remains the sole durable one-shot provenance and retains direct concurrent/partial-index-failure evidence. PM accepted the provider-neutral live/external/reconcile paths because each closes a reproduced contract gap. Canonical merge `ca815903c` completed without manual conflicts. Canonical app-server `chat_` integration tests, app-server-protocol `thread_and_turn` 48/48, thread-store title tests, Root Worker thread/config/self tests, production frontend build, debug app-server build and `git diff --check` passed.
  commit: owner `7a8bd0570` + `374901de0` + `c448f0b56`; canonical merge `ca815903c`
  commit: owner `7a8bd0570` + `374901de0` + simplification `c448f0b56`; canonical merge pending
  pending_capsule_delivery: pending after canonical merge; thread identity/restore change requires complete Runtime Capsule delivery and installed-state client verification

- id: rustponsesapi-hosted-image-generation-capability-recovery
  owner: /self/owner_dev_3
  reviewer: /self/owner_dev_3/reviewer
  checkout: /Users/bytedance/.morpheus/source_workspace-dev-3
  branch: `fix/rustponses-hosted-image-generation-capability`
  task_type: high_priority_provider_capability_and_turn_liveness_bugfix
  depends_on: canonical `994f7e8be03cbfec3e77ac8c735dc319a311bf03`; preserve installed persistent disconnect recovery and hosted web-search capability negotiation
  files: provider capability declaration/request setup, image-generation hosted-tool planning/filtering, turn startup/replanning recovery and focused provider/tool/turn tests
  base_commit: `994f7e8be03cbfec3e77ac8c735dc319a311bf03`
  status: merged_pending_capsule_delivery
  evidence: Native owner continuations repeatedly failed before model execution with `Hosted tool 'image_generation' requires authorization and metering that are not supported by rustponsesapi`. Canonical currently reports `ProviderCapabilities.image_generation=true` by default for the rustponsesapi-backed Codex auth route, while turn planning separately treats Codex backend auth as allowing the image-generation tool, so the unsupported hosted spec reaches request validation.
  product_contract: A provider route must never receive a hosted tool whose authorization/metering contract it cannot execute. If provider capability changes or stale turn planning includes such a tool, Morpheus must remove/replan the unsupported capability and continue the same user task automatically when no external side effect was dispatched. The user should not need to resend the task.
  design_intent: Fix capability negotiation at the provider-owned boundary and preserve turn liveness. This is a deterministic pre-dispatch planning mismatch, not a transient transport failure: do not loop the identical invalid request, but do automatically recover by rebuilding the request with the provider-supported tool set.
  invariants: No image-generation request is silently claimed successful; actual supported image paths remain available on providers with the required capability; no tool side effect is replayed; durable user/model history and turn identity remain intact; native/external provider-neutral lifecycle semantics remain unchanged; cancellation and genuine auth/policy failures remain authoritative.
  prohibited_paths: No string matching only in the UI; no provider-name-only catch after dispatch; no blanket disabling image generation for all providers; no swallowing the error and ending the turn; no blind infinite retry of the same invalid tool list; no fake tool output; no weakening hosted web-search negotiation or persistent network recovery.
  expected_implementation: Make image-generation availability an explicit request-setup capability alongside hosted web search, intersect it with auth/tool configuration before wire tool construction, and ensure start/resume/per-turn replanning uses the same effective capability. Add a bounded typed stale-plan recovery only where a request can be safely rebuilt before any model/tool side effect; the normal path should filter correctly before transport.
  regression_matrix: rustponsesapi/Codex-backend auth with feature enabled sends no hosted image-generation tool and model execution continues; supported configured provider still receives it; unauthenticated and missing-auth setup; start/resume/fork/per-turn config refresh; stale cached/preplanned tool set recovery; no transport call for deterministically invalid explicit requirement if no safe substitute exists; hosted web-search remains filtered independently; cancellation; no duplicate assistant/tool items; native owner continuation reproducer.
  next_action: Include this canonical merge in the next complete Runtime Capsule with the active Chat identity, persistent virtual cursor and Compact-ratio work; then verify a native owner continuation starts without the hosted image authorization/metering error.
  validation: PM read-only audit located the mismatch in `model-service` provider capabilities, `thread-service` image-generation auth planning and `tool-service` hosted tool construction. After the user rejected extra recovery complexity, owner reduced the implementation to provider request capability plus `ToolsConfig` intersection only: Codex backend, unauthenticated and conservative fallback routes report image generation unavailable; API key/external API key/provider-configured bearer routes retain it. Start, per-turn rebuild, resume and fork consume the same prepared capability. No error-string matching, post-dispatch retry/replan, wire-time stale filter, transport state, history or cancellation change remains. Fixed reviewer final P0/P1/P2=0. Canonical validation passed model-service provider runtime 22/22, Codex backend planning, supported API-key planning, resume/fork with enlarged test stack, debug app-server build and `git diff --check`; warnings are pre-existing deprecation/dead-code/linker warnings.
  commit: owner `03938241d936936083a99ae5d300bde0ae36bb01`; canonical merge `2f7a0ed351529e90482189479d1b3f55c15a1956`
  pending_capsule_delivery: pending after canonical merge; provider startup/liveness change requires complete Runtime Capsule delivery and installed native-agent continuation verification

- id: configurable-auto-compact-ratio
  owner: /self/owner_dev_2
  reviewer: /self/owner_dev_2/reviewer
  checkout: /Users/bytedance/.morpheus/source_workspace-dev-2
  branch: `feat/configurable-auto-compact-ratio`
  task_type: runtime_compaction_policy_simplification
  depends_on: canonical `c21d5d1cbc8048bd06b04c5209bebc278b1cbda0`; current Compact typed-history and latest-boundary contracts must remain unchanged
  files: compact-service threshold API, config schema/runtime loading, thread-service auto-compact trigger path, protocol/config projections and focused config/Compact tests
  base_commit: `c21d5d1cbc8048bd06b04c5209bebc278b1cbda0`
  status: merged_pending_capsule_delivery
  product_contract: Replace the current 80% soft heuristic window plus 90% hard bound with one deterministic configurable auto-Compact usage ratio. Default is `0.90`. Automatic Compact triggers when authoritative token usage reaches the configured fraction of the model's effective auto-compact token limit; manual Compact and context-window recovery remain available independently.
  design_intent: Make auto-Compact timing predictable and operator-configurable. Remove the soft-signal decision machinery instead of retaining it behind a new name or layering a third threshold over the existing soft/hard pair.
  invariants: Compact typed history, marker/summary ownership, latest primary-conversation boundary, durable replacement history, live/cold authority, mid-turn reinjection and context-window-error recovery remain unchanged; provider/model absolute `auto_compact_token_limit` overrides remain the effective capacity basis; configuration propagates across start/resume/fork and reload.
  prohibited_paths: No soft-signal evaluation using current-work completeness, recent file/search count, recent tool bytes or cooldowns; no dual soft/hard thresholds; no hidden environment-only setting; no UI-only threshold; no percentage applied twice to an already ratio-reduced value; no removal of the absolute model token limit override; no change to manual Compact semantics or Compact presentation.
  expected_implementation: Introduce one semantically named ratio field, default `0.90`, validated as finite and in `(0.0, 1.0]`; derive the deterministic trigger token count once from the effective model auto-compact limit with explicit rounding; remove obsolete soft/hard config fields and SoftCompact threshold/decision plumbing where no longer used; preserve context-window recovery as a safety fallback; update generated/config schemas and propagation points consistently.
  regression_matrix: default 90%; custom lower/higher ratio; exact boundary and one-token-below boundary; invalid zero/negative/NaN/>1 values; absent model limit; explicit absolute model limit override; start/resume/fork config propagation; pre-turn and mid-turn auto Compact; manual Compact; context-window overflow recovery; typed marker/summary and latest-boundary regressions.
  next_action: Include in the next complete Runtime Capsule after Chat identity and persistent virtual cursor work merge; then verify installed config schema/default and a safe boundary case without disrupting the long active thread.
  validation: Initial PM audit found `SoftCompactThresholds` defaults 0.80/0.90, config fields `model_auto_compact_soft_ratio` and `model_auto_compact_hard_ratio`, and `should_auto_compact_in_soft_window` using memory completeness, recent file/search activity, tool-output bytes and cooldown heuristics. Owner replaced this with `AutoCompactPolicy`/`AutoCompactTrigger`, derives one ceil-rounded threshold from effective absolute limit × ratio, uses `>=`, removes completeness/activity/tool-byte/cooldown heuristic paths, does not proactively ratio-Compact without a positive absolute limit, explicitly rejects legacy soft/hard fields at runtime load and app-server config write, and includes resolved ratio in the guardian reuse key. Fixed reviewer completed three rounds and closed the legacy-field and cache-key findings; final P0/P1/P2=0. Owner validation passed compact-service-api 5/5, compact-service 4/4, config auto_compact 5/5, thread-service Compact 60/60, guardian cache invalidation, legacy config write rejection, debug app-server build and diff check. PM design inspection confirmed the obsolete heuristic code and dual-threshold API are deleted, the trigger is derived once per turn and reused by pre-turn/mid-turn/model-downshift gates, config refresh copies the resolved ratio, and schemas expose the single field. Canonical validation passed compact-service-api 5/5, compact-service 4/4, config auto_compact 5/5, thread-service Compact 60/60, debug app-server build and `git diff --check`; warnings are pre-existing unused/deprecation/linker warnings.
  commit: owner `b9aa4f3a4da94f5dfd2538db2216cbdbb0644976`; canonical merge `7db992dabc22e67d1eaae383eaa3a068334e9e71`
  pending_capsule_delivery: pending after canonical merge; runtime policy change requires complete Runtime Capsule delivery and installed-state validation

- id: persistent-response-disconnect-recovery
  owner: /self/owner_dev_3
  reviewer: /self/owner_dev_3/reviewer
  checkout: /Users/bytedance/.morpheus/source_workspace-dev-3
  branch: `fix/persistent-response-disconnect-recovery`
  task_type: high_priority_runtime_transport_recovery_feature
  depends_on: canonical `15c6d6b2d740a34f9229515a74d94116b0afccab`; partial-output checkpoint/retract canonical `a90dcaebafcf6a8c377f7f7ba7d24b12077a8d59`; must be included before the pending complete Runtime Capsule delivery
  files: Responses sampling retry loop, existing durable item checkpoint/retract path, WebSocket-to-HTTP fallback, cancellation and focused recovery tests; avoid new cross-layer recovery machinery unless strictly required
  base_commit: `15c6d6b2d740a34f9229515a74d94116b0afccab`
  status: installed_effective
  evidence: User explicitly requires network disconnect recovery to keep retrying rather than stop after a bounded checkpoint-recovery budget. The accepted product direction is the same high-level item-boundary algorithm used by OpenAI Codex—preserve every durable `output_item.done`, discard the unfinished item and rebuild a fresh request from durable history—but retain Morpheus typed provisional retraction, tool durability gates and audit evidence.
  product_contract: Treat this primarily as disconnect retry. Keep every item/result already known durable, retract or drop unfinished data that cannot be retained reliably, and issue a fresh request from durable history. Retryable failure must not silently terminate the turn; cancellation and clearly non-retryable or ambiguous side-effect cases may stop it.
  design_intent: Prefer the smallest coherent implementation. Reuse existing completed-item checkpoints, typed provisional retract and ordinary retry/fallback paths. Do not attempt to preserve every streaming intermediate or introduce a large persistent recovery state machine merely for theoretical completeness.
  invariants: Completed assistant/reasoning/tool items remain ordered and are never regenerated as display facts; discarded preview payload is absent from rollout, thread history, snapshot/cache, reload and model input; `previous_response_id` is used only after completed responses; user cancellation is authoritative and durable; no busy retry loop; retry state survives restart; provider-neutral behavior; no exactly-once claim.
  prohibited_paths: No blind replay of the original request, no content-string dedupe, no finite retry budget that converts a retryable disconnect into terminal `StreamAfterPartialOutput`, no unbounded in-memory-only loop, no UI-only cleanup, no re-execution of a tool with an already durable output, no guessing whether an ambiguous external side effect ran, no provider/thread special case, and no claim that ordinary HTTP fallback is unfinished-response resume.
  expected_implementation: On retryable disconnect, durably retract provisional items, reset incremental WebSocket state and retry a fresh request from authoritative durable history; allow a simple WebSocket-to-HTTP fallback and cancellable backoff. Reuse durable tool call/output proof and only block genuinely ambiguous external side effects. Delete new schema/state/wiring that is not necessary for this minimal loop.
  regression_matrix: disconnect before first event; delta-only preview; completed items followed by partial output; durable tool result reuse; ambiguous tool dispatch; repeated retryable failure and eventual success; auth/policy error; cancellation; reload contains no discarded preview; completed order remains stable.
  next_action: none; retain focused recovery coverage and installed regression watch. A destructive real-network fault injection was intentionally not forced into the active user thread.
  validation: OpenAI Codex reference commit `78245b47af` confirms the same core item-boundary continuation—completed items remain in history, unfinished item is not model-visible on retry, completed tools are drained, and WebSocket retry can fall back to HTTP—but lacks clear typed provisional retraction and durable dispatch/reconciliation gates. The user approved retaining Morpheus safety layers while replacing terminal retry-budget exhaustion with persistent cancellable recovery. The first owner_dev_3 execution was itself interrupted by the installed runtime error `stream disconnected after partial output ... websocket closed by server before response.completed` and produced no valid delivery. PM preserved the checkout and confirmed substantial uncommitted WIP across state-api/state migrations/thread-service/app-server plus instruction updates; the same fixed owner must resume and validate this WIP rather than restart or overwrite it. The first resume attempt then failed before model execution with `Hosted tool 'image_generation' requires authorization and metering that are not supported by rustponsesapi`; no new code action occurred. PM will make one bounded resume attempt with image generation explicitly out of scope, then treat hosted-tool capability negotiation as a separate prerequisite rather than repeatedly retrying the same startup failure.
  owner_delivery: Minimal implementation retains durable completed items, retracts unfinished preview, rebuilds from durable history, retries WebSocket once before HTTP, continuously retries retryable HTTP failure with capped cancellable backoff, and threads cancellation through sampling/ordinary compact/staged compact. No new schema, persistent recovery state machine or startup wiring. Fixed reviewer final P0/P1/P2=0; focused sampling 11, compact 42, HTTP retry/cancellation 10, SpawnReservation registry/resume timing tests and debug app-server build passed.
  canonical_validation: PM design inspection confirmed the minimal existing-path implementation with no new schema/startup recovery machinery. Canonical sampling filter passed 11/11, Compact filter 62/62, SpawnReservation deletion-race test 1/1, debug app-server build passed, and `git diff --check` passed.
  commit: owner `ef20f76755efa345f6b2fa2d6ef1c14680504229`; canonical merge `512340f3f`; documentation head `f5b355a87`
  dispatch_note: Continuation was first attempted against the original partial-output owner `/self/owner_dev`, then the idle `/self/owner_dev_2`; both final-thread follow-ups were rejected by the currently installed old runtime with `agent path ... already exists`. The canonical agent-path fix is merged but not installed. PM dispatched to fixed `/self/owner_dev_3`, but two executions were terminated by the exact partial-output WebSocket failure under repair and another startup attempt hit unsupported hosted `image_generation`. The fixed owner briefly spawned two implementation children; PM stopped them. PM then attempted one external `codex_cli` continuation, but the user explicitly required internal agents only and instructed PM to resume the same native owner after disconnects. Both external agents were closed. The external owner expanded the dirty scope to many apparently unrelated files before shutdown; native owner_dev_3 is now the sole writer and must provenance-audit the WIP, preserve recovery changes and precisely remove unrelated churn without destructive reset.
  latest_user_direction: simplicity is a first-class principle—retain what is reliably durable, discard what is not, and do not over-design a disconnect retry.
  installed_delivery: Included in release `sha256:360bf2ba72ab28818f7ad59e7324d1e4e9d57355bbd7a24c8de2ec815b2fe38b` from source commit `ff917291c536f604eb70b4d81217d88ee1915534`; Launcher committed activation `0d40a4de-c30f-4015-b70c-8a78cca25fb9` at control revision 231901 and new generation `23943-1791915076143` is running.
  pending_capsule_delivery: none

- id: installed-renderer-crash-black-screen-input-lag
  owner: /self/owner_dev_2; read-only crash audit `/self/compact_client_audit` completed
  reviewer: /self/owner_dev_2/reviewer
  checkout: /Users/bytedance/.morpheus/source_workspace-dev-2
  branch: `fix/renderer-oom-recovery`
  task_type: urgent_installed_renderer_crash_and_performance_bug
  depends_on: canonical `77e77047b27bb85ac8c3f14808b61ed0e20c5441`; installed release `sha256:dabbe328faeef56e71c03648f7377e481c1cb4d27422176ba0beec05d4cc6640`
  files: bounded typed active-item equality/signatures, lazy and bounded structured tool detail formatting, conversation projection performance fixtures, Electron `render-process-gone` evidence and controlled recovery shell
  base_commit: `77e77047b27bb85ac8c3f14808b61ed0e20c5441`
  status: installed_effective
  problem_model: User observed a black screen followed by severe input lag. Electron main survived while renderer PID 22834 crashed at 12:14:13 and replacement PID 78479 crashed at 12:14:33. Official Electron 37.10.3 arm64 symbolication proves both were V8/partition allocator fatal OOMs; the second traversed `Builtin_JsonStringify -> FastJsonStringifier::TrySerializeSimpleObject -> OutBuffer::Extend`. The selected thread has 203 rollout segments, 202 compact segments, about 703 MB total persisted data, a 31 MB maximum segment and a 2.9 MB maximum JSON line. Reload/hydration and conversation rebuild can repeatedly project, compare and format this history before virtual-list pruning.
  evidence: Crash reports are `~/Library/Logs/DiagnosticReports/Root Worker Runtime Helper (Renderer)-2026-10-13-121513.ips` and `.000.ips`. High-confidence unbounded allocation candidates are `threadItemsEqual` full-object stringify, active-command full-item signatures, and eager structured tool argument/output formatting before virtualization. There is no main-window `render-process-gone` handler; after each crash the user closed/reopened the black window. Subscription cleanup is symmetric and observed listener/heap counts fell after GC, so a monotonic listener leak is not supported. GPU pressure amplified lag but the crash stack is renderer V8 OOM.
  product_contract: Very long and repeatedly compacted threads must remain inspectable without allocating strings proportional to complete historical or active tool payloads during ordinary reload, equality checks or collapsed conversation rendering. Full typed audit payload remains available on explicit detail access. A renderer native crash must produce a restrained recovery shell with reason/evidence and user control; at most one bounded delayed automatic recovery may occur, followed by a stable safe shell rather than a reload loop or immediate rehydration of the same pathological thread.
  design_intent: Remove unbounded allocations at their typed data boundaries, defer expensive representation work until the corresponding visible/expanded row needs it, and make renderer crash recovery an explicit generation-aware lifecycle rather than treating window recreation as recovery.
  invariants: Preserve authoritative thread items and full durable audit payload; do not truncate model-visible or persisted facts; equality must remain semantically correct for live updates; collapsed previews remain useful and expanded details remain exact; current sessions/user input are not silently discarded; recovery cannot duplicate subscriptions, turns or tool execution; installed-state self-debug is required after delivery.
  prohibited_paths: No generic stringify/hash of complete payloads, no stringify-based instrumentation, no CSS-only hiding, no deleting/truncating rollout or thread history, no disabling GPU as the fix, no unlimited automatic reload, no provider/thread-id special case, no swallowing crash reason, and no claim that the already merged Compact/animation changes alone fix OOM.
  expected_implementation: Replace whole-object stringify comparison/signatures with typed identity/revision/field comparison whose cost does not scale with full output text; move structured tool pretty-printing behind visible/expanded detail access with a bounded collapsed preview; add allocation-safe metrics/breadcrumbs around normalization/projection/formatting; register main-window crash lifecycle evidence with renderer generation and current thread identity; show an existing-language recovery shell and prevent a second immediate crash from looping back into the same full hydration.
  regression_matrix: 200+ compact pairs; latest-boundary primary projection with MB-scale pre-boundary tool output; 3 MB current visible/collapsed tool payload; active output growth; equal and meaningfully changed active items; expand exact details; reload/cold restore; OOM/crashed/killed/clean-exit renderer reasons; first bounded recovery and second-crash backoff; subscription cleanup; narrow window/long error text; no persisted/model payload mutation.
  next_action: none; retain installed crash-regression watch. Recovery-shell reason variants remain covered by focused Electron tests rather than deliberately crashing the active renderer.
  validation: Audit used official Electron symbols and read-only installed/CDP/process/persisted-state evidence. Current third renderer is alive. Input-lag animation A/B remains proven: pausing/cancelling target infinite animations reduced renderer/GPU CPU from roughly 19%/33% to near idle. The merged latest-Compact boundary and static status rendering commits are immediate pressure reductions, not the OOM root-cause closure. The first owner execution ended in a model WebSocket disconnect before any file change; PM confirmed the checkout remained clean at `77e77047b` and resumed the same fixed owner. PM accepted iterative exact equality, lazy exact audit formatting, bounded collapsed DOM and generation-aware crash recovery, but rejected the initial silent search truncation. Amended commit `b77a379b` now scans all visible sources in bounded chunks, uses debounced cancellable async UI search, returns typed `limited` state at the 2000-result cap, surfaces explicit long-query validation and preserves far-tail/chunk-boundary/Unicode contextual casing. Fixed reviewer completed iterative re-review with final P0/P1/P2=0. Owner validation passed conversationSearch 24/24, focused search/Panels/Conversation suites, 448 frontend tests, 23 Electron tests, production build, Prettier, CJS syntax checks and diff check. PM Git merge into the partial-output + agent-path canonical main was conflict-free; canonical focused thread/conversation/search/recovery/Panels tests, Electron lifecycle tests and CJS syntax checks, production renderer build and diff check all passed.
  commit: mitigation owner `2ecf86cec52e18206f5d3e433418cf6154418b69`; mitigation canonical merge `77e77047b27bb85ac8c3f14808b61ed0e20c5441`; OOM/recovery owner `b77a379ba6681fe8ea9f682006775273a11720ed`; canonical merge `53fe274e3baf08edea97388b73a2143feaaf666c`
  installed_delivery: Included in release `sha256:360bf2ba72ab28818f7ad59e7324d1e4e9d57355bbd7a24c8de2ec815b2fe38b`. Installed self-debug loaded the 33-day `/self` thread with 206 compactions, zero console errors/warnings, zero active animations and about 15 MB used JS heap without black screen or immediate OOM.
  pending_capsule_delivery: none

- id: agent-path-uniqueness-restart-recovery
  owner: /self/owner_dev_3
  reviewer: /self/owner_dev_3/reviewer
  checkout: /Users/bytedance/.morpheus/source_workspace-dev-3
  branch: `fix/agent-path-uniqueness-recovery`
  task_type: high_priority_runtime_directory_recovery_bugfix
  depends_on: canonical `6a97455299ee1edf76f9b4dbe6ca28d3da6e4a76`; blocks final review of `responses-partial-output-item-checkpoint-recovery`
  files: provider-neutral agent path reservation/directory restore and resolution, native collaboration spawn/followup/close paths, persisted cold candidates, focused restart/duplicate-path tests; client projection only if backend convergence requires it
  base_commit: `6770368ba48f68c31df8d70070de3d9b8a22de6b`
  status: installed_effective
  evidence: Installed `thread/read` originally proved three distinct thread IDs simultaneously claim canonical path `/self/owner_dev` with the same `source_workspace-dev` cwd. The duplicate persisted directory entries made `/self/owner_dev/reviewer` listable but neither resumable nor closable. After release `sha256:4285d010...` installed canonical `6770368ba...`, both unfiltered `list_agents` and `list_agents(path_prefix="/self")` still fail before returning any result because cwd-derived path `/my_codex_root_worker_chat_cwd` maps to four persisted thread IDs. The installed renderer, release identity and current `/self` thread remain healthy; the remaining failure is specifically global list materialization treating an unrelated historical ambiguity as a fatal whole-list error.
  product_contract: The global canonical agent path namespace is unique. A second spawn for an existing path must reject before creating a thread; restart/restore must resume or deterministically select the existing authoritative thread and must never materialize another thread with the same path. Follow-up/read/list/close resolution must remain deterministic across live, final and cold-restored threads.
  design_intent: Fix uniqueness and recovery at the provider-neutral directory/reservation boundary so native and external agents observe the same path truth. Existing duplicate persisted data must converge safely without deleting audit history or guessing by recency.
  invariants: Preserve thread IDs and historical turns as audit facts; absolute and relative resolution semantics remain unchanged; raw ThreadId visibility rules remain enforced; final threads remain resumable when supported; close never targets an arbitrary duplicate; current `/self` and active WIP remain intact.
  prohibited_paths: No UI-only dedupe/hiding, no label/path suffix mutation, no hardcoded `/self/owner_dev`, no newest-thread/first-match/pop guess, no destructive deletion of persisted threads, no provider-specific workaround, and no broad registry restoration.
  expected_implementation: Prove where restart reconstruction bypasses or races path reservation; establish one authoritative path owner before materialization; represent duplicate persisted candidates as a typed ambiguity/reconciliation condition; make spawn reject atomically and follow-up/close either resolve the authoritative entry or return a precise ambiguity error without attempting a conflicting spawn.
  regression_matrix: concurrent same-path spawn; sequential spawn after final; restart with one persisted owner; restart with historical duplicate candidates; live plus cold duplicate; follow-up/read/list/close by absolute and relative path; native/external parity; different paths with the same final label; current thread WIP preservation.
  next_action: none; installed broad list, `/self` prefix, exact duplicate-prefix typed ambiguity and canonical-path owner read all passed.
  validation: PM design inspection confirmed token-bound reservation commit/release, separate Thread ID materialization admission, provider-neutral native/external spawn gate, typed ambiguity containing every conflicting Thread ID, no newest/first candidate selection, explicit Thread ID reconciliation and failure rollback without edge/notification side effects. Historical duplicate threads remain audit facts. Fixed reviewer completed iterative review with final P0/P1/P2=0. Owner reported registry 27 tests, thread-service `agent_path` 19 tests, concurrency/reconciliation cases, ambiguity mapper, debug app-server build and diff check. PM merged through Git without conflict as canonical `0944cf53bd5a5c667239e21d6605bcef0031d370`; canonical registry tests passed, but both canonical and original dev-3 commit reproducibly aborted the ambiguous persisted duplicate test with a default-stack overflow. Follow-up root-cause work used LLDB to rule out production recursion and identified oversized nested async frames in session bootstrap/per-turn config plus oversized test futures. The follow-up adds narrow concrete `Box::pin` boundaries, replaces the ambiguity fixture with two real cold persisted external candidates, and heap-pins the long cwd-derived root scenario. It does not raise `RUST_MIN_STACK`, ignore tests or weaken typed path/Thread ID assertions. Owner passed the exact ambiguity test, full `agent_path` filter 19/19, registry 27/27, debug app-server build and diff check in the default environment; the fixed reviewer completed nine incremental rounds with final P0/P1/P2=0. PM merged the follow-up as canonical `d0899b46555c3437e3d2bc120d11f2fd8064b4a1`; canonical default-environment validation confirms the original ambiguity test 1/1, registry 27/27 and debug app-server build pass. The full `agent_path` filter exposed one stable failure: `completed_agent_path_can_still_receive_followup_while_registered` timed out waiting for a transient pending-input snapshot. Owner reproduced it on the original dev-3 baseline and proved production behavior is correct: `trigger_turn=true` immediately lets the same authoritative completed session consume the pending input and record typed `InterAgentCommunication` history. The test-only follow-up retains the 5-second bound and all path/target assertions but waits for typed consumption in that same live session; no production behavior, timeout or trigger semantics changed. Fixed reviewer found P0/P1/P2=0; owner passed both exact tests, full `agent_path` 19/19, registry 27/27, debug app-server build and diff check. Broader app-server integration remains blocked by the pre-existing `content_parts` fixture compile debt.
  installed_regression_validation: PM design inspection confirmed prefix resolution/filtering now happens before persisted ambiguity aggregation, exact duplicate-prefix queries still return sorted/deduplicated `AgentPathAmbiguous`, unfiltered lists omit the complete ambiguity group with path/ThreadIds warning, and reservation/read/followup/close/provider-neutral paths remain unchanged. Fixed reviewer final P0/P1/P2=0. Owner passed the new installed regression, duplicate root/worker ambiguity, root/project prefix isolation, concurrency uniqueness, external parity, agent-runtime list plan, registry 27 and debug app-server build. Canonical validation passed the three exact directory/ambiguity tests, registry 27/27, debug app-server build and diff check.
  commit: owner `62214ff80928c0f336bb3bab0bfd1ab394b5968a`; canonical merge `0944cf53bd5a5c667239e21d6605bcef0031d370`; stack follow-up `da7edf4a015536cc08fb97ae74302b6e0483875e`; canonical stack follow-up merge `d0899b46555c3437e3d2bc120d11f2fd8064b4a1`; test-race follow-up `e30398ebbb`; canonical final merge `15c6d6b2d740a34f9229515a74d94116b0afccab`; installed-list owner `f6fa841f1d54d876f9b5aa45287726259ba86e24`; canonical installed-list merge `b81199171bbc53725fe00f50cf2cc7f6ea5b0087`
  installed_delivery: Release `sha256:360bf2ba72ab28818f7ad59e7324d1e4e9d57355bbd7a24c8de2ec815b2fe38b`; source commit `ff917291c536f604eb70b4d81217d88ee1915534`; activation `0d40a4de-c30f-4015-b70c-8a78cca25fb9`; committed revision 231901; active generation `23943-1791915076143`. Unfiltered and `/self`-prefixed `list_agents` returned successfully; exact `/my_codex_root_worker_chat_cwd` remained a typed four-ThreadId ambiguity; `read_agent("/self/owner_dev_3")` resolved the fixed owner deterministically.
  pending_capsule_delivery: none

- id: schedule-subscribe-model-visible-schema-contract
  owner: /self/owner_dev_2
  reviewer: /self/owner_dev_2/reviewer
  checkout: /Users/bytedance/.morpheus/source_workspace-dev-2
  branch: `fix/schedule-subscribe-schema-contract`
  task_type: high_priority_runtime_tool_schema_bugfix
  depends_on: canonical and installed `62b5bc96f00558d22b39714243c1fce3ef632478`; existing file-subscription schedule runtime semantics
  files: extension/function tool schema generation or normalization boundary, `ScheduleSubscribeArgs` emitted schema, focused protocol/file-subscription/tool-schema tests
  base_commit: `62b5bc96f00558d22b39714243c1fce3ef632478`
  status: installed_effective
  evidence: The model-visible tool declaration exposes `schedule_subscribe.schedule` as `string`, while the Rust executor deserializes the field as internally tagged `ScheduleSpec`. Direct calls therefore fail before execution with `invalid type: string ..., expected internally tagged enum ScheduleSpec`. The existing build-cache schedule was successfully unsubscribed before the mismatch was discovered; the replacement whole-disk cleanup schedule is not yet created.
  product_contract: `schedule_subscribe` exposes the existing structured schedule union directly to models: `once_after`, `once_at`, `every_interval`, `every_day_at`, and `every_week_at`, each with the current `kind` discriminator and exact required fields. Valid structured calls execute normally; invalid calls remain typed rejects.
  design_intent: Repair schema exposure/generation so it faithfully represents the current Rust/serde contract. Do not add a string parser or change scheduler behavior merely to accommodate a broken schema.
  invariants: Schedule variant names and fields, validation, timezone/time parsing, next-fire calculation, persisted subscription JSON, notification injection, lifecycle and unsubscribe behavior remain unchanged. Existing subscriptions remain compatible.
  prohibited_paths: No backend string schedule format, no serde tag/variant rename, no prompt-only/static current-session patch, no provider/thread special case, no swallowed invalid input, and no duplicate schedule DTO that can drift from runtime persistence.
  expected_implementation: Find the schema generation/normalization/provider conversion layer that collapses the internally tagged enum to string; preserve the object union/discriminator and `$ref`/`oneOf` semantics at the generic boundary where possible. Prove the actual emitted model-visible schema rather than only testing Rust deserialization.
  regression_matrix: Emitted schema requires a structured schedule object and contains all five variants; valid calls for all variants deserialize and retain compiled semantics; wrong kind, missing/extra fields and string schedule reject; persisted roundtrip unchanged; shared native/external schema conversion remains consistent.
  next_action: none; retain installed schema regression watch
  validation: Owner identified the generic schema sanitizer as the root cause: schemars emitted inline `oneOf`, but the sanitizer recognized only `anyOf`, added `type:string`, then discarded the unknown `oneOf`. The implementation converts `oneOf` only when every branch has a required, mutually exclusive single-string discriminator; ambiguous/overlapping variants, numeric discriminators and mixed `anyOf`/`oneOf` are rejected rather than widened. Fixed reviewer completed three rounds and closed test-type, unconditional-conversion, keyword-conflict and numeric-discriminator findings; final P0/P1/P2 = 0. Owner passed four focused file-subscription schedule tests, the protocol tagged JSON roundtrip, tool-types/tool-service checks, debug app-server build and diff check. PM design inspection confirmed no string parser, serde/persistence change or widened ambiguous union. PM repeated the focused file-subscription and protocol tests on dev-2 and canonical main; canonical debug app-server build and diff check passed. Complete Capsule release `dabbe328...` from canonical `6a9745529` installed successfully. Installed model-visible tool schema exposed `schedule` as the structured `ScheduleSpec`, and a direct `every_day_at` call succeeded without compatibility wrappers. Self-debug attached to the new artifact with Electron 37.10.3, console 0 errors/0 warnings and no error-boundary/alert surface. Full crate test targets remain blocked by pre-existing missing test dependencies; workspace fmt remains blocked by unrelated existing formatting drift, while changed code was targeted-formatted.
  commit: owner `7ef054835d`; canonical merge `6a97455299ee1edf76f9b4dbe6ca28d3da6e4a76`
  installed_delivery: release `sha256:dabbe328faeef56e71c03648f7377e481c1cb4d27422176ba0beec05d4cc6640`; activation `ed975cce-0cdc-4b38-be27-ba9afada35f1`; committed receipt revision `217459`; source generation `23943-1791807365904`; active generation `23943-1791812236131`; previous release `sha256:fbfefcf51e9c5f0aca9c8663ecf89c9769d045991bad5040307d7c6468a611c3`
  installed_schedule: subscription `01a13056-8be9-7513-b936-35f91c38317f`; label `daily-safe-disk-cleanup`; every day at `01:00 Asia/Shanghai`; first fire completed `2026-10-13 01:00 Asia/Shanghai`, releasing approximately `52.8 GiB` while preserving active dev WIP and Launcher current/previous/Seed
  pending_capsule_delivery: none

- id: composer-single-submit-duplicate-user-message
  owner: /self/owner_dev_2
  reviewer: /self/owner_dev_2/reviewer
  checkout: /Users/bytedance/.morpheus/source_workspace-dev-2
  branch: `fix/composer-duplicate-input-submit`
  task_type: installed_client_intermittent_input_submission_bugfix
  depends_on: canonical and installed `bfe6a29e648c5555d0cf2d88a5c05b538fe96d76`; avoid overlapping the active Responses partial-output transport/history task
  files: root-worker composer/send flow, Electron IPC and typed user-input live/replay projection as evidence requires; app-server submission boundary only if duplication is proven there
  base_commit: `bfe6a29e648c5555d0cf2d88a5c05b538fe96d76`
  status: installed_effective
  evidence: User observed an intermittent case where one send action produced two identical user messages. The user clarified that the draft text itself was not duplicated before send.
  product_contract: One explicit send intent creates exactly one accepted user-input fact and one corresponding turn. Enter and the send button share one submission boundary; draft clearing and failure recovery cannot resubmit an accepted attempt. Two separately intended messages with identical content remain valid and must both be preserved.
  problem_model: The duplicate may be a client submit reentrancy, duplicate Electron IPC delivery/turn creation, or one authoritative backend item projected twice through live plus snapshot/replay. Diagnosis must count submit calls and compare request/turn/item ids and authoritative thread/read contents rather than infer from identical text.
  invariants: Preserve typed EventMsg/ThreadItem display facts, live thread/read authority, IME/Shift+Enter/attachments/skills/voice/thread-switch behavior, explicit failure recovery and intentional rapid identical messages. Do not alter Responses partial-output or Compact projection semantics.
  prohibited_paths: No content-string or timing-window dedupe, no broad debounce that drops legitimate messages, no CSS/DOM-only hiding, no button-only lock that leaves Enter reentrant, no provider/thread special case, and no broad idempotency protocol without proof that duplication crosses IPC.
  regression_matrix: Enter once; send button once; key repeat; keydown/form-submit overlap; IME composing Enter; pending request reentry; resolve/reject; reconnect/reload; live+snapshot convergence; attachment/skill cleanup; two intentional identical sends; listener remount cleanup.
  next_action: none; retain installed regression watch
  validation: Owner proved the duplicate at the shared frontend submission boundary: one draft could invoke `sendMessage` twice under concurrent triggers. Current DOM, authoritative thread/read, rollout inspection and typed-identity convergence tests found no evidence of backend double-write or live/replay double projection. The fix adds synchronous attempt ownership, accepted-draft identity consumption, reject recovery, protection for a newly edited draft while the prior request is pending, IME composing guards, and synchronous draft ref/state convergence for native/Computer Use setText. Focused frontend tests passed 320/320, production Vite build, Prettier and diff check passed. Fixed reviewer found one P1 and one P2, both closed; final P0/P1/P2 = 0. PM design inspection confirmed shared attempt ownership, object-identity rather than content dedupe, failure retry, preservation of newer drafts and no IPC/backend expansion. Canonical focused suites passed 37/37, production build, Prettier and diff check passed. The full frontend suite has two unrelated existing Browser bootstrap/debug-target source-structure failures; all submission tests pass. Complete Capsule build produced schema 2 release `fbfefcf...` with 293 entries, sourceCommit `62b5bc96f...`, arm64 app-server, cooperative supervision contract and strict/deep valid Runtime signature. Installed self-debug on isolated chat `01a1300e-dde8-7131-ac8e-131d50ba454a` proved two immediate `Cmd+Enter` triggers created one user item, button submission created one item, two intentional same-text button submissions created two distinct items, reload preserved exactly three unique user items and three replies, and a composing key event retained the draft without sending. Renderer URL is inside the new artifact, Electron is 37.10.3, console has 0 errors/0 warnings, and no error-boundary/alert surface is present. Reject/retry remains covered by the focused attempt-gate test rather than destructive installed fault injection.
  commit: owner `590843478930a94284c6e09ad1e045ff88db6aee`; canonical merge `62b5bc96f00558d22b39714243c1fce3ef632478`
  installed_delivery: release `sha256:fbfefcf51e9c5f0aca9c8663ecf89c9769d045991bad5040307d7c6468a611c3`; activation `8f1abb2b-b141-4a54-9234-c0170a25404d`; committed receipt revision `214627`; source generation `23943-1791804787951`; active generation `23943-1791807365904`; previous release `sha256:9e4bdac00f966e9902bbfc61d522155d2b6533152ad9d7822be712c962877bc8`
  pending_capsule_delivery: none

- id: responses-partial-output-item-checkpoint-recovery
  owner: /self/owner_dev
  reviewer: /self/owner_dev/reviewer
  checkout: /Users/bytedance/.morpheus/source_workspace-dev
  branch: `fix/responses-partial-output-checkpoint-recovery`
  task_type: queued_provider_transport_and_typed_history_recovery_feature
  depends_on: completion of an active dev checkout; current Responses WebSocket retry/fallback and output-item persistence semantics
  files: model-service stream state, thread-service sampling/retry loop, provisional display events, typed recovery/error projection and focused transport/history/client tests
  base_commit: `bfe6a29e648c5555d0cf2d88a5c05b538fe96d76`
  status: installed_effective
  problem_model: Current transport retries/falls back only before business output. After partial output it preserves completed items, executes completed tool calls, drops unfinished items from durable history, but ends the sampling loop with `StreamAfterPartialOutput` and does not continue. Live partial text may remain visible until later convergence.
  product_contract: `response.output_item.done` is the durable recovery checkpoint. Text deltas belonging to an item that has not reached `done` are ephemeral preview only; on disconnect they are removed immediately from the UI, runtime projection and every persisted representation, and never become a durable message or interrupted-text card. Rollout, thread history, display snapshot, reload cache and model-visible history must contain none of the partial text payload. Persistence may retain only a bounded typed interruption/recovery fact without the discarded text. Completed items remain in exact order. Recovery continues from the completed-item boundary rather than replaying or discarding completed work.
  design_intent: Preserve low-latency streaming while making incomplete text explicitly disposable and completed response items durable. Avoid both whole-response replay and misleading partial-message persistence.
  invariants: Never duplicate tool execution or completed assistant items; preserve completed item ordering and call/output correlation; incomplete text must disappear consistently from live state and all reload/durability paths; model context includes only completed items, tool outputs and payload-free typed recovery facts; provider-neutral behavior; no use of an incomplete response as `previous_response_id`.
  prohibited_paths: No silent promotion of partial text to a completed message, no interrupted partial-text audit card, no persistence of discarded text in rollout/history/snapshot/cache/model context, no string-overlap dedupe, no blind whole-request HTTP replay after completed items/tool calls, no UI-only deletion while stale partial content remains in runtime or storage, and no exactly-once claim without a durable execution ledger.
  expected_implementation: Track active provisional item separately from committed `output_item.done` items; emit a typed retract/remove event on disconnect; if zero items committed, use existing safe retry/fallback; if items committed, rebuild a new sampling request from durable history plus completed items and tool outputs, with a typed recovery marker, while preventing already executed calls from replaying.
  regression_matrix: partial text before any done item; completed text then partial text; completed tool call then partial text; multiple completed calls/items; disconnect before/after tool execution; WebSocket retry and HTTP fallback; live UI removal; rollout/history/snapshot/cache/reload contain no discarded payload; model input contains no discarded payload; no duplicate tool side effect; continuation ordering; native/external provider parity.
  paused_discovery: Checkout was clean at canonical `5a25b85f4`; no implementation or tests were started. Read-only exploration confirmed `output_item.done` is the durability boundary; delta/start events do not enter rollout/history, but the client live cache lacks a typed retract. `LastResponse` exists only after completed responses and reset clears incremental state. Partial output currently ends in `StreamAfterPartialOutput`; completed tool futures/outputs may still persist, but sampling does not continue. There is no cross-crash exactly-once ledger, so ambiguous tool execution must fail closed. Recovery design must also cover provisional reasoning, custom tool input and plan projections, a payload-free typed recovery fact, and a durable tool-execution ledger or equivalent proof.
  next_action: none; retain focused retraction/reload/tool-side-effect regression coverage. Destructive transport fault injection was not forced into the active user thread.
  validation: Runtime restarts interrupted earlier owner/reviewer turns but preserved the checkout. Iterative review rounds closed durable tool proof, no-store fail-closed, Compact latest-canonical, plan cleanup, attempt-scoped preview, approval/exec-intercept and raw-vs-display identity gaps. Final reviewer found the remaining P1 that `ItemRetracted` was delivered through best-effort `send_event` before crossing a persistence barrier; owner replaced it with `retract_items_durable` ordered append -> flush -> live/display mutation -> trace/deliver, and mapped append/flush/no-backend failure to `DurableCheckpointFailed`/fatal fail-closed paths. PM design inspection confirmed `output_item.done` checkpoint persistence, attempt-scoped display identity, raw provider call-id separation, durable tool call/output proof and apply-patch fatal retraction failure align with the brief. Final review P0/P1/P2/P3=0. Owner focused validation passed: thread-service retraction 5, sampling recovery 10, app-server patch/retract/approval/duplicate-id cases, command-service identity, exec JSONL, thread-history retract, root-worker 285 tests and production build, debug app-server build and `git diff --check`; worktree clean. PM merged through Git without conflicts, then canonical integration passed root-worker thread+conversation tests and thread-service `retraction_` focused tests.
  commit: owner `5e8571f7cffa0cc157057f62fe70a687187ac8fc`; canonical merge `a90dcaebafcf6a8c377f7f7ba7d24b12077a8d59`
  installed_delivery: Included in release `sha256:360bf2ba72ab28818f7ad59e7324d1e4e9d57355bbd7a24c8de2ec815b2fe38b` from source commit `ff917291c536f604eb70b4d81217d88ee1915534`; durable retraction, cold-reload exclusion and duplicate-side-effect semantics remain covered by focused backend/client tests.
  pending_capsule_delivery: none

- id: compact-summary-marker-message-single-projection
  owner: /self/owner_dev_3
  reviewer: /self/owner_dev_3/reviewer
  checkout: /Users/bytedance/.morpheus/source_workspace-dev-3
  branch: `fix/compact-summary-single-projection`
  task_type: high_priority_typed_history_display_regression
  depends_on: canonical `9afc03317d0c1068ed1687d81a3a03f28b8a4ef6`; installed release `sha256:b994060cabc7856ddd635b5eb1c4153a9d3adbbb8bac1cd9a5858a4315689dcd`
  files: compact EventMsg/ThreadItem projection, live/cold thread snapshot normalization, Conversation rendering and focused search/virtualization tests
  base_commit: `9afc03317d0c1068ed1687d81a3a03f28b8a4ef6`
  status: installed_effective_static_and_renderer_evidence_pending_live_timing_trigger
  problem_model: The merged ownership/adjacency fix is installed, but a new installed-state regression remains: when Compact is triggered, its marker/summary is not projected into the current conversation in real time and becomes visible only after the compact cycle has completed and/or a later authoritative snapshot refresh. The likely gap is between durable Compact facts and live EventMsg/ThreadItem/client-cache delivery; exact backend-vs-client boundary must be proven rather than inferred. The prior duplicate ownership and misplaced adjacency regressions remain part of the same contract.
  product_contract: Preserve a Compact marker as the structural timeline boundary, but do not render the concrete summary body in the marker. The immediately following typed message item is the sole canonical display owner for the full summary. Marker and summary form an adjacent stable pair at the real Compact boundary: `items before compact -> marker -> summary message -> items after compact`. Every real Compact renders exactly one such pair across live display and reload.
  design_intent: Separate event-boundary semantics from summary-content ownership without deleting typed history or hiding duplicate DOM after projection.
  invariants: Typed EventMsg -> ThreadItem remains the display path; model context and display remain separate; loaded thread/read remains a complete live snapshot and cold restore uses persisted history; multiple real compactions remain distinct and their marker/summary pairs never interleave; stable identity, adjacency, chronological order, search, virtualization and reload remain consistent.
  prohibited_paths: No CSS hiding, component-only DOM relocation, UI string matching, time/index/content-equality dedupe, provider/thread special case, deletion of the typed summary message, mutation of historical audit facts, raw-marker restoration as the new primary path, or persisted+live snapshot merge.
  regression_matrix: live marker+message ownership; marker/summary adjacency with ordinary message/tool items before and after; legacy marker-only restore; typed-message-only; two distinct compactions whose pairs do not cross; loaded read and cold reload order; stable ids; search; virtualization; provider parity.
  pm_design_finding: Initial marker ownership and atomic adjacency design passed, but the first implementation used length-based summary selection. Incremental commit `812edff71990805f297e97d3a2fda63e6617f675` removes that heuristic across thread-history, app-server-protocol and app-server projection: later authoritative incoming text wins unless it is a strict prefix of the existing complete text; typed equality preserves the typed original including whitespace.
  next_action: retain installed regression watch; capture a safe real Compact trigger to prove pre-done multi-delta growth and immediate post-Compact continuation timing
  validation: Prior owner/canonical focused suites and build passed. Reopened owner implementation makes the first non-commentary assistant item the canonical summary, assigns stable `${marker_id}:summary` identity before completion, streams real deltas into it, excludes commentary/extra assistant/reasoning/tool items from display ownership while retaining complete provider/model history, and makes final marker/persisted authority use the selected canonical text. Fixed reviewer completed multiple rounds with P0/P1/P2 = 0. Owner passed ordinary/staged focused Compact tests, plan-mode contributor test, debug app-server build, targeted rustfmt check and diff check. App-server compact E2E remains blocked before execution by the pre-existing unmodified `CollabAgentToolCall.content_parts` pattern compile debt. Release `sha256:9e4bdac...` from canonical `bfe6a29e...` is now installed and renderer identity/console/error-boundary checks pass; the live timing contract still needs a safe real Compact trigger because completed DOM inspection cannot prove pre-done delta timing.
  commit: prior owner `40ee12a240b2a1ebf3ad80958b5f26b204f3135b`; authority rework `812edff71990805f297e97d3a2fda63e6617f675`; prior canonical merge `351b1e5e1f8c21d375d554f8ea33e2aa8f197119`; live-stream owner `c236d55c5720d78600feca3b0e6ac6b9fad37e3f`; live-stream canonical merge `bfe6a29e648c5555d0cf2d88a5c05b538fe96d76`
  pending_capsule_delivery: none; installed in `sha256:9e4bdac00f966e9902bbfc61d522155d2b6533152ad9d7822be712c962877bc8`

- id: compact-latest-summary-conversation-boundary
  owner: /self/owner_dev_2
  reviewer: /self/owner_dev_2/reviewer
  checkout: /Users/bytedance/.morpheus/source_workspace-dev-2
  branch: `fix/compact-latest-summary-boundary`
  task_type: high_priority_compact_display_boundary_bugfix
  depends_on: canonical `6a97455299ee1edf76f9b4dbe6ca28d3da6e4a76`; installed release `sha256:dabbe328faeef56e71c03648f7377e481c1cb4d27422176ba0beec05d4cc6640`
  files: root-worker typed conversation presentation and focused reload/live/search/virtualization tests; app-server/thread-read audit projection is read-only contract evidence
  base_commit: `6a97455299ee1edf76f9b4dbe6ca28d3da6e4a76`
  status: installed_effective
  problem_model: Installed `window.codexDesktop.readThread(id, true)` proves `/self` returns three and `/cp_http_api` returns two historical `contextCompaction + :summary` audit pairs. Root-worker primary conversation currently projects every retained historical pair into ordinary cells, and the frontend regression test explicitly requires all pairs to remain visible.
  product_contract: After each completed Compact, the primary conversation starts at the latest Compact marker and its single typed summary message. All items before that boundary, including every earlier Compact marker/summary pair, are absent from the primary conversation. Authoritative thread snapshots, durable rollout/audit history and archived/lazy detail access continue retaining historical typed facts.
  design_intent: Make the latest Compact the sole visible replacement-history boundary in the root-worker presentation across live delivery and reload, without deleting or weakening provider-neutral thread/read and audit evidence.
  invariants: Keep typed EventMsg -> ThreadItem ownership; preserve stable latest marker and `${marker_id}:summary` identity; loaded thread/read remains live authority and cold restore remains persisted authority; thread/read and thread/turns/list may retain historical audit pairs; do not mutate rollout or model-visible replacement history; live and fresh reload presentation must match.
  prohibited_paths: No CSS/DOM hiding, text matching, deleting durable compact facts, app-server projection pruning that removes audit/lazy inputs, suffix-only filtering, collapsing all audit history, or weakening latest-summary streaming.
  regression_matrix: zero/one/two/three compactions; authoritative snapshot retains all typed pairs while primary cells start at latest pair; live second Compact removes the first pair from presentation atomically; loaded and cold reload presentation match; same-turn items after latest Compact remain; items before latest boundary disappear; latest summary streaming identity and adjacency remain stable; search/virtualization exclude prior summaries; archived/lazy audit access remains available; unmatched ordinary `:summary` IDs remain visible; provider-neutral paths.
  next_action: none; retain installed regression watch.
  validation: Installed self-debug and direct preload `readThread` evidence captured on 2026-10-13. Owner and fixed reviewer report presentation-only implementation aligned with the contract; Conversation 86/86, thread/search/virtualization 302/302, two Rust Compact focused tests, debug app-server build, Prettier and diff check passed. Reviewer found and owner fixed an active-command-tail boundary leak; final P0/P1/P2=0.
  commit: owner `3fff6d5f4b fix: show only latest compact boundary`; canonical merge `77e77047b27bb85ac8c3f14808b61ed0e20c5441`
  installed_delivery: Included in release `sha256:360bf2ba72ab28818f7ad59e7324d1e4e9d57355bbd7a24c8de2ec815b2fe38b`. Installed `/self` primary conversation and Thread Analysis loaded successfully; 206 compactions are represented by the current boundary/analysis rather than repeated historical primary cells, and static Done rendering remains correct.
  pending_capsule_delivery: none

- id: rustponsesapi-websocket-partial-output-fallback
  owner: /self/transport_design_audit
  reviewer: none
  checkout: /Users/bytedance/.morpheus/source_workspace
  branch: `main` (read-only audit)
  task_type: provider_transport_reliability_investigation
  depends_on: current rustponsesapi Responses WebSocket/HTTP transport implementation
  files: provider WebSocket stream retry/fallback, HTTP transport handoff, typed stream/history persistence and focused transport tests
  base_commit: initial audit `20160d63e`; upstream comparison at canonical `d0899b46555c3437e3d2bc120d11f2fd8064b4a1`
  status: investigated_upstream_comparison_complete
  evidence: User observed `stream disconnected after partial output: stream disconnected before completion: WebSocket protocol error: Connection reset without closing handshake` and expected HTTP retry.
  problem_model: A partial WebSocket stream cannot be naively replayed over HTTP because already observed assistant/tool deltas may be duplicated or produce ambiguous side effects. The original Morpheus behavior retried/fell back only before business output, but canonical `a90dcaeba` now durably retracts provisional deltas, preserves completed-item checkpoints, records typed recovery and resumes from durable history; missing durability proof and exhausted recovery remain fail-closed. OpenAI Codex reference commit `78245b47af2a7aafcabe025828ceecca69db4df1` instead treats WebSocket read/EOF/Close as ordinary retryable stream errors regardless of partial output, drains completed tool calls, rebuilds from current durable history and falls back to HTTP after the WebSocket retry budget.
  invariants: No duplicated assistant content or tool execution; preserve previous_response_id/incremental semantics, typed history transparency and provider-neutral completion ordering.
  prohibited_paths: No blind retry after partial output, no silent truncation treated as success, no UI-only suppression, and no transport-specific corruption of tool transaction history.
  next_action: No additional transport-state-machine change from the upstream comparison. Preserve Morpheus durable checkpoint/retraction gates and add end-to-end checkpoint recovery coverage in a later focused test tranche; do not copy upstream's unguarded unified retry behavior.
  validation: The initial read-only audit confirmed pre-output bounded WebSocket retry then HTTP fallback and the former partial-output non-retry guard. The later read-only comparison at OpenAI Codex reference commit `78245b47af` found: incomplete deltas are displayed but not added to durable model history; completed items remain in history; completed tool calls are drained and their outputs recorded after stream error; retry rebuilds from `clone_history()`; WebSocket budget exhaustion can switch to HTTP without a partial-output gate; `previous_response_id` is created only after `response.completed`; there is no unfinished-response resume cursor, typed provisional retraction evidence or exactly-once tool guarantee. Current Morpheus differs by durable provisional retraction, completed-item checkpoint recovery, typed `ModelStreamRecovery`, dispatch-after-durable-proof and fail-closed behavior when recovery cannot be proven.
  commit: read-only audit; implementation delivered through partial-output canonical merge `a90dcaebafcf6a8c377f7f7ba7d24b12077a8d59`

- id: rustponsesapi-hosted-web-search-capability-negotiation
  owner: /self/owner_dev
  reviewer: /self/owner_dev/reviewer
  checkout: /Users/bytedance/.morpheus/source_workspace-dev
  branch: `fix/rustponses-hosted-web-search-capability`
  task_type: provider_capability_and_tool_planning_bugfix
  depends_on: installed rustponsesapi web-search content-capability slice; available dev checkout
  files: provider capability declaration, hosted-tool planning/filtering, turn configuration and focused tests
  base_commit: `20160d63e`
  status: installed_effective
  evidence: User observed `Hosted tool 'web_search' requires authorization and metering that are not supported by rustponsesapi.`; owner_dev_2 then failed twice at model request startup with the same error while attempting to resume the lifecycle task.
  product_contract: rustponsesapi must not receive a Hosted web_search tool when its authorization/metering path cannot support it; supported non-hosted/search-content behavior must remain available through the correct capability.
  prohibited_paths: No provider-name UI workaround, no blanket disabling of all search capability, no swallowing the provider error after request dispatch.
  next_action: none; retain installed regression watch while owner turns continue
  validation: Owner reports model-service provider runtime 22 passed; config web_search tests passed; focused thread-service Codex filtering, API-key support, explicit Live/Cached zero-request failure, startup prewarm zero-transport failure and resume/fork propagation passed; final wire tools test passed with 32 MiB test stack; debug app-server build and diff check passed. Fixed reviewer final P0/P1/P2 = 0. PM design inspection confirmed auth-source precedence, typed capability separation, canonical planning filter, explicit-mode pre-network gates and resume/fork propagation. Canonical combined validation passed: model-service provider runtime, config web_search, final wire tools with 32 MiB stack, app-server thread_status 25/25, debug app-server build and diff check. Launcher committed-selection receipt control revision 210358 proves activation `708a1b1b-b86b-496e-8f53-2245e8771109` committed release `b994060...` from source generation `23943-1791780461518`; selected/externalCurrent/activeLaunch and payload/app-server paths all point to that release, active generation is `23943-1791801586294`, and manifest metadata sourceCommit is canonical `9afc03317...`. Installed owner_dev_2 and owner_dev_3 native turns both started successfully without the prior Hosted web_search authorization/metering startup failure. App-server capability integration and tool-service unit targets remain blocked before test execution by unrelated existing compile debt.
  commit: owner `f3ac0601b5c6c3b281a411f7d3c1284022ef6762`; canonical merge `9afc03317d0c1068ed1687d81a3a03f28b8a4ef6`

- id: thread-tree-remembered-nonrecursive-expansion
  owner: /self/owner_dev_2
  reviewer: /self/owner_dev_2/reviewer
  checkout: /Users/bytedance/.morpheus/source_workspace-dev-2
  branch: `fix/thread-tree-remembered-nonrecursive-expansion`
  task_type: queued_user_visible_tree_interaction_fix
  depends_on: completion and canonical merge of `thread-tree-stale-lifecycle-truth`
  files: AgentTree expansion state ownership/persistence and focused component tests
  base_commit: `39ef550230454fd569d1fd868c7b150d5509beb2`
  status: installed_effective
  product_contract: Expanding a node reveals only its direct children and never recursively opens all descendants. Newly seen nodes default collapsed. Explicit user expansion/collapse choices survive refresh and project/thread navigation; tree rebuilds and lifecycle updates do not reset them.
  invariants: Selection, lifecycle status, counts, deletion and context menus remain unchanged; persistence keys use stable node identity and are bounded/cleaned for deleted nodes.
  prohibited_paths: No default recursive expansion, no global expand-all side effect, no array-index/path-label-only unstable key, no resetting preferences on metadata refresh, and no unbounded stale persistence.
  regression_matrix: first load; nested depths; open parent with closed descendants; manual states across rerender/reload/navigation; new/deleted nodes; lifecycle refresh; project switch.
  next_action: none; retain installed regression watch
  validation: Initial dispatch ended before implementation with typed `SystemError`, then resumed successfully after Hosted capability installation. Owner reports explicit expansion preferences are versioned, bounded to 512 and keyed by stable `threadId`; selection ancestor reveal/suppression is non-persisted and project collapse remains independent. Fixed reviewer found and closed malformed persisted identity handling plus reveal/suppression state-matrix gaps, then approved with P0/P1/P2 = 0. Focused frontend tests 405/405, production build, Prettier and diff check passed; checkout clean. PM design inspection confirmed stable identity, bounded cleanup, non-persisted selection reveal, independent project collapse and no prohibited recursive/default expansion path, then merged through Git. Installed self-debug on release `sha256:9e4bdac...` proved newly visible children default collapsed; expanding `owner_dev_2` revealed only its direct reviewer while the reviewer's descendants remained collapsed; explicit expanded and collapsed choices survived renderer reload. PM restored the test preference store to an empty entry list after verification.
  commit: owner `85932faa8f30d979f9de9b2564bc9977c6a58210`; canonical merge `d3048e7a6902e149f27bc956d8b7ac5b8f5762e8`
  pending_capsule_delivery: none

- id: inter-agent-card-collapsible-content
  owner: /self/owner_dev
  reviewer: /self/owner_dev/reviewer
  checkout: /Users/bytedance/.morpheus/source_workspace-dev
  branch: `fix/inter-agent-card-collapsible-content`
  task_type: high_priority_user_visible_ui_regression
  depends_on: installed single-card presentation release `sha256:71b8a4774db4387ede41a9214e4e7596aa9b157a7bde8fb06703283126d6e1a6`; canonical `20160d63e`
  files: `apps/root-worker-prototype/src/components/Conversation.tsx`, inter-agent styles and focused conversation/browser/search/virtualization tests
  base_commit: `20160d63e`
  status: installed_effective_with_live_image_fixture_unavailable
  problem_model: The single-card fix placed ordered follow-up content inside `<summary>` so it remained visible when audit details were closed. This preserved one-card ownership but made long follow-up text effectively non-collapsible: toggling `<details>` hides only audit while the full body remains in the summary.
  product_contract: An inter-agent event remains one coherent card. Collapsed state shows route/status/time plus a bounded content preview; expanded state shows the full ordered text/image content and audit details. The same content must not be duplicated, and expanding/collapsing must work by pointer and keyboard. Image zoom must not toggle disclosure.
  design_anchor: Reuse the installed single-card visual language and native disclosure affordance; this is a bounded interaction correction, so no image generation is needed.
  design_intent: Separate content visibility state from card ownership. Keep typed content inside the same card, but make the closed state genuinely compact and the open state complete.
  invariants: Preserve typed text/image ordering, legacy/typed convergence, grouped events, image zoom/unavailable placeholders, route/status/time, search indexing, virtualization correction, reload consistency and accessible disclosure semantics.
  prohibited_paths: No sibling Follow-up content card, no duplicate summary/body text, no protocol rollback, no lossy plain-text flattening, no hiding all content without a preview, no image click disclosure toggle, and no fixed operation/item-id special case.
  regression_matrix: short and long text-only; collapsed/open; image-only; text-image-text; unavailable image; single/grouped entries; outgoing/incoming/child completion; pointer and keyboard disclosure; image zoom; reload; search; virtualization.
  next_action: none; retain image-click isolation coverage from the focused real-Chromium regression until a natural installed typed-image inter-agent card is available
  validation: Owner reports Conversation 54/54, real Chrome regression 1/1, projection 82/82, search 9/9, virtualization 10/10, thread 273/273, production frontend build and diff check passed. Fixed reviewer completed iterative review with no blocking finding. Canonical merge `5a25b85f4` is an ancestor of installed source commit `6a9745529`, so Capsule delivery is complete. Installed self-debug on the current `dabbe328...` renderer used a real long outgoing inter-agent card: closed state had one card/content owner, `aria-expanded=false`, visible bounded content height `112px` versus `579px` scroll content; pointer expansion changed to `aria-expanded=true`, `max-height:none`, and exposed the complete tail; focused Space collapsed it back to `aria-expanded=false`. Electron 37.10.3 and console 0 errors/0 warnings were confirmed. No natural installed typed-image inter-agent card was available; image-click disclosure isolation remains covered by the owner's real-Chromium regression rather than a fabricated installed fixture.
  commit: owner `c17e0913cad79806e11c7af54d3dfd4d00785a98`; canonical merge `5a25b85f4ae21b3306f831eb6098fb1b96187d29`
  pending_capsule_delivery: none; included in installed source commit `6a97455299ee1edf76f9b4dbe6ca28d3da6e4a76`

- id: thread-tree-stale-lifecycle-truth
  owner: /self/owner_dev_2
  reviewer: /self/owner_dev_2/reviewer
  checkout: /Users/bytedance/.morpheus/source_workspace-dev-2
  branch: `fix/thread-tree-stale-lifecycle-truth`
  task_type: high_priority_runtime_client_lifecycle_truth_bugfix
  depends_on: installed release `sha256:b994060cabc7856ddd635b5eb1c4153a9d3adbbb8bac1cd9a5858a4315689dcd`; canonical `9afc03317d0c1068ed1687d81a3a03f28b8a4ef6`
  files: thread list/read lifecycle projection in app-server/thread-service, root-worker thread metadata merge/refresh and focused backend/frontend tests; no broad lifecycle refactor
  base_commit: `9afc03317d0c1068ed1687d81a3a03f28b8a4ef6`
  status: installed_effective
  problem_model: The installed lifecycle authority fix now produces the correct user-visible `Done` label for quiescent threads, but the Done indicator still uses a blue/slate legacy token. Self-debug on release `b994060...` measured `.tree-inline-status.done` as `background-color: rgb(75, 85, 99)` while the Done label is neutral gray `rgb(120, 113, 108)`. The original stale `active`/`systemError` metadata and client convergence problem remains the backend context, but this reopened slice is specifically the semantic visual mapping from typed Done to its indicator token.
  product_contract: The tree must show user task activity/result, not runtime residency. The current `/self` PM may be Active while its turn runs; waiting work renders the appropriate Waiting state; any thread with no current work and no authoritative failure renders Done, including cold/nonterminal threads that may be resumed later. `loaded/notLoaded` is internal authority-routing information and must not appear as Inactive, Not loaded or Idle in text, color, accessibility or aggregate counts. A historical system error may remain visible only if it is the authoritative terminal failure; successful cold replay/read must converge the tree away from stale system error. The Done indicator must restore the prior light-neutral-gray completion visual, not the current dark blue/slate dot and not a newly invented approximate color.
  design_intent: Fix lifecycle authority at the narrow list/read/runtime boundary, then make client metadata converge when a newer authoritative snapshot arrives. Preserve genuine active and genuine terminal error states instead of cosmetically translating labels. User-facing color semantics remain: Active green, waiting categories use existing colors, Done uses the existing completion gray, and Failed/System error use error/blocked styling. Done means current work is quiescent/closed, not that the thread can never run again.
  invariants: Loaded/running threads use provider-neutral live runtime status; unloaded/cold threads use persisted authoritative lifecycle/history; runtime residency remains internal and separate from user-facing task state; no app-server/client persisted-live state synthesis for loaded truth; final/error ordering remains monotonic unless explicit live activity reopens it; provider parity and reload consistency remain.
  prohibited_paths: No thread-id/path/tool-name special cases; no age/updatedAt timeout heuristic; no blanket mapping Active/System error to Done/Inactive; no UI-only override; no mutation of historical audit items; no broad registry restoration or weakening of terminal lifecycle preservation.
  regression_matrix: loaded active thread; loaded waiting thread; completed and cold/nonterminal no-current-work threads render Done gray; no Inactive/Not loaded/Idle user-visible state; unloaded completed thread whose listing metadata says active; unloaded successful thread whose listing metadata says systemError; genuine terminal systemError; read-before-list and list-before-read; selected and non-selected sidebar rows; reload; project aggregate active/failed counts; native/external provider parity.
  evidence: Installed UI `/self` correctly Active. Stale rows: `01a124f9-2ae8-7e12-8400-dbdef0687c43` listed active but thread/read notLoaded with completed last turn; `01a1204d-f39a-70b1-891c-8d585df49493` listed systemError but thread/read final/completed; `01a12413-15fe-7b30-a647-50ec1ecc279d` listed systemError but thread/read notLoaded with completed last turn. Direct thread/read corrected later listing for reviewer_replacement, but React tree stayed System error.
  pm_design_finding: Commit `618e3ed772` is not mergeable because `project_listed_threads` calls `read_thread_history_items` for every stored thread whose embedded history is absent, including `useStateDbOnly=true`. This violates the metadata-only listing contract and implements repair-on-list instead of durable write-at-transition.
  next_action: none; retain installed regression watch
  validation: Prior backend lifecycle and frontend suites passed and release `b994060...` installed them. Installed self-debug confirmed correct Done text and no `Inactive`/`Idle`/`Not Loaded` label in the visible roots, but measured the old Done dot at `rgb(75, 85, 99)`. Owner commit restores historical light-neutral token `--tree-status-neutral-indicator: #a8a29e` (`rgb(168,162,158)`), with production CSS artifact validation and the same 405/405 focused frontend suite; fixed reviewer approved with no remaining P0/P1/P2. Installed self-debug on release `sha256:9e4bdac...` measured every visible `.tree-inline-status.done` / `.status-dot.done` background as `rgb(168, 162, 158)`, with no console errors/warnings or error boundary.
  commit: initial owner `618e3ed772`; durable-writeback rework `a663a5cc2fb97bfc7798bfe538d1c92d23f097cf`; canonical merge `39ef550230454fd569d1fd868c7b150d5509beb2`
  pending_capsule_delivery: none

- id: thread-tree-role-status-layout
  owner: /self/owner_dev
  reviewer: /self/owner_dev/reviewer
  checkout: /Users/bytedance/.morpheus/source_workspace-dev
  branch: `fix/thread-tree-role-status-layout`
  task_type: low_risk_user_visible_ui_adjustment
  depends_on: canonical `607ed336e6d8b6a9e11e6fc46b5813e65d67a320`; existing thread tree typed lifecycle and agent-role facts
  files: `apps/root-worker-prototype/src/components/AgentTree.tsx`, thread tree styles and focused component/lib tests as required
  base_commit: `607ed336e6d8b6a9e11e6fc46b5813e65d67a320`
  status: installed_effective
  product_contract: The first line of every thread tree card presents the path/label and agent role together; the second line presents only the lifecycle status name. Tree expand/collapse, selection, count, status dot, deletion and context-menu behavior remain unchanged. Every parent-child transition uses the same visual indentation increment, including levels 1->2 and 2->3.
  design_anchor: Reuse the current installed thread tree card shown in the user screenshot; this is a small hierarchy/spacing correction, so no new image generation is needed.
  design_intent: Improve scanability by grouping stable identity facts on line one and reserving line two for dynamic status, while making hierarchy depth visually regular.
  invariants: Preserve typed role and lifecycle sources; preserve accessible status label, truncation, count alignment, selected/hover states, and narrow sidebar behavior.
  prohibited_paths: No hardcoded role/status strings, no per-depth one-off margin patches, no change to runtime/thread data semantics, no unrelated sidebar redesign, and no removal of the status dot.
  regression_matrix: root and nested agents with/without children; depths 0-3; long path and role truncation; active/waiting/failed/completed status labels; selected/hover/collapsed states; descendant count; deleting placeholder.
  installed_diagnosis: Installed release `sha256:94d77652716a73c7d9449b2a9b43373bf6eaba25118a582bea22442dc8e50c6a` showed `/self/owner_dev` as green `Active` even though both `listThreads` and authoritative `thread/read` returned `lifecycleStatus: final/completed`. The canonical change already makes final lifecycle status authoritative for the tree and displays `Done`; immediate delivery is now required.
  next_action: none
  validation: Owner passed AgentTree 5/5, Panels 28/28, thread 273/273, production frontend build and `git diff --check`; fixed reviewer completed iterative review plus PM-requested role-adjacency re-review with no blocking finding. PM repeated AgentTree 5/5, Panels 28/28, thread 273/273, production frontend build and `git diff --check` on canonical main. PM design acceptance confirmed adjacent path/role, a dedicated typed status row, fixed 18px depth increments, bounded truncation and non-shrinking descendant counts.
  commit: owner `4848673d725c0b6fff2f7fa7a97af12d5258e9b2`; adjacency rework `330785481b392823b1342bc7241cd0046980b05e`; canonical merge `5d6e3d48a`
  installed_delivery: Capsule source commit `b5d72927737c9c8b52fecf2e6f555058e4ed6547`; release `sha256:71b8a4774db4387ede41a9214e4e7596aa9b157a7bde8fb06703283126d6e1a6`; request `call_zzhUWoRpenmshAupMtgjtyon`; committed activation `310de40e-cf42-49cb-993f-45be857f9546`; committed receipt revision `203040`; source generation `23943-1791774703895`; active generation `23943-1791780461518`; previous release `sha256:94d77652716a73c7d9449b2a9b43373bf6eaba25118a582bea22442dc8e50c6a`.
  installed_validation: Launcher selected/externalCurrent/activeLaunch all point to release `71b8a477...`, active phase is running, last failure is absent, Runtime app strict/deep codesign passed, Electron and app-server payloads are arm64. Installed renderer URL comes from the new artifact, Electron 37.10.3, ready state complete, zero console errors/warnings and zero error boundaries. `/self/owner_dev` renders `Done` with `tree-inline-status done`, matching authoritative `final/completed`; its path/role share the first visual line, status occupies the second line, and measured depth 1/2 row offsets advance by exactly 18px. Generated `dist-seed-capsule` was moved to recoverable Trash path `/Users/bytedance/.Trash/morpheus-dist-seed-capsule-b5d729277`.
  pending_capsule_delivery: none

- id: runtime-restart-recovery-release-proof
  owner: /self/owner_dev_3
  reviewer: /self/owner_dev_3/reviewer
  checkout: /Users/bytedance/.morpheus/source_workspace-dev-3
  branch: `fix/runtime-restart-recovery-release-proof`
  task_type: runtime_restart_truthful_completion_and_recovery_bugfix
  depends_on: canonical `509eba49550063cabb2be1b9e26c660847ce54a8`; installed schema-v5 Launcher; request `call_fUxHOobLuUfwgUXRY4sj2v1U`; activation `c05c0eb1-571e-49b1-bf0d-4d3551469d1a`; candidate `sha256:b8302e5f7422266dbd6ebecec9eee5a9dca8a4bff9116e5d0feb38c20c93e5ad`
  files: `apps/root-worker-prototype/electron/runtimeRestartIntent.cjs`, bootstrap/recovery call sites, `apps/root-worker-prototype/src/lib/runtimeRestartProgress.ts`, typed restart status/progress contracts and focused tests; Launcher/control read plumbing only if authoritative proof requires it
  base_commit: `509eba49550063cabb2be1b9e26c660847ce54a8`
  status: installed_effective
  problem_model: The request imported the expected candidate but automatic recovery relaunched old release `6751d07d...`; durable intent still reached `outcomePhase:"completed"` and UI stated “new capsule started.” Completion currently proves host recovery/intent consumption, not committed Launcher release identity.
  design_intent: A restart is completed/recovered only when the new host proves that the intended activation/release is committed and selected/current/active in authoritative Launcher state. UI wording may state only typed facts carried by that proof.
  invariants: One complete Runtime restart; no duplicate request for the same activation; Launcher remains selection authority; intent remains durable/crash-recoverable/idempotent; previous/Seed fallback and same-release semantics remain intact; orphan warnings remain non-gating; trust/signature/manifest failures remain strict.
  prohibited_paths: No success inference from process restart, new host id, intent consumption, time, request id, source commit or UI bootstrap alone. No `control.json` mutation, Launcher bypass, mismatch swallowing, request/release special case, or wording-only fix.
  expected_implementation: Persist expected activation/release identity; split host-resumed from candidate-active if necessary; verify selected/externalCurrent/activeLaunch against authoritative Launcher status before completed/recovered; add typed pending, mismatch, fallback and proof-unavailable outcomes; migrate legacy intents conservatively.
  validation: Required matrix covers committed active candidate, old-release relaunch, previous/Seed fallback, armed-not-committed, unavailable proof, repeated bootstrap, same-release restart, identity mismatch, crash between host resume and commit, and legacy intents. Focused intent/progress/lifecycle tests, frontend build, syntax/diff checks, debug app-server build only if backend startup changes, and fixed reviewer approval are required.
  design_review_finding: Owner commit `abc07383819f99ee316b1096d613d63837483958` correctly requires release/generation evidence but does not prove the expected activation was the Launcher commit. `pendingSelection.activationId` is cleared by `commit_pending_selection`, `ControlState` has no durable committed-selection receipt, and Electron accepts any later same-release active generation. This can misattribute an unrelated activation and makes the current activation-proof wording an overclaim.
  owner_runtime_note: The original fixed owner thread was rebuilt once on the same dev-3 checkout after three provider websocket/hosted-tool interruptions; its preserved uncommitted rework was handed to the replacement fixed owner without reset or file copying.
  reviewer_rework_findings: The rebuilt fixed reviewer blocked the first receipt increment on two P1s and one P2: incomplete running payload-generation validation; a crash window between fallback control CAS and separate failure evidence persistence; and insufficient validation of receipt timestamp/candidate completeness. Owner is fixing these before re-review.
  pm_design_acceptance: Passed. Schema v6 stores a bounded committed-selection receipt and bounded last failure; normal observed-empty, degraded availability-first and same-release commits share the CAS-bound commit path; fallback attribution is durable in control state; v5 migration fabricates no receipt; Electron requires exact activation/release/full source generation plus valid receipt metadata and a complete distinct running payload generation.
  next_action: none; retain the recoverable previous App bundle backup until routine cleanup
  validation: runtime-launcher 76 lib + 2 bin tests; Electron focused groups passed; frontend 94/94 and production build passed; debug app-server build passed; syntax/rustfmt/diff checks passed; fixed reviewer final P0/P1/P2 = 0. Complete mac package passed with arm64 Launcher/payload/app-server and deep/strict signing. Installed schema v6 migration passed. Legacy request `call_DSwreWhsCLy9tq4jbFHUzFqc` conservatively projected proof unavailable while Launcher authority showed the candidate committed/active. Fresh installed acceptance request `call_ebxnGGt4EMgFd2UE5IeYr1ni` produced receipt revision 201997 for activation `538853cd-779c-4e0d-aa92-755772cfa016`, exact source generation `23943-1791771329363`, and new active generation `23943-1791771463127`. Self-debug showed the matching success text, installed artifact URL, Electron 37.10.3, ready state complete, zero console errors/warnings and zero error boundaries.
  commit: owner baseline `abc07383819f99ee316b1096d613d63837483958`; activation receipt rework `194fb92661`; canonical merge `e9af10da8`
  installed_delivery: canonical/source `038bebe0b945b0ca757b729fb2c022da7b88e9c3`; Launcher SHA-256 `176dc3eeae7cccf0b3fc64edea433dbaa1cf983a9ad0c6aee69022f7d4ffbbab`; Seed `sha256:e51ebd5b1c8f2781a6834fbc19e6e31ab4eda416d2c2052a0b5bbd340d8afc03`; active external `sha256:0624bd6767b54ae4300a5b0eb307221175affd8bed3f9b94454311a6722cf66f`; previous App backup `/Users/bytedance/.Trash/root-worker-update-BoTzpE/Root Worker Prototype.app`
  pending_sync_from_main: clear after fast-forwarding the fixed dev checkouts to the delivery record commit
  pending_capsule_delivery: none

- id: full-stack-code-health-large-tranche-56
  owner: /self/owner_main
  reviewer: /self/owner_main/reviewer
  checkout: /Users/bytedance/.morpheus/source_workspace
  branch: main
  task_type: exclusive_full_stack_architecture_refactor
  depends_on: installed schema-v6 baseline at canonical `0f101a11d`
  files: `codex-rs/thread-service-api/src/lib.rs`, `codex-rs/thread-service/src/thread/manager.rs`, `codex-rs/app-server/src/live_thread_runtime.rs`, remaining app-server live-runtime consumers and focused fakes/tests
  base_commit: `d8900a113e180fb3d644f3892e2a30af35a693d9`
  status: completed_on_canonical_main
  selected_seam: Make the narrow provider-neutral `LiveThread*Runtime` contracts object-safe so app-server callers can depend on them directly and delete the nearly isomorphic `AppServerLiveThread*` mirror family.
  design_intent: Move return-type erasure to the provider-neutral owning boundary, migrate callers/fakes directly, delete the superseded mirror/delegation path in the same tranche, preserve behavior and provider parity, and avoid adding another abstraction layer.
  preserved_wip: stash `4bf7e7c5b10578ed88eb14e8f8029ccf04e50918` named `pm-paused-full-stack-code-health-large-tranche-56-2026-10-10`; tracked WIP only
  current_wip: none; canonical main worktree is clean. Recoverable historical stash remains preserved and must not be reapplied over the completed commit.
  invariants: Do not run beside product development, merge/restart or installed validation. Preserve typed history/display/model-context separation, runtime lifecycle ordering, provider parity, Capsule contracts and persisted compatibility.
  prohibited_paths: No broad registry/facade restoration, behavior changes hidden in the refactor, weakened tests, parallel legacy/new ownership left behind, or destructive resolution that discards newer canonical runtime semantics.
  regression_matrix: object-safety assertions for migrated traits; focused thread-service manager/runtime tests; focused app-server processor/fake-runtime suites; provider parity and persisted/reload coverage; listener/lifecycle ordering; source-shape assertion removing the superseded mirror traits; debug app-server build; diff check.
  next_action: none; retain stash `4bf7e7c5b10578ed88eb14e8f8029ccf04e50918` until routine cleanup confirms it is no longer needed
  validation: fixed reviewer two rounds, final P0/P1/P2/P3 = 0; `cargo test -p thread-service-api` passed; two exact relevant thread-service tests passed with `RUST_MIN_STACK=33554432` after default-stack overflow; app-server source-shape, MCP refresh, MCP processor and feedback focused tests passed; debug app-server build passed; `git diff --check` passed. One lifecycle status assertion remains a separately recorded pre-existing/current semantic failure; full `cargo fmt --check` remains blocked by unrelated existing formatting drift.
  commit: `038f799e7ad69285bb586f804491bc5571d9b594`
  pending_capsule_delivery: none

- id: restore-inter-agent-single-card-presentation
  owner: /self/owner_dev
  reviewer: /self/owner_dev/reviewer
  checkout: /Users/bytedance/.morpheus/source_workspace-dev
  branch: `fix/restore-inter-agent-single-card`
  task_type: high_priority_user_visible_ui_regression
  depends_on: safe pause of `full-stack-code-health-large-tranche-56`; commit `b19333875b3e9b6df52ffe4e72a366a034711368` introduced the regression while adding typed follow-up image projection
  files: `apps/root-worker-prototype/src/components/Conversation.tsx`, `apps/root-worker-prototype/src/styles.css`, focused conversation presentation/virtualization/search tests; projection code only if required to preserve single-card presentation without losing typed content
  base_commit: `038f799e7ad69285bb586f804491bc5571d9b594`
  status: installed_effective
  product_contract: Inter-agent follow-up, received message and child completion remain one coherent conversation card. Route, status, time and text content belong to that card; text must not be rendered as a separate sibling “Follow-up content” card. Typed image support remains, and ordered text/image parts render inside the same card rather than outside it. Existing collapse/audit behavior, direction styling and multi-entry grouping remain consistent.
  design_intent: Revert the unintended visual/layout expansion from `b19333875b3` without reverting typed history/protocol/image capability. Presentation should preserve the old compact single-card hierarchy while supporting ordered typed parts within the card.
  invariants: No runtime/history/provider contract rollback; native and external agent messages remain provider-neutral; text-only legacy and typed paths converge visually; reload/live rendering match; image failure placeholders remain bounded and accessible; search and virtualization still index/measure visible content correctly.
  prohibited_paths: No protocol rollback, dropping images, flattening typed parts to lossy plain text, duplicate text in summary and body, sibling content card, operation-specific hardcoding for only the screenshot case, or broad unrelated restyling.
  regression_matrix: outgoing follow-up text-only; incoming follow-up; child completion; typed text-only; image-only; text-image-text order; unavailable image; single and grouped entries; collapsed/open state; live notification and reload; conversation search; virtualization measurement.
  implementation: `InterAgentToolRow` again owns one direct `.inter-agent-card`: single-entry ordered typed content renders inside the visible summary; grouped ordered content renders after each entry header and before its selected audit details, all inside the group card. The sibling `.inter-agent-card-stack` and separate bordered content surface are removed. Typed text/image ordering, zoom, bounded unavailable placeholder, route/status/time, direction styling, grouping and audit remain. Image activation prevents the summary disclosure default and stops propagation so zoom never toggles audit state.
  review: Fixed reviewer `/self/owner_dev/reviewer` completed three main static rounds plus two validation-failure incremental rounds. Review found and closed summary default activation, grouped audit fixture placement, browser-test cleanup/default-discovery, and unusable Electron test-runner assumptions. Final review approved the production hierarchy and explicit real-Chromium regression with no blocking findings.
  validation: Owner passed the Conversation component suite; explicit real Chrome headless regression 1/1 proving image click opens the lightbox without changing `details.open` or toggle count; conversation projection 82/82; conversation search 9/9; virtualization 10/10; thread live/reload normalization 272/272; root-worker production Vite build; and `git diff --check`. PM repeated the canonical focused suites, real Chrome regression, production build and diff check successfully. Complete macOS Runtime Capsule packaging rebuilt release app-server and Electron payload, signed the Runtime app and Computer Use helper, and produced source commit `b78fbaa7ba85ee1679edb0aeb2ecda238ec770b3`. Launcher schema-v6 committed-selection revision 202713 proves activation `fbd13277-c318-4165-a8b1-416e8baabb2e` committed release `sha256:94d77652716a73c7d9449b2a9b43373bf6eaba25118a582bea22442dc8e50c6a` from source generation `23943-1791771463127`; active generation `23943-1791774703895` is running with no last failure. Installed self-debug attached to the new artifact, Electron 37.10.3, ready state complete, zero console errors/warnings and zero error boundaries. Visible installed DOM had three inter-agent cards, zero `.inter-agent-card-stack`, two typed content surfaces both inside their owning cards and zero sibling content surfaces; route/status/time/body were present in the same card. Real-browser regression covers image zoom without disclosure toggle, while focused reload/search/virtualization suites passed.
  next_action: none
  commit: owner `2698aa78feed7175ff303c5b098e7d40d28e8121`; progress `beaf108a5e74fff06baab963b97caf0d2b7a6587`; canonical merge `b78fbaa7ba85ee1679edb0aeb2ecda238ec770b3`
  installed_delivery: release `sha256:94d77652716a73c7d9449b2a9b43373bf6eaba25118a582bea22442dc8e50c6a`; committed activation `fbd13277-c318-4165-a8b1-416e8baabb2e`; committed receipt revision 202713; active generation `23943-1791774703895`; previous release `sha256:0624bd6767b54ae4300a5b0eb307221175affd8bed3f9b94454311a6722cf66f`
  pending_capsule_delivery: none

## Installed Runtime Slice

- id: canonical-6e2bc33f-installed-delivery
  owner: /self
  checkout: /Users/bytedance/.morpheus/source_workspace
  branch: main
  task_type: complete_runtime_capsule_delivery_and_installed_startup_service_tier_computer_use_verification
  depends_on: startup metadata/recovery decoupling, semantic lifecycle projection, Run Config service tier, Compact archive removal and Computer Use compact facts
  files: complete external Runtime Capsule, Launcher control state, installed Electron renderer, app-server payload and stable Computer Use helper
  base_commit: `6e2bc33f999c3c0ed4976bb9779f77f8f788fcf0`
  status: installed_effective
  capsule_evidence: Release `sha256:749288c3f55e561dedcf0f0fa09e1ef696252f1099b8d61a4eeb6cf0e150e5ef`; schema 2; 293 manifest entries; sourceCommit `6e2bc33f999c3c0ed4976bb9779f77f8f788fcf0`; arm64 app-server and Swift helper; Runtime and nested helper strict/deep codesign passed.
  restart_evidence: Completed request `runtime-restart:call_3b4f9973cc7a49299a447da52d28dca8`; do not repeat it for this build.
  control_evidence: Revision 247403; selected/externalCurrent/activeLaunch point to `749288c3...`; externalPrevious is `dee6b41d...`; active phase running with payload PID 61323; pending selection null; last failure null.
  renderer_evidence: Installed renderer URL points inside `749288c3...`; Electron 37.10.3; ready complete; console 0 errors/0 warnings; tree indicators are one doing plus three done with no product NotLoaded/Inactive/Idle states. Compact archive DOM, alerts and error boundaries are all zero.
  service_tier_evidence: Installed Run Config renders standard/null and server-provided `Fast: 1.5x speed, increased usage`. Cancel closed without mutation; a real Apply/turn was intentionally not sent.
  computer_use_evidence: Stable helper bundle identifier remains `com.openai.root-worker-prototype.computer-use.dev`, strict signature is valid, payload marker points to `749288c3...`, and MCP PID 61434 is a child of new app-server PID 61332. Accessibility is trusted and Screen Recording granted. Default permissions/start/observe/find/act/stop are concise; diagnostics true retains fullResult; screenshot opt-in resets on the following omitted/false call; Firefox stayed background and overlay hidden.
  next_action: user places Firefox foreground for the separate persistent-cursor visual matrix
  validation: passed for startup/lifecycle, Run Config display, Compact archive removal and authoritative Computer Use concise facts
  commit: canonical `6e2bc33f999c3c0ed4976bb9779f77f8f788fcf0`
  pending_capsule_delivery: none

- id: canonical-6a8ed206-installed-delivery
  owner: /self
  checkout: /Users/bytedance/.morpheus/source_workspace
  branch: main
  task_type: complete_runtime_capsule_delivery_and_installed_chat_compact_restart_recovery_verification
  depends_on: Chat hydration, restart recovery ordinary-user-turn fanout/external cold reactivation, Compact committed-only primary pruning and lazy audit history
  files: complete external Runtime Capsule, Launcher control state, installed Electron renderer, app-server payload and thread history projections
  base_commit: `6a8ed206d0f0c93e8336dfe7b62a9316ac63858a`
  status: installed_effective_with_compact_lazy_audit_followup_required
  capsule_evidence: Release `sha256:52f121ed662191f83bb996f4d39af0a58b04475f33a5916fb415ee62a88f5cbc`; schema 2; 293 entries; sourceCommit `6a8ed206d0f0c93e8336dfe7b62a9316ac63858a`; arm64 app-server; deep/strict codesign passed.
  restart_evidence: Recovered request `call_f84516a6c17a4535a7b14449bfb1560b`; committed activation `043bb090-effe-4729-a804-ef2d9b4a6e6c`; source release `b1660527...`; active launch `23943-1792053036242`. Do not repeat this completed request.
  control_evidence: Observed revision 245527; selected, externalCurrent and activeLaunch all point to `52f121ed...`; externalPrevious is `b1660527...`; phase running with payload PID 24360; pending selection null. A degraded warning remains from an unrelated October 13 generation and did not block this committed launch.
  renderer_evidence: self-debug attached to the installed artifact at CDP 9222; listener PID 24360; Electron 37.10.3; console 0 errors/0 warnings. Bootstrap briefly showed 0/0 then converged to 4 projects/1 Chat. Chat selection exited Loading with 8 articles; `/self -> Chat` fresh reselection caused zero additional `readThread` calls.
  recovery_evidence: At restart only `/self` was non-Done. Its authoritative live read contains exactly one ordinary `userMessage` with this recovery occurrence and the current model turn continued. Completed owner_dev_3 and Chat contain zero occurrence matches. No external eligible thread existed during this real restart, so installed external cold reactivation remains unexercised and relies on canonical E2E coverage.
  compact_evidence: Primary snapshots are bounded to the latest Compact boundary, but lazy audit is incomplete: owner_dev, owner_dev_2 and owner_dev_3 all return missing replacement history through `readCompactHistory`, and UI expansion shows zero items. This blocks declaring the Compact slice fully installed-effective.
  next_action: narrow lazy-audit history follow-up in owner_dev_3, then new Capsule/restart/self-debug
  validation: partial pass with one blocking installed finding
  commit: canonical `6a8ed206d0f0c93e8336dfe7b62a9316ac63858a`
  pending_capsule_delivery: required after follow-up merge

- id: canonical-ff917291-installed-delivery
  owner: /self
  checkout: /Users/bytedance/.morpheus/source_workspace
  branch: main
  task_type: complete_runtime_capsule_delivery_and_installed_recovery_verification
  depends_on: persistent response disconnect recovery, renderer OOM/recovery hardening, agent-path uniqueness/list isolation, latest Compact boundary and static Done rendering
  files: complete external Runtime Capsule, Launcher control state, installed Electron renderer, app-server payload and provider-neutral agent directory
  base_commit: `ff917291c536f604eb70b4d81217d88ee1915534`
  status: installed_effective
  capsule_evidence: Release `sha256:360bf2ba72ab28818f7ad59e7324d1e4e9d57355bbd7a24c8de2ec815b2fe38b`; schema 2; 293 entries; sourceCommit `ff917291c536f604eb70b4d81217d88ee1915534`; arm64 Runtime/app-server; strict/deep codesign passed.
  restart_evidence: Recovered request `call_B74IKHMf1pfv75auw9zWjmCK`; durable committed activation `0d40a4de-c30f-4015-b70c-8a78cca25fb9`; receipt revision 231901; source generation `23943-1791911367254`; active generation `23943-1791915076143`. Do not repeat this request.
  control_evidence: Observed revision 231912; selected, externalCurrent and activeLaunch all point to `360bf2ba...`; externalPrevious is `4285d010...`; active phase is running with payload PID 91746; pending selection is null. Launcher retained a degraded cooperative-cleanup warning for the prior generation (`Operation not permitted` residual observation), but committed and started the verified candidate; no pending/fallback ambiguity remains.
  agent_directory_evidence: Unfiltered `list_agents` succeeds and retains all non-ambiguous roots; `/self` prefix returns only that subtree; exact `/my_codex_root_worker_chat_cwd` returns sorted typed ambiguity with the four persisted ThreadIds; canonical `/self/owner_dev_3` read resolves correctly.
  renderer_evidence: `self-debug + frontend-debug + playwright-cli` attached to PID 91746 at CDP 9222. URL is inside `360bf2ba...`; UA contains Electron 37.10.3; console has 0 errors/0 warnings; 33-day `/self` with 206 compactions loads; zero active animations; used JS heap about 15 MB; visible inactive projects/chats use static `Done`, with no `Inactive` or `Idle` labels.
  transport_evidence: Minimal disconnect recovery remains covered by canonical sampling 11/11, Compact 62/62, HTTP retry/cancellation and durable retract focused tests plus debug app-server build. No destructive real transport fault was injected into the active user thread.
  disk_cleanup_evidence: Safe scheduled cleanup increased available disk from about 117 GiB to 267 GiB, releasing about 150 GiB. It removed four checkout Rust targets, generated frontend/capsule dist outputs, Homebrew/npm caches and pruned pnpm store; retained source, `.git`, `node_modules`, sessions/history/rollout, user config, active progress, Go/Cargo dependency caches and all Launcher current/previous/pending/Seed referenced objects.
  next_action: none
  validation: passed
  commit: canonical `ff917291c536f604eb70b4d81217d88ee1915534`
  pending_capsule_delivery: none

- id: canonical-6a974552-installed-delivery
  owner: /self
  checkout: /Users/bytedance/.morpheus/source_workspace
  branch: main
  task_type: complete_runtime_capsule_delivery_and_installed_tool_schema_verification
  depends_on: schedule-subscribe model-visible schema contract fix
  files: external Runtime Capsule artifact, Launcher control state, installed app-server tool schema, Electron renderer
  base_commit: `6a97455299ee1edf76f9b4dbe6ca28d3da6e4a76`
  status: installed_effective
  capsule_evidence: Release `sha256:dabbe328faeef56e71c03648f7377e481c1cb4d27422176ba0beec05d4cc6640`; schema 2; 293 manifest entries; metadata sourceCommit `6a97455299ee1edf76f9b4dbe6ca28d3da6e4a76`; target darwin/arm64; app-server is executable arm64 Mach-O; strict/deep codesign verification passed; process supervision contract is `cooperative-observed-v1`.
  restart_evidence: Recovered request `call_CFwXBlc4PSZVi0cXB9X2uprz`; durable committed-selection activation `ed975cce-0cdc-4b38-be27-ba9afada35f1`; receipt control revision 217459; source generation `23943-1791807365904`; active generation `23943-1791812236131`. This is the same completed request and must not be repeated.
  control_evidence: Observed control revision 217472; selected, externalCurrent and activeLaunch all point to `dabbe328...`; externalPrevious is `fbfefcf...`; active phase is running; pending selection is null.
  renderer_evidence: `self-debug + frontend-debug + playwright-cli` attached to the actual Electron renderer at CDP 9223. Renderer URL is inside `dabbe328...`; UA contains Electron 37.10.3; console has 0 errors/0 warnings; no error-boundary class or alert surface is present.
  tool_evidence: The installed tool declaration accepts structured `ScheduleSpec`; direct `schedule_subscribe` with `{kind:"every_day_at",time:"01:00",timezone:"Asia/Shanghai"}` succeeded and returned subscription `01a13056-8be9-7513-b936-35f91c38317f`.
  next_action: none
  validation: passed
  commit: canonical `6a97455299ee1edf76f9b4dbe6ca28d3da6e4a76`
  pending_capsule_delivery: none

- id: canonical-62b5bc96-installed-delivery
  owner: /self
  checkout: /Users/bytedance/.morpheus/source_workspace
  branch: main
  task_type: complete_runtime_capsule_delivery_and_installed_client_verification
  depends_on: composer single-submit duplicate-user-message fix
  files: external Runtime Capsule artifact, Launcher control state, installed Electron renderer, app-server payload
  base_commit: `62b5bc96f00558d22b39714243c1fce3ef632478`
  status: installed_effective
  capsule_evidence: Release `sha256:fbfefcf51e9c5f0aca9c8663ecf89c9769d045991bad5040307d7c6468a611c3`; schema 2; 293 manifest entries; metadata sourceCommit `62b5bc96f00558d22b39714243c1fce3ef632478`; target darwin/arm64; launch executable `payload/Root Worker Runtime.app/Contents/MacOS/Root Worker Runtime`; app-server is executable arm64 Mach-O; strict/deep codesign verification passed; process supervision contract is `cooperative-observed-v1`.
  restart_evidence: Recovered request `call_SKYU54474L0hrytJOEDDhNQl`; durable committed-selection activation `8f1abb2b-b141-4a54-9234-c0170a25404d`; receipt control revision 214627; source generation `23943-1791804787951`; active generation `23943-1791807365904`. This is the same completed request and must not be repeated.
  control_evidence: Current observed control revision 214644; selected, externalCurrent and activeLaunch all point to `fbfefcf...`; externalPrevious is `9e4bdac...`; active phase is running; payload PID 99228 and entrypoint are inside the new artifact; pending selection is null.
  renderer_evidence: `self-debug + frontend-debug + playwright-cli` attached to the actual Electron renderer at CDP 9223. Renderer URL is inside `fbfefcf...`; UA contains Electron 37.10.3; console has 0 errors/0 warnings; no error-boundary class or alert surface is present. Isolated chat `01a1300e-dde8-7131-ac8e-131d50ba454a` proved repeat-trigger suppression, button submission, intentional same-text preservation, reload identity/count convergence and IME composing suppression.
  remaining_installed_check: none for the duplicate-submit fix; reject/retry is covered by focused automated tests and was not fault-injected into the installed runtime
  next_action: none; do not repeat the recovered restart request
  validation: passed
  commit: canonical `62b5bc96f00558d22b39714243c1fce3ef632478`
  pending_capsule_delivery: none

- id: canonical-bfe6a29e-installed-delivery
  owner: /self
  checkout: /Users/bytedance/.morpheus/source_workspace
  branch: main
  task_type: complete_runtime_capsule_delivery_and_installed_client_verification
  depends_on: Compact canonical live projection, remembered non-recursive tree expansion, Done neutral indicator, and hosted web-search capability negotiation
  files: external Runtime Capsule artifact, Launcher control state, installed Electron renderer, app-server payload
  base_commit: `bfe6a29e648c5555d0cf2d88a5c05b538fe96d76`
  status: installed_effective
  capsule_evidence: Release `sha256:9e4bdac00f966e9902bbfc61d522155d2b6533152ad9d7822be712c962877bc8`; schema 2; 293 manifest entries; metadata sourceCommit `bfe6a29e648c5555d0cf2d88a5c05b538fe96d76`; target darwin/arm64; launch executable `payload/Root Worker Runtime.app/Contents/MacOS/Root Worker Runtime`; app-server is executable arm64 Mach-O; strict/deep codesign verification passed; process supervision contract is `cooperative-observed-v1`.
  restart_evidence: Recovered request `call_dV9gw6DRX4hDAOmP8DiKLChE`; durable committed-selection activation `4f35b85f-fc29-4476-9d48-9c8449a925e4`; receipt control revision 212059; source generation `23943-1791801586294`; active generation `23943-1791804787951`. This is the same completed request and must not be repeated.
  control_evidence: Current control revision 212074; selected, externalCurrent and activeLaunch all point to `9e4bdac...`; externalPrevious is `b994060...`; active phase is running; payload registration PID 73465 and app-server path are inside the new artifact.
  renderer_evidence: `self-debug + frontend-debug + playwright-cli` attached to the actual Electron renderer at CDP 9223. Renderer URL is inside `9e4bdac...`; UA contains Electron 37.10.3; readyState complete; console has 0 errors/0 warnings; error-boundary count is 0. Done computed background is `rgb(168, 162, 158)`. Tree default collapse, direct-child-only expansion, and explicit expand/collapse persistence across reload passed; test localStorage was restored.
  remaining_installed_check: A safe real Compact trigger is still needed to directly observe pre-done multi-delta growth and immediate post-Compact continuation timing; static installed identity plus focused producer tests cannot alone prove timing.
  next_action: retain installed regression watch while partial-output recovery develops; do not rebuild/restart until new code is merged
  validation: passed except for the explicitly retained live Compact timing observation
  commit: canonical `bfe6a29e648c5555d0cf2d88a5c05b538fe96d76`
  pending_capsule_delivery: none

- id: canonical-509eba495-installed-delivery
  owner: /self
  checkout: /Users/bytedance/.morpheus/source_workspace
  branch: main
  task_type: complete_desktop_bundle_runtime_capsule_delivery
  depends_on: merged Computer Use, live snapshot/Compact, typed image, rustponsesapi capability, and schema-v5 Launcher changes
  files: installed `/Applications/Root Worker Prototype.app`, Seed Capsule, external artifact, Launcher control, installed Electron renderer
  base_commit: `509eba49550063cabb2be1b9e26c660847ce54a8`
  status: superseded_by_schema_v6_delivery
  desktop_evidence: Launcher SHA-256 `fad3e87f4c7386f7808bcaae47bffc4d9161503e09221351bb23add54cb386ce`; Seed `sha256:b2598a8caf79bf3908ddc6d204aebc1a0fb71843ebea855d432afaba7dc482b2`; strict/deep signing passed; payload and app-server are arm64.
  restart_evidence: The single request `call_fUxHOobLuUfwgUXRY4sj2v1U` imported activation `c05c0eb1-571e-49b1-bf0d-4d3551469d1a` / candidate `sha256:b8302e5f7422266dbd6ebecec9eee5a9dca8a4bff9116e5d0feb38c20c93e5ad` but falsely completed while the old release remained active. PM continued the same activation with official Launcher `select-candidate`/`arm-candidate` and exact source-generation handoff; no second restart request was issued.
  control_evidence: schema v5; selected/externalCurrent/activeLaunch all `b8302e5f...`; externalPrevious `6751d07d...`; pending selection null; active phase running; supervision `cooperative_observed_empty`; Launcher/payload/app-server paths and parentage point to the installed/new artifact. Historical PID 90266 remains but did not gate availability.
  renderer_evidence: Playwright attached to the installed `b8302e5f...` renderer at the actual CDP endpoint. URL is inside the installed artifact, UA includes Electron 37.10.3, console is 0 errors/0 warnings, and `.app-error-boundary` count is 0.
  next_action: none; retained as prior-slice history
  validation: passed as described below
  commit: canonical `509eba49550063cabb2be1b9e26c660847ce54a8`
  pending_capsule_delivery: none

- id: runtime-capsule-orphaned-old-app-server-processes
  owner: /self/owner_dev_3
  checkout: /Users/bytedance/.morpheus/source_workspace-dev-3
  branch: `fix/runtime-capsule-orphan-supervision`
  task_type: schema_v5_availability_first_orphan_supervision
  depends_on: installed desktop bundle above
  files: Runtime Launcher supervision/control, Electron lifecycle/status UI
  base_commit: `c050702c92c82b6f7c5dd87b860c7dcf1e814b0f`
  status: installed_effective
  validation: schema-v5 takeover and final external selection passed; strongly attributed cleanup is bounded; ambiguity/residual warnings do not block selection/spawn/fallback; historical PID 90266 stayed visible without causing Blocked.
  commit: owner `971695453ba6dd93eaea986242f0180d25ce430e`; canonical merge `66300dd8d6`
  pending_capsule_delivery: none

- id: compact-summary-thread-read-projection
  owner: /self/owner_dev_2
  checkout: /Users/bytedance/.morpheus/source_workspace-dev-2
  branch: `fix/live-thread-snapshot-compact-reload`
  task_type: provider_neutral_live_snapshot_and_compact_reload_bugfix
  depends_on: installed runtime above
  files: provider-neutral live display snapshot, loaded/cold read split, compact rendering and virtualization
  base_commit: `0d4bbedd5`
  status: installed_effective
  validation: Direct `window.codexDesktop.readThread(id, true)` returned complete typed snapshots for `/self`, `/self/owner_dev`, and `/self/owner_dev_2`. `/self` contained one `contextCompaction`, ordered command/notification facts and stable ids. UI rendered exactly one full inline `Context compacted` region; real wheel scroll-up remained held after 1.8 seconds; reload returned to bottom and kept one Compact; console/error-boundary checks passed.
  commit: rework owner `cc58289b7`; canonical merge `9b227846b`; format merge `368637fe7`
  pending_capsule_delivery: none

- id: followup-task-image-content-client-projection
  owner: /self/owner_dev_2
  checkout: /Users/bytedance/.morpheus/source_workspace-dev-2
  branch: `fix/followup-task-image-content-projection`
  task_type: typed_inter_agent_image_history_and_client_projection_bugfix
  depends_on: installed runtime above; a real live follow-up additionally requires an already-visible parent attachment id
  files: inter-agent content/events, thread history/replay, app-server protocol, conversation rendering/search
  base_commit: `16e9512a5bf89f6a524109c0d3a4edab4815f2b6`
  status: installed_effective_with_live_attachment_fixture_unavailable
  validation: Frontend/thread/search/render suite passed 412/412, including typed image visibility and search excluding payloads. Native sender normalization/fail-closed tests passed 13/13. Receiver protocol projection test passed. PM did not bypass attachment authorization or inject Base64/IDs to fake a live fixture.
  next_action: run image-only, text-image-text and multi-image live/reload once the parent thread naturally has a visible attachment; no rebuild required
  commit: owner `b19333875b3e9b6df52ffe4e72a366a034711368`; canonical merge `7fdbef311634b0ec64e84b0d4b281deffc9d76e4`
  pending_capsule_delivery: none

- id: computer-use-unified-target-interface
  owner: /self/owner_dev
  checkout: /Users/bytedance/.morpheus/source_workspace-dev
  branch: `fix/computer-use-firefox-settext-installed`
  task_type: visibility_neutral_target_bound_computer_use
  depends_on: installed runtime above; successful live semantic actions require stable helper Accessibility trust
  files: Swift helper/MCP action schemas, policy/audit, target-bound candidate matching
  base_commit: `d8900a113e180fb3d644f3892e2a30af35a693d9`
  status: installed_effective_with_permission_gated_live_recheck
  validation: Real installed session kept Morpheus foreground and Firefox background. Stable helper reported `accessibilityTrusted:false`; target lookup was blocked with typed `needs-permission` before dispatch, Firefox remained background and no input occurred. This proves permission fail-closed. Successful background `setText` was not claimed without permission; focused owner/canonical suites and prior installed AXPress/unsupported-action evidence remain valid.
  next_action: when Accessibility trust is restored, rerun Firefox address-bar `setText`, ambiguity/stale target and Chromium/Safari press/click matrix without rebuilding
  commit: rework owner `c6d5b6e9233825276e3c64089b9d0a4bb4513450`; canonical merge `0d4bbedd5`
  pending_capsule_delivery: none

- id: rustponsesapi-web-search-content-capability
  owner: /self/owner_dev_3
  checkout: /Users/bytedance/.morpheus/source_workspace-dev-3
  branch: `fix/rustponses-web-search-content-capability`
  task_type: provider_capability_model_and_hosted_tool_schema_bugfix
  depends_on: installed runtime above
  files: provider runtime capability, tool planning/configuration, turn context
  base_commit: `cb138124f42cd9ba1e5dc9fa611f5a6c0a854987`
  status: installed_effective
  validation: `codex_backend_turn_configs_clamp_image_web_search_to_text` passed and verifies initial/resumed/per-turn clamp from model `TextAndImage` preference to text-only ChatGPT/rustponsesapi. Lower tool-service filtered tests remain blocked by the documented pre-existing missing dev-dependency/import baseline; owner validation passed model-service/tool-config, `cargo check -p codex-tool-service --lib`, debug app-server build and reviewer approval.
  commit: owner `26059a49486838135faf18ba49b1153a36820fd1`; canonical merge `34f756e83c030eed15deb761f3b5106902bf7cb7`
  pending_capsule_delivery: none

## PM Progress Archive

- Archive index: [pm-progress-archive/index.md](pm-progress-archive/index.md)
- 2026-10-11 closeout: [pm-progress-archive/2026-10-11.md](pm-progress-archive/2026-10-11.md)

## Known Issues

- `runtime-restart-recovery-release-proof`: host/intent recovery can overclaim success without proving committed active release identity. Active owner task above.
- Computer Use helper currently lacks verified Accessibility trust, so success-path Firefox `setText` cannot be rerun. Fail-closed behavior is verified.
- Typed image live acceptance still needs a naturally visible parent attachment id; authorization must not be bypassed.
- Historical app-server PID 90266 remains. Schema-v5 correctly does not block availability; do not kill by broad name/port/UID matching.
- `codex-tool-service` filtered library tests have a pre-existing missing dev-dependency/import baseline; use the previously passing library check and focused turn-context test until that baseline is repaired.
- Browser first-navigation investigation was cancelled on 2026-10-09 and must not be merged.
