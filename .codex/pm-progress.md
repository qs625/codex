# PM Progress

## Current Goal

Keep only current delivery state and work with a concrete next action. Historical detail through the initial 2026-10-28 Tool Inspector delivery is archived in
[`pm-progress-archive/2026-10-28-pre-tool-inspector-delivery.md`](pm-progress-archive/2026-10-28-pre-tool-inspector-delivery.md).

## Active Work

- id: remove-external-agent-runtime-wrapper
  owner: `/self/owner_dev`
  checkout: `~/.morpheus/source_workspace-dev`
  branch: `refactor/external-agent-runtime-wrapper`
  task_type: behavior_preserving_runtime_boundary_refactor
  depends_on: native `ThreadService` import orchestration; provider-neutral external lifecycle remains separate
  files: `codex-rs/app-server/src/request_processors/external_agent_config_processor.rs`; only constructor adjustment if required
  base_commit: `c9af24220`
  status: implementation_in_progress
  next_action: Remove the single-implementation app-server-local trait object without expanding provider-neutral external runtime, obtain fixed-reviewer PASS, then run focused external-agent tests and debug app-server build.
  validation: Discovery found no fake or second impl; all import behavior and JSON-RPC mapping must remain in the processor/native boundary.
  commit: none

- id: extract-browser-annotation-controller
  owner: `/self/owner_dev_2`
  checkout: `~/.morpheus/source_workspace-dev-2`
  branch: `refactor/browser-annotation-controller`
  task_type: behavior_preserving_component_ownership_refactor
  depends_on: installed Browser Annotation lifecycle and the completed dead-surface removal
  files: `apps/root-worker-prototype/src/components/BrowserPanel.tsx`; one dedicated controller/hook module; focused Browser annotation tests
  base_commit: `c9af24220`
  status: implementation_in_progress
  next_action: Mechanically move annotation refs/effects/delivery/teardown ownership out of BrowserPanel while preserving the exact public props and IPC contract, obtain fixed-reviewer PASS, then run focused tests, real browser regression, and production build.
  validation: Generation fencing, bounded queue, reopen, delivery dedupe, tab/thread/url/unmount cleanup, UI status, and all success/failure semantics must remain byte-for-byte equivalent at boundaries.
  commit: none

- id: narrow-test-only-context-helper-chain
  owner: `/self/owner_dev_3`
  checkout: `~/.morpheus/source_workspace-dev-3`
  branch: `refactor/test-only-context-helper-chain`
  task_type: behavior_preserving_dead_production_api_removal
  depends_on: `Session::build_initial_context` now `#[cfg(test)]`
  files: `codex-rs/thread-service/src/session/events_history.rs`; only directly proven test-only helpers
  base_commit: `c9af24220`
  status: discovery_in_progress
  next_action: Inventory each new non-test dead-code warning and caller; apply `#[cfg(test)]` only to helpers exclusively owned by the test-only response facade, otherwise leave it unchanged. Obtain fixed-reviewer PASS before tests/build.
  validation: Production initial-context assembly, fresh compact, record/persistence, canonical tools, and display facts must remain unchanged; broad cfg cascades or shared callers require a pause.
  commit: none

## Installed Runtime Slice

- release: `sha256:6136e8129e2e7cd24c67295c99115112cd626f86a4523246c32134353eb9b817`
  source_commit: `42e77ee350690cbf50ac48755e597347c372c255`
  status: installed_effective
  committed_at: `2026-10-30`
  included_changes: Six behavior-preserving code-health tranches on top of the prior installed slice: one MCP configured-server capability owner; removal of Annotation dead session/API compatibility surface; workflow discovery budget test aligned to frontmatter-only rendering; removal of single-implementation catalog runtime wrappers while retaining provider-neutral descriptor ownership; one App DOM legacy ordinal/comment normalization owner; response-only initial-context wrapper removed from production compile/API surface.
  validation: Fixed reviewers PASS for all six tranches. Canonical workflow-api tests passed 22/22; MCP refresh/processor/status/OAuth coverage passed; catalog processor and model-list coverage passed; initial-context/fresh-compact/rollout-reconstruction focused tests passed; frontend annotation/send suites passed; real-Chromium annotation regression passed; production frontend builds and debug app-server builds passed. The complete Runtime Capsule built from canonical main and restart `call_9fed215103f449f084b1181cc30a1b9f` completed `committed_active`. Installed Electron restored the active goal and `/self` conversation, loaded Projects and catalog-backed UI, and displayed Current Init Context with 12 sections and 59 tool specifications; console verification found zero errors and zero warnings.
  launcher: `externalCurrent`, `selected`, and `activeLaunch.payloadRegistration` all match release `sha256:6136e8129e2e7cd24c67295c99115112cd626f86a4523246c32134353eb9b817`; capsule metadata source commit is exact at `42e77ee350690cbf50ac48755e597347c372c255`. Payload PID 54790 runs from the active capsule. Historical control-state supervision remains `degraded` because of older Computer Use helper/process-group residue, so supervision is not claimed clean.

## Operational Notes

- Terminal raw 8-bit standalone C1 compatibility remains NO-GO without a concrete legacy producer/byte contract. Standard ESC/CSI/SGR, OSC/ST, split deltas, UTF-8 and UTF-8 C1 passed installed testing.
- The broad thread-service `compact` test filter has multiple pre-existing assertion failures, including `compact_without_persistence_keeps_existing_canonical_tools_once`; focused initial-context, fresh-compact, and rollout-reconstruction coverage passed, and the code-health diff did not alter the test-only wrapper body. Treat the broad failures as separate test-contract/runtime debt before relying on that suite as a global gate.
- Unknown untracked design, generated-image, dist and asset paths in canonical remain user-owned and were not removed or committed.
- Three fixed dev checkouts were clean at delivery close and may be fast-forwarded to canonical; never use a destructive reset to do so.
