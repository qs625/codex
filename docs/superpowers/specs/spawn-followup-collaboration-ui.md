# Spawn / follow-up collaboration UI

Status: superseded

The only authoritative active design is
`.morpheus/design/inter-agent-chat/review.html`. This legacy document is kept
only as a migration pointer; its lifecycle-in-conversation contract must not be
implemented.

Scope: `spawn_agent`（产品语言可称 spawn subagent）、`followup_task`、child lifecycle notification

Baseline: installed Runtime Capsule `sha256:50aa76…`, source HEAD `cb8712cc6`

## Authority and supersession

This document supersedes conflicting UI ownership statements in
[`inter-agent-mentions.md`](inter-agent-mentions.md). In particular:

- full call parameters, result, provider facts, and replay provenance belong to
  the **independent workspace Tool Inspector**;
- they do **not** belong to RightPanel;
- opening Tool Inspector must not replace, navigate, reset, or otherwise mutate
  the current RightPanel view;
- the next planned persistent Init Context panel is outside this story.

The earlier typed-message contract remains valid where it does not conflict
with this ownership correction.

## Installed baseline audit

![Installed heavy-card baseline](inter-agent-collaboration-ui/baseline-installed-heavy-card-2026-10-29.png)

Live Electron/CDP inspection on 2026-10-29 confirmed:

- renderer: `Root Worker Prototype`, Electron 37.10.3;
- `.inter-agent-card`: 903px wide and approximately 1072px / 2094px tall in
  the captured thread;
- `.inter-agent-audit`: approximately 337px / 1143px tall;
- identity header, actual message, lifecycle summary, parameters, and raw audit
  are mixed in the conversation;
- the oversized surface obscures sequence and makes collaboration resemble
  tool noise.

Preserve: workspace shell, tabs, left project tree, normal agent-message
content column, v3 Tools, composer, RightPanel state, dark density.

Change: replace the heavy card with a chat-native collaboration message
primitive and move complete audit to independent Tool Inspector.

## Verified references

### Anthropic / Claude running state

![Claude running reference](inter-agent-collaboration-ui/reference-claude-running.png)

Source: repository-verified screenshot previously captured for
`tool-inspector-parameters-result`. Adopt compact explicit running status and
progress legibility. Reject terminal chrome and any implied typing/presence.

### Linear completed activity

![Linear completed reference](inter-agent-collaboration-ui/reference-linear-completed.png)

Source: repository-verified Linear screenshot. Adopt compact final-state
hierarchy and readable activity sequence. Reject issue-specific metadata and
workflow controls.

### OpenAI Codex collapsed tools

![Codex collapsed reference](inter-agent-collaboration-ui/reference-codex-collapsed.png)

Source: repository-verified OpenAI Codex screenshot captured 2026-10-23.
Adopt bounded disclosure and quiet density. Reject product branding, generic
tool grouping, and its shell.

### Morpheus independent Inspector ownership baseline

![Independent Inspector and RightPanel baseline](inter-agent-collaboration-ui/baseline-independent-inspector-and-rightpanel.png)

This is not an external reference; it is the existing Morpheus ownership
contract. Tool Inspector is a workspace surface beside Conversation while
RightPanel remains independently visible.

## Interaction contract

Conversation answers only:

1. who spoke to whom;
2. what actual ordered content was sent or reported;
3. the typed lifecycle state;
4. when it happened.

### Visible in Conversation

- outgoing spawn task or follow-up message;
- incoming child report/status message;
- member mention, direction, timestamp;
- typed lifecycle text plus non-color icon;
- typed external-provider badge when present;
- ordered text/image content parts;
- bounded long-message disclosure.

### Never visible in Conversation

- raw/canonical agent path;
- model or reasoning effort;
- checkout/cwd;
- call arguments or result envelope;
- JSON, provider payload, replay ID, transaction ID;
- stale prior result inferred from state;
- invented presence, typing, delivery/read receipt, or completion.

Complete parameters/result/provider/replay facts remain selectable and
reloadable in independent Tool Inspector.

### Alignment and grouping

