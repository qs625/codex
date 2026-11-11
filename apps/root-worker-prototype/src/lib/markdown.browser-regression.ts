import test from "node:test";
import assert from "node:assert/strict";
import { existsSync } from "node:fs";
import { resolve } from "node:path";
import { fileURLToPath } from "node:url";

import { chromium, type Browser, type Page } from "playwright";
import { createServer, type ViteDevServer } from "vite";

const appRoot = fileURLToPath(new URL("../..", import.meta.url));
const remotePng = Buffer.from(
  "iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAADUlEQVR42mP4z8DwHwAFAAH/iZk9HQAAAABJRU5ErkJggg==",
  "base64",
);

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

async function waitForLocalImages(page: Page, expectedReads: number) {
  await page.waitForFunction(
    () => {
      const snapshot = window.markdownImageHarness.snapshot();
      return snapshot.loadingCount === 0 && snapshot.imageCount === 3;
    },
  );
  await page.waitForFunction(
    (minimumReads) =>
      window.markdownImageHarness.snapshot().readCount >= minimumReads,
    expectedReads,
  );
}

test(
  "Markdown local images survive unrelated parent rerenders and reload only for identity changes",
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
      await page.route("https://example.invalid/remote.png", (route) =>
        route.fulfill({ body: remotePng, contentType: "image/png" }),
      );
      await page.goto(
        `http://127.0.0.1:${address.port}/src/testFixtures/markdownImageHarness.html`,
      );
      await waitForLocalImages(page, 2);
      const initial = await page.evaluate(() =>
        window.markdownImageHarness.snapshot(),
      );
      const imageHandles = await page.locator(".markdown-image").elementHandles();
      assert.equal(initial.linkedImageAnchorCount, 0);

      const firstImage = page.locator(".markdown-image").nth(0);
      await firstImage.click();
      await page.locator(".image-lightbox").waitFor({ state: "visible" });
      assert.equal(
        await page.getByRole("dialog", { name: "First" }).count(),
        1,
      );
      await page.getByRole("button", { name: "Zoom in" }).click();
      assert.equal(
        await page.locator(".image-lightbox-scale").textContent(),
        "125%",
      );
      await page.keyboard.press("Escape");
      await page.locator(".image-lightbox").waitFor({ state: "hidden" });

      await firstImage.focus();
      await page.keyboard.press("Enter");
      await page.locator(".image-lightbox").waitFor({ state: "visible" });
      await page.getByRole("button", { name: "Close image preview" }).click();
      await page.locator(".image-lightbox").waitFor({ state: "hidden" });

      const linkedImage = page.locator(".markdown-image").nth(2);
      await linkedImage.focus();
      await page.keyboard.press("Space");
      await page.locator(".image-lightbox").waitFor({ state: "visible" });
      await page.locator(".image-lightbox").evaluate((backdrop) => {
        (backdrop as HTMLElement).click();
      });
      await page.locator(".image-lightbox").waitFor({ state: "hidden" });

      const afterLightbox = await page.evaluate(() =>
        window.markdownImageHarness.snapshot(),
      );
      assert.equal(afterLightbox.readCount, initial.readCount);
      assert.equal(afterLightbox.createCount, initial.createCount);
      assert.equal(afterLightbox.revokeCount, initial.revokeCount);
      assert.deepEqual(afterLightbox.sources, initial.sources);

      await page.evaluate(() => window.markdownImageHarness.rerenderParent());
      await waitForLocalImages(page, 2);
      const rerendered = await page.evaluate(() =>
        window.markdownImageHarness.snapshot(),
      );
      assert.equal(rerendered.readCount, initial.readCount);
      assert.equal(rerendered.createCount, initial.createCount);
      assert.equal(rerendered.revokeCount, initial.revokeCount);
      assert.deepEqual(rerendered.sources, initial.sources);
      assert.deepEqual(
        await Promise.all(
          imageHandles.map((image, index) =>
            image.evaluate(
              (element, expectedIndex) =>
                element ===
                document.querySelectorAll(".markdown-image")[expectedIndex],
              index,
            ),
          ),
        ),
        [true, true, true],
      );
      assert.equal(
        initial.sources.filter((source) => source.startsWith("https://"))
          .length,
        1,
      );

      await page.evaluate(() =>
        window.markdownImageHarness.setTarget("images/changed.png"),
      );
      await waitForLocalImages(page, 3);
      const targetChanged = await page.evaluate(() =>
        window.markdownImageHarness.snapshot(),
      );
      assert.equal(targetChanged.revokeCount, initial.revokeCount + 1);
      assert.notEqual(targetChanged.sources[0], initial.sources[0]);

      await page.evaluate(() =>
        window.markdownImageHarness.setBasePath("/tmp/project-b"),
      );
      await waitForLocalImages(page, 5);
      const basePathChanged = await page.evaluate(() =>
        window.markdownImageHarness.snapshot(),
      );
      assert.equal(basePathChanged.revokeCount, targetChanged.revokeCount + 2);
      assert.deepEqual(basePathChanged.readPayloads.slice(-2), [
        { cwd: "/tmp/project-b", target: "images/changed.png" },
        { cwd: "/tmp/project-b", target: "images/two.png" },
      ]);

      await page.evaluate(() =>
        window.markdownImageHarness.setTarget("images/missing.png"),
      );
      await page
        .locator('.markdown-image-failure[aria-label="First"]')
        .waitFor();
      await page
        .locator(
          '.markdown-image-failure[aria-label="First"] .markdown-image-error',
        )
        .getByText("The image file was not found.", { exact: true })
        .waitFor();
      const missing = await page.evaluate(() =>
        window.markdownImageHarness.snapshot(),
      );
      const failure = page.locator('.markdown-image-failure[aria-label="First"]');
      const failureNode = await failure.elementHandle();
      for (const locale of ["zh-CN", "en"] as const) {
        await page.evaluate((locale) => window.markdownImageHarness.setLocale(locale), locale);
        await failure.getByText(locale === "en"
          ? "The image file was not found." : "找不到图片文件。", { exact: true }).waitFor();
        assert.equal(await failureNode!.evaluate((node) => node.isConnected), true);
        assert.equal(await failure.locator(".markdown-image-error").getAttribute("title"), "Image missing.");
        assert.equal(await failure.locator(".markdown-image-error").getAttribute("data-error-code"), "notFound");
        const switched = await page.evaluate(() => window.markdownImageHarness.snapshot());
        assert.equal(switched.readCount, missing.readCount);
        assert.equal(switched.createCount, missing.createCount);
        assert.equal(switched.revokeCount, missing.revokeCount);
      }
      await page.evaluate(() => window.markdownImageHarness.rerenderParent());
      await page.waitForTimeout(50);
      const missingRerendered = await page.evaluate(() =>
        window.markdownImageHarness.snapshot(),
      );
      assert.equal(missingRerendered.readCount, missing.readCount);
      assert.equal(missingRerendered.revokeCount, missing.revokeCount);

      await page.evaluate(() =>
        window.markdownImageHarness.setTarget(
          "data:image/png;base64,cG5n",
        ),
      );
      await page
        .locator(
          '.markdown-image-failure[aria-label="First"] .markdown-image-error',
        )
        .getByText("This image URL type is not supported.", { exact: true })
        .waitFor();
      const unsupported = await page.evaluate(() =>
        window.markdownImageHarness.snapshot(),
      );
      assert.equal(unsupported.readCount, missing.readCount);

      await page.evaluate(() =>
        window.markdownImageHarness.setTarget("images/bad.png"),
      );
      await page.waitForFunction(
        ({ expectedReads, expectedRevokes }) => {
          const snapshot = window.markdownImageHarness.snapshot();
          const failure = document.querySelector(
            '.markdown-image-failure[aria-label="First"] .markdown-image-error',
          );
          return (
            snapshot.readCount === expectedReads &&
            snapshot.revokeCount === expectedRevokes &&
            failure?.textContent === "The image could not be displayed."
          );
        },
        {
          expectedReads: unsupported.readCount + 1,
          expectedRevokes: unsupported.revokeCount + 1,
        },
      );
      const decodeFailed = await page.evaluate(() =>
        window.markdownImageHarness.snapshot(),
      );
      assert.equal(decodeFailed.readCount, unsupported.readCount + 1);
      assert.equal(decodeFailed.revokeCount, unsupported.revokeCount + 1);

      await page.evaluate(() =>
        window.markdownImageHarness.setTarget("images/final.png"),
      );
      await waitForLocalImages(page, decodeFailed.readCount + 1);
      const beforeUnmount = await page.evaluate(() =>
        window.markdownImageHarness.snapshot(),
      );
      await page.evaluate(() => window.markdownImageHarness.setMounted(false));
      await page
        .locator('[data-testid="markdown-unmounted"]')
        .waitFor({ state: "attached" });
      const unmounted = await page.evaluate(() =>
        window.markdownImageHarness.snapshot(),
      );
      assert.equal(unmounted.revokeCount, beforeUnmount.revokeCount + 2);
    } finally {
      await Promise.allSettled([
        ...(browser ? [browser.close()] : []),
        ...(server ? [server.close()] : []),
      ]);
    }
  },
);
