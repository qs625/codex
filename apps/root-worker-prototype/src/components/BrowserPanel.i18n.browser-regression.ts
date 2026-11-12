import test from "node:test";
import assert from "node:assert/strict";
import { chromium } from "playwright";
import { createServer } from "vite";
import { fileURLToPath } from "node:url";

test("Browser chrome accessible names and cached errors follow locale without changing raw titles or repeating commands",
  { timeout: 60_000 }, async () => {
    const server = await createServer({
      root: fileURLToPath(new URL("../..", import.meta.url)), logLevel: "silent",
      server: { host: "127.0.0.1", port: 0 },
    });
    let browser: Awaited<ReturnType<typeof chromium.launch>> | undefined;
    try {
      await server.listen();
      const address = server.httpServer?.address();
      assert.ok(address && typeof address !== "string");
      browser = await chromium.launch({
        executablePath: process.env.CHROME_EXECUTABLE_PATH
          || "/Applications/Google Chrome.app/Contents/MacOS/Google Chrome",
        headless: true,
      });
      const page = await browser.newPage();
      await page.goto(`http://127.0.0.1:${address.port}/src/testFixtures/browserI18nHarness.html`);
      await page.getByRole("button", { name: "Close Original 网站 title", exact: true }).waitFor();
      await page.getByRole("button", { name: "Close New tab", exact: true }).waitFor();
      assert.equal(await page.locator(".browser-status-row").count(), 0);
      await page.getByRole("button", { name: "New browser tab", exact: true }).click();
      await page.getByText("Could not create a tab.", { exact: true }).waitFor();
      for (const locale of ["zh-CN", "en"] as const) {
        await page.evaluate((locale) => window.browserI18nHarness.setLocale(locale), locale);
        await page.getByRole("button", {
          name: `${locale === "en" ? "Close" : "关闭"} Original 网站 title`, exact: true,
        }).waitFor();
        await page.getByRole("button", {
          name: locale === "en" ? "Close New tab" : "关闭 新标签页", exact: true,
        }).waitFor();
        await page.getByText(locale === "en" ? "Could not create a tab." : "无法新建标签页。", { exact: true }).waitFor();
        assert.equal(await page.locator(".browser-status-row").innerText(), locale === "en" ? "Could not create a tab." : "无法新建标签页。");
        assert.deepEqual(await page.evaluate(() => window.browserI18nHarness.calls()), ["create"]);
      }
      const input = page.getByRole("textbox", { name: "Browser URL", exact: true });
      await input.fill("ftp://example.com/raw");
      await input.press("Enter");
      await page.getByText("Only HTTP, HTTPS, and approved local documents can be opened.", { exact: true }).waitFor();
      const node = await input.elementHandle();
      for (const locale of ["zh-CN", "en"] as const) {
        await page.evaluate((locale) => window.browserI18nHarness.setLocale(locale), locale);
        await page.getByText(locale === "en"
          ? "Only HTTP, HTTPS, and approved local documents can be opened."
          : "只能打开 HTTP、HTTPS 和已批准的本地文档。", { exact: true }).waitFor();
        assert.equal(await node!.evaluate((element) =>
          element instanceof HTMLInputElement ? element.value : null), "ftp://example.com/raw");
        assert.equal(await node!.evaluate((element) => document.activeElement === element), true);
        assert.deepEqual(await page.evaluate(() => window.browserI18nHarness.calls()), ["create"]);
      }
      // Both browser surfaces keep the URL between navigation and the final Annotate action.
      for (const variant of ["manager", "workspace"]) {
        await page.goto(`http://127.0.0.1:${address.port}/src/testFixtures/browserI18nHarness.html${variant === "workspace" ? "?workspace=1" : ""}`);
        const toolbar = page.locator(".browser-toolbar");
        await toolbar.waitFor();
        assert.equal(await page.locator(".browser-status-row").count(), 0);
        const url = toolbar.getByRole("textbox");
        const originalUrlNode = await url.elementHandle();
        await url.fill("https://example.com/unsent-draft");
        for (const locale of ["en", "zh-CN"] as const) {
          await page.evaluate((locale) => window.browserI18nHarness.setLocale(locale), locale);
          const go = toolbar.locator(".browser-go-button");
          const annotate = toolbar.getByRole("button", { name: locale === "en" ? "Annotate" : "标注", exact: true });
          for (const width of [900, 410, 320]) {
            // Keep the viewport wide: the panel itself must drive the narrow layout.
            await page.locator(".browser-panel").evaluate((element, width) => { (element as HTMLElement).style.width = `${width}px`; }, width);
            const inputBox = await url.boundingBox();
            const goBox = await go.boundingBox();
            const annotateBox = await annotate.boundingBox();
            const toolbarBox = await toolbar.boundingBox();
            const backBox = await toolbar.locator(".browser-icon-button").first().boundingBox();
            assert.ok(inputBox && goBox && annotateBox && toolbarBox && backBox);
            assert.ok(inputBox.width >= 150);
            assert.ok(inputBox.x + inputBox.width <= goBox.x && goBox.x + goBox.width <= annotateBox.x);
            assert.ok(annotateBox.x + annotateBox.width <= toolbarBox.x + toolbarBox.width);
            assert.ok(Math.abs(inputBox.y - goBox.y) < 1 && Math.abs(goBox.y - annotateBox.y) < 1);
            assert.equal(inputBox.y > backBox.y, width <= 480);
            assert.equal(await toolbar.evaluate((element) => element.scrollWidth <= element.clientWidth), true);
            assert.equal(await url.inputValue(), "https://example.com/unsent-draft");
            assert.equal(await originalUrlNode!.evaluate((element) => element.isConnected), true);
            await url.focus();
            await page.keyboard.press("Tab");
            assert.equal(await go.evaluate((element) => element === document.activeElement), true);
            await page.keyboard.press("Tab");
            assert.equal(await annotate.evaluate((element) => element === document.activeElement), true);
          }
        }
        await page.evaluate(() => window.browserI18nHarness.setLocale("en"));
        await url.focus();
        await page.keyboard.press("Enter");
        await page.waitForFunction(() => window.browserI18nHarness.calls().includes("navigate:https://example.com/unsent-draft"));
        assert.deepEqual(await page.evaluate(() => window.browserI18nHarness.calls()), ["navigate:https://example.com/unsent-draft"]);
        assert.equal(await url.evaluate((element) => element === document.activeElement), true);
        const annotate = toolbar.getByRole("button", { name: "Annotate", exact: true });
        await annotate.click();
        await page.waitForFunction(() => document.querySelector(".browser-annotation-toggle")?.getAttribute("aria-pressed") === "true");
        await url.fill("https://example.com/annotating");
        await url.press("Enter");
        await page.waitForFunction(() => window.browserI18nHarness.calls().includes("navigate:https://example.com/annotating"));
        assert.deepEqual(await page.evaluate(() => window.browserI18nHarness.calls()), [
          "navigate:https://example.com/unsent-draft", "annotate:true", "navigate:https://example.com/annotating",
        ]);
        assert.equal(await toolbar.getByRole("button", { name: "Go back", exact: true }).isDisabled(), true);
        assert.equal(await toolbar.getByRole("button", { name: "Go forward", exact: true }).isDisabled(), true);
        await page.evaluate(() => window.browserI18nHarness.setLoading(true));
        await toolbar.getByRole("button", { name: "Stop loading", exact: true }).waitFor();
        assert.equal(await page.locator(".browser-status-row").count(), 0);
        await page.evaluate(() => window.browserI18nHarness.setLoading(false));
        await toolbar.getByRole("button", { name: "Reload", exact: true }).waitFor();
        const devTools = toolbar.locator(".browser-icon-button").nth(3);
        await devTools.click();
        await page.waitForFunction(() => (document.querySelectorAll(".browser-toolbar .browser-icon-button")[3] as HTMLButtonElement)?.disabled);
        await page.evaluate(() => window.browserI18nHarness.finishDevTools());
        await page.waitForFunction(() => !(document.querySelectorAll(".browser-toolbar .browser-icon-button")[3] as HTMLButtonElement)?.disabled);
        await page.evaluate(() => window.browserI18nHarness.clearTabs());
        await toolbar.waitFor({ state: "detached" });
      }
    } finally {
      await browser?.close();
      await server.close();
    }
  });
