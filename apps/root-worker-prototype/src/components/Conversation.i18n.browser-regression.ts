import test from "node:test";
import assert from "node:assert/strict";
import { chromium } from "playwright";
import { createServer } from "vite";
import { fileURLToPath } from "node:url";

test("unlabelled context sections preserve DOM and focus; cached voice UI changes without audio requests",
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
      await page.goto(`http://127.0.0.1:${address.port}/src/testFixtures/conversationI18nHarness.html`);
      const button = page.getByRole("button", { name: "Section 1", exact: true });
      await button.focus();
      const node = await button.elementHandle();
      for (const locale of ["zh-CN", "en"] as const) {
        await page.evaluate((locale) => window.conversationI18nHarness.setLocale(locale), locale);
        await page.getByRole("button", { name: locale === "en" ? "Section 1" : "分节 1", exact: true }).waitFor();
        assert.equal(await node!.evaluate((element) => element.isConnected
          && document.activeElement === element
          && document.querySelector(".context-card-labels button") === element), true);
        assert.equal(await page.locator(".context-card strong").textContent(), "Raw context title");
        assert.deepEqual(await page.evaluate(() => window.conversationI18nHarness.audioCalls()),
          { microphoneRequests: 0, deviceRequests: 0 });
      }
      await page.getByRole("button", { name: "Stub voice", exact: true }).click();
      await page.getByTestId("voice-message").filter({
        hasText: "Microphone access is denied. Enable it in System Settings.",
      }).waitFor();
      for (const locale of ["zh-CN", "en"] as const) {
        await page.evaluate((locale) => window.conversationI18nHarness.setLocale(locale), locale);
        await page.getByTestId("voice-message").filter({ hasText: locale === "en"
          ? "Microphone access is denied. Enable it in System Settings."
          : "麦克风权限状态为 denied。请在系统设置中启用。" }).waitFor();
        assert.equal(await page.getByTestId("voice-status").textContent(), "error");
        assert.deepEqual(await page.evaluate(() => window.conversationI18nHarness.audioCalls()),
          { microphoneRequests: 1, deviceRequests: 0 });
      }
      await page.getByRole("button", { name: "Empty goal", exact: true }).click();
      await page.getByTestId("goal-error").filter({ hasText: "Enter a goal objective." }).waitFor();
      const goalCalls = await page.evaluate(() => window.conversationI18nHarness.goalCalls());
      for (const locale of ["zh-CN", "en"] as const) {
        await page.evaluate((locale) => window.conversationI18nHarness.setLocale(locale), locale);
        await page.getByTestId("goal-error").filter({ hasText: locale === "en"
          ? "Enter a goal objective." : "请输入目标。" }).waitFor();
        assert.equal(await page.evaluate(() => window.conversationI18nHarness.goalCalls()), goalCalls);
      }
    } finally {
      await browser?.close();
      await server.close();
    }
  });
