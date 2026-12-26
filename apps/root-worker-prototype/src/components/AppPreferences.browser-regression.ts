import assert from "node:assert/strict";
import test from "node:test";
import { existsSync } from "node:fs";
import { fileURLToPath } from "node:url";
import { chromium } from "playwright";
import { createServer } from "vite";
import { selectUiOption } from "../test/playwrightSelect";

test("Settings opens Application and language changes preserve the running app through storage retry", { timeout: 30_000 }, async () => {
  const server = await createServer({ root: fileURLToPath(new URL("../..", import.meta.url)), logLevel: "silent", server: { host: "127.0.0.1", port: 0 } });
  let browser: Awaited<ReturnType<typeof chromium.launch>> | undefined;
  try {
    await server.listen();
    const address = server.httpServer!.address();
    assert.ok(address && typeof address !== "string");
    const executablePath = ["/Applications/Google Chrome.app/Contents/MacOS/Google Chrome", "/usr/bin/google-chrome", "/usr/bin/chromium"].find(existsSync);
    assert.ok(executablePath);
    browser = await chromium.launch({ executablePath, headless: true });
    const page = await browser.newPage({ locale: "en-US" });
    await page.goto(`http://127.0.0.1:${address.port}/src/testFixtures/appPreferencesHarness.html`);
    const draft = page.getByLabel("Draft");
    await draft.fill("Draft + annotation + 附件");
    const input = await draft.elementHandle();
    const facts = await page.getByTestId("facts").textContent();
    const timeOrigin = await page.evaluate(() => performance.timeOrigin);
    await page.getByRole("button", { name: "Open settings", exact: true }).click();
    await page.getByRole("heading", { name: "Application", exact: true }).waitFor();
    assert.equal(await page.getByRole("dialog").count(), 0);
    const language = page.getByLabel("Language", { exact: true });
    await language.focus();
    await selectUiOption(language, "zh-CN");
    await page.waitForFunction(() => document.documentElement.lang === "zh-CN");
    assert.equal(await input!.evaluate((node) => node.isConnected), true);
    assert.equal(await draft.inputValue(), "Draft + annotation + 附件");
    assert.equal(await page.getByTestId("facts").textContent(), facts);
    assert.equal(await page.evaluate(() => performance.timeOrigin), timeOrigin);
    assert.equal(await page.evaluate(() => (window as any).preferencesHarness.mounts()), 1);
    await page.evaluate(`(() => {
      const original = Storage.prototype.setItem;
      Object.assign(window, { restoreStorage: () => { Storage.prototype.setItem = original; } });
      Storage.prototype.setItem = () => { throw new Error("Synthetic storage failure"); };
    })()`);
    await selectUiOption(page.getByRole("button", { name: "语言", exact: true }), "en");
    await page.getByText("Language changed. Preference not saved.", { exact: true }).waitFor();
    await page.evaluate(() => (window as any).restoreStorage());
    await page.getByRole("button", { name: "Retry saving language", exact: true }).click();
    await page.getByText("Language changed. Preference not saved.", { exact: true }).waitFor({ state: "detached" });
    assert.equal(await page.evaluate(() => localStorage.getItem("morpheus.ui.locale")), "en");
    assert.equal(await language.evaluate((node) => node === document.activeElement), true);
    const size = page.getByLabel("Font size", { exact: true });
    await size.fill("18");
    assert.equal(await size.inputValue(), "18");
    await page.getByRole("button", { name: "Reset terminal display", exact: true }).click();
    assert.equal(await size.inputValue(), "12");
  } finally { await browser?.close(); await server.close(); }
});