- ordinary user input keeps its existing alignment;
- ordinary model messages keep the existing left content column;
- outgoing inter-agent messages align right within that same bounded column;
- incoming lifecycle/report messages align left with ordinary agent content;
- inter-agent rows never enter ordinary v3 Tools groups;
- consecutive same-sender updates may share avatar/header spacing, but each
  typed transaction retains its own focus, selection, and audit identity;
- base gap between distinct senders is 20px; same-sender continuation is 8px;
  message body starts 8px below its identity line.

### Selection and navigation

- clicking message body/status selects the typed transaction and opens
  independent Tool Inspector;
- clicking `@member` navigates to that thread and does not select the audit
  transaction;
- these are separate hit targets and keyboard stops;
- Tool Inspector opens without changing RightPanel route, width state,
  selection, scroll, or content.

## Storyboard

Each step shows the same installed baseline and its actual reference input
adjacent to the generated full-product state.

### 1. Spawn task starts

Precondition: user/model invokes `spawn_agent`; runtime has a typed in-progress
call but no active child lifecycle yet.

Baseline:

![Baseline for spawn starting](inter-agent-collaboration-ui/baseline-installed-heavy-card-2026-10-29.png)

Reference:

![Running reference](inter-agent-collaboration-ui/reference-claude-running.png)

Action: the call enters starting.

![Spawn starting](inter-agent-collaboration-ui/s1-spawn-starting.png)

The actual initial task appears as a quiet outgoing collaboration message with
explicit `Starting`; no audit payload is in the row. Next, runtime may publish
the child as active or return a typed failure.

### 2. Spawn becomes active

Precondition: the same spawn transaction resolves a child and typed lifecycle
becomes active.

Baseline:

![Baseline for spawn active](inter-agent-collaboration-ui/baseline-installed-heavy-card-2026-10-29.png)

Reference:

![Active reference](inter-agent-collaboration-ui/reference-claude-running.png)

Action: lifecycle changes from starting to active.

![Spawn active](inter-agent-collaboration-ui/s2-spawn-active.png)

The outgoing task retains identity while an incoming active update follows in
sequence. Status comes only from typed facts; no presence or typing indicator
is invented.

### 3. Follow-up with ordered parts and recipients

Precondition: one or more child targets exist.

Baseline:

![Baseline for follow-up](inter-agent-collaboration-ui/baseline-installed-heavy-card-2026-10-29.png)

Reference:

![Collapsed content reference](inter-agent-collaboration-ui/reference-codex-collapsed.png)

Action: user/model sends a `followup_task` containing text → image → text to
multiple recipients.

![Follow-up sent](inter-agent-collaboration-ui/s3-followup-sent-parts-recipients.png)

The row preserves content-part order, shows at most two recipients plus `+N`,
and exposes a typed external-provider badge. `Sent` means the typed call
completed; it is not a read receipt.

### 4. Waiting and blocked are non-final

Precondition: children remain alive but cannot currently finish.

Baseline:

![Baseline for non-final state](inter-agent-collaboration-ui/baseline-installed-heavy-card-2026-10-29.png)

Reference:

![Non-final reference](inter-agent-collaboration-ui/reference-claude-running.png)

Action: runtime publishes waiting and blocked lifecycle updates.

![Waiting and blocked](inter-agent-collaboration-ui/s4-waiting-blocked.png)

Both rows use icon plus explicit text and remain visibly non-final. The UI must
not translate a parent-side notification or waiting state into “completed.”

### 5. Final completed, error, and cancelled

Precondition: runtime emits typed final lifecycle results.

Baseline:

![Baseline for final state](inter-agent-collaboration-ui/baseline-installed-heavy-card-2026-10-29.png)

Reference:

![Final activity reference](inter-agent-collaboration-ui/reference-linear-completed.png)

Action: each child reaches one terminal state.

![Final states](inter-agent-collaboration-ui/s5-final-states.png)

Completed, error, and cancelled are distinct final variants. `Retry` appears
only where the product has a real retry entry point; otherwise Inspector
provides evidence and the conversation remains descriptive.

### 6. Long report is bounded

