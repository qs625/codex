---
name: ui-design
description: "Baseline-first UI design for Morpheus. Use for new UI, new component states, panels, dashboards, frontend workflows, or app redesigns. Requires real current-UI and reference-app screenshots, contextual design images, and a visual storyboard of every key post-action state."
---

# UI Design

Use this skill for non-trivial UI design or implementation. Establish visual and
product evidence before coding; do not use ImageGen to invent a detached UI.

Before starting in the Morpheus source workspace, read
[`../../design/ui-preferences.md`](../../design/ui-preferences.md). Current user
requirements and the running product take precedence. Update that file only when
the user establishes a durable preference.

## Required evidence

A non-trivial UI task is not design-complete without all of the following:

1. A screenshot of the current, real target UI as the baseline.
2. Real screenshots from 1–3 relevant reference apps.
3. A reference board that identifies each source and states what to adopt,
   adapt, and reject.
4. A generated contextual UI image for Morpheus, placed inside the real product
   surface rather than shown as an isolated component.
5. A visual storyboard showing every key action and the complete UI state after
   that action.

Text, a wireframe, a design brief, or a component diagram may supplement these
images but cannot replace them. If evidence cannot be obtained, report the gap,
the substitute source, and the resulting uncertainty.

Small copy, spacing, or state fixes may skip ImageGen when the existing product
pattern fully determines the result. They still require a current baseline and
implementation verification.

## Workflow

### 1. Capture the baseline

Inspect the current runnable product before designing.

- For Morpheus/Root Worker, use `self-debug`, `frontend-debug`, and
  `playwright-cli` against the installed Electron UI.
- For other web UI, use `frontend-debug` and `playwright-cli`.
- A user-provided current screenshot is acceptable.
- If the UI cannot run, use the newest verifiable repository screenshot,
  fixture, or implemented component and label its confidence.

Record the viewport, layout and scroll boundaries, information hierarchy,
density, existing component patterns, relevant states, what must remain, and
the concrete problem. A redesign starts from current product facts; it must not
replace Morpheus with an unrelated generic dashboard.

### 2. Study relevant reference apps

Choose only references that demonstrate the same workflow or state problem.
Capture the relevant real UI, not a marketing page or an unrelated home screen.
Prefer a running app; otherwise use user-provided, official, or repository-
verified screenshots.

Create a compact reference board containing:

- screenshot and source;
- observed interaction or information pattern;
- why it helps this task;
- how to adapt it for Morpheus;
- what must not be copied.

Learn from hierarchy, density, interaction sequence, feedback, and recovery.
Do not copy brand assets, proprietary wording, or semantics that Morpheus does
not support.

### 3. Define the interaction contract

Before generating a design, state:

- the user's task, entry point, and success condition;
- running/streaming feedback;
- confirm, cancel, stop, retry, and takeover behavior where relevant;
- permission, blocked, error, recovery, stale, and restored behavior;
- audit evidence and completion proof;
- responsibilities of Conversation, RightPanel, Browser, Terminal,
  Live Commands, or desktop surfaces;
- UI claims that would misrepresent runtime capability.

The UI must expose real system state. A mockup must not manufacture backend or
runtime behavior.

### 4. Generate one contextual design system

Use ImageGen when the task introduces a page, major panel, complex workflow,
new visual pattern, or unresolved hierarchy/state behavior.

Provide the baseline and reference screenshots as visual inputs when possible.
The prompt must name:

- baseline structures to preserve, change, and remove;
- adopted and rejected reference patterns;
- interaction contract and required states;
- placement in the existing Morpheus window;
- realistic content, density, and scroll behavior;
- forbidden misleading or decorative treatments.

Generate a complete page, panel, or application context. Do not generate
unrelated floating cards, buttons, modals, or separate component styles.
Subsequent images must explicitly inherit the same layout, tokens, components,
and data.

### 5. Generate the state storyboard

Write the flow as `action → state change → next available action`, then show it
visually. Include every state that naturally occurs, such as entry, immediate
feedback, running, selection or expansion, approval, blocked/error/retry,
completion, and reload/restored behavior.

Each storyboard step must show:

- the triggering action or control;
- the full contextual UI after the action;
- what changed from the previous step;
- the next available action.

Prefer one numbered storyboard. Split it only when readability requires it, and
keep the same design system across every image.

### 6. Produce the implementation brief

Compare the proposed design with the baseline and discard visually appealing
details that violate the interaction contract. The brief should contain only
implementation-relevant decisions:

- retained, changed, added, and removed structures;
- layout, hierarchy, density, and scroll boundaries;
- component and semantic-state rules;
- responsive and long-content behavior;
- adopted/rejected reference patterns and reasons;
- explicit non-goals and misleading treatments to avoid.

This brief, the contextual design image, and the storyboard are the owner
contract.

### 7. Implement and verify

Reuse existing components, tokens, icons, CSS conventions, and data flow.
Implement natural loading, error, empty, disabled, stale/restored, and narrow
states rather than a static happy path.

After implementation:

- run focused component and behavior tests;
- replay the storyboard in the real UI;
- capture each implemented post-action state at a comparable viewport;
- compare baseline, design, and implementation;
- verify long content, narrow width, reload/restored paths, and scroll behavior
  where relevant.

Review the interaction contract and visual evidence before accepting test
results. Passing tests alone does not establish design fidelity.

## Handoff

The PM brief must include the baseline, reference board, interaction contract,
contextual design image, storyboard, implementation brief, required states,
and explicit non-goals.

The owner must return implementation files, focused validation, before/after
screenshots, replayed storyboard states, deviations from the design with
reasons, and any genuinely reusable pattern added to the project.

Reject delivery when a required visual artifact is missing, a component is
shown outside its real context, a key action lacks a post-action state image,
runtime facts are hidden or fabricated, or unrelated visual redesign is mixed
into the task.
