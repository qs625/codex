import assert from "node:assert/strict";
import { existsSync } from "node:fs";
import { fileURLToPath } from "node:url";
import test from "node:test";
import { chromium } from "playwright";
import { createServer } from "vite";

test("User model select preserves custom values, uses the existing catalog and saves only explicit fields", { timeout: 60_000 }, async () => {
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
    const page = await browser.newPage({ locale: "en-US" });
    const url = `http://127.0.0.1:${address.port}/src/testFixtures/configWorkspaceHarness.html`;
    await page.goto(url);
    await page.getByRole("button", { name: "Language English", exact: true }).click();
    const model = page.locator("#config-field-model");
    const provider = page.locator("#config-field-model_provider");
    await model.waitFor();
    assert.equal(await model.evaluate(node => node.tagName), "SELECT");
    assert.equal(await model.inputValue(), "model-A");
    assert.equal(await provider.locator('option[value="__inherit__"]').innerText(), "Not set in User");
    const control = await model.elementHandle();
    const custom = await model.locator('option[value="model-A"]').elementHandle();
    await provider.selectOption("second");
    assert.equal(await model.inputValue(), "model-A");
    assert.equal(await model.locator('option[value="discovered-model"]').count(), 0);
    assert.equal(await model.locator('option[value="second-model"]').count(), 1);
    assert.equal(await custom!.evaluate(node => node.isConnected), true);
    await model.selectOption("second-model");
    await provider.selectOption("__inherit__");
    assert.equal(await model.locator('option[value="shared-model"]').count(), 1);
    assert.match(await model.locator('option[value="shared-model"]').innerText(), /custom.*second/);
    for (const state of ["loading", "empty", "error", "ready"]) {
      await page.getByRole("button", { name: `Model catalog ${state}`, exact: true }).click();
      if (state === "loading") await page.getByText("Loading models… Current value is kept.", { exact: true }).waitFor();
      if (state === "empty") await page.getByText("No models listed for this Provider. Current value is kept.", { exact: true }).waitFor();
      if (state === "error") await page.getByText("Model list unavailable: RAW_MODEL_DIRECTORY_ERROR", { exact: true }).waitFor();
      assert.equal(await model.inputValue(), "second-model");
    }
    await page.getByRole("button", { name: "Language Chinese", exact: true }).click();
    assert.equal(await provider.locator('option[value="__inherit__"]').innerText(), "未在 User 中设置");
    assert.equal(await control!.evaluate(node => node.isConnected), true);
    assert.equal(await model.inputValue(), "second-model");
    await page.getByRole("button", { name: "Language English", exact: true }).click();
    await page.getByRole("button", { name: "Inspect calls", exact: true }).click();
    const before = JSON.parse(await page.locator("output").innerText());
    assert.equal(before.reads.length, 1);
    assert.equal(before.writes.length, 0);
    await provider.selectOption("custom");
    await model.selectOption("discovered-model");
    await page.getByRole("button", { name: "Save", exact: true }).click();
    await page.getByRole("button", { name: "Complete write", exact: true }).click();
    await page.waitForFunction(() => document.querySelector("#config-field-model")?.matches(":enabled")
      && (document.querySelector("#config-field-model") as HTMLSelectElement)?.value === "discovered-model");
    await page.getByRole("button", { name: "Inspect calls", exact: true }).click();
    const saved = JSON.parse(await page.locator("output").innerText()).writes[0];
    assert.deepEqual(saved.fields, { model: "discovered-model" });
    assert.equal(saved.target.version, "version-A");
    assert.equal(saved.target.path, "/home/config.toml");
    await model.selectOption("__inherit__");
    await provider.selectOption("__inherit__");
    await page.getByRole("button", { name: "Save", exact: true }).click();
    await page.getByRole("button", { name: "Complete write", exact: true }).click();
    await page.getByRole("button", { name: "Inspect calls", exact: true }).click();
    assert.deepEqual(JSON.parse(await page.locator("output").innerText()).writes[1].fields, { model: null, model_provider: null });
    await page.getByRole("tab", { name: "Current thread context", exact: true }).click();
    await page.waitForFunction(() => document.querySelector("#config-field-model")?.tagName === "INPUT");
    assert.equal(await provider.locator('option[value="__inherit__"]').innerText(), "Use inherited value");
    assert.equal(await provider.isDisabled(), true);

    const unset = await browser.newPage({ locale: "en-US" });
    await unset.goto(`${url}?unsetDefaults=1`);
    await unset.getByRole("button", { name: "Language English", exact: true }).click();
    await unset.getByRole("tab", { name: "User defaults", exact: true }).click();
    const unsetModel = unset.locator("#config-field-model");
    await unsetModel.waitFor();
    await unsetModel.selectOption("__inherit__");
    await unset.locator("#config-field-model_provider").selectOption("__inherit__");
    assert.equal(await unset.getByRole("button", { name: "Save", exact: true }).isDisabled(), true);
  } finally {
    await browser?.close();
    await server.close();
  }
});
