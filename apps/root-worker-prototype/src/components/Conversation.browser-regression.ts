import test from "node:test";
import assert from "node:assert/strict";
import { existsSync } from "node:fs";
import { resolve } from "node:path";
import { fileURLToPath } from "node:url";

import { chromium, type Browser } from "playwright";
import { createServer, type ViteDevServer } from "vite";

const appRoot = fileURLToPath(new URL("../..", import.meta.url));
const browserExecutable = resolveBrowserExecutable();

function resolveBrowserExecutable() {
  const configured = process.env.CHROME_EXECUTABLE_PATH?.trim();
  if (configured) {
    assert.ok(
      existsSync(configured),
      `CHROME_EXECUTABLE_PATH does not exist: ${configured}`,
    );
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
  assert.ok(
    executable,
    "Chrome/Chromium executable not found; set CHROME_EXECUTABLE_PATH.",
  );
  return executable;
}

test(
  "lightweight inter-agent messages preserve interaction state",
  { timeout: 90_000 },
  async () => {
    let server: ViteDevServer | null = null;
    let browser: Browser | null = null;

    try {
      server = await createServer({
        root: appRoot,
        logLevel: "silent",
        server: {
          host: "127.0.0.1",
          port: 0,
        },
      });
      await server.listen();
      const address = server.httpServer?.address();
      assert.ok(address && typeof address !== "string");

      browser = await chromium.launch({
        executablePath: browserExecutable,
        headless: true,
      });
      const page = await browser.newPage();
      await page.goto(
        `http://127.0.0.1:${address.port}/src/testFixtures/interAgentCardHarness.html`,
      );
      const message = page.locator(
        '[data-conversation-entry-ids="browser-image"]',
      );
      await message.waitFor();
      const mention = message.locator(".inter-agent-mention");
      assert.equal(await mention.textContent(), "@owner_dev_2");
      assert.equal(
        await mention.getAttribute("data-agent-path"),
        "/self/owner_dev_2",
      );
      const content = message.locator(".inter-agent-message-content");
      const expand = message.getByRole("button", { name: "Show full message" });
      assert.equal(await message.getAttribute("data-expanded"), "false");
      assert.equal(
        await message.locator(".inter-agent-image-placeholder").count(),
        2,
      );
      await content.click();
      assert.equal(
        await page.getByTestId("inspected-entry").textContent(),
        "browser-image",
      );
      assert.equal(await page.getByTestId("inspect-count").textContent(), "1");
      const inspector = message.getByRole("button", {
        name: "Inspect message",
      });
      await inspector.focus();
      await page.keyboard.press("Enter");
      assert.equal(
        await page.getByTestId("inspected-entry").textContent(),
        "browser-image",
      );
      assert.equal(await page.getByTestId("inspect-count").textContent(), "2");
      const link = message.getByRole("link", { name: "linked evidence" });
      await link.click();
      assert.equal(
        await page.getByTestId("opened-link").textContent(),
        "https://example.com/evidence",
      );
      assert.equal(await page.getByTestId("inspect-count").textContent(), "2");
      await link.focus();
      await page.keyboard.press("Enter");
      assert.equal(await page.getByTestId("inspect-count").textContent(), "2");
      await mention.click();
      assert.equal(
        await page.getByTestId("navigated-thread").textContent(),
        "thread-worker",
      );
      assert.equal(
        await page.getByTestId("navigated-agent-path").textContent(),
        "/self/owner_dev_2",
      );
      await expand.focus();
      await expand.click();
      assert.equal(await message.getAttribute("data-expanded"), "true");
      assert.equal(
        await page.evaluate(() => document.activeElement?.textContent),
        "Show less",
      );
      assert.equal(
        await message.locator(".inter-agent-image-placeholder").textContent(),
        "Image unavailable",
      );
      await page.setViewportSize({ width: 400, height: 900 });
      assert.ok(
        (await message.evaluate(
          (element) => element.getBoundingClientRect().right,
        )) <= 400,
      );
    } finally {
      await Promise.allSettled([
        ...(browser ? [browser.close()] : []),
        ...(server ? [server.close()] : []),
      ]);
    }
  },
);
