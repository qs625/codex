# Persistent Init Context RightPanel

Status: authoritative UI design

Scope: replace selection-driven `Context Inspector` with a thread-scoped,
persistent `Init Context` RightPanel view. UI only; no product code changes.

## Authority and supersession

This spec supersedes every prior clause that makes context inspection depend on
a selected conversation item, disables the rail without selection, shows a
Close X, or restores a previous RightPanel view when closed.

The authoritative ownership is:

- `Init Context` is a stable, thread-scoped RightPanel route;
- independent Tool Inspector remains a temporary workspace surface;
- selecting a conversation init-context row deep-links the persistent view; it
  does not create a temporary panel;
- ordinary conversation selection never changes the RightPanel route;
- “persistent” means accessible and stateful, not automatically foregrounded
  whenever context changes.

## Current baseline

### Disabled rail, captured live

![Disabled rail baseline](persistent-init-context-panel/baseline-gray-rail-disabled.png)

Captured from installed release `sha256:50aa76…` through Electron CDP on
2026-10-29. `Context Inspector` is disabled without selection while File
Preview is active.

### Selection-driven open panel

![Selection-driven open baseline](persistent-init-context-panel/baseline-selection-driven-open-panel.png)

Same installed UI family, repository-verified prior capture. The current panel
has selection identity and Close/previous-view semantics. The active thread in
this live session had no typed injected-context row, so this task could not
honestly replay the click; the prior real capture is used instead of a mock.

Code evidence matches the UI:

- missing `contextInspectorItem` falls back to Skills;
- rail is disabled without an item;
- conversation click creates selection and switches view;
- Close restores `previousContextInspectorView`.

## References

### Linear activity timeline

![Linear timeline reference](persistent-init-context-panel/reference-linear-activity-timeline.png)

Adopt: clear current/terminal identity and chronological activity hierarchy.
Reject: issue-specific workflow actions and merging events into one state.

### OpenAI Codex bounded disclosure

![Codex disclosure reference](persistent-init-context-panel/reference-codex-disclosure.png)

Adopt: compact expandable collections and restrained density. Reject: generic
tool grouping, product shell, and hiding snapshot identity.

### Anthropic running/status structure

![Anthropic structure reference](persistent-init-context-panel/reference-devtool-running-structure.png)

Adopt: explicit loading/status language and structured facts. Reject: terminal
chrome and transient-task ownership.

## Interaction contract

### Stable route

- Rail always exposes enabled `Init Context`.
- Activating it selects a RightPanel route; there is no Close X.
- Users leave it by choosing another rail view.
- No typed snapshot produces a stable empty view, never a fallback to Skills.
- Thread switch and reload preserve `Init Context` as the active route.
- Route, per-thread selected snapshot, section, scroll, disclosures, and
  Structured/Exact mode are held independently per thread when feasible.
- An init update never steals focus or switches the current RightPanel view.

### Snapshot identity

- Snapshots remain separate persisted facts: Initial, post-compact, and
  reinjection are never merged into a synthetic “current context.”
- Default is the latest visible snapshot for the selected thread.
- Selector labels kind, ordinal/reason, and timestamp.
- Timeline order follows typed history; “Current” means latest visible
  snapshot, not a recomputed merge.
- When a newer snapshot arrives while an older one is open, keep selection,
  section, and scroll. Show a bounded `New snapshot available` notice.

### Content

Retain current capabilities:

- structured facts and exact model-visible text;
- instructions, skills, tools, apps, workflows, permissions, schemas, and
  other typed sections;
- complete / omitted / unavailable schema states;
- bounded large-collection disclosure;
- copy section/value/exact text;
- typed source, injection reason, timestamp, sizes, counts, and visibility.

Source is only typed `injectedContext`. Never infer from message text, tool
summary, raw marker, assistant JSON, or visual proximity.

### Conversation deep-link

- Clicking an Initialization Context row opens `Init Context`, selects the
  corresponding snapshot, and scrolls/focuses the requested section.
- Clicking a section affordance deep-links that exact section.
- Returning to the conversation does not close or reset the RightPanel view.
- If the referenced snapshot is unavailable, panel shows a typed unavailable
  state and a path to the latest snapshot; it never substitutes another
  snapshot silently.

## Storyboard

### 1. Stable empty state

Precondition: thread has no typed snapshots. Action: choose `Init Context`.

Baseline:

![Baseline for empty](persistent-init-context-panel/baseline-gray-rail-disabled.png)

Reference:

![Status reference](persistent-init-context-panel/reference-devtool-running-structure.png)

