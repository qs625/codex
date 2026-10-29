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
  "Revision 5 keeps one sidebar entry, immutable ordinals, and atomic dual actions",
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
      const create = page.getByRole("button", {
        name: "New project or chat",
      });
      assert.equal(await trigger.count(), 1);
      assert.equal(
        await trigger.evaluate(
          (element) => element.closest(".sidebar-actions")?.className,
        ),
        "sidebar-actions",
      );
      assert.equal(
        await trigger.evaluate(
          (element) =>
            Boolean(
              element.compareDocumentPosition(
                document.querySelector(
                  '[aria-label="New project or chat"]',
                )!,
              ) & Node.DOCUMENT_POSITION_FOLLOWING,
            ),
        ),
        true,
      );
      for (const button of [trigger, create]) {
        const box = await button.boundingBox();
        assert.ok(box);
        assert.equal(box.width, 24);
        assert.equal(box.height, 24);
      }

      await trigger.focus();
      await page.keyboard.press("Tab");
      assert.equal(
        await page.evaluate(
          () => (document.activeElement as HTMLElement)?.getAttribute("aria-label"),
        ),
        "New project or chat",
      );
      await trigger.click();
      await page.getByText("Selecting element").waitFor();
      assert.equal(await page.getByRole("dialog").count(), 0);
      assert.equal(await page.locator(".modal, .backdrop").count(), 0);
      assert.equal(await trigger.getAttribute("aria-pressed"), "true");

      await page.getByTestId("business-target-1").hover();
      await page.locator(".app-annotation-highlight.preview").waitFor();
      assert.equal(await page.locator(".app-annotation-ordinal").count(), 0);
      await page.getByTestId("business-target-1").click();
      await page
        .getByText("Comment for selection #1", { exact: true })
        .waitFor();
      assert.equal(
        await page.evaluate(() => window.appAnnotationHarness.pointerDownCount()),
        0,
      );
      await page.getByPlaceholder("Describe what should change…").fill("One");

      for (const [target, ordinal, comment] of [
        [2, 2, "Two"],
        [3, 3, "Three"],
      ] as const) {
        await page.getByRole("button", { name: "Select another element" }).click();
        await page.getByTestId(`business-target-${target}`).click();
        await page
          .getByText(`Comment for selection #${ordinal}`, { exact: true })
          .waitFor();
        await page
          .getByPlaceholder("Describe what should change…")
          .fill(comment);
      }
      assert.deepEqual(
        await page
          .locator(".app-annotation-ordinal")
          .allTextContents(),
        ["1", "2", "3"],
      );

      await page.getByRole("button", { name: "Select another element" }).click();
      await page.getByTestId("business-target-1").click();
      assert.equal(await page.locator(".app-annotation-ordinal").count(), 3);
      assert.equal(
        await page.getByPlaceholder("Describe what should change…").inputValue(),
        "One",
      );

      await page.getByRole("button", { name: "Remove selection 2" }).click();
      await page.getByRole("button", { name: "Select another element" }).click();
      await page.getByTestId("business-target-4").click();
      await page.getByPlaceholder("Describe what should change…").fill("Four");
      assert.deepEqual(
        await page
          .locator(".app-annotation-ordinal")
          .allTextContents(),
        ["1", "3", "4"],
      );

      const composerBeforeAdd = await page.evaluate(
        () => window.appAnnotationHarness.composerSnapshot(),
      );
      await page.getByRole("button", { name: "Add to prompt" }).click();
      assert.equal(
        await page.evaluate(() => window.appAnnotationHarness.addCount()),
        1,
      );
      assert.equal(
        await page.evaluate(() => window.appAnnotationHarness.sendCount()),
        0,
      );
      const added = await page.evaluate(
        () => window.appAnnotationHarness.lastAdded(),
      );
      assert.deepEqual(
        added?.selections.map(({ ordinal, comment }) => ({ ordinal, comment })),
        [
          { ordinal: 1, comment: "One" },
          { ordinal: 3, comment: "Three" },
          { ordinal: 4, comment: "Four" },
        ],
      );
      const composerAfterAdd = JSON.parse(
        await page.evaluate(() => window.appAnnotationHarness.composerSnapshot()),
      );
      const composerBefore = JSON.parse(composerBeforeAdd);
      assert.equal(composerAfterAdd.text, composerBefore.text);
      assert.deepEqual(composerAfterAdd.images, composerBefore.images);
      assert.deepEqual(composerAfterAdd.skills, composerBefore.skills);
      await page.getByTestId("composer-annotation-card").waitFor();

      await page.evaluate(() => window.appAnnotationHarness.reopenLatest());
      await page.getByRole("button", { name: "Remove selection 4" }).click();
      await page.getByRole("button", { name: "Select another element" }).click();
      await page.getByTestId("business-target-4").click();
      await page.getByPlaceholder("Describe what should change…").fill("Five");
      assert.deepEqual(
        await page
          .locator(".app-annotation-ordinal")
          .allTextContents(),
        ["1", "3", "5"],
      );

      await page.getByRole("button", { name: "Select another element" }).click();
      await page.getByText("Selecting element").waitFor();
      const pointerDownBeforeSend = await page.evaluate(
        () => window.appAnnotationHarness.pointerDownCount(),
      );
      await page.evaluate(() => window.appAnnotationHarness.deferNextSend());
      const composerBeforeSend = await page.evaluate(
        () => window.appAnnotationHarness.composerSnapshot(),
      );
      await page.getByRole("button", { name: "Send now" }).click();
      await page.getByRole("button", { name: "Sending…" }).waitFor();
      assert.equal(await trigger.isDisabled(), true);
      assert.equal(
        await page.getByRole("button", { name: "Cancel annotation" }).isDisabled(),
        true,
      );
      assert.equal(
        await page.getByRole("button", { name: "Remove selection 5" }).isDisabled(),
        true,
      );
      assert.equal(
        await page.getByPlaceholder("Describe what should change…").isDisabled(),
        true,
      );
      assert.equal(
        await page
          .getByRole("button", { name: "Select another element" })
          .isDisabled(),
        true,
      );
      await page.keyboard.press("Delete");
      await page.keyboard.press("Escape");
      await page.getByTestId("business-target-2").click();
      assert.equal(
        await page.evaluate(() => window.appAnnotationHarness.pointerDownCount()),
        pointerDownBeforeSend + 1,
      );
      assert.equal(await trigger.getAttribute("aria-pressed"), "true");
      assert.deepEqual(
        await page.locator(".app-annotation-ordinal").allTextContents(),
        ["1", "3", "5"],
      );
      await page.evaluate(() => window.appAnnotationHarness.rejectDeferredSend());
      await page.getByRole("alert").waitFor();
      assert.match(
        await page.getByRole("alert").textContent(),
        /Synthetic deferred/,
      );
      assert.deepEqual(
        await page
          .locator(".app-annotation-ordinal")
          .allTextContents(),
        ["1", "3", "5"],
      );
      const rejectedDraft = await page.evaluate(
        () => window.appAnnotationHarness.lastSent(),
      );
      assert.deepEqual(
        rejectedDraft?.selections.map(({ ordinal, comment }) => ({
          ordinal,
          comment,
        })),
        [
          { ordinal: 1, comment: "One" },
          { ordinal: 3, comment: "Three" },
          { ordinal: 5, comment: "Five" },
        ],
      );
      assert.equal(
        await page.getByPlaceholder("Describe what should change…").inputValue(),
        "Five",
      );
      await page.waitForFunction(
        () => document.activeElement?.textContent === "Send now",
      );
      assert.equal(
        await page.evaluate(() => window.appAnnotationHarness.composerSnapshot()),
        composerBeforeSend,
      );

      await page.getByTestId("business-target-2").click();
      await page
        .getByText("Comment for selection #6", { exact: true })
        .waitFor();
      assert.deepEqual(
        await page.locator(".app-annotation-ordinal").allTextContents(),
        ["1", "3", "5", "6"],
      );
      await page.getByRole("button", { name: "Remove selection 6" }).click();
      await page.getByRole("button", { name: "Send now" }).click();
      assert.equal(await trigger.getAttribute("aria-pressed"), "false");
      const sent = await page.evaluate(
        () => window.appAnnotationHarness.lastSent(),
      );
      assert.deepEqual(
        sent?.selections.map(({ ordinal }) => ordinal),
        [1, 3, 5],
      );
      assert.equal(
        await page.evaluate(() => window.appAnnotationHarness.composerSnapshot()),
        composerBeforeSend,
      );

      await page.evaluate(() => window.appAnnotationHarness.setCollapsed(true));
      await page.setViewportSize({ width: 400, height: 900 });
      const cdp = await page.context().newCDPSession(page);
      await cdp.send("Emulation.setDeviceMetricsOverride", {
        width: 200,
        height: 450,
        screenWidth: 400,
        screenHeight: 900,
        deviceScaleFactor: 2,
        mobile: false,
      });
      const actionsBox = await page.getByTestId("sidebar-actions").boundingBox();
      assert.ok(actionsBox);
      assert.ok(actionsBox.x >= 0);
      assert.ok(actionsBox.x + actionsBox.width <= 200);
      assert.equal(
        await page.evaluate(
          () => document.documentElement.scrollWidth <= innerWidth,
        ),
        true,
      );

      await trigger.click();
      await page.keyboard.press("Escape");
      await page.waitForFunction(
        () =>
          (document.activeElement as HTMLElement)?.getAttribute("aria-label") ===
          "Annotate Morpheus UI",
      );
    } finally {
      await browser?.close();
      await server?.close();
    }
  },
);
