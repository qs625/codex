import test from "node:test";
import assert from "node:assert/strict";
import { chromium } from "playwright";
import { createServer } from "vite";
import { fileURLToPath } from "node:url";
import { mkdir } from "node:fs/promises";
import path from "node:path";
import type { GenerationUsageSnapshot } from "../types";

test("composer input aligns with the conversation content width", { timeout: 60_000 }, async () => {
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
    const page = await browser.newPage({ viewport: { width: 1500, height: 900 } });
    await page.goto(`http://127.0.0.1:${address.port}/src/testFixtures/composerUsageHarness.html`);
    await page.locator(".conversation-virtual-list").waitFor();
    await page.locator(".composer-input-shell").waitFor();

    const measure = async () => page.evaluate(() => {
      const transcript = document.querySelector(".conversation-virtual-list")!.getBoundingClientRect();
      const composer = document.querySelector(".composer-input-shell")!.getBoundingClientRect();
      const panel = document.querySelector(".conversation-panel")!.getBoundingClientRect();
      return {
        panelWidth: panel.width,
        transcriptLeft: transcript.left,
        transcriptRight: transcript.right,
        transcriptWidth: transcript.width,
        composerLeft: composer.left,
        composerRight: composer.right,
        composerWidth: composer.width,
      };
    });

    await page.evaluate(() => window.composerUsageHarness.setPaneWidth(1416));
    await page.waitForTimeout(60);
    const wide = await measure();
    assert.equal(wide.panelWidth, 1416);
    assert.equal(wide.transcriptWidth, 880);
    assert.equal(wide.composerWidth, 880);
    assert.ok(Math.abs(wide.composerLeft - wide.transcriptLeft) <= 1,
      `wide composer left aligns with transcript: ${JSON.stringify(wide)}`);
    assert.ok(Math.abs(wide.composerRight - wide.transcriptRight) <= 1,
      `wide composer right aligns with transcript: ${JSON.stringify(wide)}`);

    await page.setViewportSize({ width: 680, height: 900 });
    await page.evaluate(() => window.composerUsageHarness.setPaneWidth(680));
    await page.waitForTimeout(60);
    const narrow = await measure();
    assert.equal(narrow.panelWidth, 680);
    assert.equal(narrow.transcriptWidth, 648);
    assert.equal(narrow.composerWidth, 648);
    assert.ok(Math.abs(narrow.composerLeft - narrow.transcriptLeft) <= 1,
      `narrow composer left aligns with transcript: ${JSON.stringify(narrow)}`);
    assert.ok(Math.abs(narrow.composerRight - narrow.transcriptRight) <= 1,
      `narrow composer right aligns with transcript: ${JSON.stringify(narrow)}`);
  } finally {
    await browser?.close();
    await server.close();
  }
});

