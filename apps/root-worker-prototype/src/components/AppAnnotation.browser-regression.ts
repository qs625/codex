import assert from "node:assert/strict";
import { existsSync } from "node:fs";
import { resolve } from "node:path";
import test from "node:test";
import { fileURLToPath } from "node:url";

import { chromium, type Browser } from "playwright";
import { createServer, type ViteDevServer } from "vite";

const appRoot = fileURLToPath(new URL("../..", import.meta.url));

function browserExecutable() {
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
  const executable = candidates.find(existsSync);
  assert.ok(executable, "Chrome/Chromium executable not found.");
  return executable;
}

test(
  "App annotation immediately selects live DOM, protects controls, and preserves stale drafts",
  { timeout: 90_000 },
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
        executablePath: browserExecutable(),
        headless: true,
      });
      const page = await browser.newPage();
      await page.goto(
        `http://127.0.0.1:${address.port}/src/testFixtures/appAnnotationHarness.html`,
      );

      const trigger = page.getByRole("button", {
        name: "Annotate Morpheus UI",
      });
      await trigger.click();
      await page.getByText("Selecting element").waitFor();
      assert.equal(await page.getByRole("dialog").count(), 0);
      await trigger.click();
      assert.equal(await page.getByText("Selecting element").count(), 0);

      await trigger.click();
      await page.getByTestId("business-target").click();
      assert.equal(
        await page.evaluate(() =>
          window.appAnnotationHarness.pointerDownCount(),
        ),
        0,
      );
      await page.getByPlaceholder("Describe what should change…").fill(
        "Increase spacing.",
      );
      await page.getByRole("button", { name: "Save" }).click();
      assert.equal(
        await page.evaluate(() => window.appAnnotationHarness.saveCount()),
        1,
      );
      assert.equal(
        await page.evaluate(() => window.appAnnotationHarness.savedThreadId()),
        "thread-1",
      );

      await trigger.click();
      await page.getByTestId("business-target").click();
      await page.evaluate(() => window.appAnnotationHarness.removeTarget());
      await page.getByText("Target changed — select again").waitFor();
      assert.equal(
        await page.evaluate(() => window.appAnnotationHarness.saveCount()),
        1,
      );
      await page.keyboard.press("Escape");
      assert.equal(await page.getByText("Selecting element").count(), 0);
    } finally {
      await browser?.close();
      await server?.close();
    }
  },
);
