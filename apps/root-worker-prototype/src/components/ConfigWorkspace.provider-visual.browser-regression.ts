import assert from "node:assert/strict";
import test from "node:test";
import { existsSync, readFileSync, writeFileSync } from "node:fs";
import { createHash } from "node:crypto";
import { execFileSync } from "node:child_process";
import { fileURLToPath } from "node:url";
import { chromium, type Page } from "playwright";
import { createServer } from "vite";
import { selectUiOption } from "../test/playwrightSelect";

test("Provider visual evidence binds actual section, selection and viewport to each fixture capture", { timeout: 60_000 }, async () => {
  const server = await createServer({ root: fileURLToPath(new URL("../..", import.meta.url)), logLevel: "silent", server: { host: "127.0.0.1", port: 0 } });
  let browser: Awaited<ReturnType<typeof chromium.launch>> | undefined;
  const source = ["ConfigWorkspace.tsx", "ConfigWorkspace.css", "SettingsPanel.tsx",
    "../testFixtures/configWorkspaceHarness.tsx", "ConfigWorkspace.provider-visual.browser-regression.ts"].map((name) => ({
    name, sha256: createHash("sha256").update(readFileSync(new URL(name, import.meta.url))).digest("hex"),
  }));
  const head = execFileSync("git", ["rev-parse", "HEAD"], { encoding: "utf8" }).trim();
  async function facts(page: Page) {
    return page.evaluate(() => ({
      section: document.querySelector('[data-section][aria-selected="true"]')?.getAttribute("data-section"),
      selection: document.querySelector<HTMLElement>("#config-provider-select")?.dataset.value,
      viewport: { width: innerWidth, height: innerHeight, zoom: getComputedStyle(document.body).zoom },
      pane: document.querySelector(".config-workspace-shell")?.getBoundingClientRect().toJSON(),
      authInDetail: Boolean(document.querySelector(".config-provider-detail .config-connections")),
      editors: document.querySelectorAll(".config-workspace-provider-editor").length,
      detailScroll: document.querySelector(".config-provider-detail")?.scrollTop,
      focus: { id: document.activeElement?.id, text: document.activeElement?.textContent },
    }));
  }
  async function capture(page: Page, name: string) {
    const before = await facts(page);
    assert.equal(before.section, "providers");
    assert.ok(before.selection);
    assert.equal(before.editors, 1);
    const base = `/tmp/r295-fixture-provider-${name}`;
    await page.screenshot({ path: `${base}.png` });
    await page.locator(".config-workspace-shell").screenshot({ path: `${base}-pane.png` });
    const after = await facts(page);
    assert.deepEqual(after, before);
    writeFileSync(`${base}.json`, JSON.stringify({ evidence: "synthetic component fixture, not installed shell", head, source, before, after }, null, 2));
  }
  async function fixtureAction(page: Page, name: string) {
    await page.locator("button").filter({ hasText: new RegExp(`^${name}$`) }).evaluate((node) => (node as HTMLButtonElement).click());
  }
  try {
    await server.listen();
    const address = server.httpServer!.address();
    assert.ok(address && typeof address !== "string");
    const executablePath = ["/Applications/Google Chrome.app/Contents/MacOS/Google Chrome", "/usr/bin/google-chrome", "/usr/bin/chromium"].find(existsSync);
    assert.ok(executablePath);
    browser = await chromium.launch({ executablePath, headless: true });
    const page = await browser.newPage({ locale: "en-US", viewport: { width: 1584, height: 993 } });
    const url = `http://127.0.0.1:${address.port}/src/testFixtures/configWorkspaceHarness.html?providerVisual=1`;
    await page.goto(url);
    await fixtureAction(page, "Language English");
    await page.getByRole("tab", { name: "Providers", exact: true }).click();
    await page.locator('[data-provider-id="custom"] > button.config-provider-option').click();
    await capture(page, "existing");
    await page.getByRole("button", { name: "Add provider", exact: true }).click();
    assert.equal(await page.locator("#provider-id").evaluate((node) => node === document.activeElement), true);
    await capture(page, "add");
    await page.locator("#provider-baseUrl").fill("https://fixture.example/v1");
    await page.getByRole("button", { name: "Add model entry", exact: true }).click();
    await page.getByLabel("Model entry name", { exact: true }).fill("fixture-model");
    await capture(page, "models");
    await page.getByRole("button", { name: "Discard new provider", exact: true }).click();
    await page.locator('[data-provider-id="openai"] > button.config-provider-option').click();
    await page.getByLabel("OpenAI API key", { exact: true }).waitFor();
    await page.getByText("Not signed in", { exact: true }).waitFor();
    await capture(page, "openai-ready");
    await page.getByRole("button", { name: "Sign in with ChatGPT", exact: true }).click();
    await page.getByText("Complete the browser sign-in window.", { exact: true }).waitFor();
    await capture(page, "openai-pending");
    await fixtureAction(page, "Complete current login");
    await page.getByText("Signed in", { exact: true }).waitFor();
    await capture(page, "openai-success");
    await page.getByRole("button", { name: "Switch account", exact: true }).click();
    await page.getByText("Complete the browser sign-in window.", { exact: true }).waitFor();
    await capture(page, "openai-switch-pending");
    await fixtureAction(page, "Complete current login");
    await page.getByText("Signed in", { exact: true }).waitFor();
    await capture(page, "openai-switched");
    await page.getByRole("button", { name: "Sign out", exact: true }).click();
    await page.getByText("Not signed in", { exact: true }).waitFor();
    await capture(page, "openai-signed-out");
    for (const width of [923, 410, 390]) {
      await page.setViewportSize({ width, height: 993 });
      await page.goto(`${url}&pane=${width}`);
      await page.getByRole("tab", { name: "Providers", exact: true }).click();
      if (width <= 410) await selectUiOption(page.locator("#config-provider-select"), "provider:custom");
      else await page.locator('[data-provider-id="custom"] > button.config-provider-option').click();
      await capture(page, `pane-${width}`);
      if (width === 410) {
        await page.goto(`${url}&pane=205&visualHeight=478`);
        await page.evaluate(() => {
          document.body.style.zoom = "2";
          document.querySelector<HTMLElement>(".workspace-tab-panel")!.style.top = "18px";
        });
        await selectUiOption(page.locator("#config-provider-select"), "provider:custom");
        await capture(page, "pane-410-zoom200");
        await page.locator("#provider-name").fill("Zoom fixture");
        const model = page.getByLabel("Model entry name", { exact: true });
        await model.focus();
        const modelBox = await model.boundingBox();
        const detailBox = await page.locator(".config-provider-detail").boundingBox();
        assert.ok(modelBox && detailBox && modelBox.y >= detailBox.y && modelBox.y + modelBox.height <= detailBox.y + detailBox.height);
        // No save footer exists: tabbing out of the model field scrolls to the
        // next control in the provider detail instead of a Save button.
        assert.equal(await page.getByRole("button", { name: "Save", exact: true }).count(), 0);
        assert.equal(await page.locator(".config-workspace-footer").count(), 0);
        for (let index = 0; index < 8; index++) await page.keyboard.press("Tab");
        assert.equal(await model.evaluate((node) => node === document.activeElement), false);
        await capture(page, "pane-410-zoom200-scrolled");
      }
    }
  } finally { await browser?.close(); await server.close(); }
});
