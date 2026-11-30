import test from "node:test";
import assert from "node:assert/strict";
import { existsSync } from "node:fs";
import { resolve } from "node:path";
import { fileURLToPath } from "node:url";

import { chromium, type Browser } from "playwright";
import { createServer } from "vite";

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

// Counts actual row-build executions inside ConversationVirtualList. With the
// row-memo fix, scrolling within an unchanged visible window must not rebuild
// visible rows; without it, every scroll frame rebuilds all visible rows.
// Measured on the pre-fix baseline (d53073de0d): 250 row rebuilds over 10
// one-pixel scroll steps (25 visible rows x 10 frames). After the fix: 0.
test(
  "scrolling within an unchanged window does not rebuild conversation rows",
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
      // The row counter is gated on the client-performance flag, read from
      // localStorage at module load. Seed it before any app code runs.
      await page.addInitScript(() => {
        window.localStorage.setItem("morpheus:client-performance", "1");
      });
      await page.goto(
        `http://127.0.0.1:${address.port}/src/testFixtures/conversationLayoutHarness.html?row-render-count`,
      );
      await page.getByRole("button", { name: "reset row count" }).waitFor();
      await page.locator(".conversation-virtual-row").first().waitFor();
      // Let mount-time measurements settle.
      await page.waitForTimeout(100);

      const readCount = () =>
        page.evaluate(
          () =>
            (window as unknown as { __morpheusRowRenderCount?: number })
              .__morpheusRowRenderCount ?? 0,
        );

      await page.getByRole("button", { name: "reset row count" }).click();
      // Move away from the bottom edge first: the list sticks to bottom on
      // mount, which would clamp small scroll deltas back to the bottom.
      await page.evaluate(() => {
        const el = document.querySelector(".conversation-scroll");
        if (el) {
          el.scrollTop = el.scrollTop - 250;
          el.dispatchEvent(new Event("scroll"));
        }
      });
      await page.waitForTimeout(120);
      await page.getByRole("button", { name: "reset row count" }).click();
      const visibleIds = () =>
        page.evaluate(() =>
          [...document.querySelectorAll(".conversation-virtual-row")]
            .map((row) =>
              row
                .querySelector("[data-conversation-entry-ids]")
                ?.getAttribute("data-conversation-entry-ids"),
            )
            .join(","),
        );
      const before = await readCount();
      const idsBefore = await visibleIds();

      // Ten 1px scroll steps that stay inside the same visible window. No row
      // content changes, so no row should be rebuilt.
      const STEPS = 10;
      for (let i = 0; i < STEPS; i += 1) {
        await page.evaluate(() => {
          const el = document.querySelector(".conversation-scroll");
          if (el) {
            el.scrollTop -= 1;
            el.dispatchEvent(new Event("scroll"));
          }
        });
        await page.waitForTimeout(20);
      }
      const after = await readCount();
      const idsAfter = await visibleIds();
      const rowRebuilds = after - before;

      console.log(
        `[morpheus] conversation-row-render scroll-steps=${STEPS} row-rebuilds=${rowRebuilds} same-window=${idsBefore === idsAfter}`,
      );

      // The visible window must be identical for this to be a scroll-only
      // re-render (otherwise a new row legitimately mounts).
      assert.equal(
        idsBefore,
        idsAfter,
        "test must scroll within an unchanged visible window",
      );
      // Before the fix this was STEPS * visibleRowCount (every scroll frame
      // rebuilt all visible rows). After the fix it must stay at 0.
      assert.equal(
        rowRebuilds,
        0,
        `scrolling within an unchanged window must not rebuild rows (got ${rowRebuilds})`,
      );
    } finally {
      await browser?.close();
      await server.close();
    }
  },
);
