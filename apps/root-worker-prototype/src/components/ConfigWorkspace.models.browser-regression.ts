import assert from "node:assert/strict";
import { existsSync } from "node:fs";
import { fileURLToPath } from "node:url";
import test from "node:test";
import { chromium, type Page } from "playwright";
import { createServer } from "vite";

async function writes(page: Page) {
  await page.getByRole("button", { name: "Inspect calls", exact: true }).click();
  return JSON.parse(await page.locator("output").innerText()) as { writes: Array<{ fields: Record<string, unknown>; target: { version: string; path: string } }> };
}

async function waitForWrites(page: Page, count: number) {
  for (let attempt = 0; attempt < 100; attempt++) {
    if ((await writes(page)).writes.length >= count) return;
    await page.waitForTimeout(50);
  }
  throw new Error(`timed out waiting for ${count} automatic writes`);
}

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
    const imageProvider = page.locator("#config-field-image_provider");
    await model.waitFor();
    assert.equal(await model.evaluate(node => node.tagName), "SELECT");
    assert.equal(await model.inputValue(), "model-A");
    assert.equal(await provider.locator('option[value="__inherit__"]').innerText(), "Not set in User");
    assert.equal(await imageProvider.evaluate(node => node.tagName), "SELECT");
    assert.equal(await imageProvider.locator('option[value="__inherit__"]').innerText(), "Not set in User");
    assert.equal(await imageProvider.locator('option[value="custom"]').innerText(), "Custom Provider · custom");
    assert.equal(await imageProvider.locator('option[value="second"]').innerText(), "Second Provider · second");
    assert.equal(await imageProvider.inputValue(), "__inherit__");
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
    await waitForWrites(page, 1);
    await page.waitForFunction(() => document.querySelector("#config-field-model")?.matches(":enabled")
      && (document.querySelector("#config-field-model") as HTMLSelectElement)?.value === "discovered-model");
    const saved = (await writes(page)).writes[0]!;
    assert.deepEqual(saved.fields, { model: "discovered-model" });
    assert.equal(saved.target.version, "version-A");
    assert.equal(saved.target.path, "/home/config.toml");
    await model.selectOption("__inherit__");
    await provider.selectOption("__inherit__");
    await imageProvider.selectOption("second");
    await waitForWrites(page, 2);
    assert.deepEqual((await writes(page)).writes[1]!.fields, { model: null, model_provider: null, image_provider: "second" });
    await imageProvider.selectOption("__inherit__");
    await waitForWrites(page, 3);
    assert.deepEqual((await writes(page)).writes[2]!.fields, { image_provider: null });
    await page.getByRole("tab", { name: "Current thread context", exact: true }).click();
    await page.waitForFunction(() => document.querySelector("#config-field-model")?.tagName === "INPUT");
    assert.equal(await provider.locator('option[value="__inherit__"]').innerText(), "Use inherited value");
    assert.equal(await provider.isDisabled(), true);
    assert.equal(await imageProvider.isDisabled(), true);
    assert.equal(await imageProvider.locator('option[value="__inherit__"]').innerText(), "Use inherited value");

    const unset = await browser.newPage({ locale: "en-US" });
    await unset.goto(`${url}?unsetDefaults=1`);
    await unset.getByRole("button", { name: "Language English", exact: true }).click();
    await unset.getByRole("tab", { name: "User defaults", exact: true }).click();
    const unsetModel = unset.locator("#config-field-model");
    await unsetModel.waitFor();
    await unsetModel.selectOption("__inherit__");
    await unset.locator("#config-field-model_provider").selectOption("__inherit__");
    // The fields are already at their inherited values: no write is scheduled.
    await unset.waitForTimeout(700);
    assert.equal((await writes(unset)).writes.length, 0);

    const legacy = await browser.newPage({ locale: "en-US" });
    await legacy.goto(`${url}?noDefaults=1`);
    await legacy.getByRole("button", { name: "Language English", exact: true }).click();
    await legacy.locator("#config-field-model_provider").waitFor();
    assert.equal(await legacy.locator("#config-field-model_provider").inputValue(), "custom");
    const legacyApproval = legacy.locator("#config-field-approval_policy");
    await legacyApproval.locator("xpath=ancestor::details").locator("summary").click();
    assert.equal(await legacyApproval.inputValue(), "__inherit__");
    assert.equal(await legacyApproval.locator('option[value="on-request"]').innerText(), "on-request");
    assert.equal(await legacy.getByRole("button", { name: "Remove override", exact: true }).count(), 0);

    const defaults = await browser.newPage({ locale: "en-US" });
    await defaults.goto(url);
    await defaults.getByRole("button", { name: "Language English", exact: true }).click();
    await defaults.locator("#config-field-model_provider").waitFor();
    assert.equal(await defaults.getByRole("button", { name: "Remove override", exact: true }).count(), 0);
    const approval = defaults.locator("#config-field-approval_policy");
    await approval.locator("xpath=ancestor::details").locator("summary").click();
    assert.equal(await approval.inputValue(), "on-request");
    assert.equal(await approval.locator('option[value="on-request"]').innerText(), "on-request (default)");
    await defaults.getByRole("button", { name: "Language Chinese", exact: true }).click();
    assert.equal(await approval.locator('option[value="on-request"]').innerText(), "on-request（默认）");

    const image = await browser.newPage({ locale: "en-US" });
    await image.goto(`${url}?imageProvider=1`);
    await image.getByRole("button", { name: "Language English", exact: true }).click();
    const imageProviderSelect = image.locator("#config-field-image_provider");
    await imageProviderSelect.waitFor();
    assert.equal(await imageProviderSelect.inputValue(), "second");
    await image.getByRole("tab", { name: "Providers", exact: true }).click();
    await image.locator('[data-provider-id="second"] > button.config-provider-option').click();
    await image.locator("#provider-id").fill("second-renamed");
    await image.getByRole("tab", { name: "Config", exact: true }).click();
    assert.equal(await imageProviderSelect.getAttribute("aria-invalid"), "true");
    const imageReferenceId = await imageProviderSelect.getAttribute("aria-describedby");
    assert.ok(imageReferenceId);
    assert.match(await image.locator("#config-image-provider-reference-error").innerText(), /second/);
    assert.equal(await image.locator("#config-image-provider-reference-error").getAttribute("id"), imageReferenceId);
    await image.getByRole("tab", { name: "Providers", exact: true }).click();
    await image.getByRole("button", { name: "Undo rename", exact: true }).click();
    await image.getByRole("tab", { name: "Config", exact: true }).click();
    await imageProviderSelect.selectOption("__inherit__");
    await waitForWrites(image, 1);
    await image.locator("#config-field-image_provider").waitFor();
    assert.deepEqual((await writes(image)).writes[0]!.fields, { image_provider: null });
  } finally {
    await browser?.close();
    await server.close();
  }
});
