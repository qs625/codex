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
    } finally {
      await browser?.close();
      await server.close();
    }
  });
