import test from "node:test";
import assert from "node:assert/strict";
import { existsSync } from "node:fs";
import { resolve } from "node:path";
import { fileURLToPath } from "node:url";

import { chromium, type Browser } from "playwright";
import { createServer } from "vite";

const appRoot = fileURLToPath(new URL("../..", import.meta.url));

// This is a props-stability contract test for ConversationPanel: given a
// streaming token on a NON-selected thread (all panel props stay referentially
// stable, mirroring App), the memoized panel must not re-render; when the
// SELECTED thread's content changes, it must re-render. It does not exercise
// the real App update pipeline end-to-end; verifying that every prop is stable
// on the live streaming path is covered by the stage-3 store split.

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
            resolve(
              process.env["PROGRAMFILES(X86)"] ?? "C:\\Program Files (x86)",
              "Google/Chrome/Application/chrome.exe",
            ),
          ]
        : [
            "/usr/bin/google-chrome",
            "/usr/bin/google-chrome-stable",
            "/usr/bin/chromium",
            "/usr/bin/chromium-browser",
          ];
  const executable = candidates.find((candidate) => existsSync(candidate));
  assert.ok(executable, "Chrome/Chromium executable not found; set CHROME_EXECUTABLE_PATH.");
  return executable;
}

test(
  "background thread streaming does not re-render the memoized conversation panel",
  { timeout: 30_000 },
  async () => {
    const server = await createServer({
      root: appRoot,
      logLevel: "silent",
      server: { host: "127.0.0.1", port: 0 },
    });
    let browser: Browser | null = null;
    try {
      await server.listen();
      const address = server.httpServer?.address();
      assert.ok(address && typeof address !== "string");
      browser = await chromium.launch({
        executablePath: resolveBrowserExecutable(),
        headless: true,
      });
      const page = await browser.newPage();
      await page.goto(
        `http://127.0.0.1:${address.port}/src/testFixtures/conversationPanelProfilerHarness.html`,
      );
      await page.getByRole("button", { name: "stream background token" }).waitFor();

      const read = () =>
        page.evaluate(
          () =>
            (
              window as unknown as {
                __readCounts: () => Record<string, number>;
              }
            ).__readCounts(),
        );
      const readExportChecks = () =>
        page.evaluate(
          () =>
            (
              window as unknown as {
                __readExportChecks: () => Record<string, boolean>;
              }
            ).__readExportChecks(),
        );

      const exportChecks = await readExportChecks();
      assert.equal(
        exportChecks.exportedIsMemoized,
        true,
        "exported ConversationPanel must be wrapped in React.memo",
      );
      assert.equal(
        exportChecks.exportedWrapsImpl,
        true,
        "exported ConversationPanel must wrap ConversationPanelImpl",
      );

      // Let the initial mount settle.
      await page.waitForTimeout(50);
      const before = await read();

      const TOKENS = 10;
      for (let i = 0; i < TOKENS; i += 1) {
        await page.getByRole("button", { name: "stream background token" }).click();
      }
      await page.waitForTimeout(50);
      const after = await read();

      const memoizedRenders = after.memoized - before.memoized;
      const unmemoizedRenders = after.unmemoized - before.unmemoized;

      // Report numbers for the delivery record.
      console.log(
        `[morpheus] conversation-panel-profiler memoized=${memoizedRenders} unmemoized=${unmemoizedRenders} tokens=${TOKENS}`,
      );

      // The unmemoized panel re-renders once per background token update (its
      // parent re-renders). The memoized panel must not re-render at all,
      // because every prop stays referentially stable across a background-only
      // token.
      assert.ok(
        unmemoizedRenders >= TOKENS,
        `unmemoized panel should re-render per token (got ${unmemoizedRenders})`,
      );
      assert.equal(
        memoizedRenders,
        0,
        `memoized panel must not re-render on background token updates (got ${memoizedRenders})`,
      );

      // Guard against over-memoization: when the SELECTED thread's content
      // changes (conversationCells becomes a new array), the memoized panel
      // must still re-render.
      const beforeSelected = await read();
      const SELECTED_TOKENS = 3;
      for (let i = 0; i < SELECTED_TOKENS; i += 1) {
        await page.getByRole("button", { name: "stream selected token" }).click();
      }
      await page.waitForTimeout(50);
      const afterSelected = await read();
      const memoizedSelectedRenders =
        afterSelected.memoized - beforeSelected.memoized;
      console.log(
        `[morpheus] conversation-panel-profiler selected-changes memoized=${memoizedSelectedRenders} tokens=${SELECTED_TOKENS}`,
      );
      assert.ok(
        memoizedSelectedRenders >= SELECTED_TOKENS,
        `memoized panel must re-render when the selected thread's content changes (got ${memoizedSelectedRenders})`,
      );
    } finally {
      await browser?.close();
      await server.close();
    }
  },
);
