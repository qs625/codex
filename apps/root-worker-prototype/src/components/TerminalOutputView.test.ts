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
  assert.equal(presentation.background, "#f5f5f4");
  assert.equal(presentation.convertEol, true);
  assert.equal(presentation.fontSize, 11);
  assert.equal(presentation.lineHeight, 1.25);
});

test("inspector output follows the resolved theme", () => {
  const light = terminalOutputPresentation("inspector", "light");
  const dark = terminalOutputPresentation("inspector", "dark");
  assert.equal(light.theme.background, "#f5f5f4");
  assert.equal(light.theme.foreground, "#292524");
  assert.equal(dark.background, "#15161a");
  assert.equal(dark.theme.background, "#15161a");
  assert.equal(dark.theme.foreground, "#d8dae0");
});

test("TerminalOutputView updates a mounted inspector xterm theme when the resolved theme changes", async () => {
  const { readFileSync } = await import("node:fs");
  const source = readFileSync(
    new URL("./TerminalOutputView.tsx", import.meta.url),
    "utf8",
  );
  assert.match(source, /const resolvedTheme = useResolvedTheme\(\)/);
  assert.match(
    source,
    /terminalOutputPresentation\(\s*variant,\s*resolvedThemeRef\.current,?\s*\)/,
  );
  assert.match(
    source,
    /if \(!terminal \|\| variant !== "inspector"\) \{[\s\S]*terminal\.options\.theme = inspectorOutputThemeFor\(resolvedTheme\);[\s\S]*\}, \[resolvedTheme, variant\]\)/,
  );
});

test("explicit auto-scroll applies only to the inspector variant", () => {
  assert.equal(shouldScrollTerminalOutput("conversation", true), false);
  assert.equal(shouldScrollTerminalOutput("conversation", false), false);
  assert.equal(shouldScrollTerminalOutput("inspector", false), false);
  assert.equal(shouldScrollTerminalOutput("inspector", true), true);
});

test("TerminalOutputView coalesces resize observer callbacks through the frame scheduler", async () => {
  const { readFileSync } = await import("node:fs");
  const source = readFileSync(
    new URL("./TerminalOutputView.tsx", import.meta.url),
    "utf8",
  );
  assert.match(source, /createResizeFrameScheduler\(/);
  assert.match(source, /new ResizeObserver\(resizeFrameScheduler\.schedule\)/);
  assert.match(source, /resizeFrameScheduler\?\.cancel\(\)/);
});
