import assert from "node:assert/strict";
import test from "node:test";
import { existsSync } from "node:fs";
import { fileURLToPath } from "node:url";
import { chromium } from "playwright";
import { createServer } from "vite";

test("Inspector language switch keeps exact code, full-view state, selection and clipboard bytes", { timeout: 30_000 }, async () => {
  const server = await createServer({ root: fileURLToPath(new URL("../..", import.meta.url)), logLevel: "silent", server: { host: "127.0.0.1", port: 0 } });
  let browser: Awaited<ReturnType<typeof chromium.launch>> | undefined;
  try {
    await server.listen();
    const address = server.httpServer!.address();
    assert.ok(address && typeof address !== "string");
    const executable = ["/Applications/Google Chrome.app/Contents/MacOS/Google Chrome", "/usr/bin/google-chrome", "/usr/bin/chromium"].find(existsSync);
    assert.ok(executable);
    browser = await chromium.launch({ executablePath: executable, headless: true });
    const page = await browser.newPage({ locale: "en-US" });
    await page.goto(`http://127.0.0.1:${address.port}/src/testFixtures/toolInspectorHarness.html`);
    const code = await page.locator(".tool-inspector-value").first().textContent();
    const panel = await page.locator("#tool-inspector-panel").elementHandle();
    await page.getByRole("button", { name: "Open full code", exact: true }).click();
    const dialog = await page.getByRole("dialog", { name: "full code" }).elementHandle();
    await page.getByRole("dialog").locator("pre").evaluate((node) => {
      const range = document.createRange();
      range.selectNodeContents(node);
      window.getSelection()?.removeAllRanges();
      window.getSelection()?.addRange(range);
    });
    await page.evaluate(() => window.inspectHarness.setLocale("zh-CN"));
    await page.getByRole("dialog", { name: "查看完整代码" }).waitFor();
    assert.equal(await dialog!.evaluate((node) => node.isConnected), true);
    assert.equal(await panel!.evaluate((node) => node.isConnected), true);
    assert.equal(await page.getByRole("dialog").locator("pre").textContent(), code);
    assert.equal(await page.evaluate(() => window.getSelection()?.toString()), code);
    await page.keyboard.press("Escape");
    await page.getByRole("dialog").waitFor({ state: "detached" });
    assert.equal(await page.getByRole("button", { name: "查看完整代码" }).evaluate((node) => node === document.activeElement), true);
    await page.evaluate(`(() => {
      window.copiedInspectorValue = null;
      Object.defineProperty(navigator, "clipboard", { configurable: true, value: {
        writeText: async (text) => { window.copiedInspectorValue = text; }
      } });
    })()`);
    await page.getByRole("button", { name: "复制代码", exact: true }).click();
    await page.waitForFunction(() => (window as any).copiedInspectorValue !== null);
    assert.equal(await page.evaluate(() => (window as any).copiedInspectorValue), code);
    await page.evaluate(() => window.inspectHarness.setLocale("en"));
    await page.getByText("Copy code copied", { exact: true }).waitFor();
    await page.evaluate(() => window.inspectHarness.setScenario("error"));
    await page.getByText("Recorded fixture failure", { exact: true }).waitFor();
    await page.evaluate(() => window.inspectHarness.setLocale("zh-CN"));
    await page.getByText("Tool 执行失败", { exact: true }).waitFor();
    assert.equal(await page.getByText("Recorded fixture failure", { exact: true }).count(), 1);
    assert.equal(await page.getByText("E_FIXTURE", { exact: true }).count(), 1);
    await page.evaluate(() => window.inspectHarness.setScenario("command"));
    await page.getByText("已退出 0", { exact: true }).waitFor();
    await page.getByRole("button", { name: "复制输出", exact: true }).click();
    await page.waitForFunction(() => (window as any).copiedInspectorValue === "\u001b[32mv22.0.0\u001b[0m\n");
    assert.equal(await page.evaluate(() => (window as any).copiedInspectorValue), "\u001b[32mv22.0.0\u001b[0m\n");
    await page.getByRole("button", { name: "Self fixture", exact: true }).click();
    await page.getByText("Self 命令不可用。", { exact: true }).waitFor();
    await page.getByText("Error: RAW_SELF_FIXTURE", { exact: true }).waitFor();
    await page.evaluate(() => window.inspectHarness.setLocale("en"));
    await page.getByText("Self command is unavailable.", { exact: true }).waitFor();
    assert.equal(await page.getByText("Error: RAW_SELF_FIXTURE", { exact: true }).count(), 1);
    await page.getByRole("button", { name: "Close self command", exact: true }).click();
    await page.setViewportSize({ width: 320, height: 600 });
    assert.equal(await page.evaluate(() => document.documentElement.scrollWidth <= innerWidth), true);
  } finally { await browser?.close(); await server.close(); }
});
