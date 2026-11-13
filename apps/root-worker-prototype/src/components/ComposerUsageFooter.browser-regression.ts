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
    await page.evaluate(() => window.composerUsageHarness.setLocale("en"));
    await page.evaluate(() => window.composerUsageHarness.setCache({
      epochId: "epoch", reportedRequests: "2", endedRequests: null,
      result: { status: "unknown", reason: "missing_usage" },
      reportedUsage: { inputTokens: "100", cachedInputTokens: "25" },
      generation: {
        generationRate: {
          completedAttempts: "2", samples: "1", outputTokens: "50",
          totalMicros: "1000000", unavailable: false,
        },
        completedAttempts: "10", ttftSamples: "10", ttftTotalMicros: "79000000",
        outputSamples: "1", outputTokens: "50", outputTotalMicros: "1000000",
        incomplete: true, unknownHistory: true, ttftUnavailable: false,
        outputUnavailable: false, pending: false,
      },
    }));
    await trigger.focus();
    await tooltip.waitFor();
    await tooltip.getByRole("heading", { name: "Since compact", exact: true }).waitFor();
    const details = await tooltip.textContent();
    assert.match(details!, /Since compact/);
    assert.match(details!, /7\.9 s · Partial/);
    assert.match(details!, /50 tok\/s · Partial/);
    assert.match(details!, /10 samples · Unknown coverage/);
    assert.match(details!, /1\/2 normal completed attempts since metric update/);
    assert.match(details!, /Generation rate \(including thinking\)/);
    assert.match(details!, /full send-to-completion time/);
    const description = await trigger.evaluate((node) =>
      document.getElementById(node.getAttribute("aria-describedby")!)?.textContent);
    assert.doesNotMatch(`${details} ${description} ${await trigger.getAttribute("aria-label")}`,
      /native|invocation|transport|weighted|µs|Σ|Exact measured totals/i);
    const draft = await page.evaluate(() => JSON.stringify(window.composerUsageHarness.snapshot().draft));
    await page.evaluate(() => window.composerUsageHarness.setLocale("zh-CN"));
    await tooltip.getByRole("heading", { name: "自上次 Compact", exact: true }).waitFor();
    assert.match((await tooltip.textContent())!, /10 个样本 · 覆盖范围未知/);
    assert.match((await tooltip.textContent())!, /新口径 2 个正常完成请求中有 1 个有效样本/);
    assert.match((await tooltip.textContent())!, /生成速率（含思考）/);
    assert.equal(await trigger.evaluate((node) => document.activeElement === node), true);
    assert.equal(await page.evaluate(() => JSON.stringify(window.composerUsageHarness.snapshot().draft)), draft);
    await page.evaluate(() => window.composerUsageHarness.setLocale("en"));
    await tooltip.getByRole("heading", { name: "Since compact", exact: true }).waitFor();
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
    const config = page.getByRole("button", { name: /^Run configuration, model/ });
    await config.focus();
    await config.press("Enter");
    assert.equal(await tooltip.count(), 0);
    await trigger.focus();
    await trigger.press("Space");
    await page.locator("#fixture-outside").focus();
    assert.equal(await tooltip.isVisible(), true, "first activation after another popover pins anew");
    await page.keyboard.press("Escape");
    await page.locator(".composer-cache-trigger").click();
    const cache = page.getByRole("dialog");
    assert.match((await cache.textContent())!, /25\.0%/);
    assert.match((await cache.textContent())!, /Partial · Reported requests/);
    assert.match((await cache.textContent())!, /2 reported · total request scope unknown/);
    assert.doesNotMatch((await cache.textContent())!, /÷|billing|snapshot|In-flight|excluded/);
    await page.evaluate(() => window.composerUsageHarness.setCache({
      epochId: "epoch", reportedRequests: "1", endedRequests: null,
      result: { status: "unknown", reason: "missing_usage" },
    }));
    await cache.getByText("Some usage is missing.", { exact: true }).waitFor();
    assert.match((await cache.textContent())!, /Some usage is missing/);
    await page.keyboard.press("Escape");
    await page.locator(".composer-context-trigger").click();
    assert.equal(await page.locator(".composer-context-legend [title]").count(), 0);
    await page.keyboard.press("Escape");
    await page.evaluate(() => window.composerUsageHarness.setTerminalOutput("\u001b[31mRAW Tool /path/Agent JSON 中文\r\nline 2\u001b[0m"));
    const xterm = page.locator(".terminal-output-view .xterm");
    await xterm.waitFor();
    await xterm.evaluate((node) => node.setAttribute("data-r283-proof", "retained"));
    await page.getByRole("button", { name: "Auto-scroll on", exact: true }).click();
    await page.evaluate(() => window.composerUsageHarness.setLocale("zh-CN"));
    await page.getByRole("button", { name: "自动滚动已暂停", exact: true }).waitFor();
    assert.equal(await xterm.getAttribute("data-r283-proof"), "retained", "locale must not recreate the terminal");
    assert.equal(await page.locator(".terminal-output-view").getAttribute("aria-label"), "终端渲染的命令输出");
    await page.evaluate(() => window.composerUsageHarness.setLocale("en"));
    await page.getByRole("button", { name: "Auto-scroll paused", exact: true }).waitFor();
    assert.equal(await xterm.getAttribute("data-r283-proof"), "retained");
  } finally {
    await browser?.close();
    await server.close();
  }
});