Result:

![Empty state](persistent-init-context-panel/s1-empty.png)

Rail stays enabled and the panel explains the absence without Close or
previous-view behavior. Next snapshot can populate this same route.

### 2. Latest snapshot by default

Precondition: thread has multiple snapshots. Action: open `Init Context`.

Baseline:

![Open baseline](persistent-init-context-panel/baseline-selection-driven-open-panel.png)

Reference:

![Timeline reference](persistent-init-context-panel/reference-linear-activity-timeline.png)

Result:

![Default latest](persistent-init-context-panel/s2-default-latest.png)

The latest visible snapshot is explicit in the selector; structured facts,
exact text, copy, and disclosures remain available.

### 3. Switch snapshot without merging

Precondition: latest snapshot is visible. Action: open snapshot selector.

Baseline:

![Open baseline for selector](persistent-init-context-panel/baseline-selection-driven-open-panel.png)

Reference:

![Timeline reference](persistent-init-context-panel/reference-linear-activity-timeline.png)

Result:

![Snapshot selector](persistent-init-context-panel/s3-snapshot-selector.png)

Initial and post-compact snapshots are separate timeline entries. Choosing one
replaces the panel facts atomically; it never merges sections across entries.

### 4. Conversation section deep-link

Precondition: conversation contains typed Initialization Context row. Action:
activate its Schemas section.

Baseline:

![Open baseline for deep-link](persistent-init-context-panel/baseline-selection-driven-open-panel.png)

Reference:

![Disclosure reference](persistent-init-context-panel/reference-codex-disclosure.png)

Result:

![Section deep-link](persistent-init-context-panel/s4-section-deeplink.png)

The persistent route selects that snapshot and focuses Schemas, preserving
complete/omitted/unavailable states and bounded collection disclosure.

### 5. New snapshot while viewing an older section

Precondition: user is deep-scrolled in post-compact #2. Action: runtime appends
post-compact #3.

Baseline:

![Open baseline for update](persistent-init-context-panel/baseline-selection-driven-open-panel.png)

Reference:

![Timeline reference](persistent-init-context-panel/reference-linear-activity-timeline.png)

Result:

![New snapshot banner](persistent-init-context-panel/s5-new-snapshot-banner.png)

Selection and scroll do not jump. `View` explicitly opts into the new
snapshot; dismiss only removes the notice.

### 6. Reload and thread switch

Precondition: `Init Context` is active. Action: reload, then select another
thread.

Baseline:

![Persistent route baseline](persistent-init-context-panel/baseline-gray-rail-disabled.png)

Reference:

![Timeline reference](persistent-init-context-panel/reference-linear-activity-timeline.png)

Result:

![Reload and thread switch](persistent-init-context-panel/s6-reload-thread-switch.png)

The route remains active and resolves the new thread's own latest/per-thread
state. Switching back restores that thread's snapshot/section/scroll where
persisted.

### 7. Independent Tool Inspector coexists

Precondition: Init Context is open at a section. Action: select a tool
transaction in Conversation.

Baseline:

![Open baseline for coexistence](persistent-init-context-panel/baseline-selection-driven-open-panel.png)

Reference:

![Disclosure reference](persistent-init-context-panel/reference-codex-disclosure.png)

Result:

![Tool Inspector coexistence](persistent-init-context-panel/s7-tool-inspector-coexist.png)

Tool Inspector opens as a temporary workspace surface with Close X. Far-right
Init Context retains route, snapshot, mode, scroll, and section; ordinary
conversation selection never navigates RightPanel.

### 8. Narrow layout

Precondition: app narrows to approximately 1100px. Action: keep Init Context
active.

Baseline:

![Narrow source baseline](persistent-init-context-panel/baseline-gray-rail-disabled.png)

Reference:

![Disclosure reference](persistent-init-context-panel/reference-codex-disclosure.png)

Result:

![Narrow layout](persistent-init-context-panel/s8-narrow.png)

Init Context becomes a right-anchored, independently scrolling drawer. Rail
switching hides it without destroying route state; composer remains usable.

## Loading, malformed, partial, and recovery

- Loading: retain title/selector shell, use bounded skeleton rows and status
  “Loading snapshot”; do not show prior thread data.
- Malformed typed payload: show “Snapshot could not be decoded,” snapshot
  identity, typed error facts, copy raw evidence where safe, and Retry reload.
- Partial payload: render valid sections; invalid/missing sections display
  `Unavailable`, never empty success.
- Omitted schemas: label Omitted with typed reason; absence is not Complete.
- Snapshot disappears after replay: retain requested identity as Unavailable
  and offer `View latest`; never silently substitute.
