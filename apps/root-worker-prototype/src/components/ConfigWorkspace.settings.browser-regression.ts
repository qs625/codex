import assert from "node:assert/strict";
import test from "node:test";
import { existsSync } from "node:fs";
import { fileURLToPath } from "node:url";
import { chromium } from "playwright";
import { createServer } from "vite";
import { selectUiOption, uiSelectValue } from "../test/playwrightSelect";

test("Providers preserve auth ownership and Application hides Android secrets across navigation", { timeout: 60_000 }, async () => {
  const server = await createServer({ root: fileURLToPath(new URL("../..", import.meta.url)), logLevel: "silent", server: { host: "127.0.0.1", port: 0 } });
  let browser: Awaited<ReturnType<typeof chromium.launch>> | undefined;
  try {
    await server.listen();
    const address = server.httpServer!.address();
    assert.ok(address && typeof address !== "string");
    const executablePath = ["/Applications/Google Chrome.app/Contents/MacOS/Google Chrome", "/usr/bin/google-chrome", "/usr/bin/chromium"].find(existsSync);
    assert.ok(executablePath);
    browser = await chromium.launch({ executablePath, headless: true });
    const page = await browser.newPage({ locale: "en-US", viewport: { width: 1584, height: 993 } });
    await page.goto(`http://127.0.0.1:${address.port}/src/testFixtures/configWorkspaceHarness.html`);
    await page.getByRole("button", { name: "Language English", exact: true }).click();
    await page.getByRole("tab", { name: "Providers", exact: true }).click();
    const selector = page.locator(".config-provider-selector");
    const detail = page.locator(".config-provider-detail");
    const listBox = await selector.boundingBox();
    const detailBox = await detail.boundingBox();
    assert.ok(listBox && detailBox && listBox.x + listBox.width < detailBox.x);
    assert.equal(await page.locator(".config-provider-list .config-workspace-provider-editor").count(), 0);
    assert.equal(await detail.locator(".config-workspace-provider-editor").count(), 1);
    const calls = async () => {
      await page.getByRole("button", { name: "Inspect calls", exact: true }).click();
      return JSON.parse(await page.locator("output").innerText()) as { writes: Array<{ providers: unknown[] }> };
    };
    const waitWrites = async (count: number) => {
      for (let attempt = 0; attempt < 100; attempt++) {
        if ((await calls()).writes.length >= count) return;
        await page.waitForTimeout(50);
      }
      throw new Error(`timed out waiting for ${count} automatic writes`);
    };
    // No save/discard footer or unsaved prompt exists: edits save themselves.
    assert.equal(await page.locator(".config-workspace-footer").count(), 0);
    assert.equal(await page.getByRole("button", { name: "Save", exact: true }).count(), 0);
    assert.equal(await page.getByRole("button", { name: "Discard changes", exact: true }).count(), 0);
    await page.getByRole("button", { name: "Add provider", exact: true }).click();
    assert.equal(await page.locator("#provider-id").evaluate((node) => node === document.activeElement), true);
    await page.getByRole("button", { name: "Add model entry", exact: true }).click();
    const newModel = page.getByLabel("Model entry name", { exact: true });
    await newModel.fill("attached-model");
    assert.equal(await newModel.locator("xpath=ancestor::*[@data-provider][1]").getAttribute("data-provider"), "custom-provider");
    await page.getByRole("button", { name: "Discard new provider", exact: true }).click();
    // The new provider had no Base URL, so it was never written.
    await page.waitForTimeout(700);
    assert.equal((await calls()).writes.length, 0);
    await page.locator('[data-provider-id="custom"] > button.config-provider-option').click();
    await page.locator("#provider-id").fill("renamed-custom");
    await page.locator('[data-provider-id="second"] > button.config-provider-option').click();
    await page.locator(".config-workspace-error .config-link").filter({ hasText: "custom-model" }).click();
    const modelReference = page.getByLabel("Provider for custom-model", { exact: true });
    assert.equal(await modelReference.evaluate((node) => node === document.activeElement), true);
    await page.getByRole("tab", { name: "Models & reasoning", exact: true }).click();
    await page.locator(".config-workspace-error .config-link").filter({ hasText: "custom-model" }).click();
    assert.equal(await modelReference.evaluate((node) => node === document.activeElement), true);
    // The invalid rename is not written; undo restores the original id.
    await page.getByRole("tab", { name: "Providers", exact: true }).click();
    await page.locator('[data-provider-id="custom"] > button.config-provider-option').click();
    await page.getByRole("button", { name: "Undo rename", exact: true }).click();
    await page.waitForTimeout(700);
    assert.equal((await calls()).writes.length, 0);
    // A new provider without a valid Base URL stays a local draft and can be discarded.
    await page.getByRole("button", { name: "Add provider", exact: true }).click();
    await page.locator("#provider-id").fill("draft-only");
    const draftOptionBox = await page.locator('[data-provider-id="draft-only"] button.config-provider-option').boundingBox();
    const openaiOptionBox = await page.locator('[data-provider-id="openai"] button.config-provider-option').boundingBox();
    assert.ok(draftOptionBox && openaiOptionBox);
    assert.ok(Math.abs(draftOptionBox.x - openaiOptionBox.x) <= 1, "draft option starts at the same x");
    assert.ok(Math.abs(draftOptionBox.width - openaiOptionBox.width) <= 1, "draft option has the same width");
    await page.getByRole("tab", { name: "Models & reasoning", exact: true }).click();
    await selectUiOption(page.locator("#config-field-model_provider"), "draft-only");
    await page.getByRole("tab", { name: "Providers", exact: true }).click();
    await page.locator('[data-provider-id="draft-only"] > button.config-provider-option').click();
    await page.getByRole("button", { name: "Discard new provider", exact: true }).click();
    assert.equal(await page.locator("#config-field-model_provider").evaluate((node) => node === document.activeElement), true);
    await page.getByText("Update the references to this provider before discarding it.", { exact: true }).waitFor();
    await page.getByRole("tab", { name: "Models & reasoning", exact: true }).click();
    await selectUiOption(page.locator("#config-field-model_provider"), "custom");
    await page.getByRole("tab", { name: "Providers", exact: true }).click();
    await page.locator('[data-provider-id="draft-only"] > button.config-provider-option').click();
    await page.getByRole("button", { name: "Discard new provider", exact: true }).click();
    assert.equal(await page.locator('[data-provider-id="draft-only"]').count(), 0);
    await page.locator('[data-provider-id="advanced"] > button.config-provider-option').click();
    assert.equal(await page.getByRole("button", { name: "Open source file", exact: true }).count(), 1);
    // Read-only fields stay disabled without the "Advanced or sensitive fields"
    // explanatory copy under the editor or model rows.
    assert.equal(await page.getByText("Advanced or sensitive fields; edit the source file.", { exact: true }).count(), 0);
    assert.equal(await page.locator(".config-workspace-provider-editor > small").count(), 0);
    assert.equal(await page.locator("#provider-id").isDisabled(), true);
    // `wire_api` is a protocol selector, not a secret: an advanced provider
    // (inline token) can still switch it, and the select never shows the
    // "Secrets hidden" placeholder.
    assert.equal(await page.locator("#provider-wireApi").isDisabled(), false);
    assert.equal(await uiSelectValue(page.locator("#provider-wireApi")), "chat_completions");
    await page.locator("#provider-wireApi").click();
    assert.equal(await page.locator('#provider-wireApi-listbox [role="option"]').evaluateAll((nodes) => nodes.some((node) => node.textContent?.includes("Secrets hidden"))), false);
    await page.keyboard.press("Escape");
    assert.equal(await page.locator("#provider-apiKey").isDisabled(), true);
    assert.equal(await page.locator("#provider-apiKey").getAttribute("placeholder"), "Secrets hidden");
    // A non-editable non-secret field still shows its current value while
    // disabled; only the write-only API key field uses "Secrets hidden".
    await page.locator('[data-provider-id="locked"] > button.config-provider-option').click();
    assert.equal(await page.locator("#provider-wireApi").isDisabled(), true);
    assert.equal(await uiSelectValue(page.locator("#provider-wireApi")), "azure_chat_completions");
    assert.equal(await page.locator('#provider-wireApi-listbox').count(), 0);
    assert.equal(await page.locator("#provider-name").inputValue(), "Locked");
    assert.equal(await page.getByText("Advanced or sensitive fields; edit the source file.", { exact: true }).count(), 0);
    await page.locator('[data-provider-id="advanced"] > button.config-provider-option').click();
    // Advanced providers keep their fields read-only, but a user-layer entry
    // can still be removed because removal deletes the whole table entry.
    const advancedRow = page.locator('[data-provider-id="advanced"]');
    const removeAdvanced = advancedRow.getByRole("button", { name: "Remove", exact: true });
    assert.equal(await removeAdvanced.count(), 1);
    assert.equal(await detail.getByRole("button", { name: "Remove", exact: true }).count(), 0);
    assert.equal(await page.locator('[data-provider-id="openai"] .config-provider-delete-button').count(), 0);
    assert.equal(await removeAdvanced.isDisabled(), false);
    await page.mouse.move(0, 0);
    // The selected row owns the highlight (background + left border) and keeps
    // its delete button visible inside that highlighted block.
    const advancedRowStyle = await advancedRow.evaluate((node) => {
      const style = getComputedStyle(node);
      return { background: style.backgroundColor, borderLeft: style.borderLeftColor };
    });
    assert.notEqual(advancedRowStyle.background, "rgba(0, 0, 0, 0)");
    assert.notEqual(advancedRowStyle.borderLeft, "rgba(0, 0, 0, 0)");
    const advancedOptionStyle = await advancedRow.locator("button.config-provider-option").evaluate((node) => getComputedStyle(node).backgroundColor);
    assert.equal(advancedOptionStyle, "rgba(0, 0, 0, 0)");
    await page.waitForFunction(() => {
      const row = document.querySelector('[data-provider-id="advanced"]');
      const button = row?.querySelector(".config-provider-delete-button");
      return Boolean(button) && getComputedStyle(button!).opacity === "1";
    });
    assert.equal(await removeAdvanced.evaluate((node) => getComputedStyle(node).opacity), "1");
    assert.equal(await removeAdvanced.evaluate((node) => getComputedStyle(node).pointerEvents), "auto");
    const advancedOptionBox = await advancedRow.locator("button.config-provider-option").boundingBox();
    const advancedDeleteBox = await removeAdvanced.boundingBox();
    assert.ok(advancedOptionBox && advancedDeleteBox);
    assert.ok(advancedDeleteBox.x >= advancedOptionBox.x + advancedOptionBox.width - 1);
    const builtinRow = page.locator('[data-provider-id="openai"]');
    const builtinOptionBox = await builtinRow.locator("button.config-provider-option").boundingBox();
    assert.ok(builtinOptionBox);
    assert.ok(Math.abs(builtinOptionBox.x - advancedOptionBox.x) <= 1, "built-in option starts at the same x");
    assert.ok(Math.abs(builtinOptionBox.width - advancedOptionBox.width) <= 1, "built-in option has the same width");
    assert.ok(Math.abs((builtinOptionBox.x + builtinOptionBox.width) - (advancedOptionBox.x + advancedOptionBox.width)) <= 1, "built-in option has the same right edge");
    // A non-selected row keeps its delete button hidden until hovered.
    const otherRow = page.locator('[data-provider-id="second"]');
    const otherDelete = otherRow.locator(".config-provider-delete-button");
    await page.waitForTimeout(200);
    assert.equal(await otherDelete.evaluate((node) => getComputedStyle(node).opacity), "0");
    assert.equal(await otherDelete.evaluate((node) => getComputedStyle(node).pointerEvents), "none");
    await otherRow.hover();
    await page.waitForFunction(() => {
      const row = document.querySelector('[data-provider-id="second"]');
      const button = row?.querySelector(".config-provider-delete-button");
      return Boolean(button) && getComputedStyle(button!).opacity === "1";
    });
    assert.equal(await otherDelete.evaluate((node) => getComputedStyle(node).opacity), "1");
    assert.equal(await otherDelete.evaluate((node) => getComputedStyle(node).pointerEvents), "auto");
    // Deleting a provider writes immediately (no pending removal / undo step).
    await advancedRow.hover();
    assert.equal(await removeAdvanced.evaluate((node) => getComputedStyle(node).pointerEvents), "auto");
    await removeAdvanced.click();
    await waitWrites(1);
    assert.deepEqual((await calls()).writes[0]!.providers, [{ originalId: "advanced", value: null }]);
    assert.equal(await page.locator('[data-provider-id="advanced"]').count(), 0);
    assert.equal(await page.getByRole("button", { name: "Undo removal", exact: true }).count(), 0);
    // Renaming a provider saves automatically after the debounce.
    await page.locator('[data-provider-id="locked"] > button.config-provider-option').click();
    await page.locator("#provider-name").fill("Locked rename");
    await waitWrites(2);
    assert.deepEqual((await calls()).writes[1]!.providers, [{ originalId: "locked", value: null, patch: { name: "Locked rename" } }]);
    await page.locator('[data-provider-id="openai"] > button.config-provider-option').click();
    assert.equal(await detail.locator(".config-connections").count(), 1);
    assert.equal(await page.locator(".config-connections").count(), 1);
    assert.equal(await detail.getByRole("button", { name: "Remove", exact: true }).count(), 0);
    const apiKey = page.getByLabel("OpenAI API key", { exact: true });
    await apiKey.fill("unsubmitted-secret");
    await page.locator('[data-provider-id="custom"] > button.config-provider-option').click();
    assert.equal(await apiKey.count(), 0);
    await page.locator('[data-provider-id="openai"] > button.config-provider-option').click();
    assert.equal(await apiKey.inputValue(), "");
    await apiKey.fill("unsubmitted-secret");
    await page.getByRole("tab", { name: "Appearance & language", exact: true }).click();
    await page.getByRole("tab", { name: "Providers", exact: true }).click();
    assert.equal(await apiKey.inputValue(), "");
    await page.getByRole("button", { name: "Device code", exact: true }).click();
    await page.getByText(/FIXTURE-CODE/).waitFor();
    await page.getByRole("tab", { name: "Appearance & language", exact: true }).click();
    await page.getByRole("tab", { name: "Providers", exact: true }).click();
    await page.getByText(/FIXTURE-CODE/).waitFor();
    await page.getByRole("button", { name: "Complete old login", exact: true }).click();
    assert.equal(await page.getByText(/FIXTURE-CODE/).count(), 1);
    await page.getByRole("button", { name: "Toggle cancel failure", exact: true }).click();
    await page.getByRole("button", { name: "Cancel", exact: true }).click();
    await page.getByText("Could not cancel sign-in. Retry cancellation.", { exact: true }).waitFor();
    assert.equal(await page.getByText(/FIXTURE-CODE/).count(), 1);
    assert.doesNotMatch(await page.locator(".config-connections").innerText(), /RAW_SECRET_URL/);
    await page.getByRole("button", { name: "Complete current login", exact: true }).click();
    await page.getByText(/FIXTURE-CODE/).waitFor({ state: "detached" });
    await page.getByRole("tab", { name: "Mobile", exact: true }).click();
    await page.getByLabel("WebSocket endpoint", { exact: true }).fill("ws://example.test/mobile");
    await page.getByLabel("Bearer token", { exact: true }).fill("android-secret");
    assert.equal(await page.locator(".android-connect-qr").count(), 0);
    assert.equal(await page.locator(".android-connect-payload-row code").count(), 0);
    await page.getByRole("button", { name: "Show QR", exact: true }).click();
    await page.locator(".android-connect-qr").waitFor();
    await page.getByRole("tab", { name: "Models & reasoning", exact: true }).click();
    await page.getByRole("tab", { name: "Mobile", exact: true }).click();
    assert.equal(await page.getByLabel("Bearer token", { exact: true }).inputValue(), "android-secret");
    assert.equal(await page.locator(".android-connect-qr").count(), 0);
    for (const width of [923, 410, 390]) {
      await page.setViewportSize({ width, height: 750 });
      assert.equal(await page.locator(".config-workspace-shell").evaluate((node) => node.scrollWidth <= node.clientWidth), true);
      await page.getByRole("tab", { name: "Providers", exact: true }).click();
      if (width <= 410) {
        assert.equal(await page.locator(".config-provider-select").isVisible(), true);
        assert.equal(await page.locator(".config-provider-list").isVisible(), false);
        await selectUiOption(page.locator(".config-provider-select"), "provider:custom");
        assert.equal(await detail.locator("#provider-id").inputValue(), "custom");
        assert.equal(await detail.locator(".config-workspace-provider-editor").count(), 1);
      } else {
        assert.equal(await page.locator(".config-provider-list").isVisible(), true);
        assert.equal(await page.locator(".config-provider-select").isVisible(), false);
      }
      await page.getByRole("tab", { name: "Appearance & language", exact: true }).click();
    }
    await page.getByRole("button", { name: "Open Application settings", exact: true }).click();
    assert.equal(await page.locator("#config-application-heading").evaluate((node) => node === document.activeElement), true);
    await page.keyboard.press("Tab");
    assert.equal(await page.getByLabel("Language", { exact: true }).evaluate((node) => node === document.activeElement), true);
    await page.setViewportSize({ width: 1584, height: 993 });
    await page.reload();
    await page.getByRole("tab", { name: "Providers", exact: true }).click();
    await page.locator('[data-provider-id="openai"] > button.config-provider-option').click();
    await page.getByRole("button", { name: "Toggle login delay", exact: true }).click();
    await page.getByRole("button", { name: "Device code", exact: true }).click();
    await page.getByRole("button", { name: "Account updated", exact: true }).click();
    assert.equal(await page.getByRole("button", { name: "Sign in with ChatGPT", exact: true }).isDisabled(), true);
    assert.equal(await page.getByRole("button", { name: "Device code", exact: true }).isDisabled(), true);
    await page.getByRole("button", { name: "Sign in with ChatGPT", exact: true }).evaluate((node) => (node as HTMLButtonElement).click());
    await page.getByRole("button", { name: "Inspect calls", exact: true }).click();
    assert.equal(JSON.parse(await page.locator("output").innerText()).loginStarts, 1);
    await page.getByRole("button", { name: "Complete login start", exact: true }).click();
    await page.getByText(/FIXTURE-CODE/).waitFor();
    await page.getByRole("button", { name: "Cancel", exact: true }).click();
    await page.getByText(/FIXTURE-CODE/).waitFor({ state: "detached" });
    await page.getByRole("button", { name: "Toggle login delay", exact: true }).click();
    await page.getByRole("button", { name: "Toggle early completion", exact: true }).click();
    await page.getByRole("button", { name: "Toggle account read failure", exact: true }).click();
    await page.getByRole("button", { name: "Device code", exact: true }).click();
    await page.getByText("Could not confirm the account. Retry the account read.", { exact: true }).waitFor();
    assert.equal(await page.getByText(/FIXTURE-CODE/).count(), 1);
    await page.getByRole("button", { name: "Toggle account read failure", exact: true }).click();
    await page.getByRole("button", { name: "Retry account read", exact: true }).click();
    await page.getByText(/FIXTURE-CODE/).waitFor({ state: "detached" });
    await page.getByText("Signed in", { exact: true }).waitFor();
    // The account is now signed in via ChatGPT; switching accounts signs out
    // and immediately starts a fresh ChatGPT browser login. Turn early
    // completion off so the pending browser-signin state is observable.
    await page.getByRole("button", { name: "Toggle early completion", exact: true }).click();
    await page.getByRole("button", { name: "Switch account", exact: true }).click();
    await page.getByText("Complete the browser sign-in window.", { exact: true }).waitFor();
    await page.getByRole("button", { name: "Complete current login", exact: true }).click();
    await page.getByText("Signed in", { exact: true }).waitFor();
    // A failed logout leaves the account signed in and surfaces an error.
    await page.getByRole("button", { name: "Toggle logout failure", exact: true }).click();
    await page.getByRole("button", { name: "Switch account", exact: true }).click();
    await page.getByText("Could not switch accounts. Try again.", { exact: true }).waitFor();
    await page.getByText("Signed in", { exact: true }).waitFor();
    await page.getByRole("button", { name: "Sign out", exact: true }).click();
    await page.getByText("Could not sign out. Try again.", { exact: true }).waitFor();
    await page.getByText("Signed in", { exact: true }).waitFor();
    await page.getByRole("button", { name: "Toggle logout failure", exact: true }).click();
    await page.getByRole("button", { name: "Sign out", exact: true }).click();
    await page.getByText("Not signed in", { exact: true }).waitFor();
    await page.getByRole("button", { name: "Sign in with ChatGPT", exact: true }).waitFor();
    // A rejected login surfaces the server's actionable message instead of the
    // generic failure copy.
    await page.getByRole("button", { name: "Toggle login failure", exact: true }).click();
    await page.getByRole("button", { name: "Sign in with ChatGPT", exact: true }).click();
    await page
      .getByText("ChatGPT login is disabled. Use API key login instead.", { exact: true })
      .waitFor();
    await page.getByRole("button", { name: "Toggle login failure", exact: true }).click();
    // A completed login notification carries the server's failure message;
    // surface it and refresh the account state after clearing pending login.
    await page.getByRole("button", { name: "Device code", exact: true }).click();
    await page.getByText(/FIXTURE-CODE/).waitFor();
    await page.getByRole("button", { name: "Complete current login with error", exact: true }).click();
    await page
      .getByText("ChatGPT login is disabled. Use API key login instead.", { exact: true })
      .waitFor();
    await page.getByText(/FIXTURE-CODE/).waitFor({ state: "detached" });
    assert.equal(await page.getByText("Not signed in", { exact: true }).count(), 1);

    // The embedded provider view is the only production SettingsPanel mount,
    // so it must read config/read itself to honor forced_login_method.
    await page.getByRole("button", { name: "Force API login", exact: true }).click();
    await page.getByRole("tab", { name: "Models & reasoning", exact: true }).click();
    await page.getByRole("tab", { name: "Providers", exact: true }).click();
    await page.getByRole("button", { name: "Sign in with ChatGPT", exact: true }).waitFor({ state: "detached" });
    assert.equal(await page.getByRole("button", { name: "Device code", exact: true }).count(), 0);
    assert.equal(await page.getByLabel("OpenAI API key", { exact: true }).count(), 1);
    await page.getByRole("button", { name: "Force ChatGPT login", exact: true }).click();
    await page.getByRole("tab", { name: "Models & reasoning", exact: true }).click();
    await page.getByRole("tab", { name: "Providers", exact: true }).click();
    await page.getByRole("button", { name: "Sign in with ChatGPT", exact: true }).waitFor();
    assert.equal(await page.getByLabel("OpenAI API key", { exact: true }).count(), 0);
    await page.getByRole("button", { name: "Clear forced login", exact: true }).click();
    await page.getByRole("tab", { name: "Models & reasoning", exact: true }).click();
    await page.getByRole("tab", { name: "Providers", exact: true }).click();
    await page.getByLabel("OpenAI API key", { exact: true }).waitFor();

    // SettingsPanel must stay mounted while Account is open so an in-flight
    // ChatGPT login and its completion listener survive the tab switch.
    await page.getByRole("button", { name: "Sign in with ChatGPT", exact: true }).click();
    await page.getByText("Complete the browser sign-in window.", { exact: true }).waitFor();
    await page.getByRole("tab", { name: "Cloud account", exact: true }).click();
    await page.getByRole("heading", { name: "Cloud account", exact: true }).waitFor();
    assert.equal(await page.locator(".config-connections").count(), 0);
    await page.getByRole("tab", { name: "Providers", exact: true }).click();
    await page.getByText("Complete the browser sign-in window.", { exact: true }).waitFor();
    await page.getByRole("tab", { name: "Cloud account", exact: true }).click();
    await page.getByRole("button", { name: "Complete current login", exact: true }).click();
    await page.getByRole("tab", { name: "Providers", exact: true }).click();
    await page.getByText("Signed in", { exact: true }).waitFor();
    assert.equal(await page.getByText("Complete the browser sign-in window.", { exact: true }).count(), 0);
  } finally { await browser?.close(); await server.close(); }
});
