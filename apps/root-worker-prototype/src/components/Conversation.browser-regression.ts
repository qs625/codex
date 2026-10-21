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
  "inter-agent cards collapse content height and preserve image zoom disclosure state",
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

      const card = page
        .locator(
          '[data-conversation-entry-ids="browser-image"] .inter-agent-card',
        )
        .first();
      const content = card.locator(".inter-agent-content");
      await card.waitFor();
      const cardHandle = await card.elementHandle();
      assert.ok(cardHandle);
      assert.equal(await card.getAttribute("data-open"), "false");
      assert.equal(
        await page.locator('[data-testid="toggle-count"]').textContent(),
        "0",
      );

      const collapsedHeight = await content.evaluate(
        (element) => element.getBoundingClientRect().height,
      );
      const collapsedScrollHeight = await content.evaluate(
        (element) => element.scrollHeight,
      );
      assert.ok(collapsedHeight <= 112);
      assert.ok(collapsedScrollHeight > collapsedHeight * 2);

      const summary = card.locator(".inter-agent-disclosure");
      await summary.focus();
      await page.keyboard.press("Tab");
      assert.equal(
        await page.evaluate(
          () =>
            document.activeElement ===
            document.querySelector(
              '[data-conversation-entry-ids="browser-group-one browser-group-two"] .inter-agent-disclosure',
            ),
        ),
        true,
      );

      await content.locator(".inter-agent-content-text").first().click();
      await page.waitForFunction(
        (element) => element.getAttribute("data-open") === "true",
        cardHandle,
      );
      await summary.click();
      await page.waitForFunction(
        (element) => element.getAttribute("data-open") === "false",
        cardHandle,
      );

      await summary.locator("strong").click();
      await page.waitForFunction(
        (element) => element.getAttribute("data-open") === "true",
        cardHandle,
      );
      const expandedHeight = await content.evaluate(
        (element) => element.getBoundingClientRect().height,
      );
      assert.ok(expandedHeight > collapsedHeight * 2);
      assert.ok(
        Math.abs(
          expandedHeight -
            (await content.evaluate((element) => element.scrollHeight)),
        ) < 2,
      );

      await summary.focus();
      await page.keyboard.press("Tab");
      assert.equal(
        await page.evaluate(
          () => document.activeElement?.getAttribute("alt") ?? "",
        ),
        "Follow-up image",
      );
      await page.keyboard.press("Enter");
      await page.locator(".image-lightbox").waitFor({ state: "visible" });
      assert.equal(await card.getAttribute("data-open"), "true");
      assert.equal(
        await page.locator('[data-testid="toggle-count"]').textContent(),
        "3",
      );
      await page.getByRole("button", { name: "Close image preview" }).click();
      await page.locator(".image-lightbox").waitFor({ state: "hidden" });
      await summary.focus();
      await summary.press("Enter");
      await page.waitForFunction(
        (element) => element.getAttribute("data-open") === "false",
        cardHandle,
      );
      assert.equal(
        await page.locator('[data-testid="toggle-count"]').textContent(),
        "4",
      );

      const groupCard = page
        .locator(
          '[data-conversation-entry-ids="browser-group-one browser-group-two"] .inter-agent-card',
        )
        .first();
      const groupList = groupCard.locator(".inter-agent-list");
      await groupCard.waitFor();
      const groupCardHandle = await groupCard.elementHandle();
      assert.ok(groupCardHandle);
      assert.equal(await groupCard.getAttribute("data-open"), "false");
      const collapsedGroupHeight = await groupList.evaluate(
        (element) => element.getBoundingClientRect().height,
      );
      assert.ok(collapsedGroupHeight > 0);
      assert.ok(collapsedGroupHeight <= 112);
      assert.ok(
        (await groupList.evaluate((element) => element.scrollHeight)) >
          collapsedGroupHeight,
      );
      assert.deepEqual(
        await groupCard
          .locator(".inter-agent-list-item")
          .evaluateAll((elements) =>
            elements.map((element) => element.getAttribute("tabindex")),
          ),
        ["-1", "-1"],
      );
      await groupCard.locator(".inter-agent-list-item").first().click();
      await page.waitForFunction(
        (element) => element.getAttribute("data-open") === "true",
        groupCardHandle,
      );
      assert.equal(await groupCard.locator(".inter-agent-audit").count(), 0);
      assert.ok(
        (await groupList.evaluate(
          (element) => element.getBoundingClientRect().height,
        )) >
          collapsedGroupHeight * 2,
      );
      assert.deepEqual(
        await groupCard
          .locator(".inter-agent-list-item")
          .evaluateAll((elements) =>
            elements.map((element) => element.getAttribute("tabindex")),
          ),
        ["0", "0"],
      );
      await groupCard.locator(".inter-agent-list-item").first().click();
      const groupAudit = groupCard.locator(".inter-agent-audit");
      await groupAudit.waitFor({ state: "visible" });
      await groupAudit.locator("pre").click();
      assert.equal(await groupCard.getAttribute("data-open"), "true");
      await groupCard.locator(".inter-agent-content-text").first().click();
      assert.equal(await groupCard.getAttribute("data-open"), "true");

      await summary.click();
      await page.waitForFunction(
        (element) => element.getAttribute("data-open") === "true",
        cardHandle,
      );
      await page.getByRole("button", { name: "Follow-up image" }).click();
      await page.locator(".image-lightbox").waitFor({ state: "visible" });
      await page.getByRole("button", { name: "Close image preview" }).click();
      await summary.click();
      await page.waitForFunction(
        (element) => element.getAttribute("data-open") === "false",
        cardHandle,
      );

      assert.equal(await card.getAttribute("data-open"), "false");
      assert.equal(
        await page.locator('[data-testid="toggle-count"]').textContent(),
        "6",
      );
    } finally {
      await Promise.allSettled([
        ...(browser ? [browser.close()] : []),
        ...(server ? [server.close()] : []),
      ]);
    }
  },
);
