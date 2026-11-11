# PM Progress archived at R280 installed delivery

Current canonical: c62839352; installed source32a964000. Historical progress:
[pre-delivery archive](pm-progress-archive/round266-pre-delivery-progress.md).

## Active queue

- id: R273
  owner: owner_dev_2; checkout: source_workspace-dev-2; branch: fixed dev2
  task_type: Config implementation; depends_on: approved R272 + thread override
  files: config/thread authority, restricted writer, workspace protocol/UI
  base_commit: 93d4e7e1f; status: merged_pending_capsule_delivery
  next_action: final combined Capsule/restart and installed Config acceptance.
  validation: fixed61paths plus3dependency commits verified; backend12+manager30+
    skills15+native1+protocol2/frontend16/IPC59/tsc/Vite/debug/schema PASS.
    Integrated main tsc0 and combined schema898localrefs PASS.
  commit: 8dc8a18e6/b6b859a08/db81d083e/000cc95ec; merge c62839352

- id: R279
  owner: owner_dev_3; checkout: source_workspace-dev-3; branch: fixed dev3
  task_type: compact epoch performance metrics; depends_on: R274 delivered
  files: attempt timing/source facts, existing usage checkpoint, composer footer
  base_commit: b11d68c4c; status: merged_pending_capsule_delivery
  commit: 309b60cbe; merge: a1d590bcf
  next_action: final combined Capsule with Config/restart and actual samples/footer.
  validation: fixed43paths/55Rust+29frontend/browser/tsc/Vite/schema/debug PASS;
    PM committed hash verified. Native-observed timing, not wire/decode claim.
    Single candidate83578b23/sourcea1d590bcf built but not activated; final
    combined build runs as round280/sourcec62839352, no partial-delivery claim.

- id: R269
  owner: owner_dev; checkout: source_workspace-dev; branch: fixed dev1 branch
  task_type: UI implementation; depends_on: user explicitly approved R261
  files: RightPanel/ScheduleAgenda layout/styles/tests; not R268 statistics files
  base_commit: 1380bb2bf; commit: a720a8dcf
  status: installed_pending_remaining_ui_acceptance
  next_action: initial actual content observed, but concurrent switch to
    File Preview stopped geometry/Terminal acceptance; do not restore user view.
  validation: fixed review7paths PASS;173 focused/tsc/Vite/isolated fixture
    width+keyboard+Goal+terminal callbacks PASS, not installed proof.

## Installed state

R278b release3b0b5a3f/source32a964000: manifest/signature/app-server hash PASS,
payload96326. Actual native view_image preview decoded1584x993 in Inspector;
exec args.code exact with keyword/string/number spans observed; Escape closed
and returned focus to exec item. Session detached, no draft writes; no OS
clipboard/all-media/live-partial-failure E2E claim.25focused/tsc/Vite/fixture
PASS; owner230e0f23e8paths PM hash verified and merged. Dev1 clean synchronized
to main, original2untracked preserved. Evidence round278b-delivery.
Init Context actual12-section selector/Permissions captured values/Exact362chars
light inherited theme and overflow visible observed at401px/no horizontal overflow.
Tools/Structured preference and original Thread Analysis view restored; detached.
This closes default installed acceptance, not all states/OS clipboard.

R274/R278a releasedc298bc5/sourceb11d68c4c: manifest/signature/app-server hash
PASS, payload92749. Actual get_goal/workflow_list/update_plan each started+
completed persisted and visible as completed conversation items in renderer.
New bracket Init icon differs from File Preview. Readonly session detached,
no navigation/draft writes. Five baseline diffs are active owner/reviewer work;
no equality claim. Two obsolete IDs already absent before restart.
Evidence ~/.morpheus/analysis-artifacts/round278-delivery/.

R268/R269 release661abf8c/sourcec1d8054e7: manifest/signature/app-server hash
PASS, payload50774. Six existing baseline IDs unchanged; two obsolete IDs were
already absent before restart, not eight-existing equality.
Actual usage source registeredTools/tools262091 logical bytes; other history
categories retained. Initial Thread Analysis content shows new hierarchy/badges
and Upcoming after Skills. Later navigation drift to File Preview invalidated
geometry screenshot/Terminal check; session detached without forcing restoration.
Evidence ~/.morpheus/analysis-artifacts/round269-delivery/.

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