test("usage popups open on hover and keep only values", { timeout: 60_000 }, async () => {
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
    const details = await tooltip.textContent();
    // Values and sample counts only: the popup has no header, title, close
    // button or explanatory copy.
    assert.doesNotMatch(details!, /Since compact|Updating…|Updating/);
    assert.equal(await tooltip.locator("header").count(), 0);
    assert.equal(await tooltip.locator("h3").count(), 0);
    assert.equal(await tooltip.locator("p").count(), 0);
    assert.equal(await tooltip.locator("button,input,[tabindex]").count(), 0);
    assert.match(details!, /7\.9 s/);
    assert.match(details!, /50 tok\/s/);
    assert.match(details!, /10\/— samples · Coverage unknown/);
    assert.match(details!, /1\/2 samples/);
    assert.match(details!, /Gen rate/);
    const description = await trigger.evaluate((node) =>
      document.getElementById(node.getAttribute("aria-describedby")!)?.textContent);
    assert.doesNotMatch(`${details} ${description} ${await trigger.getAttribute("aria-label")}`,
      /native|invocation|transport|weighted|µs|Σ|Exact measured totals/i);
    const draft = await page.evaluate(() => JSON.stringify(window.composerUsageHarness.snapshot().draft));
    await page.evaluate(() => window.composerUsageHarness.setLocale("zh-CN"));
    await tooltip.getByText("7.9 秒", { exact: true }).waitFor();
    assert.match((await tooltip.textContent())!, /10\/— 样本 · 覆盖未知/);
    assert.match((await tooltip.textContent())!, /1\/2 样本/);
    assert.match((await tooltip.textContent())!, /生成速率/);
    assert.equal(await trigger.evaluate((node) => document.activeElement === node), true);
    assert.equal(await page.evaluate(() => JSON.stringify(window.composerUsageHarness.snapshot().draft)), draft);
    await page.evaluate(() => window.composerUsageHarness.setLocale("en"));
    await tooltip.getByText("7.9 s", { exact: true }).waitFor();
    assert.equal(await trigger.evaluate((node) => document.activeElement === node), true);
    const bounds = await tooltip.boundingBox();
    assert.ok(bounds && bounds.width <= 294 && bounds.height <= 240);
    const base: GenerationUsageSnapshot = {
      completedAttempts: "20", ttftSamples: "18", ttftTotalMicros: "37800000",
      generationRate: { completedAttempts: "10", samples: "7", outputTokens: "294", totalMicros: "7000000", unavailable: false },
      outputSamples: "99", outputTokens: "99999", outputTotalMicros: "1",
      incomplete: false, unknownHistory: false, ttftUnavailable: false, outputUnavailable: false, pending: false,
    };
    const cases = [
      { name: "partial", generation: base, ttft: "18/20", rate: "7/10" },
      { name: "empty", generation: { ...base, completedAttempts: "0", ttftSamples: "0", ttftTotalMicros: "0",
        generationRate: { completedAttempts: "0", samples: "0", outputTokens: "0", totalMicros: "0", unavailable: false } }, ttft: "0/0", rate: "0/0" },
      { name: "unknown", generation: { ...base, unknownHistory: true, ttftSamples: "8" }, ttft: "8/—", rate: "7/10" },
      { name: "missing", generation: { ...base, generationRate: undefined }, ttft: "18/20", rate: "—/—" },
      { name: "unavailable", generation: { ...base, completedAttempts: "bad", generationRate: { ...base.generationRate!, samples: "-1" } }, ttft: null, rate: null },
      { name: "pending", generation: { ...base, pending: true }, ttft: "18/20", rate: "7/10" },
    ];
    for (const locale of ["en", "zh-CN"] as const) {
      for (const entry of cases) {
        await page.evaluate(({ locale, generation }) => {
          window.composerUsageHarness.setLocale(locale);
          window.composerUsageHarness.setCache({
            epochId: "epoch", reportedRequests: "2", endedRequests: null,
            result: { status: "unknown", reason: "missing_usage" },
            reportedUsage: { inputTokens: "100", cachedInputTokens: "25" }, generation,
          });
        }, { locale, generation: entry.generation });
        const meta = tooltip.locator(".composer-generation-metrics small");
        await page.waitForFunction(expected =>
          document.querySelector(".composer-generation-metrics small")?.textContent?.includes(expected),
        entry.ttft ?? (locale === "en" ? "Unavailable" : "不可用"));
        const texts = await meta.allTextContents();
        assert(texts[0].includes(entry.ttft ?? (locale === "en" ? "Unavailable" : "不可用")));
        assert(texts[1].includes(entry.rate ?? (locale === "en" ? "Unavailable" : "不可用")));
        assert.equal(await tooltip.locator("h3").count(), 0);
        // No title and no "Updating…" line, even while pending.
        assert.doesNotMatch((await tooltip.textContent())!, /Updating…|更新中…/);
        if (entry.name === "pending") assert.equal(await tooltip.locator(".composer-generation-value").first().textContent(), locale === "en" ? "2.1 s" : "2.1 秒");
        for (const width of [560, 220]) {
          await page.evaluate(width => window.composerUsageHarness.setPaneWidth(width), width);
          await page.waitForTimeout(40);
          assert.equal(await tooltip.evaluate(node => node.scrollWidth <= node.clientWidth), true);
          const values = await tooltip.locator(".composer-generation-value").evaluateAll(nodes =>
            nodes.map(node => ({ right: node.getBoundingClientRect().right, overflow: node.scrollWidth > node.clientWidth })));
          assert(Math.abs(values[0].right - values[1].right) <= 1, "both values right align");
          assert(values.every(value => !value.overflow));
        }
        if (process.env.R324_EVIDENCE_DIR) {
          await mkdir(process.env.R324_EVIDENCE_DIR, { recursive: true });
          await page.screenshot({ path: path.join(process.env.R324_EVIDENCE_DIR, `${locale}-${entry.name}.png`) });
        }
      }
    }
    // Narrow CSS viewport at DPR 2. This checks renderer sizing/rasterization,
    // not browser 200% zoom or installed desktop zoom.
    const metrics = await page.context().newCDPSession(page);
    await metrics.send("Emulation.setDeviceMetricsOverride", { width: 390, height: 900, deviceScaleFactor: 2, mobile: false });
    await page.evaluate(() => window.composerUsageHarness.setPaneWidth(350));
    await page.waitForTimeout(80);
    const narrow = await tooltip.boundingBox();
    assert(narrow && narrow.x >= 0 && narrow.x + narrow.width <= 390 && narrow.height <= 240);
    assert.equal(await tooltip.evaluate(node => node.scrollWidth <= node.clientWidth), true);
    if (process.env.R324_EVIDENCE_DIR) await page.screenshot({ path: path.join(process.env.R324_EVIDENCE_DIR, "zh-CN-narrow-dpr2.png") });
    await metrics.send("Emulation.clearDeviceMetricsOverride");
    await metrics.detach();
    await page.evaluate(() => {
      window.composerUsageHarness.setPaneWidth(560);
      window.composerUsageHarness.setLocale("en");
    });
    // Escape closes a hover-opened popup.
    await page.keyboard.press("Escape");
    assert.equal(await tooltip.count(), 0);
    // Hover opens without clicking, and the pointer can cross the trigger gap.
    await trigger.hover();
    await tooltip.waitFor();
    const from = await trigger.boundingBox();
    const to = await tooltip.boundingBox();
    assert.ok(from && to);
    await page.mouse.move(from.x + from.width / 2, from.y - 4);
    await page.mouse.move(to.x + to.width / 2, to.y + to.height / 2);
    await page.waitForTimeout(250);
    assert.equal(await tooltip.isVisible(), true, "pointer can cross the trigger gap");
    // Moving the pointer away closes after the small delay; there is no pin.
    await page.mouse.move(600, 20);
    await page.waitForFunction(() => !document.querySelector(".composer-usage-popover"));
    // A click is not a pin: moving away still closes.
    await trigger.click();
    await tooltip.waitFor();
    await page.mouse.move(600, 20);
    await page.waitForFunction(() => !document.querySelector(".composer-usage-popover"));
    // Another popover closes the usage popup.
    await trigger.hover();
    await tooltip.waitFor();
    const config = page.getByRole("button", { name: /^Run configuration, model/ });
    await config.focus();
    await config.press("Enter");
    await page.waitForFunction(() => !document.querySelector(".composer-usage-popover"));
    await page.keyboard.press("Escape");
    // Cache popup keeps only the four value rows.
    const cacheTrigger = page.locator(".composer-cache-trigger");
    await cacheTrigger.hover();
    const cache = page.getByRole("dialog");
    await cache.waitFor();
    const cacheText = await cache.textContent();
    assert.match(cacheText!, /25\.0%/);
    assert.match(cacheText!, /Cache read/);
    assert.match(cacheText!, /Reported input/);
    assert.match(cacheText!, /Uncached input/);
    assert.match(cacheText!, /Ratio/);
    assert.doesNotMatch(cacheText!, /Partial · Reported requests|Some usage is missing|Reported-request cache usage|Cache ·|÷|billing|snapshot|In-flight|excluded/);
    assert.equal(await cache.locator("header").count(), 0);
    assert.equal(await cache.locator("h3").count(), 0);
    assert.equal(await cache.locator("p").count(), 0);
    assert.equal(await cache.locator("button").count(), 0);
    assert.equal(await cache.locator("dl dt").count(), 4);
    // Missing counts render no cache popup at all (nothing but values to show).
    await page.evaluate(() => window.composerUsageHarness.setCache({
      epochId: "epoch", reportedRequests: "1", endedRequests: null,
      result: { status: "unknown", reason: "missing_usage" },
    }));
    await page.waitForFunction(() => !document.querySelector(".composer-usage-popover"));
    await page.mouse.move(600, 20);
    // Context popup keeps the legend and drops the metadata note.
    const contextTrigger = page.locator(".composer-context-trigger");
    await page.evaluate(() => window.composerUsageHarness.setMixKnown(false));
    await contextTrigger.hover();
    await page.waitForTimeout(120);
    assert.equal(await page.locator(".composer-usage-popover").count(), 0, "no legend means no context popup");
    await page.mouse.move(600, 20);
    await page.evaluate(() => window.composerUsageHarness.setMixKnown(true));
    await contextTrigger.hover();
    const context = page.getByRole("dialog");
    await context.waitFor();
    assert.ok(await context.locator(".composer-context-legend li").count() > 0);
    const legendSwatches = context.locator(".composer-context-legend .ui-context-swatch");
    assert.equal(
      await legendSwatches.count(),
      await context.locator(".composer-context-legend li").count(),
    );
    assert.equal(await context.locator(".composer-context-legend i").count(), 0);
    assert.deepEqual(
      await legendSwatches.first().evaluate((node) => {
        const style = getComputedStyle(node);
        return {
          width: style.width,
          height: style.height,
          borderRadius: style.borderRadius,
          background: style.backgroundColor,
        };
      }),
      {
        width: "7px",
        height: "7px",
        borderRadius: "2px",
        background: "rgb(192, 132, 26)",
      },
    );
    assert.equal(await context.locator(".composer-context-legend [title]").count(), 0);
    assert.equal(await context.locator("small").count(), 0);
    assert.equal(await context.locator("header").count(), 0);
    assert.equal(await context.locator("button").count(), 0);
    assert.doesNotMatch((await context.textContent())!, /Tool metadata unavailable|estimates/i);
    await page.keyboard.press("Escape");
    assert.equal(await page.locator(".composer-usage-popover").count(), 0);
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
