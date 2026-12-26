import test from "node:test";
import assert from "node:assert/strict";
import { existsSync } from "node:fs";
import { resolve } from "node:path";
import { fileURLToPath } from "node:url";

import { chromium, type Browser } from "playwright";

const appRoot = fileURLToPath(new URL("..", import.meta.url));
const themeCss = resolve(appRoot, "src/theme.css");
const stylesCss = resolve(appRoot, "src/styles.css");
const primitivesCss = resolve(appRoot, "src/ui-primitives.css");

function browserExecutable() {
  const configured = process.env.CHROME_EXECUTABLE_PATH?.trim();
  if (configured) return configured;
  const candidates =
    process.platform === "darwin"
      ? ["/Applications/Google Chrome.app/Contents/MacOS/Google Chrome"]
      : process.platform === "win32"
        ? [resolve(process.env.PROGRAMFILES ?? "C:\\Program Files", "Google/Chrome/Application/chrome.exe")]
        : ["/usr/bin/google-chrome", "/usr/bin/chromium"];
  const executable = candidates.find((candidate) => existsSync(candidate));
  assert.ok(executable, "Chrome/Chromium executable not found.");
  return executable;
}

// Mirrors main.tsx: theme.css loads before styles.css, and the resolved dark
// theme is announced on <html> as data-resolved-theme="dark".
test("dark theme computed styles keep text and error surfaces readable", { timeout: 60_000 }, async () => {
  let browser: Browser | null = null;
  try {
    browser = await chromium.launch({ executablePath: browserExecutable(), headless: true });
    const page = await browser.newPage();
    await page.setContent(`<!doctype html><html data-theme="dark" data-resolved-theme="dark"><head></head><body>
      <div class="ui-row chat-list-row-shell" id="shell"><button class="chat-list-row" id="row"><span class="chat-row-label" id="label">x</span></button></div>
      <div class="tool-inspector-error" id="tool-error"><strong id="tool-error-strong">Tool failed</strong><p id="tool-error-p">msg</p></div>
      <div class="preview-edit-error" id="preview-error">edit error</div>
      <section class="context-inspector-unavailable" id="unavailable"><button id="retry">Retry</button></section>
      <div class="compact-card" id="compact">compact</div>
    </body></html>`);
    await page.addStyleTag({ path: themeCss });
    await page.addStyleTag({ path: stylesCss });
    await page.addStyleTag({ path: primitivesCss });

    await page.hover("#shell");
    const computed = await page.evaluate(() => {
      const shell = getComputedStyle(document.getElementById("shell")!);
      const toolError = getComputedStyle(document.getElementById("tool-error")!);
      const toolErrorStrong = getComputedStyle(document.getElementById("tool-error-strong")!);
      const previewError = getComputedStyle(document.getElementById("preview-error")!);
      const retry = getComputedStyle(document.getElementById("retry")!);
      const compact = getComputedStyle(document.getElementById("compact")!);
      return {
        shellColor: shell.color,
        toolErrorStrongColor: toolErrorStrong.color,
        toolErrorBackground: toolError.backgroundColor,
        previewErrorBackground: previewError.backgroundColor,
        previewErrorBorder: previewError.borderColor,
        retryBackground: retry.backgroundColor,
        retryBorder: retry.borderColor,
        retryColor: retry.color,
        compactBackground: compact.backgroundColor,
        compactBorderWidth: compact.borderTopWidth,
      };
    });

    // --text-primary dark token is #ececee; --status-danger-bg is #2a1a1a;
    // --bg-raised-2 is #2a2c31; --border-default is rgba(255,255,255,.1).
    assert.equal(computed.shellColor, "rgb(236, 236, 238)");
    assert.equal(computed.toolErrorStrongColor, "rgb(236, 236, 238)");
    assert.equal(computed.toolErrorBackground, "rgb(42, 26, 26)");
    assert.equal(computed.previewErrorBackground, "rgb(42, 26, 26)");
    assert.equal(computed.previewErrorBorder, "rgba(248, 113, 113, 0.28)");
    assert.equal(computed.retryBackground, "rgb(42, 44, 49)");
    assert.equal(computed.retryBorder, "rgba(255, 255, 255, 0.1)");
    assert.equal(computed.retryColor, "rgb(111, 168, 255)");
    assert.equal(computed.compactBackground, "rgba(0, 0, 0, 0)");
    assert.equal(computed.compactBorderWidth, "0px");

    await page.hover("#retry");
    const retryHover = await page.evaluate(() =>
      getComputedStyle(document.getElementById("retry")!).backgroundColor,
    );
    assert.equal(retryHover, "rgba(111, 168, 255, 0.16)");
  } finally {
    await browser?.close();
  }
});
