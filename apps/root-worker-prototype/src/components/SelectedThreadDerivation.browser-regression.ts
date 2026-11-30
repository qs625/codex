import test from "node:test";
import assert from "node:assert/strict";
import { existsSync } from "node:fs";
import { resolve } from "node:path";
import { fileURLToPath } from "node:url";

import { chromium, type Browser, type Page } from "playwright";
import { createServer, type ViteDevServer } from "vite";

const appRoot = fileURLToPath(new URL("../..", import.meta.url));

function resolveBrowserExecutable(): string {
  const configured = process.env.CHROME_EXECUTABLE_PATH?.trim();
  if (configured) {
    assert.ok(existsSync(configured), `CHROME_EXECUTABLE_PATH does not exist: ${configured}`);
    return configured;
  }
  const candidates =
    process.platform === "darwin"
      ? ["/Applications/Google Chrome.app/Contents/MacOS/Google Chrome"]
      : process.platform === "win32"
        ? [
            resolve(
              process.env.PROGRAMFILES ?? "C:\\Program Files",
              "Google/Chrome/Application/chrome.exe",
            ),
          ]
        : ["/usr/bin/google-chrome", "/usr/bin/chromium"];
  const executable = candidates.find((candidate) => existsSync(candidate));
  assert.ok(executable, "Chrome/Chromium executable not found; set CHROME_EXECUTABLE_PATH.");
  return executable;
}

type Derivation = {
  selectedThreadMemo: number;
  conversationCellsMemo: number;
  panelRenders: number;
  selectedThreadInspections: number;
};

async function runScenario(
  browser: Browser,
  port: number,
  mode: "legacy" | "fixed",
  button: "background token" | "selected token",
  tokens: number,
): Promise<Derivation> {
  const page: Page = await browser.newPage();
  try {
    await page.goto(
      `http://127.0.0.1:${port}/src/testFixtures/selectedThreadDerivationHarness.html?mode=${mode}`,
    );
    await page.getByRole("button", { name: button }).waitFor();
    await page.waitForTimeout(80);
    await page.evaluate(() =>
      (window as unknown as { __resetDerivation: () => void }).__resetDerivation(),
    );
    for (let i = 0; i < tokens; i += 1) {
      await page.getByRole("button", { name: button }).click();
    }
    await page.waitForTimeout(80);
    return await page.evaluate(
      () =>
        (window as unknown as { __readDerivation: () => Derivation }).__readDerivation(),
    );
  } finally {
    await page.close();
  }
}

// Faithfully mirrors App.tsx's derivation chain (real thread reducer ->
// selectedThread useMemo -> conversationCells memo -> memoized panel) on a
// realistic 201-thread list with the selected thread near the end.
test(
  "selectedThread resolution is O(1) per background token and panel/cells stay stable",
  { timeout: 60_000 },
  async () => {
    let server: ViteDevServer | null = null;
    let browser: Browser | null = null;
    try {
      server = await createServer({
        root: appRoot,
        logLevel: "silent",
        server: { host: "127.0.0.1", port: 0 },
      });
      await server.listen();
      const address = server.httpServer?.address();
      assert.ok(address && typeof address !== "string");
      browser = await chromium.launch({
        executablePath: resolveBrowserExecutable(),
        headless: true,
      });
      const port = address.port;

      const TOKENS = 10;
      const legacyBg = await runScenario(browser, port, "legacy", "background token", TOKENS);
      const fixedBg = await runScenario(browser, port, "fixed", "background token", TOKENS);
      console.log(
        `[morpheus] selected-thread background tokens=${TOKENS} ` +
          `legacy{inspections=${legacyBg.selectedThreadInspections},cells=${legacyBg.conversationCellsMemo},panel=${legacyBg.panelRenders}} ` +
          `fixed{inspections=${fixedBg.selectedThreadInspections},cells=${fixedBg.conversationCellsMemo},panel=${fixedBg.panelRenders}}`,
      );

      // Stage 2 already keeps the selected thread's cells and the panel stable
      // across a background-thread token, in both modes.
      assert.equal(legacyBg.conversationCellsMemo, 0);
      assert.equal(legacyBg.panelRenders, 0);
      assert.equal(fixedBg.conversationCellsMemo, 0);
      assert.equal(fixedBg.panelRenders, 0);

      // The memo still runs once per token (App re-renders), but the old code
      // scanned ~the whole list each time; the fix inspects O(1) per token.
      assert.equal(fixedBg.selectedThreadMemo, TOKENS);
      assert.equal(fixedBg.selectedThreadInspections, TOKENS);
      assert.ok(
        legacyBg.selectedThreadInspections >= TOKENS * 100,
        `legacy must scan the list per token (got ${legacyBg.selectedThreadInspections})`,
      );

      // A selected-thread token must still update cells and re-render the panel
      // (no stale data): both modes agree.
      const SELECTED_TOKENS = 3;
      const fixedSel = await runScenario(browser, port, "fixed", "selected token", SELECTED_TOKENS);
      assert.equal(fixedSel.conversationCellsMemo, SELECTED_TOKENS);
      assert.equal(fixedSel.panelRenders, SELECTED_TOKENS);
      assert.equal(fixedSel.selectedThreadInspections, SELECTED_TOKENS);
    } finally {
      await browser?.close();
      await server?.close();
    }
  },
);
