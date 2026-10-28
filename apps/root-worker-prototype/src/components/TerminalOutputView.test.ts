import assert from "node:assert/strict";
import test from "node:test";

import {
  shouldScrollTerminalOutput,
  terminalOutputPresentation,
} from "./TerminalOutputView";

test("conversation output keeps the v3 terminal presentation contract", () => {
  const presentation = terminalOutputPresentation("conversation");
  assert.equal(presentation.background, "#111827");
  assert.equal(presentation.convertEol, false);
  assert.equal(
    presentation.fontFamily,
    '"SFMono-Regular", "Consolas", "Liberation Mono", monospace',
  );
  assert.equal(presentation.fontSize, 12);
  assert.equal(presentation.lineHeight, 1.45);
  assert.deepEqual(presentation.theme, {
    background: "#111827",
    foreground: "#e7e5e4",
    cursor: "#111827",
    cursorAccent: "#111827",
    selectionBackground: "#0f766e66",
  });
});

test("inspector output can use its compact presentation independently", () => {
  const presentation = terminalOutputPresentation("inspector");
  assert.equal(presentation.background, "#1c1917");
  assert.equal(presentation.convertEol, true);
  assert.equal(presentation.fontSize, 11);
  assert.equal(presentation.lineHeight, 1.25);
});

test("explicit auto-scroll applies only to the inspector variant", () => {
  assert.equal(shouldScrollTerminalOutput("conversation", true), false);
  assert.equal(shouldScrollTerminalOutput("conversation", false), false);
  assert.equal(shouldScrollTerminalOutput("inspector", false), false);
  assert.equal(shouldScrollTerminalOutput("inspector", true), true);
});
