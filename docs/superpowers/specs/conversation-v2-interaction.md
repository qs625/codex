# Morpheus Conversation v2 Interaction Design

## Scope

This design refines the existing Morpheus Conversation surface. It does not
change runtime facts, persistence, provider behavior, or agent lifecycle
semantics. Implementation is a separate feature tranche.

## Visual evidence

Current product baseline:

- `/tmp/morpheus-conversation-redesign/baseline-top.png`

Real comparative references:

- DeepSeek Harness:
  `/tmp/morpheus-conversation-redesign/dsh-session.png`
- Codex runtime:
  `/tmp/morpheus-conversation-redesign/codex-runtime-reference.png`

Morpheus design outputs:

- First contextual direction:
  `generated_images/01a162d1-ba7f-7e50-bc36-af9833dd56ce/call_387ba7efeb2548549392ff634574912c.png`
- Reference board and first seven-step storyboard:
  `generated_images/01a162d1-ba7f-7e50-bc36-af9833dd56ce/call_024f22048cc64a738a3ccbf5a931a952.png`
- Refined complete-window design:
  `generated_images/01a162d1-ba7f-7e50-bc36-af9833dd56ce/call_c808ce79b9374194ad56c6ea407280bc.png`
- Refined eight-step storyboard:
  `generated_images/01a162d1-ba7f-7e50-bc36-af9833dd56ce/call_56dbff8eaf024ace9143634db5c0628a.png`

## Reference decisions

| Reference | Adapt | Reject |
| --- | --- | --- |
| Current Morpheus | Projects and agent tree, workspace tabs, composer, Right Panel rail, typed lifecycle status | Large undifferentiated cards, process detail dominating the reading flow |
| DeepSeek Harness | Compact turn status, elapsed time, rapid turn navigation | Treating Morpheus as a session trace viewer or hiding collaboration in a separate destination |
| Codex runtime | Calm operational density, clear disclosure hierarchy, compact activity rows | Copying brand styling or reducing Morpheus runtime facts to generic chat |

## Product contract

The primary reading path is the user's request followed by the final answer.
Every user request establishes a visible turn boundary.

Each turn may contain two secondary layers:

- **Collaboration** is always a first-class lane. Agent send, reply, reviewer
  finding, completion, and blocked facts remain visible as compact lifecycle
  rows.
- **Process** is a disclosure containing routine reasoning, commands, tool
  calls, browser actions, Init Context, and Compact facts. Its closed state
  shows bounded counts, elapsed time, and completion state.

Approval, permission, blocked, failure, retry, reconciliation, and
user-action-required states must remain visible outside a closed Process
disclosure. A user must never have to expand routine audit detail to discover
that work cannot continue.

The left agent tree, center Collaboration lane, and Right Panel Agent activity
must project the same typed lifecycle facts. They may use different density,
but must not disagree on active, waiting, blocked, failed, or completed state.

Completion is proven by the final answer and concise available evidence.
Reloaded history preserves ordering and does not create duplicate collaboration
or process activity.

## Interaction sequence

1. **Send task** — the accepted message creates a new turn, clears the
   composer, and shows a closed Process summary.
2. **Owner starts** — the Collaboration lane, tree, and Agent activity surface
   the same active owner.
3. **Inspect process** — expanding Process reveals a compact chronological
   audit without hiding Collaboration.
4. **Reviewer replies** — the reviewer finding is promoted into Collaboration
   rather than rendered as an ordinary tool event.
5. **Approval required** — an amber persistent card offers Approve, Reject,
   and Take over independently of Process expansion.
6. **Blocked and recover** — the reason and preserved evidence are bounded and
   the user can Retry or Take over.
7. **Complete** — the final answer is visually dominant; Collaboration is
   complete and Process collapses to a summary.
8. **Reload restored** — the completed turn returns in the same order with
   stable evidence and no duplicate activity.

## Visual system

- Preserve the warm neutral Morpheus surfaces and three-column application
  structure.
- Use 12–15 px operational typography with compact but readable rows.
- Use an 8–12 px spacing rhythm, 8–12 px radii, subtle one-pixel borders, and
  minimal shadow.
- Reserve blue for collaboration, teal/green for active and completed, amber
  for approval and blocked, and red for terminal failure.
- Keep turn, Process, and Collaboration row heights stable while content
  streams.
- Allow one vertical conversation scroll boundary. Process detail scrolls with
  its owning turn rather than becoming a competing page.

## Explicit rejections

- Do not hide collaboration as generic tool activity.
- Do not hide approval, blocked, or user-action-required state inside Process.
- Do not infer importance from tool names or UI strings.
- Do not create a second lifecycle truth source for the tree or Right Panel.
- Do not invent changed files, diffs, commits, tests, completion, or runtime
  state when the typed facts are absent.
- Do not use the specific file names, branch names, counts, or timestamps in
  generated images as implementation fixtures; they are visual placeholders.
- Do not replace the current product with a generic chat app, trace viewer, or
  dashboard.

## Implementation boundary

Before implementation, an owner must map each visible row to existing typed
conversation and lifecycle facts, identify which current cards move under the
Process disclosure, and prove that approval/blocked/failure facts remain
outside it. No new persisted schema or lifecycle state is justified by this
design alone.
