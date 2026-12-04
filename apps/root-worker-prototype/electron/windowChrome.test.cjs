const assert = require("node:assert/strict");
const { readFileSync } = require("node:fs");
const { join } = require("node:path");
const test = require("node:test");

test("main window minimum width matches the base renderer width declaration", () => {
  const mainSource = readFileSync(join(__dirname, "main.cjs"), "utf8");
  const stylesSource = readFileSync(join(__dirname, "../src/styles.css"), "utf8");
  // createWindow now takes an options object (881952a854), so match that
  // signature instead of the old zero-argument form.
  const mainWindowOptions = mainSource.match(
    /async function createWindow\(\{[^)]*\} = \{\}\) \{[\s\S]*?createApplicationWindow\(\{([\s\S]*?)\n    title:/,
  );
  const baseBodyRule = stylesSource.match(/(?:^|\n)body \{([^}]*)\}/);
  assert.ok(mainWindowOptions, "the main createWindow options must be present");
  assert.ok(baseBodyRule, "the base body rule must be present");

  const nativeMinimum = Number(mainWindowOptions[1].match(/\bminWidth: (\d+),/)?.[1]);
  const rendererMinimum = Number(baseBodyRule[1].match(/\bmin-width: (\d+)px;/)?.[1]);
  assert.equal(nativeMinimum, 1400);
  assert.equal(rendererMinimum, 1400);
  assert.equal(nativeMinimum, rendererMinimum);
});

test("main window uses minimal macOS titlebar chrome without going frameless", () => {
  const mainSource = readFileSync(join(__dirname, "main.cjs"), "utf8");
  const appSource = readFileSync(join(__dirname, "../src/App.tsx"), "utf8");
  const stylesSource = readFileSync(join(__dirname, "../src/styles.css"), "utf8");

  assert.match(mainSource, /process\.platform === "darwin"/);
  assert.match(mainSource, /titleBarStyle: "hiddenInset"/);
  assert.match(mainSource, /trafficLightPosition: \{ x: 14, y: 14 \}/);
  assert.doesNotMatch(mainSource, /frame:\s*false/);
  assert.match(appSource, /document\.body\.classList\.toggle\("macos-window-chrome", isMac\)/);
  assert.match(stylesSource, /body\.macos-window-chrome \.sidebar > \.sidebar-global-chrome/);
  assert.match(stylesSource, /\.sidebar-window-drag-strip \{[\s\S]*grid-area: drag;[\s\S]*min-height: 22px;/);
  assert.match(stylesSource, /\.section-heading \{[\s\S]*grid-area: heading;[\s\S]*flex-direction: column;/);
  assert.match(stylesSource, /\.sidebar-actions \{[\s\S]*grid-area: actions;[\s\S]*-webkit-app-region: no-drag;/);
  assert.doesNotMatch(stylesSource, /padding-left: 86px;/);
  assert.match(stylesSource, /\.workspace-tab-strip \{[\s\S]*-webkit-app-region: drag;/);
  assert.match(stylesSource, /\.sidebar-section-header \{[\s\S]*-webkit-app-region: drag;/);
  assert.match(stylesSource, /button,[\s\S]*-webkit-app-region: no-drag;/);
  assert.match(stylesSource, /\.workspace-tab,[\s\S]*-webkit-app-region: no-drag;/);
  assert.match(stylesSource, /\.workspace-tab-close \{[\s\S]*-webkit-app-region: no-drag;/);
  assert.match(stylesSource, /\.panel-resizer,[\s\S]*-webkit-app-region: no-drag;/);
  assert.match(stylesSource, /\.thread-chip,[\s\S]*-webkit-app-region: no-drag;/);
  assert.match(stylesSource, /\.composer-shell,[\s\S]*-webkit-app-region: no-drag;/);
});
