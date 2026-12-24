import assert from "node:assert/strict";
import { existsSync } from "node:fs";
import { fileURLToPath } from "node:url";
import test from "node:test";
import { chromium } from "playwright";
import { createServer } from "vite";

test("Provider credentials are write-only direct keys with explicit clear and no env input", { timeout: 60_000 }, async () => {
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
    await page.goto(`http://127.0.0.1:${address.port}/src/testFixtures/configWorkspaceHarness.html?directKey=1`);
    await page.getByRole("button", { name: "Language English", exact: true }).click();
    await page.getByRole("tab", { name: "User defaults", exact: true }).click();
    await page.getByRole("tab", { name: "Providers", exact: true }).click();
    await page.locator('[data-provider-id="custom"] > button.config-provider-option').click();
    const key = page.locator("#provider-apiKey");
    assert.equal(await key.getAttribute("type"), "password");
    assert.equal(await key.inputValue(), "");
    assert.equal(await page.locator("#provider-envKey").count(), 0);
    // The provider key field is a write-only direct key with an explicit clear
    // action next to the input (the old explanatory copy was dropped).
    assert.equal(await page.locator("#provider-apiKey").isEnabled(), true);
    const clearButton = page.locator(".config-provider-key-clear");
    assert.equal(await clearButton.count(), 1);
    // The clear action sits inline with the key input instead of wrapping to
    // the next grid column/row.
    const inputBox = await key.boundingBox();
    const clearBox = await clearButton.boundingBox();
    assert.ok(inputBox && clearBox);
    assert.ok(Math.abs((inputBox.y + inputBox.height / 2) - (clearBox.y + clearBox.height / 2)) < 8);
    assert.ok(clearBox.x >= inputBox.x + inputBox.width - 1);
    // The clear action is a regular button (border + background), not a
    // borderless text link.
    const clearStyle = await clearButton.evaluate((node) => {
      const style = getComputedStyle(node);
      return {
        borderWidth: style.borderTopWidth,
        background: style.backgroundColor,
        whiteSpace: style.whiteSpace,
      };
    });
    assert.notEqual(clearStyle.borderWidth, "0px");
    assert.notEqual(clearStyle.background, "rgba(0, 0, 0, 0)");
    assert.equal(clearStyle.whiteSpace, "nowrap");
    const fake = "fixture-credential-without-a-required-prefix";
    const calls = async () => {
      await page.getByRole("button", { name: "Inspect calls", exact: true }).click();
      return JSON.parse(await page.locator("output").innerText()) as { writes: unknown[] };
    };
    const waitWrites = async (count: number) => {
      for (let attempt = 0; attempt < 100; attempt++) {
        if ((await calls()).writes.length >= count) return;
        await page.waitForTimeout(50);
      }
      throw new Error(`timed out waiting for ${count} automatic writes`);
    };
    // No save/discard footer: edits are written automatically.
    assert.equal(await page.getByRole("button", { name: "Save", exact: true }).count(), 0);
    assert.equal(await page.locator(".config-workspace-footer").count(), 0);
    await key.fill(fake);
    // Emptying the input before the debounce fires means untouched, never a clear.
    await key.fill("");
    await key.fill("   ");
    await page.waitForTimeout(700);
    assert.equal((await calls()).writes.length, 0);
    await key.fill(fake);
    await page.locator("#provider-name").fill("Custom with direct key");
    await waitWrites(1);
    await page.waitForFunction(() => {
      const key = document.querySelector<HTMLInputElement>("#provider-apiKey");
      return key?.value === "" && key.matches(":enabled");
    });
    await page.getByRole("button", { name: "Inspect key facts", exact: true }).click();
    assert.deepEqual(JSON.parse(await page.locator("output").innerText()), {
      configured: true, keySets: 1, keyClears: 0, legacyKeySource: false,
    });
    assert.equal(await page.evaluate(value => document.body.innerText.includes(value) || JSON.stringify(localStorage).includes(value), fake), false);
    await page.locator("#provider-name").fill("Changed name");
    await waitWrites(2);
    await page.getByRole("button", { name: "Inspect key facts", exact: true }).click();
    assert.equal(JSON.parse(await page.locator("output").innerText()).keySets, 1);
    // Clearing the saved key writes immediately (no debounce).
    await page.getByRole("button", { name: "Clear saved API key", exact: true }).click();
    await waitWrites(3);
    await page.getByRole("button", { name: "Inspect key facts", exact: true }).click();
    assert.deepEqual(JSON.parse(await page.locator("output").innerText()), {
      configured: false, keySets: 1, keyClears: 1, legacyKeySource: false,
    });
    await page.locator('[data-provider-id="openai"] > button.config-provider-option').click();
    assert.equal(await page.locator("#provider-apiKey").count(), 0);
    await page.getByLabel("OpenAI API key", { exact: true }).waitFor();
  } finally {
    await browser?.close();
    await server.close();
  }
});
