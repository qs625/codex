import test from "node:test";
import assert from "node:assert/strict";
import { existsSync } from "node:fs";
import { resolve } from "node:path";
import { fileURLToPath } from "node:url";

import { chromium, type Browser } from "playwright";
import { createServer, type ViteDevServer } from "vite";

const appRoot = fileURLToPath(new URL("../..", import.meta.url));

function browserExecutable() {
  const configured = process.env.CHROME_EXECUTABLE_PATH?.trim();
  if (configured) {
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
  assert.ok(executable, "Chrome/Chromium executable not found.");
  return executable;
}

test(
  "Context Inspector retains section state and resets it for a new item",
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
        `http://127.0.0.1:${address.port}/src/testFixtures/contextInspectorHarness.html`,
      );

      const skill = page.getByRole("button", { name: /imagegen/ });
      assert.equal(await skill.getAttribute("aria-expanded"), "false");
      await skill.focus();
      await page.keyboard.press("Enter");
      assert.equal(await skill.getAttribute("aria-expanded"), "true");
      const controlledId = await skill.getAttribute("aria-controls");
      assert.ok(controlledId);
      assert.equal(await page.locator(`#${controlledId}`).isVisible(), true);
      assert.equal(
        await page.getByRole("button", { name: "Collapse all" }).count(),
        1,
      );

      await page.getByRole("button", { name: "Exact" }).click();
      assert.equal(
        await page.getByRole("button", { name: "Exact" }).getAttribute(
          "aria-pressed",
        ),
        "true",
      );
      await page.getByRole("button", { name: "Overview" }).click();
      await page.getByRole("button", { name: /Tools/ }).click();
      await page.getByRole("button", { name: "Overview" }).click();
      await page.getByRole("button", { name: /Skills/ }).click();
      assert.equal(
        await page.getByRole("button", { name: "Exact" }).getAttribute(
          "aria-pressed",
        ),
        "true",
      );
      await page.getByRole("button", { name: "Structured" }).click();
      assert.equal(await skill.getAttribute("aria-expanded"), "true");
      await page.getByRole("button", { name: "Exact" }).click();

      await page.evaluate(() =>
        window.contextInspectorHarness.setItemId("context-2"),
      );
      await page
        .getByTestId("current-item-id")
        .filter({ hasText: "context-2" })
        .waitFor();
      assert.equal(
        await page.getByRole("button", { name: "Structured" }).getAttribute(
          "aria-pressed",
        ),
        "true",
      );
      assert.equal(await skill.getAttribute("aria-expanded"), "false");
      assert.equal(
        await page.getByRole("button", { name: "Collapse all" }).count(),
        0,
      );
    } finally {
      await browser?.close();
      await server?.close();
    }
  },
);
