import assert from "node:assert/strict";
import { existsSync, mkdirSync } from "node:fs";
import { fileURLToPath } from "node:url";
import test from "node:test";
import { chromium } from "playwright";
import { createServer } from "vite";

test("successful provider model saves refresh an already open project popup without changing its selection", { timeout: 60_000 }, async () => {
  const server = await createServer({ root: fileURLToPath(new URL("../..", import.meta.url)), logLevel: "silent",
    server: { host: "127.0.0.1", port: 0 } });
  let browser: Awaited<ReturnType<typeof chromium.launch>> | undefined;
  try {
    await server.listen();
    const address = server.httpServer!.address();
    assert.ok(address && typeof address !== "string");
    const executablePath = ["/Applications/Google Chrome.app/Contents/MacOS/Google Chrome", "/usr/bin/google-chrome", "/usr/bin/chromium"].find(existsSync);
    assert.ok(executablePath);
    browser = await chromium.launch({ executablePath, headless: true });
    const page = await browser.newPage({ locale: "en-US", viewport: { width: 1440, height: 1000 } });
    page.on("pageerror", error => console.error("fixture pageerror:", error.message));
    await page.goto(`http://127.0.0.1:${address.port}/src/testFixtures/configWorkspaceHarness.html?catalogRefresh=1`);
    await page.getByRole("button", { name: "Language English", exact: true }).click();
    await page.getByRole("tab", { name: "Providers", exact: true }).click();
    await page.locator('[data-provider-id="custom"] > button.config-provider-option').click();
    await page.getByRole("button", { name: "Open project creation", exact: true }).click();
    assert.equal(await page.locator('section[aria-label="Project creation fixture"]').count(), 1);
    const popup = page.getByRole("region", { name: "Project creation fixture" });
    // The project creation fixture remains on native selects; only the Config
    // workspace controls were migrated to .ui-select.
    const modelControls = popup.locator(".sidebar-create-disabled-grid").first().locator("select");
    const provider = modelControls.nth(0);
    const model = modelControls.nth(1);
    await provider.selectOption("custom");
    const selected = await model.locator("option").filter({ hasText: "discovered-model" }).getAttribute("value");
    assert.ok(selected);
    await model.selectOption(selected);
    const control = await model.elementHandle();
    let expectedWrites = 0;
    async function waitWrites(count: number) {
      for (let attempt = 0; attempt < 200; attempt++) {
        await page.getByRole("button", { name: "Inspect calls", exact: true }).click();
        if (JSON.parse(await page.locator("output").innerText()).writes.length >= count) return;
        await page.waitForTimeout(25);
      }
      throw new Error(`timed out waiting for ${count} automatic writes`);
    }
    async function add(name: string, keepPickerDraft = false) {
      // Edits save themselves after a short debounce: there is no Save button.
      if (keepPickerDraft) await page.getByRole("button", { name: "Hold writes", exact: true }).click();
      await page.getByRole("button", { name: "Add model entry", exact: true }).click();
      await page.getByLabel("Model entry name", { exact: true }).last().fill(name);
      await waitWrites(++expectedWrites);
      if (keepPickerDraft) {
        await page.getByRole("button", { name: "Hold next catalog", exact: true }).click();
        await page.getByRole("region", { name: "Run picker fixture" }).locator(".run-config-trigger").click();
        await page.getByRole("dialog").getByRole("radio", { name: "custom", exact: true }).click();
        await page.getByRole("dialog").getByRole("radio", { name: "custom · discovered-model · custom", exact: true }).click();
      }
      // A fixture completion signal must not dismiss the already open picker.
      await page.getByRole("button", { name: "Complete write", exact: true }).evaluate(node => (node as HTMLButtonElement).click());
      if (keepPickerDraft) {
        await page.waitForFunction(() => document.querySelector(".run-config-trigger")?.matches(":disabled"));
        await page.getByRole("button", { name: "Complete catalog read", exact: true }).evaluate(node => (node as HTMLButtonElement).click());
        // Programmatic click so the open picker is not dismissed by an outside pointerdown.
        await page.getByRole("button", { name: "Hold writes", exact: true }).evaluate(node => (node as HTMLButtonElement).click());
      }
    }
    await add("r331-added-model", true);
    await model.locator("option").filter({ hasText: "r331-added-model" }).waitFor({ state: "attached" });
    assert.equal(await model.inputValue(), selected);
    assert.equal(await control!.evaluate(node => node.isConnected), true);
    assert.equal(await page.getByRole("dialog").count(), 1);
    await page.getByRole("dialog").getByRole("button", { name: "Back", exact: true }).click();
    assert.equal(await page.getByRole("dialog").getByRole("radio", {
      name: "custom · discovered-model · custom", exact: true,
    }).getAttribute("aria-checked"), "true");
    assert.match(await page.getByRole("region", { name: "Run picker fixture" }).locator(".run-config-trigger").innerText(), /Raw Model/);
    await provider.selectOption("second");
    assert.equal(await model.locator("option").filter({ hasText: "r331-added-model" }).count(), 0);
    await provider.selectOption("custom");
    await model.selectOption(selected);
    await page.getByRole("button", { name: "Toggle conflict", exact: true }).click();
    await add("r331-rejected-model");
    await page.getByText("Fixture conflict", { exact: true }).waitFor();
    assert.equal(await model.locator("option").filter({ hasText: "r331-rejected-model" }).count(), 0);
    await page.getByRole("button", { name: "Inspect calls", exact: true }).click();
    assert.equal(JSON.parse(await page.locator("output").innerText()).catalogReads, 2);
    await page.getByRole("button", { name: "Toggle conflict", exact: true }).click();
    await page.getByRole("button", { name: "Toggle read failure", exact: true }).click();
    // Retrying the rejected edit: the failed draft is still in place, so any
    // further edit triggers the next automatic write.
    const rejected = page.getByLabel("Model entry name", { exact: true }).last();
    await rejected.fill("");
    await rejected.fill("r331-rejected-model");
    await waitWrites(++expectedWrites);
    await model.locator("option").filter({ hasText: "r331-rejected-model" }).waitFor({ state: "attached" });
    assert.equal(await model.inputValue(), selected);
    const output = process.env.R331_OUTPUT;
    if (output) {
      mkdirSync(output, { recursive: true });
      await page.screenshot({ path: `${output}/open-project-refreshed.png`, fullPage: true });
    }
  } finally {
    await browser?.close();
    await server.close();
  }
});