Precondition: a child report exceeds the preview budget.

Baseline:

![Baseline for long report](inter-agent-collaboration-ui/baseline-installed-heavy-card-2026-10-29.png)

Reference:

![Bounded disclosure reference](inter-agent-collaboration-ui/reference-codex-collapsed.png)

Action: the final report arrives.

![Long report collapsed](inter-agent-collaboration-ui/s6-long-collapsed.png)

Four lines are visible with a soft fade and `Show full message`; the bounded
row preserves the conversation sequence. Next, the user may expand it.

### 7. Long report expands inline

Precondition: the report is collapsed.

Baseline:

![Baseline for expanded report](inter-agent-collaboration-ui/baseline-installed-heavy-card-2026-10-29.png)

Reference:

![Disclosure reference](inter-agent-collaboration-ui/reference-codex-collapsed.png)

Action: user activates `Show full message`.

![Long report expanded](inter-agent-collaboration-ui/s7-long-expanded.png)

The complete report expands in the text flow and retains normal message width;
it never becomes an audit card. `Show less` returns to the bounded state.

### 8. Select transaction; independent Inspector opens

Precondition: a collaboration message is visible and RightPanel Graph is open.

Baseline:

![Independent ownership baseline](inter-agent-collaboration-ui/baseline-independent-inspector-and-rightpanel.png)

Reference:

![Selected activity reference](inter-agent-collaboration-ui/reference-linear-completed.png)

Action: user clicks the message body or status.

![Selected message and independent Inspector](inter-agent-collaboration-ui/s8-selected-independent-inspector.png)

The message gains a quiet selection outline and independent Tool Inspector
opens with full Parameters/Result. RightPanel Graph remains present and
unchanged; clicking `@reviewer` instead navigates the thread.

The unrelated historical message visible above the selected row is inherited
from the existing Inspector-ownership baseline. It is background shell evidence
only and does not specify or implement the planned persistent Init Context
panel.

### 9. Reload and replay restore identity

Precondition: a selected collaboration transaction and open Inspector were
persisted.

Baseline:

![Replay ownership baseline](inter-agent-collaboration-ui/baseline-independent-inspector-and-rightpanel.png)

Reference:

![Durable final reference](inter-agent-collaboration-ui/reference-linear-completed.png)

Action: reload the workspace/thread.

![Reload restored](inter-agent-collaboration-ui/s9-reload-replay-restored.png)

Persisted item identity restores the message, lifecycle, selection, and audit
record without parsing visible text. A bounded restoration notice may appear;
no read receipt or presence state is inferred.

As in S8, unrelated historical conversation content is inherited baseline
context, not part of this story.

## Error and recovery

- spawn failure before child resolution: retain actual task, show typed
  `Error`, and expose raw error only in Inspector;
- missing/expired target: show typed error/cancelled message; never synthesize a
  recipient or success;
- image unavailable after replay: preserve the ordered part with an
  `Image unavailable` placeholder and audit attachment identity in Inspector;
- provider unavailable: provider badge appears only if typed; error message is
  the actual child/runtime report;
- stale or partial replay: keep durable completed items, omit unrecoverable
  incomplete display facts, and use the runtime recovery marker rather than
  inventing a result;
- Inspector load failure does not erase or mutate the conversation item or
  RightPanel; it exposes retry inside Inspector.

## Keyboard and accessibility

- tab order per row: `@member` → message/status selection → disclosure/action;
- `Enter`/`Space` on member navigates the thread; on body/status opens
  Inspector; on disclosure toggles expansion;
- collapsed links/images are removed from tab order; expanded content restores
  their native focusability;
- focus outline, selected outline, hover, and lifecycle color are distinct;
- every status includes text and icon, never color alone;
- accessible names include direction, member, lifecycle, and time, for example
  “Incoming status from reviewer, waiting, 1:14 PM”;
- raw hidden audit facts are not duplicated into the row's accessible name.

## Responsive behavior

- ≥1440px: Conversation, independent Tool Inspector, and RightPanel may coexist;
- 1100–1439px: Inspector overlays/draws over the workspace edge while
  RightPanel state remains mounted and unchanged;
