import test from "node:test";
import assert from "node:assert/strict";
import { chromium } from "playwright";
import { createServer } from "vite";
import { fileURLToPath } from "node:url";

test("generation tooltip preserves focus, pin lifecycle and pointer access", { timeout: 60_000 }, async () => {
  const server = await createServer({
    root: fileURLToPath(new URL("../..", import.meta.url)),
    logLevel: "silent",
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
    const page = await browser.newPage({ viewport: { width: 1200, height: 900 } });
    await page.goto(`http://127.0.0.1:${address.port}/src/testFixtures/composerUsageHarness.html`);
    const trigger = page.locator(".composer-generation-trigger");
    const tooltip = page.getByRole("tooltip");
    await trigger.waitFor();
    await trigger.focus();
    await tooltip.waitFor();
    assert.equal(await trigger.evaluate((node) => document.activeElement === node), true);
    assert.equal(await tooltip.locator("button,input,[tabindex]").count(), 0);
    const bounds = await tooltip.boundingBox();
    assert.ok(bounds && bounds.width <= 294 && bounds.height <= 240);
    await trigger.press("Space");
    await page.locator("#fixture-outside").focus();
    assert.equal(await tooltip.isVisible(), true, "pinned tooltip survives blur");
    await page.keyboard.press("Escape");
    assert.equal(await tooltip.count(), 0);
    await trigger.hover();
    await tooltip.waitFor();
    const from = await trigger.boundingBox();
    const to = await tooltip.boundingBox();
    assert.ok(from && to);
    await page.mouse.move(from.x + from.width / 2, from.y - 4);
    await page.mouse.move(to.x + to.width / 2, to.y + to.height / 2);
    await page.waitForTimeout(250);
    assert.equal(await tooltip.isVisible(), true, "pointer can cross the trigger gap");
    await page.locator("#fixture-outside").click();
    assert.equal(await tooltip.count(), 0);
    await trigger.focus();
    await trigger.press("Space");
    const config = page.getByRole("button", { name: /^运行配置，当前模型/ });
    await config.focus();
    await config.press("Enter");
    assert.equal(await tooltip.count(), 0);
    await trigger.focus();
    await trigger.press("Space");
    await page.locator("#fixture-outside").focus();
    assert.equal(await tooltip.isVisible(), true, "first activation after another popover pins anew");
  } finally {
    await browser?.close();
    await server.close();
  }
});
