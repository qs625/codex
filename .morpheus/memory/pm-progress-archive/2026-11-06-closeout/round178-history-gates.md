# Round178 bounded historical screening

2026-11-08; dev2/dev3 baseline b21249c5b, then clean ff86fe9f9de.
Both fixed reviewers independently support stopping; no implementation candidate.
This is historical gate verification, not a new caller-complete or whole-domain
audit. No product edits, Cargo/metadata/fmt/tests/build/cache/restart or owner
commit. Ownership unchanged, no retired path or new public compatibility cost.

Backend: file-search hits exclusions399–400 and
2026-10-28-pre-tool-inspector-delivery.md582–602 (code-health-296).
file_name_from_path already retired; no new consumer/ownership evidence.
Filesystem/exec copy-error cluster hits exclusions292–309 (Round15,
732cf79d8) and876–882 (Round43,9c49dcb0c).
filesystem-output-authority.md confirms duplicate DTOs/four conversions already
unified. std/Tokio, blocking/cancellation, copy/JoinError, sandbox rejection and
recursive/symlink/platform duties remain retained historical boundaries.
No product function bodies re-audited; no claim all present callers/dependencies
were newly inventoried. Historical tests/install evidence are not current runs.

Frontend: workspaceObjectDrag initially hits pre-delivery.md316 Round101.
Full archive and ancestry correct that history: code-health-batch-three.md19–29,
95c71c540+0cce790a0 already migrated return types and consumer identity guards.
PM independently confirmed 0cce790a0 is current HEAD ancestor and read the archive.
Do not describe old union drift as an unfixed current issue.
Current raw kind-only / JSON concrete-or-active identity routing and input
shape normalization have no new demonstrated removable path.
Only targeted wiring inspected: App/RightPanel/BrowserPanel/TerminalPanel write;
App/RightPanel has/read; normalize serves read.
workspaceObjectDrag retains encoding/recognition/parsing; consumers retain
identity routing. sendMessagePayload excluded by historical gates and this
round's thread boundary exclusion, not newly audited.
package test script and node:test/helper imports establish test wiring only;
archived helper4/consumer4 results are not current test runs.

No new regression matrix or Capsule delivery warranted without code changes.
Both owners idle after reviewer closeout; final documentation sync by PM.