- <1100px: only one auxiliary surface is visible at once, but opening Inspector
  must not navigate or reset RightPanel; closing Inspector restores the exact
  prior RightPanel;
- outgoing/incoming rows remain within the normal content column and never
  expand to viewport width;
- recipient overflow collapses to `+N`; status text never collapses to
  color-only dots;
- composer remains anchored and is not covered by expanded content.

## Typed facts and source boundary

Use only typed display/history facts:

- content: persisted prompt/content parts or child report;
- direction: sender/recipient relationship;
- identity: item/transaction ID;
- lifecycle: typed starting/active/waiting/blocked/final result;
- provider badge: typed provider surface;
- time: persisted event timestamp;
- audit: original call, result, lifecycle, provider, and replay provenance.

Do not derive lifecycle/provider/recipient/selection by parsing message text,
legacy titles, assistant JSON, DOM content, tool name strings, or visual order.
Native and external provider surfaces remain distinct; external badges do not
imply a human identity.

## Implementation brief

1. Introduce one chat-native collaboration row primitive shared by spawn,
   follow-up, incoming report, and lifecycle notification variants.
2. Project from existing typed inter-agent presentation and transaction IDs;
   preserve ordered `contentParts`.
3. Keep rows outside ordinary v3 Tools clustering while reusing the normal
   agent-message leading/content column measurements.
4. Split member-navigation and transaction-selection controls.
5. Delete conversation-owned `.inter-agent-audit`; route selection to the
   independent workspace Tool Inspector.
6. Preserve RightPanel route/selection/scroll/width while Inspector opens,
   closes, or restores after reload.
7. Persist/restore selected transaction and expansion state where current
   product persistence supports it; never reconstruct from text.
8. Bound collapsed DOM/content budget and keep hidden interactive descendants
   out of tab order.
9. Test native and external providers, multi-recipient overflow, all lifecycle
   variants, missing image replay, and narrow layouts.

## Acceptance matrix

| Requirement | Acceptance evidence |
| --- | --- |
| Shell/tabs/three columns/composer do not drift | Pixel comparison against installed baseline for all nine states |
| RightPanel remains unchanged | S1–S9 retain Graph; S8/S9 show Graph alongside Inspector |
| Inspector ownership is independent | Selecting body opens workspace Tool Inspector, never a RightPanel route |
| Conversation is message-first | Only identity, actual content, typed status, and time are visible |
| No raw audit leakage | No path/model/reasoning/JSON/params/result in conversation DOM or accessible name |
| Spawn starting → active | S1 and S2 use same transaction/message with typed state change |
| Ordered follow-up parts | S3 preserves text → image → text |
| Multi-recipient/provider | S3 shows two recipients, `+N`, and typed provider badge |
| Waiting/blocked remain non-final | S4 never uses completed styling or label |
| Final variants are distinct | S5 covers completed/error/cancelled with text + icon |
| Long content bounded and expandable | S6/S7 preserve one item identity and normal content width |
| Separate member navigation | `@member` and body/status are separate keyboard/click targets |
| Typed transaction remains selectable | S8 Inspector shows the selected spawn/follow-up audit identity |
| Reload/replay | S9 restores item, lifecycle, selection, Inspector facts, and unchanged RightPanel |
| No invented social state | No typing, presence, or read receipt without typed fact |
| Responsive ownership | Narrow view hides/overlays surfaces without resetting RightPanel |

## Asset generation record

Built-in ImageGen was used. Every Morpheus state received the installed
baseline plus the listed real reference as actual image inputs; S8/S9 also
received the Morpheus independent-Inspector ownership baseline. Generated
screens are full product states, not montages.

- S1/S2/S4: installed baseline + Claude running reference.
- S3/S6/S7: installed baseline + Codex collapsed reference.
- S5: installed baseline + Linear completed reference.
- S8/S9: installed baseline + independent Inspector baseline + Linear
  completed reference.

Example copy, timestamps, and audit values illustrate the information
architecture only. Production UI must render the runtime's persisted typed
facts.
