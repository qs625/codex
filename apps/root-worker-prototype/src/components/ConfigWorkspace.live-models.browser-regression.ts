import assert from "node:assert/strict";
import { existsSync } from "node:fs";
import { fileURLToPath } from "node:url";
import test from "node:test";
import { chromium, type Browser, type Page } from "playwright";
import { createServer, type ViteDevServer } from "vite";
import { selectUiOption, uiSelectValue } from "../test/playwrightSelect";

async function withPage(
  query: string,
  run: (page: Page) => Promise<void>,
): Promise<void> {
  let server: ViteDevServer | null = null;
  let browser: Browser | null = null;
  try {
    server = await createServer({ root: fileURLToPath(new URL("../..", import.meta.url)), logLevel: "silent",
      server: { host: "127.0.0.1", port: 0 } });
    await server.listen();
    const address = server.httpServer?.address();
    assert.ok(address && typeof address !== "string");
    const executablePath = ["/Applications/Google Chrome.app/Contents/MacOS/Google Chrome", "/usr/bin/google-chrome", "/usr/bin/chromium"].find(existsSync);
    assert.ok(executablePath, "Chrome executable required");
    browser = await chromium.launch({ executablePath, headless: true });
    const page = await browser.newPage({ locale: "en-US", viewport: { width: 1440, height: 1000 } });
    const pageErrors: string[] = [];
    page.on("pageerror", (error) => pageErrors.push(error.message));
    await page.goto(`http://127.0.0.1:${address.port}/src/testFixtures/configWorkspaceHarness.html?${query}`);
    await page.getByRole("button", { name: "Language English", exact: true }).click();
    await run(page);
    assert.deepEqual(pageErrors, []);
  } finally {
    await browser?.close();
    await server?.close();
  }
}

async function inspectCalls(page: Page) {
  await page.getByRole("button", { name: "Inspect calls", exact: true }).click();
  return JSON.parse(await page.locator("output").innerText()) as {
    reads: Array<{ threadId: string | null; scope: string }>;
    writes: unknown[];
  };
}

test("Provider details list every provider's live catalog and fold configured entries as Override", { timeout: 60_000 }, async () => {
  await withPage("liveModels=1", async (page) => {
    await page.getByRole("tab", { name: "Providers", exact: true }).click();
    // Active provider rows first: the non-builtin provider's real catalog model
    // is visible without editing the default `model` field.
    await page.locator('[data-provider-id="traex"] > button.config-provider-option').click();
    const firstRow = page.locator(".config-provider-models .config-provider-model-row").first();
    await firstRow.waitFor();
    assert.equal(await firstRow.getAttribute("data-provider"), "traex");
    assert.match(await firstRow.innerText(), /DeepSeek-V4\.1-Flash-1214/);
    assert.equal(await firstRow.locator(".config-provider-badge").count(), 0);
    assert.equal(await firstRow.getByText("Catalog", { exact: true }).count(), 0);
    assert.equal(await firstRow.getByText("Override", { exact: true }).count(), 0);
    // The catalog default is the input placeholder; the effective max sits
    // above the input and no hint line is rendered below it.
    const firstContext = firstRow.locator('input[type="number"]');
    assert.equal(await firstContext.getAttribute("placeholder"), "500K");
    assert.equal(await firstContext.inputValue(), "");
    assert.equal(await firstRow.locator(".config-provider-model-max").innerText(), "max 500K");
    assert.equal(await firstRow.locator(".config-provider-model-hint").count(), 0);
    // Switching provider shows that provider's catalog rows too, and a
    // configured entry for the same (provider, model) stays one Override row.
    await page.locator('[data-provider-id="second"] > button.config-provider-option').click();
    const secondRows = page.locator(".config-provider-models .config-provider-model-row");
    await secondRows.first().waitFor();
    assert.equal(await secondRows.filter({ hasText: "ep-live-model" }).count(), 1);
    const override = secondRows.filter({ hasText: "configured-override" });
    assert.equal(await override.count(), 1);
    assert.equal(await override.getByText("Override", { exact: true }).count(), 0);
    assert.equal(await override.locator(".config-provider-badge").count(), 0);
    assert.equal(await override.getByText("Catalog", { exact: true }).count(), 0);
    assert.equal(await override.locator('input[type="number"]').inputValue(), "64000");
    assert.equal(await override.locator('input[type="number"]').getAttribute("placeholder"), "128K");
    // A catalog row whose default and max differ shows the max above the input.
    const liveRow = secondRows.filter({ hasText: "ep-live-model" });
    assert.equal(await liveRow.locator('input[type="number"]').getAttribute("placeholder"), "128K");
    assert.equal(await liveRow.locator(".config-provider-model-max").innerText(), "max 1M");
    assert.equal(await liveRow.locator(".config-provider-model-hint").count(), 0);
    // The custom provider's configured-only row is still listed.
    await page.locator('[data-provider-id="custom"] > button.config-provider-option').click();
    const customRows = page.locator(".config-provider-models .config-provider-model-row");
    await customRows.first().waitFor();
    assert.equal(await customRows.locator('input[aria-label="Model entry name"]').inputValue(), "custom-model");
  });
});

