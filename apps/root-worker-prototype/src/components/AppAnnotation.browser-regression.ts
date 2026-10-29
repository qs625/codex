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
      const triggerTokens = await trigger.evaluate((element) => {
          const style = getComputedStyle(element);
          return {
            minHeight: style.minHeight,
            paddingLeft: style.paddingLeft,
            paddingRight: style.paddingRight,
            borderRadius: style.borderRadius,
            borderColor: style.borderColor,
            borderStyle: style.borderStyle,
            borderWidth: style.borderWidth,
            backgroundColor: style.backgroundColor,
            color: style.color,
            fontSize: style.fontSize,
            fontWeight: style.fontWeight,
          };
        });
      const browserToggleTokens = await page
        .getByTestId("browser-annotation-toggle-reference")
        .evaluate((element) => {
          const style = getComputedStyle(element);
          return {
            minHeight: style.minHeight,
            paddingLeft: style.paddingLeft,
            paddingRight: style.paddingRight,
            borderRadius: style.borderRadius,
            borderColor: style.borderColor,
            borderStyle: style.borderStyle,
            borderWidth: style.borderWidth,
            backgroundColor: style.backgroundColor,
            color: style.color,
            fontSize: style.fontSize,
            fontWeight: style.fontWeight,
          };
        });
      assert.deepEqual(
        triggerTokens,
        browserToggleTokens,
      );
      const header = page.getByTestId("app-header");
      const conversation = page.getByTestId("conversation");
      const stableRects = {
        before: {
          header: await header.boundingBox(),
          conversation: await conversation.boundingBox(),
        },
        frames: [] as Array<{
          header: Awaited<ReturnType<typeof header.boundingBox>>;
          conversation: Awaited<ReturnType<typeof conversation.boundingBox>>;
        }>,
        mutations: 0,
      };
      await page.evaluate(`
        window.__appAnnotationMutationCount = 0;
        window.__appAnnotationMutationObserver = new MutationObserver(
          records => { window.__appAnnotationMutationCount += records.length; }
        );
        window.__appAnnotationMutationObserver.observe(
          document.body,
          { childList: true, subtree: true }
        );
      `);
      await trigger.click();
      for (let index = 0; index < 30; index += 1) {
        await page.evaluate("new Promise(resolve => requestAnimationFrame(resolve))");
        stableRects.frames.push({
          header: await header.boundingBox(),
          conversation: await conversation.boundingBox(),
        });
      }
      stableRects.mutations = await page.evaluate(`
        window.__appAnnotationMutationObserver.disconnect();
        window.__appAnnotationMutationCount;
      `);
      assert.ok(
        stableRects.frames.every(
          (frame) =>
            JSON.stringify(frame.header) ===
              JSON.stringify(stableRects.before.header) &&
            JSON.stringify(frame.conversation) ===
              JSON.stringify(stableRects.before.conversation),
        ),
        "annotation overlays must not reflow app chrome or conversation",
      );
      assert.ok(
        stableRects.mutations < 10,
        `annotation overlay mutation count should settle, got ${stableRects.mutations}`,
      );
      await page
        .getByTestId("browser-annotation-toggle-reference")
        .evaluate((element) => element.classList.add("active"));
      assert.deepEqual(
        await trigger.evaluate((element) => {
          const style = getComputedStyle(element);
          return {
            minHeight: style.minHeight,
            paddingLeft: style.paddingLeft,
            paddingRight: style.paddingRight,
            borderRadius: style.borderRadius,
            borderColor: style.borderColor,
            borderStyle: style.borderStyle,
            borderWidth: style.borderWidth,
            backgroundColor: style.backgroundColor,
            color: style.color,
            fontSize: style.fontSize,
            fontWeight: style.fontWeight,
          };
        }),
        await page
          .getByTestId("browser-annotation-toggle-reference")
          .evaluate((element) => {
            const style = getComputedStyle(element);
            return {
              minHeight: style.minHeight,
              paddingLeft: style.paddingLeft,
              paddingRight: style.paddingRight,
              borderRadius: style.borderRadius,
              borderColor: style.borderColor,
              borderStyle: style.borderStyle,
              borderWidth: style.borderWidth,
              backgroundColor: style.backgroundColor,
              color: style.color,
              fontSize: style.fontSize,
              fontWeight: style.fontWeight,
            };
          }),
      );
      await trigger.click();
      assert.equal(await page.getByText("Selecting element").count(), 0);

      await trigger.click();
      await page.getByTestId("business-target").hover();
      const highlight = page.locator(".app-annotation-highlight");
      await highlight.waitFor();
      assert.equal(
        await highlight.evaluate((element) => getComputedStyle(element).pointerEvents),
        "none",
      );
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
      await page.getByTestId("composer-annotation-card").waitFor();
      assert.equal(
        await page.getByTestId("composer-annotation-card").textContent(),
        "Increase spacing.",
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
      await page.evaluate(() => {
        window.appAnnotationHarness.restoreTarget();
      });
      const zoomedViewport = await page.evaluate(() => ({
        width: innerWidth,
        height: innerHeight,
      }));
      assert.deepEqual(zoomedViewport, { width: 200, height: 450 });
      await trigger.click();
      const modeBarRect = await page.locator(".app-annotation-mode-bar").boundingBox();
      assert.ok(modeBarRect);
      assert.ok(modeBarRect.x >= 0);
      assert.ok(modeBarRect.y >= 0);
      assert.ok(modeBarRect.x + modeBarRect.width <= zoomedViewport.width);
      assert.ok(modeBarRect.y + modeBarRect.height <= zoomedViewport.height);
      await page.getByTestId("business-target").hover();
      await page.getByTestId("business-target").click();
      const editor = page.locator(".app-annotation-comment-editor");
      const editorRect = await editor.boundingBox();
      assert.ok(editorRect);
      assert.ok(editorRect.x >= 0);
      assert.ok(editorRect.y >= 0);
      assert.ok(editorRect.x + editorRect.width <= zoomedViewport.width);
      assert.ok(editorRect.y + editorRect.height <= zoomedViewport.height);
      await page.keyboard.press("Escape");
      assert.equal(await page.getByText("Add comment").count(), 0);
    } finally {
      await browser?.close();
      await server?.close();
    }
  },
);
