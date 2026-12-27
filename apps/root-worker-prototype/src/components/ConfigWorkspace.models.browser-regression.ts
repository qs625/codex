import assert from "node:assert/strict";
import { existsSync } from "node:fs";
import { fileURLToPath } from "node:url";
import test from "node:test";
import { chromium, type Page } from "playwright";
import { createServer } from "vite";
import { selectUiOption, uiSelectValue } from "../test/playwrightSelect";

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
    assert.equal(await model.evaluate(node => node.tagName), "BUTTON");
    assert.equal(await uiSelectValue(model), "model-A");
    assert.equal(await model.locator(".ui-select__value").innerText(), "model-A · current/custom");
    await provider.click();
    assert.equal(await page.locator('#config-field-model_provider-listbox [data-value="__inherit__"] > span:first-child').innerText(), "Not set in User");
    await page.keyboard.press("Escape");
    assert.equal(await imageProvider.evaluate(node => node.tagName), "BUTTON");
    await imageProvider.click();
    assert.equal(await page.locator('#config-field-image_provider-listbox [data-value="__inherit__"] > span:first-child').innerText(), "Not set in User");
    assert.equal(await page.locator('#config-field-image_provider-listbox [data-value="custom"] > span:first-child').innerText(), "Custom Provider · custom");
    assert.equal(await page.locator('#config-field-image_provider-listbox [data-value="second"] > span:first-child').innerText(), "Second Provider · second");
    await page.keyboard.press("Escape");
    assert.equal(await uiSelectValue(imageProvider), "__inherit__");
    const control = await model.elementHandle();
    const custom = await model.locator('[data-value="model-A"]').count();
    await selectUiOption(provider, "second");
    assert.equal(await uiSelectValue(model), "model-A");
    await model.click();
    assert.equal(await page.locator('#config-field-model-listbox [data-value="discovered-model"]').count(), 0);
    assert.equal(await page.locator('#config-field-model-listbox [data-value="second-model"]').count(), 1);
    await page.keyboard.press("Escape");
    assert.equal(custom, 0);
    await selectUiOption(model, "second-model");
    await selectUiOption(provider, "__inherit__");
    await model.click();
    assert.equal(await page.locator('#config-field-model-listbox [data-value="shared-model"]').count(), 1);
    assert.match(await page.locator('#config-field-model-listbox [data-value="shared-model"]').innerText(), /custom.*second/);
    await page.keyboard.press("Escape");
    for (const state of ["loading", "empty", "error", "ready"]) {
      await page.getByRole("button", { name: `Model catalog ${state}`, exact: true }).click();
      if (state === "loading") await page.getByText("Loading models… Current value is kept.", { exact: true }).waitFor();
      if (state === "empty") await page.getByText("No models listed for this Provider. Current value is kept.", { exact: true }).waitFor();
      if (state === "error") await page.getByText("Model list unavailable: RAW_MODEL_DIRECTORY_ERROR", { exact: true }).waitFor();
      assert.equal(await uiSelectValue(model), "second-model");
    }
    await page.getByRole("button", { name: "Language Chinese", exact: true }).click();
    await provider.click();
    assert.equal(await page.locator('#config-field-model_provider-listbox [data-value="__inherit__"] > span:first-child').innerText(), "未在 User 中设置");
    await page.keyboard.press("Escape");
    assert.equal(await control!.evaluate(node => node.isConnected), true);
    assert.equal(await uiSelectValue(model), "second-model");
    await page.getByRole("button", { name: "Language English", exact: true }).click();
    await page.getByRole("button", { name: "Inspect calls", exact: true }).click();
    const before = JSON.parse(await page.locator("output").innerText());
    assert.equal(before.reads.length, 1);
    assert.equal(before.writes.length, 0);
    await selectUiOption(provider, "custom");
    await selectUiOption(model, "discovered-model");
    await waitForWrites(page, 1);
    await page.waitForFunction(() => document.querySelector("#config-field-model")?.matches(":enabled")
      && (document.querySelector("#config-field-model") as HTMLElement)?.dataset.value === "discovered-model");
    const saved = (await writes(page)).writes[0]!;
    assert.deepEqual(saved.fields, { model: "discovered-model" });
    assert.equal(saved.target.version, "version-A");
    assert.equal(saved.target.path, "/home/config.toml");
    await selectUiOption(model, "__inherit__");
    await selectUiOption(provider, "__inherit__");
    await selectUiOption(imageProvider, "second");
    await waitForWrites(page, 2);
    assert.deepEqual((await writes(page)).writes[1]!.fields, { model: null, model_provider: null, image_provider: "second" });
    await selectUiOption(imageProvider, "__inherit__");
    await waitForWrites(page, 3);
    assert.deepEqual((await writes(page)).writes[2]!.fields, { image_provider: null });
    await page.getByRole("button", { name: "Open thread config", exact: true }).click();
    await page.waitForFunction(() => document.querySelector("#config-field-model")?.tagName === "INPUT");
    assert.equal(await uiSelectValue(provider), "openai");
    assert.equal(await provider.isDisabled(), true);
    assert.equal(await imageProvider.isDisabled(), true);
    assert.equal(await uiSelectValue(imageProvider), "__inherit__");

    const unset = await browser.newPage({ locale: "en-US" });
    await unset.goto(`${url}?unsetDefaults=1`);
    await unset.getByRole("button", { name: "Language English", exact: true }).click();
    const unsetModel = unset.locator("#config-field-model");
    await unsetModel.waitFor();
    await selectUiOption(unsetModel, "__inherit__");
    await selectUiOption(unset.locator("#config-field-model_provider"), "__inherit__");
    // The fields are already at their inherited values: no write is scheduled.
    await unset.waitForTimeout(700);
    assert.equal((await writes(unset)).writes.length, 0);

    const legacy = await browser.newPage({ locale: "en-US" });
    await legacy.goto(`${url}?noDefaults=1`);
    await legacy.getByRole("button", { name: "Language English", exact: true }).click();
    await legacy.locator("#config-field-model_provider").waitFor();
    assert.equal(await uiSelectValue(legacy.locator("#config-field-model_provider")), "custom");
    await legacy.getByRole("tab", { name: "Execution & safety", exact: true }).click();
    const legacyApproval = legacy.locator("#config-field-approval_policy");
    assert.equal(await uiSelectValue(legacyApproval), "__inherit__");
    await legacyApproval.click();
    assert.equal(await legacy.locator('#config-field-approval_policy-listbox [data-value="on-request"] > span:first-child').innerText(), "on-request");
    await legacy.keyboard.press("Escape");
    assert.equal(await legacy.getByRole("button", { name: "Remove override", exact: true }).count(), 0);

    const defaults = await browser.newPage({ locale: "en-US" });
    await defaults.goto(url);
    await defaults.getByRole("button", { name: "Language English", exact: true }).click();
    await defaults.locator("#config-field-model_provider").waitFor();
    assert.equal(await defaults.getByRole("button", { name: "Remove override", exact: true }).count(), 0);
    await defaults.getByRole("tab", { name: "Execution & safety", exact: true }).click();
    const approval = defaults.locator("#config-field-approval_policy");
    assert.equal(await uiSelectValue(approval), "on-request");
    await approval.click();
    assert.equal(await defaults.locator('#config-field-approval_policy-listbox [data-value="on-request"] > span:first-child').innerText(), "on-request (default)");
    await defaults.keyboard.press("Escape");
    await defaults.getByRole("button", { name: "Language Chinese", exact: true }).click();
    await approval.click();
    assert.equal(await defaults.locator('#config-field-approval_policy-listbox [data-value="on-request"] > span:first-child').innerText(), "on-request（默认）");
    await defaults.keyboard.press("Escape");

    const image = await browser.newPage({ locale: "en-US" });
    await image.goto(`${url}?imageProvider=1`);
    await image.getByRole("button", { name: "Language English", exact: true }).click();
    const imageProviderSelect = image.locator("#config-field-image_provider");
    await imageProviderSelect.waitFor();
    assert.equal(await uiSelectValue(imageProviderSelect), "second");
    await image.getByRole("tab", { name: "Providers", exact: true }).click();
    await image.locator('[data-provider-id="second"] > button.config-provider-option').click();
    await image.locator("#provider-id").fill("second-renamed");
    await image.getByRole("tab", { name: "Models & reasoning", exact: true }).click();
    assert.equal(await imageProviderSelect.getAttribute("aria-invalid"), "true");
    const imageReferenceId = await imageProviderSelect.getAttribute("aria-describedby");
    assert.ok(imageReferenceId);
    assert.match(await image.locator("#config-image-provider-reference-error").innerText(), /second/);
    assert.equal(await image.locator("#config-image-provider-reference-error").getAttribute("id"), imageReferenceId);
    await image.getByRole("tab", { name: "Providers", exact: true }).click();
    await image.getByRole("button", { name: "Undo rename", exact: true }).click();
    await image.getByRole("tab", { name: "Models & reasoning", exact: true }).click();
    await selectUiOption(imageProviderSelect, "__inherit__");
    await waitForWrites(image, 1);
    await image.locator("#config-field-image_provider").waitFor();
    assert.deepEqual((await writes(image)).writes[0]!.fields, { image_provider: null });
  } finally {
    await browser?.close();
    await server.close();
  }
});