- Thread without data after switch: show stable empty state.
- New snapshot while another rail view is active: badge/indicator may update,
  but do not switch views or steal focus.
- Closing independent Tool Inspector restores focus to its trigger and leaves
  Init Context untouched.

## Keyboard and accessibility

- Rail button is always enabled, named “Init Context,” and reports active page.
- Snapshot selector uses a listbox/menu with checked current item and full kind
  + timestamp accessible name.
- Timeline is chronological in DOM and announces Current separately.
- Deep-link focuses the section heading without trapping focus.
- `Tab` order: selector → timeline → Structured/Exact → sections/disclosures →
  copy controls.
- Disclosure uses `aria-expanded`; counts and schema states include text, not
  color alone.
- New-snapshot notice uses polite live status; it never moves focus.
- Loading uses `aria-busy`; malformed/partial states use status/alert
  proportional to severity.
- Copy announces success without replacing visible labels.

## Responsive rules

- ≥1440px: standard RightPanel width; Tool Inspector may coexist in workspace.
- 1100–1439px: RightPanel is a 360px anchored drawer with internal scroll.
- <1100px: one auxiliary surface visible at once; opening Tool Inspector may
  overlay workspace, but Init Context state stays mounted/persisted.
- Rail remains reachable; selector labels truncate with tooltip/accessibility
  name, never timestamp-only.
- Large exact text and collections wrap/scroll inside panel, never widen the
  workspace or cover composer.

## Typed ownership

Authoritative key: thread ID + injected-context item/snapshot ID.

Typed facts own:

- snapshot kind/reason/ordinal/timestamp;
- exact model-visible text and structured sections;
- complete/omitted/unavailable state and reason;
- counts, sizes, source, visibility, and replay identity.

RightPanel owns view route and per-thread UI state. Conversation owns only its
typed row/deep-link trigger. Independent Tool Inspector owns tool transaction
audit. No layer reconstructs injected context from prose or tool output.

## Implementation brief

1. Rename RightPanel route/rail label to `Init Context`; remove selection gate,
   disabled state, `effectiveActiveView` fallback, Close, and previous-view ref.
2. Resolve snapshots for selected thread from typed injected-context history;
   expose stable loading/empty/error/partial states.
3. Add snapshot selector/timeline with atomic identity selection and latest
   default.
4. Store RightPanel route and per-thread snapshot/section/scroll/mode state
   across thread switch/reload as supported.
5. Change conversation clicks to route + snapshot/section deep-links.
6. On appended snapshot, never auto-switch route or selected snapshot; show
   bounded update notice only when Init Context is open.
7. Preserve current structured/exact/schema/disclosure/copy renderers.
8. Keep independent Tool Inspector lifecycle and focus restoration separate.
9. Add responsive drawer behavior without resetting panel state.

## Acceptance matrix

| Requirement | Acceptance |
| --- | --- |
| Rail always usable | Enabled with/without snapshots; S1 |
| Stable empty | No Skills fallback or disabled button; S1 |
| Persistent route | No Close/previous restoration; S1–S8 |
| Latest default | Explicit latest snapshot; S2 |
| No snapshot merging | Selector entries render atomic facts; S3 |
| Section deep-link | Correct snapshot and section focused; S4 |
| Existing capabilities | Structured/exact, schema states, disclosure, copy; S2/S4 |
| Non-disruptive update | No focus/scroll/selection jump; S5 |
| Reload/thread switch | Route persists; per-thread state resolves/restores; S6 |
| No automatic takeover | Updates in other views only badge; test required |
| Tool Inspector coexistence | Workspace Inspector + unchanged Init Context; S7 |
| Narrow layout | Drawer/internal scroll/composer preserved; S8 |
| Typed source only | `injectedContext` ID; no text/tool parsing |
| Malformed/partial | Explicit error/unavailable, valid sections retained |
| A11y | Enabled rail, checked selector, focusable deep-link, text+icon states |

## Asset generation record

Built-in ImageGen was used. Every state received a real Morpheus baseline and
its corresponding verified reference as actual image inputs. S3–S8 also used a
prior generated state as a local-edit target to preserve shell continuity.
Images are independent complete states, not montages.

- S1: live disabled-rail baseline + Anthropic status reference.
- S2/S3/S5/S6: open-panel baseline + Linear timeline reference.
- S4/S7/S8: open/live baseline + Codex disclosure reference.

Example snapshot names, times, and counts express information architecture;
implementation must render persisted typed facts.
