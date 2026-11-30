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

type AppStreamCounters = {
  appRenders: number;
  sidebarRenders: number;
  panelRenders: number;
  workspaceTabSyncs: number;
};

async function readCounters(page: Page): Promise<AppStreamCounters> {
  return page.evaluate(
    () =>
      (window as unknown as { __readAppStream: () => AppStreamCounters })
        .__readAppStream(),
  );
}

async function resetCounters(page: Page): Promise<void> {
  await page.evaluate(() =>
    (window as unknown as { __resetAppStream: () => void }).__resetAppStream(),
  );
}

// Faithfully mirrors App's render topology on a realistic 61-thread sidebar:
// threads state (real reducer) at the root, metadata-gated projectSidebar and
// workspace-tab sync, and the real (now memoized) SidebarPanel + ConversationPanel.
test(
  "selected-thread streaming bails out the sidebar; metadata changes still re-render it",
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
      const page = await browser.newPage();
      await page.goto(
        `http://127.0.0.1:${address.port}/src/testFixtures/appStreamRenderHarness.html`,
      );
      await page.getByRole("button", { name: "selected token" }).waitFor();
      await page.waitForTimeout(250);

      // Direction 1: streaming tokens on the selected thread must NOT re-render
      // the sidebar (its props are stable); the panel legitimately re-renders.
      await resetCounters(page);
      const TOKENS = 10;
      for (let i = 0; i < TOKENS; i += 1) {
        await page.getByRole("button", { name: "selected token" }).click();
      }
      await page.waitForTimeout(120);
      const tokens = await readCounters(page);
      console.log(
        `[morpheus] app-stream tokens=${TOKENS} app=${tokens.appRenders} ` +
          `sidebar=${tokens.sidebarRenders} panel=${tokens.panelRenders} tabs=${tokens.workspaceTabSyncs}`,
      );
      assert.equal(
        tokens.sidebarRenders,
        0,
        `sidebar must not re-render on selected-thread streaming (got ${tokens.sidebarRenders})`,
      );
      assert.equal(
        tokens.panelRenders,
        TOKENS,
        `conversation panel must re-render per selected token (got ${tokens.panelRenders})`,
      );

      // Direction 2: a metadata change (rename → sidebar/tab label) must still
      // re-render the sidebar. Guards against memo swallowing real changes.
      await resetCounters(page);
      const RENAMES = 3;
      for (let i = 0; i < RENAMES; i += 1) {
        await page.getByRole("button", { name: "rename selected" }).click();
      }
      await page.waitForTimeout(120);
      const renames = await readCounters(page);
      console.log(
        `[morpheus] app-stream renames=${RENAMES} app=${renames.appRenders} ` +
          `sidebar=${renames.sidebarRenders} panel=${renames.panelRenders} tabs=${renames.workspaceTabSyncs}`,
      );
      assert.ok(
        renames.sidebarRenders >= RENAMES,
        `sidebar must re-render on metadata changes (got ${renames.sidebarRenders})`,
      );
      assert.ok(
        renames.workspaceTabSyncs >= RENAMES,
        `workspace tabs must resync on label changes (got ${renames.workspaceTabSyncs})`,
      );
    } finally {
      await browser?.close();
      await server?.close();
    }
  },
);
