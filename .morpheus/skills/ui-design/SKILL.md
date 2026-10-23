---
name: ui-design
description: "Design Morpheus UI stories from the current real UI baseline and relevant reference apps. Use for new UI, component states, panels, workflows, or redesigns. Requires a visual storyboard in which every interaction step includes a real reference-app screenshot."
---

# UI Design

Before designing, read
[`../../design/ui-preferences.md`](../../design/ui-preferences.md).

For each UI story:

1. Capture the current real UI as the baseline.
   - For Morpheus, use `self-debug`, `frontend-debug`, and `playwright-cli`.
   - Record what must stay, what changes, and the current problem.
2. Capture real screenshots from 1–3 relevant reference apps.
   - Use the same or a closely related interaction state.
   - Prefer a running app; otherwise use user-provided, official, or
     repository-verified screenshots.
   - State what to adopt and what not to copy.
3. Briefly define the user interaction:
   - entry action;
   - system feedback;
   - confirm, cancel, retry, or takeover when relevant;
   - error/recovery;
   - completion result.
4. Generate one consistent storyboard based on the baseline and references.

## Storyboard requirement

Every interaction step must contain:

- the user's action;
- the complete Morpheus UI state after the action;
- a real reference-app screenshot for that specific step;
- the reference source and the pattern being adapted;
- one or two sentences describing the state change and next action.

Do not use one general reference screenshot for the whole story when different
steps have different interactions. If no suitable reference exists for a step,
say so explicitly and request one or mark that step as unsupported; do not
invent reference evidence.

Keep all Morpheus storyboard frames in the current product context and the same
visual system. Do not replace screenshots with text, wireframes, or isolated
components. Do not copy another app's branding or imply capabilities that the
runtime does not provide.

The storyboard and its short interaction notes are the implementation brief.
After implementation, replay the story in the real UI and compare every
post-action state with its storyboard frame.
