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
    const model = page.getByLabel("Default model", { exact: true });
    await model.waitFor();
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
    await model.fill("discard-A");
    await page.getByRole("button", { name: "Select B", exact: true }).click();
    await page.getByRole("button", { name: "Cancel", exact: true }).click();
    await page.getByRole("button", { name: "Discard changes", exact: true }).click();
    await page.waitForFunction(() => (document.querySelector("#config-field-model") as HTMLInputElement)?.value === "model-B");
    await page.getByRole("button", { name: "Select A", exact: true }).click();
    await page.waitForFunction(() => (document.querySelector("#config-field-model") as HTMLInputElement)?.value === "model-A");
    await model.locator("..").getByRole("button", { name: "Remove override", exact: true }).click();
    await page.getByRole("button", { name: "Select B", exact: true }).click();
    await page.getByRole("button", { name: "Cancel", exact: true }).click();
    await model.locator("..").getByRole("button", { name: "Undo removal", exact: true }).click();
    await page.waitForFunction(() => (document.querySelector("#config-field-model") as HTMLInputElement)?.value === "model-B");
    await page.getByRole("button", { name: "Select A", exact: true }).click();
    await page.waitForFunction(() => (document.querySelector("#config-field-model") as HTMLInputElement)?.value === "model-A");
    await model.fill("draft-A");
    await page.getByRole("button", { name: "Select B", exact: true }).click();
    await page.getByRole("alertdialog").waitFor();
    await page.getByRole("button", { name: "Cancel", exact: true }).click();
    assert.equal(await model.inputValue(), "draft-A");
    assert.match(await page.locator(".config-workspace-detached").innerText(), /Current selection: B/);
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

    await model.fill("draft-C");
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
    assert.equal(await model.inputValue(), "draft-C");
    assert.equal(await page.getByRole("button", { name: "Save", exact: true }).isDisabled(), true);
    await page.getByRole("button", { name: "Toggle read failure", exact: true }).click();
    await page.getByRole("button", { name: "Reload and discard draft", exact: true }).click();
    await page.getByText("Fixture read failed", { exact: true }).waitFor();
    assert.equal(await model.inputValue(), "draft-C");
    await page.getByRole("button", { name: "Toggle read failure", exact: true }).click();
    await page.getByRole("button", { name: "Retry read", exact: true }).click();
    await page.waitForFunction(() => (document.querySelector("#config-field-model") as HTMLInputElement)?.value === "model-C");
    await page.getByRole("button", { name: "Toggle conflict", exact: true }).click();

    await model.fill("saved-C");
    await page.getByRole("button", { name: "Save", exact: true }).click();
    await page.getByRole("button", { name: "Toggle read failure", exact: true }).click();
    await page.getByRole("button", { name: "Complete write", exact: true }).click();
    await page.getByRole("button", { name: "Retry read only", exact: true }).waitFor();
    await page.getByRole("button", { name: "Inspect calls", exact: true }).click();
    const beforeRetry = JSON.parse(await page.locator("output").innerText()).writes.length;
    await page.getByRole("button", { name: "Toggle read failure", exact: true }).click();
    await page.getByRole("button", { name: "Retry read only", exact: true }).click();
    await page.waitForFunction(() => (document.querySelector("#config-field-model") as HTMLInputElement)?.value === "saved-C");
    await page.getByRole("button", { name: "Inspect calls", exact: true }).click();
    assert.equal(JSON.parse(await page.locator("output").innerText()).writes.length, beforeRetry);

    await model.fill("section-save");
    await page.getByRole("tab", { name: "Compact", exact: true }).click();
    await page.getByRole("alertdialog").waitFor();
    await page.keyboard.press(process.platform === "darwin" ? "Meta+s" : "Control+s");
    await page.getByRole("button", { name: "Complete write", exact: true }).click();
    await page.getByText("Fixture compact preview", { exact: true }).waitFor();
    await page.getByRole("tab", { name: "Config", exact: true }).click();
    await page.setViewportSize({ width: 390, height: 750 });
    assert.equal(await page.evaluate(() => document.documentElement.scrollWidth <= innerWidth), true);
    const footer = await page.locator(".config-workspace-footer").boundingBox();
    assert.ok(footer && footer.y >= 0 && footer.y + footer.height <= 750);
    const root = await page.locator(".config-workspace").boundingBox();
    assert.ok(root && root.width === 390);
    await model.fill("close-draft");
    await page.getByRole("button", { name: "Close Config", exact: true }).click();
    await page.getByRole("button", { name: "Cancel", exact: true }).click();
    assert.equal(await model.inputValue(), "close-draft");
    await page.getByRole("button", { name: "Close Config", exact: true }).click();
    await page.keyboard.press(process.platform === "darwin" ? "Meta+s" : "Control+s");
    await page.getByRole("button", { name: "Complete write", exact: true }).click();
    await page.getByText("Config closed", { exact: true }).waitFor();
    assert.deepEqual(pageErrors, []);
  } finally {
    await browser?.close();
    await server?.close();
  }
});
