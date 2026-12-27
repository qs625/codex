import assert from "node:assert/strict";
import { existsSync } from "node:fs";
import { fileURLToPath } from "node:url";
import test from "node:test";
import { chromium, type Browser } from "playwright";
import { createServer, type ViteDevServer } from "vite";
import { selectUiOption, uiSelectValue } from "../test/playwrightSelect";

test("Config keeps the original draft through context changes, conflict and readback failure", { timeout: 90_000 }, async () => {
  let server: ViteDevServer | null = null;
  let browser: Browser | null = null;
  try {
    server = await createServer({
      root: fileURLToPath(new URL("../..", import.meta.url)),
      logLevel: "silent", server: { host: "127.0.0.1", port: 0 },
    });
    await server.listen();
    const address = server.httpServer?.address();
    assert.ok(address && typeof address !== "string");
    const executablePath = [
      "/Applications/Google Chrome.app/Contents/MacOS/Google Chrome",
      "/usr/bin/google-chrome", "/usr/bin/chromium",
    ].find(existsSync);
    assert.ok(executablePath, "Chrome executable required");
    browser = await chromium.launch({ executablePath, headless: true });
    const page = await browser.newPage({ viewport: { width: 1000, height: 800 } });
    const pageErrors: string[] = [];
    page.on("pageerror", (error) => pageErrors.push(error.message));
    await page.goto(`http://127.0.0.1:${address.port}/src/testFixtures/configWorkspaceHarness.html`);
    await page.getByRole("button", { name: "Language English", exact: true }).click();
    const model = page.locator("#config-field-model");
    await model.waitFor();
    assert.match(await page.locator(".config-workspace-header").innerText(), /Local defaults/);
    assert.match(await page.locator(".config-workspace-target").innerText(), /Target: \/home\/config.toml/);
    assert.doesNotMatch(await page.locator(".config-workspace-target").innerText(), /Shared file/);
    await page.getByRole("button", { name: "Delay next read", exact: true }).click();
    await page.getByRole("button", { name: "Select B", exact: true }).click();
    await page.getByRole("button", { name: "Select A", exact: true }).click();
    await page.waitForFunction(() => !(document.querySelector("#config-field-model") as HTMLButtonElement)?.disabled
      && (document.querySelector("#config-field-model") as HTMLElement)?.dataset.value === "model-A");
    await page.getByRole("button", { name: "Complete read", exact: true }).click();
    // Consume browser tasks after the deferred late B response is resolved.
    await page.evaluate(() => new Promise<void>((resolve) => requestAnimationFrame(() => requestAnimationFrame(() => resolve()))));
    assert.equal(await uiSelectValue(model), "model-A");
    const calls = async () => {
      await page.getByRole("button", { name: "Inspect calls", exact: true }).click();
      return JSON.parse(await page.locator("output").innerText()) as {
        reads: Array<{ threadId: string | null }>;
        writes: Array<{ fields: Record<string, unknown>; context: { threadId: string | null }; target: { version: string } }>;
      };
    };
    const waitWrites = async (count: number) => {
      for (let attempt = 0; attempt < 100; attempt++) {
        if ((await calls()).writes.length >= count) return;
        await page.waitForTimeout(50);
      }
      throw new Error(`timed out waiting for ${count} automatic writes`);
    };
    // No save/discard footer or unsaved prompt exists any more.
    assert.equal(await page.locator(".config-workspace-footer").count(), 0);
    assert.equal(await page.getByRole("button", { name: "Save", exact: true }).count(), 0);
    assert.equal(await page.getByRole("button", { name: "Discard changes", exact: true }).count(), 0);

    // A change is written automatically after a short debounce, then read back.
    await selectUiOption(model, "discard-A");
    await waitWrites(1);
    const firstWrite = (await calls()).writes[0]!;
    assert.deepEqual(firstWrite.fields, { model: "discard-A" });
    assert.equal(firstWrite.context.threadId, "A");
    assert.equal(firstWrite.target.version, "version-A");
    await page.waitForFunction(() => (document.querySelector("#config-field-model") as HTMLElement)?.dataset.value === "discard-A");
    assert.equal(await page.getByRole("alertdialog").count(), 0);

    // Switching thread while an edit is pending flushes the write, then loads B.
    await selectUiOption(model, "draft-A");
    await page.getByRole("button", { name: "Select B", exact: true }).click();
    await page.waitForFunction(() => (document.querySelector("#config-field-model") as HTMLElement)?.dataset.value === "model-B");
    assert.equal((await calls()).writes.length, 2);
    assert.deepEqual((await calls()).writes[1]!.fields, { model: "draft-A" });
    assert.equal(await page.getByRole("alertdialog").count(), 0);
    await page.getByRole("button", { name: "Select A", exact: true }).click();
    await page.waitForFunction(() => (document.querySelector("#config-field-model") as HTMLElement)?.dataset.value === "draft-A");

    // Leaving a section right after an edit saves it before the section changes.
    await selectUiOption(model, "__inherit__");
    await page.getByRole("tab", { name: "Instructions", exact: true }).click();
    await page.getByRole("heading", { name: "First source", exact: true }).waitFor();
    assert.equal((await calls()).writes.length, 3);
    assert.deepEqual((await calls()).writes[2]!.fields, { model: null });
    assert.equal(await page.getByRole("alertdialog").count(), 0);

    // Resource selection owns its preview, including late completion and retry.
    await page.getByRole("heading", { name: "First source", exact: true }).waitFor();
    assert.match(await page.locator(".config-workspace-header").innerText(), /Local defaults/);
    assert.equal(await page.getByLabel("Sources", { exact: true }).innerText(), "Sources\n/home/instructions");
    assert.doesNotMatch(await page.getByLabel("Selected source preview").innerText(), /\/home\/instructions\/first.md/);
    assert.equal(await page.getByRole("button", { name: "Copy path", exact: true }).count(), 0);
    assert.equal(await page.locator(".config-resource-row button button").count(), 0);
    assert.equal(await page.locator(".config-resource-row").getByRole("button", { name: "Open file", exact: true }).count(), 0);
    assert.doesNotMatch(await page.locator(".config-resource-list").innerText(), /Present/);
    assert.equal(await page.locator(".config-resource-row").count(), 2);
    assert.deepEqual(await page.locator(".config-resource-select").evaluateAll((nodes) => nodes.map((node) => {
      const style = getComputedStyle(node);
      return [style.backgroundColor, style.borderRadius, style.boxShadow, style.padding];
    })), [
      ["rgba(28, 25, 23, 0.075)", "6px", "none", "9px 8px"],
      ["rgba(0, 0, 0, 0)", "6px", "none", "9px 8px"],
    ]);
    // `.ui-btn` centers inline-flex content; these grid rows must override that
    // so the name/path labels start at the row's left padding instead of the
    // center of a max-content track.
    const resourceAlignment = await page.locator(".config-resource-select").first().evaluate((node) => {
      const row = node.getBoundingClientRect();
      const strong = node.querySelector("strong")!.getBoundingClientRect();
      const small = node.querySelector("small")!.getBoundingClientRect();
      const style = getComputedStyle(node);
      return {
        justify: style.justifyContent,
        strongOffset: strong.left - row.left,
        smallOffset: small.left - row.left,
        strongWidth: strong.width,
        rowWidth: row.width,
      };
    });
    assert.equal(resourceAlignment.justify, "start");
    assert.ok(resourceAlignment.strongOffset <= 8.5, `skill label hugs the row's 8px left padding, got ${resourceAlignment.strongOffset}`);
    assert.ok(resourceAlignment.smallOffset <= 8.5, `skill path hugs the row's 8px left padding, got ${resourceAlignment.smallOffset}`);
    assert.ok(resourceAlignment.strongWidth > resourceAlignment.rowWidth - 30, "skill label fills the row instead of collapsing to max-content");
    assert.doesNotMatch(await page.locator(".config-resources").innerText(), /Read-only disk preview|Running thread loaded|Discovery sources & limitations|historical injection|Disk discovery/);
    assert.match(await page.locator(".config-workspace-target").innerText(), /Target: \/home\/config.toml/);
    assert.equal(await page.locator(".config-workspace-footer").count(), 0);
    await page.getByRole("button", { name: "Delay next resource", exact: true }).click();
    await page.getByRole("button", { name: /instructions second/ }).click();
    assert.equal(await page.locator(".config-resource-open").count(), 0);
    await page.getByRole("button", { name: /instructions first/ }).click();
    await page.getByRole("heading", { name: "First source", exact: true }).waitFor();
    await page.getByRole("button", { name: "Complete resource", exact: true }).click();
    await page.evaluate(() => new Promise<void>((resolve) => requestAnimationFrame(() => requestAnimationFrame(() => resolve()))));
    assert.equal(await page.getByRole("heading", { name: "Second source", exact: true }).count(), 0);
    await page.getByRole("button", { name: "Toggle resource failure", exact: true }).click();
    await page.getByRole("button", { name: /instructions second/ }).click();
    await page.getByRole("button", { name: "Retry source read", exact: true }).waitFor();
    assert.equal(await page.locator(".config-resource-open").count(), 0);
    await page.getByRole("button", { name: "Toggle resource failure", exact: true }).click();
    await page.getByRole("button", { name: "Retry source read", exact: true }).click();
    await page.getByRole("heading", { name: "Second source", exact: true }).waitFor();
    assert.equal(await page.getByRole("button", { name: /instructions second/ }).getAttribute("aria-pressed"), "true");
    await page.getByRole("tab", { name: "Skills", exact: true }).click();
    await page.getByRole("heading", { name: "First source", exact: true }).waitFor();
    await page.getByRole("button", { name: /skills first/ }).focus();
    await page.keyboard.press("ArrowDown");
    await page.getByRole("heading", { name: "Second source", exact: true }).waitFor();
    assert.equal(await page.getByRole("button", { name: /skills second/ }).getAttribute("aria-pressed"), "true");
    assert.equal(await page.getByRole("button", { name: /skills second/ }).evaluate((node) => node === document.activeElement), true);
    await page.keyboard.press("Home");
    await page.keyboard.press("Space");
    assert.equal(await page.getByRole("button", { name: /skills first/ }).getAttribute("aria-pressed"), "true");
    assert.equal(await page.getByRole("button", { name: /skills first/ }).evaluate((node) => node === document.activeElement), true);
    await page.keyboard.press("ArrowUp");
    assert.equal(await page.getByRole("button", { name: /skills second/ }).evaluate((node) => node === document.activeElement), true);
    await page.keyboard.press("End");
    await page.keyboard.press("Enter");
    assert.equal(await page.getByRole("button", { name: /skills second/ }).getAttribute("aria-pressed"), "true");
    await page.getByRole("tab", { name: "Models & reasoning", exact: true }).click();
    await page.setViewportSize({ width: 1728, height: 1085 });
    await page.getByRole("button", { name: "Pane 410", exact: true }).click();
    await page.waitForFunction(() => document.querySelector('[aria-label="Configuration sections"]')?.getAttribute("aria-orientation") === "horizontal");
    assert.equal(await page.locator(".config-workspace-shell").evaluate((element) => element.scrollWidth <= element.clientWidth), true);
    await page.getByRole("button", { name: "Pane full", exact: true }).click();
    await page.getByRole("tab", { name: "Providers", exact: true }).click();
    await page.locator('[data-provider-id="custom"] > button.config-provider-option').click();
    const providerAlignment = await page.locator('[data-provider-id="custom"] > button.config-provider-option').evaluate((node) => {
      const row = node.getBoundingClientRect();
      const strong = node.querySelector("strong")!.getBoundingClientRect();
      const small = node.querySelector("small")!.getBoundingClientRect();
      const style = getComputedStyle(node);
      return {
        justify: style.justifyContent,
        strongOffset: strong.left - row.left,
        smallOffset: small.left - row.left,
        strongWidth: strong.width,
        rowWidth: row.width,
      };
    });
    assert.equal(providerAlignment.justify, "start");
    assert.ok(providerAlignment.strongOffset <= 12.5, `provider name hugs the row's 12px left padding, got ${providerAlignment.strongOffset}`);
    assert.ok(providerAlignment.smallOffset <= 12.5, `provider source hugs the row's 12px left padding, got ${providerAlignment.smallOffset}`);
    assert.ok(providerAlignment.strongWidth > providerAlignment.rowWidth - 30, "provider label fills the row instead of collapsing to max-content");
    // Every retry input (including the stacked stream idle timeout) keeps the
    // same 160px width.
    const retryWidths = await page.locator(".config-provider-retry-control .ui-input").evaluateAll((nodes) =>
      nodes.map((node) => node.getBoundingClientRect().width));
    assert.equal(retryWidths.length, 5);
    for (const width of retryWidths) assert.ok(Math.abs(width - 160) <= 1, `retry input width is 160px, got ${width}`);
    await page.getByLabel("Provider ID / reference key", { exact: true }).fill("renamed");
    await page.getByLabel("Display name", { exact: true }).fill("Retained name");
    const explanations = /Saved defaults do not change|Disk preview basis|Read-only disk preview|Running thread loaded|Discovery sources & limitations|historical injection|does not prove|Variable name only|References are not changed automatically/;
    assert.doesNotMatch(await page.locator(".config-workspace-provider-editor").innerText(), explanations);
    assert.equal(await page.getByLabel("Provider for custom-model", { exact: true }).getAttribute("aria-invalid"), "true");
    await page.getByRole("tab", { name: "Models & reasoning", exact: true }).click();
    assert.equal(await page.getByLabel("Default provider", { exact: true }).getAttribute("aria-invalid"), "true");
    assert.ok(await page.getByLabel("Default provider", { exact: true }).getAttribute("aria-describedby"));
    await page.getByRole("tab", { name: "Providers", exact: true }).click();
    assert.equal(await page.getByRole("alertdialog").count(), 0);
    // An invalid draft (renamed provider still referenced) is never written.
    await page.waitForTimeout(700);
    assert.equal((await calls()).writes.length, 3);
    await page.locator('[data-provider-id="second"] > button.config-provider-option').click();
    await page.getByLabel("Display name", { exact: true }).fill("Second retained name");
    await page.locator('[data-provider-id="custom"] > button.config-provider-option').click();
    await page.getByRole("button", { name: "Undo rename", exact: true }).click();
    await page.locator('[data-provider-id="custom"] > button.config-provider-option').click();
    assert.equal(await page.getByLabel("Display name", { exact: true }).inputValue(), "Retained name");
    assert.equal(await page.getByLabel("Provider ID / reference key", { exact: true }).inputValue(), "custom");

    // Conflict keeps the draft and pauses saving until the user reloads.
    await page.getByRole("tab", { name: "Models & reasoning", exact: true }).click();
    await selectUiOption(model, "draft-C");
    await page.getByRole("button", { name: "Toggle conflict", exact: true }).click();
    await page.locator(".config-workspace-conflict").waitFor();
    await page.getByRole("button", { name: "Language Chinese", exact: true }).click();
    await page.getByRole("button", { name: "重新加载", exact: true }).waitFor();
    await page.getByRole("button", { name: "Language English", exact: true }).click();
    assert.equal(await uiSelectValue(model), "draft-C");
    assert.equal(await model.isDisabled(), true);
    assert.equal(await page.getByRole("tab", { name: "Providers", exact: true }).isDisabled(), true);
    await page.getByRole("button", { name: "Toggle read failure", exact: true }).click();
    await page.getByRole("button", { name: "Reload", exact: true }).click();
    await page.getByText("Fixture read failed", { exact: true }).waitFor();
    assert.equal(await uiSelectValue(model), "draft-C");
    await page.getByRole("button", { name: "Toggle read failure", exact: true }).click();
    await page.getByRole("button", { name: "Retry read", exact: true }).click();
    // The earlier `__inherit__` write removed `model`, so the reloaded baseline
    // shows the inherited (unset) value rather than the stale draft.
    await page.waitForFunction(() => (document.querySelector("#config-field-model") as HTMLElement)?.dataset.value === "__inherit__");
    await page.getByRole("button", { name: "Toggle conflict", exact: true }).click();

    // A write whose readback fails surfaces the retry-read action without re-writing.
    await selectUiOption(model, "saved-C");
    await page.getByRole("button", { name: "Toggle read failure", exact: true }).click();
    await page.getByRole("button", { name: "Retry read only", exact: true }).waitFor();
    await page.getByRole("button", { name: "Language Chinese", exact: true }).click();
    await page.getByRole("button", { name: "仅重试读取", exact: true }).waitFor();
    await page.getByRole("button", { name: "Language English", exact: true }).click();
    const beforeRetry = (await calls()).writes.length;
    await page.getByRole("button", { name: "Toggle read failure", exact: true }).click();
    await page.getByRole("button", { name: "Retry read only", exact: true }).click();
    await page.waitForFunction(() => (document.querySelector("#config-field-model") as HTMLElement)?.dataset.value === "saved-C");
    assert.equal((await calls()).writes.length, beforeRetry);

    // Leaving the section right after an edit saves it before the section changes.
    await selectUiOption(model, "section-save");
    await page.getByRole("tab", { name: "Compact", exact: true }).click();
    await page.getByText("Fixture compact preview", { exact: true }).waitFor();
    assert.equal(await page.getByRole("alertdialog").count(), 0);
    assert.doesNotMatch(await page.locator(".config-workspace-resource").innerText(), /does not prove|Running thread Compact source|disk preview/);
    assert.deepEqual((await calls()).writes.at(-1)!.fields, { model: "section-save" });
    await page.getByRole("tab", { name: "Models & reasoning", exact: true }).click();
    await page.setViewportSize({ width: 390, height: 750 });
    assert.equal(await page.evaluate(() => document.documentElement.scrollWidth <= innerWidth), true);
    const root = await page.locator(".config-workspace").boundingBox();
    assert.ok(root && root.width === 390);
    // Closing the panel flushes the last edit and closes without a prompt.
    await selectUiOption(model, "close-draft");
    await page.getByRole("button", { name: "Close Config", exact: true }).click();
    await page.getByText("Config closed", { exact: true }).waitFor();
    assert.equal(await page.getByRole("alertdialog").count(), 0);
    assert.deepEqual((await calls()).writes.at(-1)!.fields, { model: "close-draft" });
    await page.goto(`http://127.0.0.1:${address.port}/src/testFixtures/configWorkspaceHarness.html?longResources=1`);
    for (const size of [{ width: 1000, height: 800 }, { width: 410, height: 750 }, { width: 390, height: 750 }]) {
      await page.setViewportSize(size);
      for (const sectionName of ["Skills", "Instructions"]) {
        await page.getByRole("tab", { name: sectionName, exact: true }).click();
        await page.getByRole("heading", { name: "First source", exact: true }).waitFor();
        const list = page.locator(".config-resource-list");
        const detail = page.locator(".config-resource-detail");
        await list.evaluate((element) => { element.scrollTop = 0; });
        await detail.evaluate((element) => { element.scrollTop = 0; });
        const headerBefore = await page.locator(".config-section-heading").boundingBox();
        await detail.hover();
        await page.mouse.wheel(0, 400);
        await page.waitForFunction(() => (document.querySelector(".config-resource-detail")?.scrollTop ?? 0) > 0);
        assert.equal(await list.evaluate((element) => element.scrollTop), 0);
        const detailTop = await detail.evaluate((element) => element.scrollTop);
        await list.hover();
        await page.mouse.wheel(0, 300);
        await page.waitForFunction(() => (document.querySelector(".config-resource-list")?.scrollTop ?? 0) > 0);
        assert.equal(await detail.evaluate((element) => element.scrollTop), detailTop);
        assert.deepEqual(await page.locator(".config-section-heading").boundingBox(), headerBefore);
        await page.getByRole("button", { name: new RegExp(`${sectionName.toLowerCase()} first`) }).focus();
        await page.keyboard.press("End");
        assert.match(await page.getByRole("button", { pressed: true }).innerText(), new RegExp(`${sectionName.toLowerCase()} source 59`));
        assert.equal(await page.locator(".config-workspace-scroll").evaluate((element) => element.scrollTop), 0);
        assert.equal(await page.evaluate(() => document.documentElement.scrollWidth <= innerWidth), true);
        const bounds = await detail.boundingBox();
        assert.ok(bounds && bounds.height >= 120 && bounds.y + bounds.height <= size.height);
      }
    }
    assert.deepEqual(pageErrors, []);
  } finally {
    await browser?.close();
    await server?.close();
  }
});
