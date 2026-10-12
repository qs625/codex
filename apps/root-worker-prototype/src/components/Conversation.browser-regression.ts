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
  "clicking a follow-up image opens the lightbox without toggling audit details",
  { timeout: 30_000 },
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
      const card = page.locator("details.inter-agent-card");
      await card.waitFor();
      assert.equal(await card.evaluate((element) => element.open), false);
      assert.equal(
        await page.locator('[data-testid="toggle-count"]').textContent(),
        "0",
      );

      await page.getByRole("button", { name: "Follow-up image" }).click();
      await page.locator(".image-lightbox").waitFor({ state: "visible" });

      assert.equal(await card.evaluate((element) => element.open), false);
      assert.equal(
        await page.locator('[data-testid="toggle-count"]').textContent(),
        "0",
      );
    } finally {
      await Promise.allSettled([
        ...(browser ? [browser.close()] : []),
        ...(server ? [server.close()] : []),
      ]);
    }
  },
);
