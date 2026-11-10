# PM Progress

Current canonical: d80b80f8e. Historical progress:
[pre-delivery archive](pm-progress-archive/round266-pre-delivery-progress.md).

## Active queue

- id: R268
  owner: owner_dev_2; checkout: source_workspace-dev-2
  branch: fixed dev2 branch; task_type: context statistics correction
  depends_on: R267 merged; base_commit: d80b80f8e
  files: context-manager/context-usage/thread-service/protocol/app-server replay/
    existing frontend types and description
  status: owner_in_progress
  next_action: Tools Metadata only effective prepared registered definitions,
    optional source marker for legacy versus observed; fixed review/tests/build.
  validation: pending; preserve total history occupancy, no new category,
    unknown distinct from known empty, no wire/token precision claims.
  commit: pending

- id: R261
  owner: ui_design; checkout: canonical design directory; branch: main
  task_type: design; depends_on: user design approval
  files: .morpheus/design/thread-analysis-hierarchy/
  base_commit: e046b391; commit: 92d0c4ff8
  status: design_complete_awaiting_user_approval
  next_action: user confirms final board before implementation.
  validation: bottom Upcoming HTMLf9ee7410 and open9855b9bb/collapsed43b05192
    fixed independent visual/contract PASS. No implementation.

## Installed state

R267 release6c99c862/sourced80b80f8: full manifest/signature/app-server hash PASS;
Launcher5856 → payload34776 → app-server34783. Actual ALL_TOOLS excludes
spawn_agents_on_csv/report_agent_job_result; ordinary spawn/followup retained.
21 distinct tests/debug build/fixed review PASS. Eight snapshots:6 unchanged;
dev2 active work and reviewer new real review round changed, not equality.
Evidence ~/.morpheus/{round267-evidence,analysis-artifacts/round267-delivery}.

R266 release44d20d59/source8535bf3aa: manifest exact/signature/app-server hash
PASS; Launcher5856 → payload26116 → app-server26124. Eight baseline final IDs
unchanged. New view_image attachment img-483329dad81b4375b48bfb01ed6196d6
actually sent to ui_design successfully; designer confirmed seeing it and
forwarded the same image_ref to its fixed reviewer successfully.

R265 release38c6531c/sourcee046b391 activated. Manifest exact and signature PASS;
Launcher5856 → payload19464 → app-server19474 observed. UI acceptance pending.
Eight baseline IDs captured; later comparison6 unchanged/2 changed after genuine
agent work, so no eight-snapshot equality claim. Evidence round265-delivery.

## Constraints

Three fixed dev checkouts only. Owners implement/review/test/commit autonomously;
PM Git-merges and alone builds/installs complete Capsule. Preserve all existing
untracked user/design assets. No UI product implementation without design approval.
DeepSeek paused. R264 metadata investigation read-only complete, no implementation.
Daily01:00 Asia/Shanghai cleanup already scheduled; ~/.sia explicitly preserved.
