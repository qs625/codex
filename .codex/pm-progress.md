# PM Progress

## Current Goal

Keep only current delivery state and work with a concrete next action. Historical detail through the initial 2026-10-28 Tool Inspector delivery is archived in
[`pm-progress-archive/2026-10-28-pre-tool-inspector-delivery.md`](pm-progress-archive/2026-10-28-pre-tool-inspector-delivery.md).

## Active Work

None. The second code-health batch is installed-effective; refresh the candidate
queue before starting the next tranche.

## Installed Runtime Slice

- release: `sha256:78bea4f80e17832fec0d26bf21bb6e3802c4c48a45bb04a1689b632ce9e61e83`
  source_commit: `6c9bacb6b0577bfb5c9da13e2fdc4897c720b4ae`
  status: installed_effective
  committed_at: `2026-10-31`
  included_changes: Voice realtime, Self Command, panel resize, and selected-thread project-resource lifecycle ownership extracted from App; three test-only Rust surfaces removed from production compilation; compact checkpoint and active-collision reconstruction tests aligned to typed persisted/display/model-visible contracts.
  validation: All fixed reviewers PASS. Canonical voice tests 87/87, Self Command 19/19, panel/UI 152/152, project-resource/UI 182/182, app-server reconstruction 4/4, compact checkpoint 6/6, fresh compact 5/5, context-manager focused tests, and debug app-server build pass. Restart `call_b5b19cb3a7ed4780846f6fe43d03e991` completed `committed_active`. Installed Electron restored the active Goal, `/self` conversation and Projects; Self Command opened with the packaged `/self` project and closed without submission; File Preview loaded the real cwd tree; Electron UA was confirmed; renderer console contained zero errors and zero warnings.
  launcher: `externalCurrent`, `selected`, and `activeLaunch.payloadRegistration` all match release `sha256:78bea4f80e17832fec0d26bf21bb6e3802c4c48a45bb04a1689b632ce9e61e83`; capsule metadata source commit is exact at `6c9bacb6b0577bfb5c9da13e2fdc4897c720b4ae`. Payload PID 42080 runs from the active capsule. Historical control-state supervision remains `degraded` because of older Computer Use helper/process-group residue, so supervision is not claimed clean.

## Operational Notes

- Terminal raw 8-bit standalone C1 compatibility remains NO-GO without a concrete legacy producer/byte contract. Standard ESC/CSI/SGR, OSC/ST, split deltas, UTF-8 and UTF-8 C1 passed installed testing.
- The previously stale external-agent import and canonical-tools compact assertions have been replaced with typed behavior contracts and their focused suites are green. Any remaining broad-filter failures must be evaluated independently rather than inferred from those resolved cases.
- Unknown untracked design, generated-image, dist and asset paths in canonical remain user-owned and were not removed or committed.
- Three fixed dev checkouts were clean at delivery close and may be fast-forwarded to canonical; never use a destructive reset to do so.