test("A live catalog refresh re-reads quietly and keeps model drafts and existing rows", { timeout: 60_000 }, async () => {
  await withPage("liveModels=1", async (page) => {
    await page.locator("#config-field-model").waitFor();
    await selectUiOption(page.locator("#config-field-model"), "draft-A");
    await page.getByRole("tab", { name: "Providers", exact: true }).click();
    await page.locator('[data-provider-id="second"] > button.config-provider-option').click();
    const rows = page.locator(".config-provider-models .config-provider-model-row");
    const liveRow = rows.filter({ hasText: "ep-live-model" });
    await liveRow.waitFor();
    const context = liveRow.locator('input[type="number"]');
    await context.fill("64000");
    const before = (await inspectCalls(page)).reads.length;
    // `model/list` (cache watcher) hands over a new list; the workspace snapshot
    // is re-read without a loading state and merged in place.
    await page.getByRole("button", { name: "Refresh model catalog", exact: true }).click();
    await rows.filter({ hasText: "live-added-model-1" }).waitFor();
    const after = await inspectCalls(page);
    assert.equal(after.reads.length, before + 1);
    assert.equal(after.writes.length, 0);
    assert.equal(await liveRow.locator('input[type="number"]').inputValue(), "64000");
    assert.equal(await page.getByRole("tab", { name: "Models & reasoning", exact: true }).count(), 1);
    await page.getByRole("tab", { name: "Models & reasoning", exact: true }).click();
    assert.equal(await uiSelectValue(page.locator("#config-field-model")), "draft-A");
    // A failed/empty `model/list` keeps the existing catalog rows and draft.
    await page.getByRole("tab", { name: "Providers", exact: true }).click();
    await page.locator('[data-provider-id="second"] > button.config-provider-option').click();
    await page.getByRole("button", { name: "Model catalog error", exact: true }).click();
    await page.getByRole("button", { name: "Model catalog empty", exact: true }).click();
    assert.equal(await rows.filter({ hasText: "ep-live-model" }).count(), 1);
    assert.equal(await rows.filter({ hasText: "live-added-model-1" }).count(), 1);
    assert.equal(await rows.filter({ hasText: "ep-live-model" }).locator('input[type="number"]').inputValue(), "64000");
  });
});

test("Provider catalogs over 20 rows fold into details, expand fully and keep a new draft row visible", { timeout: 60_000 }, async () => {
  await withPage("manyModels=1", async (page) => {
    await page.getByRole("tab", { name: "Providers", exact: true }).click();
    await page.locator('[data-provider-id="second"] > button.config-provider-option').click();
    const container = page.locator(".config-provider-models");
    await container.locator(".config-provider-model-row").first().waitFor();
    const details = container.locator("details.config-provider-models-more");
    assert.equal(await details.count(), 1);
    assert.equal(await details.getAttribute("open"), null);
    assert.match(await details.locator("summary").innerText(), /Show all 25 models/);
    assert.equal(await container.locator(":scope > .config-provider-model-row").count(), 20);
    assert.equal(await details.locator(".config-provider-model-row").count(), 5);
    await details.locator("summary").click();
    assert.notEqual(await details.getAttribute("open"), null);
    await container.locator(".config-provider-model-row").filter({ hasText: "ark-live-model-25" }).waitFor();
    assert.equal(await container.locator(".config-provider-model-row").count(), 25);
    // Adding a manual model while folded keeps its input focusable outside details.
    await page.getByRole("button", { name: "Add model entry", exact: true }).click();
    const nameInput = page.getByLabel("Model entry name", { exact: true });
    await nameInput.fill("fresh-manual-model");
    assert.equal(await nameInput.evaluate((node) => node === document.activeElement), true);
    assert.equal(await details.locator('input[aria-label="Model entry name"]').count(), 0);
  });
});
