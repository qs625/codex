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
  "initialization tool disclosures preserve nested state",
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
      const realShapeRoot = page.locator("#real-shape-conversation-root");
      const realShapeScroll = realShapeRoot.locator(".conversation-scroll");
      const realShapeScrollHandle = await realShapeScroll.elementHandle();
      assert.ok(realShapeScrollHandle);
      await page.waitForFunction((element) => {
        const maxScrollTop = element.scrollHeight - element.clientHeight;
        return maxScrollTop > 0 && maxScrollTop - element.scrollTop < 1;
      }, realShapeScrollHandle);
      await realShapeScroll.evaluate((element) => {
        element.scrollTop = 0;
      });
      await page.waitForTimeout(800);
      const realShapeToolsCell = realShapeRoot.locator(
        '[data-conversation-entry-ids="real-shape-tools:section:0"]',
      );
      await realShapeToolsCell.waitFor();
      assert.ok(
        (await realShapeScroll.evaluate((element) => element.scrollTop)) < 1,
      );
      assert.equal(await realShapeToolsCell.isVisible(), true);
      await realShapeToolsCell.locator(".tool-card-summary").click();
      await realShapeToolsCell
        .locator(".initialization-tool-summary")
        .first()
        .waitFor();
      assert.equal(
        await realShapeToolsCell
          .locator(".initialization-tool-summary")
          .count(),
        57,
      );
      const realShapeFirstTool = realShapeToolsCell
        .locator(".initialization-tool-summary")
        .first();
      assert.equal(
        await realShapeFirstTool.getAttribute("aria-expanded"),
        "false",
      );
      await realShapeFirstTool.click();
      assert.equal(
        await realShapeFirstTool.getAttribute("aria-expanded"),
        "true",
      );
      assert.ok(
        (await realShapeToolsCell.locator(".json-token.json-key").count()) > 0,
      );

      const initializationRoot = page.locator(
        "#initialization-tools-test-root",
      );
      await initializationRoot.waitFor();
      const auditDisclosure = initializationRoot.locator(".tool-card-summary");
      const initializationCard = initializationRoot.locator(".tool-card");
      assert.equal(await initializationCard.getAttribute("open"), null);
      await auditDisclosure.click();
      await initializationRoot.locator(".initialization-tools").waitFor();
      assert.equal(await initializationCard.getAttribute("open"), "");

      const toolDisclosure = initializationRoot.locator(
        ".initialization-tool-summary",
      );
      assert.equal(await toolDisclosure.getAttribute("aria-expanded"), "false");
      await toolDisclosure.click();
      assert.equal(await toolDisclosure.getAttribute("aria-expanded"), "true");

      const nestedDisclosure = initializationRoot
        .locator(".json-disclosure")
        .nth(2);
      assert.equal(
        await nestedDisclosure.getAttribute("aria-expanded"),
        "true",
      );
      await nestedDisclosure.click();
      assert.equal(
        await nestedDisclosure.getAttribute("aria-expanded"),
        "false",
      );
      await nestedDisclosure.click();
      assert.equal(
        await nestedDisclosure.getAttribute("aria-expanded"),
        "true",
      );
      assert.equal(
        await initializationRoot
          .locator(".json-token.json-key")
          .filter({ hasText: '"city"' })
          .count(),
        1,
      );

      await toolDisclosure.click();
      assert.equal(await toolDisclosure.getAttribute("aria-expanded"), "false");
      await toolDisclosure.click();
      assert.equal(await toolDisclosure.getAttribute("aria-expanded"), "true");
      assert.equal(
        await initializationRoot
          .locator(".json-token.json-key")
          .filter({ hasText: '"city"' })
          .count(),
        1,
      );


    } finally {
      await Promise.allSettled([
        ...(browser ? [browser.close()] : []),
        ...(server ? [server.close()] : []),
      ]);
    }
  },
);
