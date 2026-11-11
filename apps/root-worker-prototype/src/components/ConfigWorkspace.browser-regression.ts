import assert from "node:assert/strict";
import { existsSync } from "node:fs";
import { fileURLToPath } from "node:url";
import test from "node:test";
import { chromium, type Browser } from "playwright";
import { createServer, type ViteDevServer } from "vite";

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
    assert.equal(await page.locator(".config-workspace-header").count(), 0);
    assert.match(await page.locator(".config-workspace-target").innerText(), /Target: \/home\/config.toml · Shared file/);
    await page.getByRole("button", { name: "Delay next read", exact: true }).click();
    await page.getByRole("button", { name: "Select B", exact: true }).click();
    await page.getByRole("button", { name: "Select A", exact: true }).click();
    await page.waitForFunction(() => !(document.querySelector("#config-field-model") as HTMLInputElement)?.disabled
      && (document.querySelector("#config-field-model") as HTMLInputElement)?.value === "model-A");
    await page.getByRole("button", { name: "Complete read", exact: true }).click();
    // Consume browser tasks after the deferred late B response is resolved.
    await page.evaluate(() => new Promise<void>((resolve) => requestAnimationFrame(() => requestAnimationFrame(() => resolve()))));
    assert.equal(await model.inputValue(), "model-A");
    await page.getByRole("button", { name: "Toggle read failure", exact: true }).click();
    await page.getByRole("button", { name: "Select B", exact: true }).click();
    await page.getByText("Fixture read failed", { exact: true }).waitFor();
    await page.getByRole("button", { name: "Toggle read failure", exact: true }).click();
    await page.getByRole("button", { name: "Select A", exact: true }).click();
    await page.waitForFunction(() => (document.querySelector("#config-field-model") as HTMLInputElement)?.value === "model-A"
      && document.querySelector(".config-workspace-error") === null);
    await model.selectOption("discard-A");
    await page.getByRole("button", { name: "Select B", exact: true }).click();
    await page.getByRole("button", { name: "Cancel", exact: true }).click();
    await page.getByRole("button", { name: "Discard changes", exact: true }).click();
    await page.waitForFunction(() => (document.querySelector("#config-field-model") as HTMLInputElement)?.value === "model-B");
    await page.getByRole("button", { name: "Select A", exact: true }).click();
    await page.waitForFunction(() => (document.querySelector("#config-field-model") as HTMLInputElement)?.value === "model-A");
    await model.locator("..").locator("..").getByRole("button", { name: "Remove override", exact: true }).click();
    await page.getByRole("button", { name: "Select B", exact: true }).click();
    await page.getByRole("button", { name: "Cancel", exact: true }).click();
    await model.locator("..").locator("..").getByRole("button", { name: "Undo removal", exact: true }).click();
    await page.waitForFunction(() => (document.querySelector("#config-field-model") as HTMLInputElement)?.value === "model-B");
    await page.getByRole("button", { name: "Select A", exact: true }).click();
    await page.waitForFunction(() => (document.querySelector("#config-field-model") as HTMLInputElement)?.value === "model-A");
    await model.selectOption("draft-A");
    await page.getByRole("button", { name: "Select B", exact: true }).click();
    await page.getByRole("alertdialog").waitFor();
    await page.getByRole("button", { name: "Cancel", exact: true }).click();
    assert.equal(await model.inputValue(), "draft-A");
    assert.match(await page.locator(".config-workspace-detached").innerText(), /Current selection: B/);
    await page.getByRole("button", { name: "Language Chinese", exact: true }).click();
    assert.equal(await model.inputValue(), "draft-A");
    assert.match(await page.locator(".config-workspace-detached").innerText(), /B/);
    await page.getByRole("button", { name: "Language English", exact: true }).click();
    await page.getByRole("button", { name: "Save", exact: true }).click();
    await page.getByRole("button", { name: "Select C", exact: true }).click();
    await page.getByRole("button", { name: "Complete write", exact: true }).click();
    await page.waitForFunction(() => (document.querySelector("#config-field-model") as HTMLInputElement)?.value === "model-C");
    await page.getByRole("button", { name: "Inspect calls", exact: true }).click();
    const first = JSON.parse(await page.locator("output").innerText());
    assert.equal(first.writes.length, 1);
    assert.equal(first.writes[0].context.threadId, "A");
    assert.equal(first.writes[0].target.version, "version-A");
    assert.deepEqual(first.reads.map((read: { threadId: string }) => read.threadId), ["A", "B", "A", "B", "A", "B", "A", "B", "A", "A", "C"]);

    await page.getByRole("tab", { name: "Current thread context", exact: true }).click();
    await page.waitForFunction(() => document.querySelector(".config-workspace-header")?.textContent?.includes("Config cwd: /work/C"));
    assert.match(await page.locator(".config-workspace-header").innerText(), /Thread: C/);
    assert.match(await page.locator(".config-workspace-header").innerText(), /Filesystem: local/);
    assert.equal(await page.getByRole("button", { name: "Show thread", exact: true }).isVisible(), true);
    await page.getByRole("tab", { name: "User defaults", exact: true }).click();
    await page.waitForFunction(() => !(document.querySelector("#config-field-model") as HTMLInputElement)?.disabled);
    assert.equal(await page.locator(".config-workspace-header").count(), 0);
    assert.equal(await page.getByRole("button", { name: "Show thread", exact: true }).count(), 0);
    assert.match(await page.locator(".config-workspace-target").innerText(), /Target: \/home\/config.toml · Shared file/);
    const explanations = /Saved defaults do not change|Disk preview basis|Read-only disk preview|Running thread loaded|Discovery sources & limitations|historical injection|does not prove|Variable name only|References are not changed automatically/;
    for (const scopeName of ["Current thread context", "User defaults"]) {
      await page.getByRole("tab", { name: scopeName, exact: true }).click();
      await page.waitForFunction(() => !(document.querySelector('[data-scope="user"]') as HTMLButtonElement)?.disabled);
      for (const sectionName of ["Instructions", "Compact", "Skills", "Config"]) {
        await page.getByRole("tab", { name: sectionName, exact: true }).click();
        assert.doesNotMatch(await page.locator(".config-workspace-body").innerText(), explanations);
      }
    }
    await page.getByText("Execution & other defaults", { exact: true }).click();
    assert.equal(await page.getByLabel("Approval policy", { exact: true }).isVisible(), true);
    assert.doesNotMatch(await page.locator(".config-execution").innerText(), explanations);
    await page.locator(".config-workspace-provider").filter({ has: page.getByText("custom", { exact: true }) }).getByRole("button", { name: "Edit", exact: true }).click();
    await page.getByLabel("Provider ID / reference key", { exact: true }).fill("renamed");
    await page.getByLabel("Display name", { exact: true }).fill("Retained name");
    assert.doesNotMatch(await page.locator(".config-workspace-provider-editor").innerText(), explanations);
    assert.equal(await page.getByLabel("Default provider", { exact: true }).getAttribute("aria-invalid"), "true");
    assert.ok(await page.getByLabel("Default provider", { exact: true }).getAttribute("aria-describedby"));
    assert.equal(await page.getByLabel("Provider for custom-model", { exact: true }).getAttribute("aria-invalid"), "true");
    await page.getByRole("button", { name: "Back to provider list", exact: true }).click();
    assert.equal(await page.getByRole("alertdialog").count(), 0);
    await page.locator(".config-workspace-provider").filter({ has: page.getByText("second", { exact: true }) }).getByRole("button", { name: "Edit", exact: true }).click();
    await page.getByLabel("Display name", { exact: true }).fill("Second retained name");
    await page.getByRole("button", { name: "Back to provider list", exact: true }).click();
    await page.getByRole("button", { name: "Undo rename", exact: true }).click();
    await page.locator(".config-workspace-provider").filter({ has: page.getByText("custom", { exact: true }) }).getByRole("button", { name: "Edit", exact: true }).click();
    assert.equal(await page.getByLabel("Display name", { exact: true }).inputValue(), "Retained name");
    assert.equal(await page.getByLabel("Provider ID / reference key", { exact: true }).inputValue(), "custom");
    await page.getByRole("button", { name: "Back to provider list", exact: true }).click();
    await page.getByRole("button", { name: "Discard changes", exact: true }).click();
    // Resource selection owns its preview, including late completion and retry.
    await page.getByRole("tab", { name: "Instructions", exact: true }).click();
    await page.getByRole("heading", { name: "First source", exact: true }).waitFor();
    assert.equal(await page.locator(".config-workspace-header").count(), 0);
    assert.equal(await page.getByLabel("Sources", { exact: true }).innerText(), "Sources\n/home/instructions");
    assert.doesNotMatch(await page.getByLabel("Selected source preview").innerText(), /\/home\/instructions\/first.md/);
    assert.equal(await page.getByRole("button", { name: "Copy path", exact: true }).count(), 0);
    assert.equal(await page.locator(".config-resource-row button button").count(), 0);
    assert.doesNotMatch(await page.locator(".config-resource-list").innerText(), /Present/);
    assert.equal(await page.locator(".config-resource-row").count(), 2);
    assert.equal(await page.locator(".config-resource-row").nth(1).getByRole("button", { name: "Open in editor", exact: true }).isDisabled(), true);
    assert.deepEqual(await page.locator(".config-resource-select").evaluateAll((nodes) => nodes.map((node) => {
      const style = getComputedStyle(node);
      return [style.backgroundColor, style.borderRadius, style.borderLeftWidth, style.padding];
    })), [
      ["rgb(234, 241, 255)", "0px", "2px", "9px 8px"],
      ["rgba(0, 0, 0, 0)", "0px", "2px", "9px 8px"],
    ]);
    assert.doesNotMatch(await page.locator(".config-resources").innerText(), /Read-only disk preview|Running thread loaded|Discovery sources & limitations|historical injection|Disk discovery/);
    assert.equal(await page.locator(".config-workspace-target").count(), 0);
    assert.equal(await page.locator(".config-workspace-footer").count(), 0);
    await page.getByRole("button", { name: "Delay next resource", exact: true }).click();
    await page.getByRole("button", { name: /instructions second/ }).click();
    assert.equal(await page.locator(".config-resource-row").filter({ has: page.getByRole("button", { pressed: true }) }).getByRole("button", { name: "Open in editor", exact: true }).isDisabled(), true);
    await page.getByRole("button", { name: /instructions first/ }).click();
    await page.getByRole("heading", { name: "First source", exact: true }).waitFor();
    await page.getByRole("button", { name: "Complete resource", exact: true }).click();
    await page.evaluate(() => new Promise<void>((resolve) => requestAnimationFrame(() => requestAnimationFrame(() => resolve()))));
    assert.equal(await page.getByRole("heading", { name: "Second source", exact: true }).count(), 0);
    await page.getByRole("button", { name: "Toggle resource failure", exact: true }).click();
    await page.getByRole("button", { name: /instructions second/ }).click();
    await page.getByRole("button", { name: "Retry source read", exact: true }).waitFor();
    assert.equal(await page.locator(".config-resource-row").filter({ has: page.getByRole("button", { pressed: true }) }).getByRole("button", { name: "Open in editor", exact: true }).isDisabled(), true);
    await page.getByRole("button", { name: "Toggle resource failure", exact: true }).click();
    await page.getByRole("button", { name: "Retry source read", exact: true }).click();
    await page.getByRole("heading", { name: "Second source", exact: true }).waitFor();
    await page.locator(".config-resource-row").filter({ has: page.getByRole("button", { pressed: true }) }).getByRole("button", { name: "Open in editor", exact: true }).click();
    assert.equal(await page.locator("output").innerText(), "/home/instructions/second.md");
    assert.equal(await page.getByRole("button", { name: /instructions second/ }).getAttribute("aria-pressed"), "true");
    await page.getByRole("button", { name: /instructions second/ }).focus();
    await page.keyboard.press("Tab");
    assert.equal(await page.locator(".config-resource-open:focus").count(), 1);
    await page.keyboard.press("Enter");
    assert.equal(await page.locator("output").innerText(), "/home/instructions/second.md");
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
    await page.getByRole("tab", { name: "Config", exact: true }).click();
    await page.setViewportSize({ width: 1728, height: 1085 });
    await page.getByRole("button", { name: "Pane 410", exact: true }).click();
    await page.waitForFunction(() => document.querySelector('[aria-label="Configuration sections"]')?.getAttribute("aria-orientation") === "horizontal");
    assert.equal(await page.locator(".config-workspace-shell").evaluate((element) => element.scrollWidth <= element.clientWidth), true);
    await page.getByRole("button", { name: "Pane full", exact: true }).click();
    await model.selectOption("draft-C");
    await page.getByRole("button", { name: "Account & connections", exact: true }).click();
    await page.getByLabel("Account API key").fill("fixture-secret");
    await page.keyboard.press(process.platform === "darwin" ? "Meta+s" : "Control+s");
    await page.getByRole("button", { name: "Close account", exact: true }).click();
    await page.getByRole("button", { name: "Inspect calls", exact: true }).click();
    assert.equal(JSON.parse(await page.locator("output").innerText()).writes.length, 1);
    await page.getByRole("button", { name: "Toggle conflict", exact: true }).click();
    await page.getByRole("button", { name: "Save", exact: true }).click();
    await page.getByRole("button", { name: "Complete write", exact: true }).click();
    await page.locator(".config-workspace-conflict").waitFor();
    await page.getByRole("button", { name: "Language Chinese", exact: true }).click();
    await page.getByRole("button", { name: "保留草稿", exact: true }).waitFor();
    assert.equal(await model.isDisabled(), true);
    await page.getByRole("button", { name: "Language English", exact: true }).click();
    assert.equal(await model.inputValue(), "draft-C");
    assert.equal(await model.isDisabled(), true);
    assert.equal(await page.getByRole("button", { name: "Add provider", exact: true }).isDisabled(), true);
    assert.equal(await page.getByRole("button", { name: "Save", exact: true }).isDisabled(), true);
    await page.getByRole("button", { name: "Toggle read failure", exact: true }).click();
    await page.getByRole("button", { name: "Reload and discard draft", exact: true }).click();
    await page.getByText("Fixture read failed", { exact: true }).waitFor();
    assert.equal(await model.inputValue(), "draft-C");
    await page.getByRole("button", { name: "Toggle read failure", exact: true }).click();
    await page.getByRole("button", { name: "Retry read", exact: true }).click();
    await page.waitForFunction(() => (document.querySelector("#config-field-model") as HTMLInputElement)?.value === "model-C");
    await page.getByRole("button", { name: "Toggle conflict", exact: true }).click();

    await model.selectOption("saved-C");
    await page.getByRole("button", { name: "Save", exact: true }).click();
    await page.getByRole("button", { name: "Toggle read failure", exact: true }).click();
    await page.getByRole("button", { name: "Complete write", exact: true }).click();
    await page.getByRole("button", { name: "Retry read only", exact: true }).waitFor();
    await page.getByRole("button", { name: "Language Chinese", exact: true }).click();
    await page.getByRole("button", { name: "仅重试读取", exact: true }).waitFor();
    await page.getByRole("button", { name: "Language English", exact: true }).click();
    await page.getByRole("button", { name: "Inspect calls", exact: true }).click();
    const beforeRetry = JSON.parse(await page.locator("output").innerText()).writes.length;
    await page.getByRole("button", { name: "Toggle read failure", exact: true }).click();
    await page.getByRole("button", { name: "Retry read only", exact: true }).click();
    await page.waitForFunction(() => (document.querySelector("#config-field-model") as HTMLInputElement)?.value === "saved-C");
    await page.getByRole("button", { name: "Inspect calls", exact: true }).click();
    assert.equal(JSON.parse(await page.locator("output").innerText()).writes.length, beforeRetry);

    await model.selectOption("section-save");
    await page.getByRole("tab", { name: "Compact", exact: true }).click();
    await page.getByRole("alertdialog").waitFor();
    await page.keyboard.press(process.platform === "darwin" ? "Meta+s" : "Control+s");
    await page.getByRole("button", { name: "Complete write", exact: true }).click();
    await page.getByText("Fixture compact preview", { exact: true }).waitFor();
    assert.doesNotMatch(await page.locator(".config-workspace-resource").innerText(), /does not prove|Running thread Compact source|disk preview/);
    await page.getByRole("tab", { name: "Config", exact: true }).click();
    await page.setViewportSize({ width: 390, height: 750 });
    assert.equal(await page.evaluate(() => document.documentElement.scrollWidth <= innerWidth), true);
    const footer = await page.locator(".config-workspace-footer").boundingBox();
    assert.ok(footer && footer.y >= 0 && footer.y + footer.height <= 750);
    const root = await page.locator(".config-workspace").boundingBox();
    assert.ok(root && root.width === 390);
    await model.selectOption("close-draft");
    await page.getByRole("button", { name: "Close Config", exact: true }).click();
    await page.getByRole("button", { name: "Cancel", exact: true }).click();
    assert.equal(await model.inputValue(), "close-draft");
    await page.getByRole("button", { name: "Close Config", exact: true }).click();
    await page.keyboard.press(process.platform === "darwin" ? "Meta+s" : "Control+s");
    await page.getByRole("button", { name: "Complete write", exact: true }).click();
    await page.getByText("Config closed", { exact: true }).waitFor();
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
