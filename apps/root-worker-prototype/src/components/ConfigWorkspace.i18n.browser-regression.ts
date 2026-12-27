import assert from "node:assert/strict";
import { existsSync } from "node:fs";
import { fileURLToPath } from "node:url";
import test from "node:test";
import { chromium, type Browser, type Locator } from "playwright";
import { createServer, type ViteDevServer } from "vite";
import { selectUiOption, uiSelectValue } from "../test/playwrightSelect";

test("Config/account/picker language switches preserve drafts, targets, refs and raw sources", { timeout: 90_000 }, async () => {
  let server: ViteDevServer | null = null;
  let browser: Browser | null = null;
  try {
    server = await createServer({ root: fileURLToPath(new URL("../..", import.meta.url)), logLevel: "silent",
      server: { host: "127.0.0.1", port: 0 } });
    await server.listen();
    const address = server.httpServer?.address();
    assert.ok(address && typeof address !== "string");
    const executablePath = ["/Applications/Google Chrome.app/Contents/MacOS/Google Chrome", "/usr/bin/google-chrome", "/usr/bin/chromium"].find(existsSync);
    assert.ok(executablePath);
    browser = await chromium.launch({ executablePath, headless: true });
    const page = await browser.newPage({ viewport: { width: 1000, height: 800 } });
    const errors: string[] = [];
    page.on("pageerror", (error) => errors.push(error.message));
    const checkOpenIcon = async (button: Locator, label: string) => {
      assert.equal(await button.innerText(), "");
      assert.equal(await button.getAttribute("title"), label);
      assert.equal(await button.getAttribute("aria-label"), label);
      assert.equal(await button.locator('svg[aria-hidden="true"]').count(), 1);
      const box = await button.boundingBox();
      assert.ok(box && box.width >= 28 && box.height >= 28);
    };
    const url = `http://127.0.0.1:${address.port}/src/testFixtures/configWorkspaceHarness.html?i18n=1`;
    await page.goto(url);
    await page.getByRole("button", { name: "Language English", exact: true }).click();
    const model = page.locator("#config-field-model");
    await model.waitFor();
    await page.getByRole("button", { name: "Inspect calls", exact: true }).click();
    const initialReadCount = JSON.parse(await page.locator("output").innerText()).reads.length;
    await selectUiOption(model, "raw-dirty-model");
    const originalNode = await model.elementHandle();
    await page.getByRole("button", { name: "Language Chinese", exact: true }).click();
    await page.getByRole("heading", { name: "模型与推理", exact: true }).waitFor();
    assert.equal(await originalNode!.evaluate((element) => element.isConnected), true);
    assert.equal(await uiSelectValue(model), "raw-dirty-model");
    await page.getByRole("button", { name: "Inspect calls", exact: true }).click();
    assert.equal(JSON.parse(await page.locator("output").innerText()).reads.length, initialReadCount);
    assert.match(await page.locator(".config-workspace-target").innerText(), /\/home\/config.toml/);
    await page.getByRole("tab", { name: "Provider", exact: true }).click();
    await page.locator('[data-provider-id="custom"] > button.config-provider-option').click();
    await page.locator("#provider-id").fill("raw-renamed-provider");
    await page.getByRole("tab", { name: "模型与推理", exact: true }).click();
    const ref = page.locator("#config-field-model_provider");
    const referenceId = await ref.getAttribute("aria-describedby");
    assert.equal(await ref.getAttribute("aria-invalid"), "true");
    assert.match(await page.locator("#config-provider-reference-error").innerText(), /custom/);
    const chineseReferenceError = await page.locator("#config-provider-reference-error").innerText();
    await page.getByRole("button", { name: "Language English", exact: true }).click();
    assert.equal(await uiSelectValue(model), "raw-dirty-model");
    await page.getByRole("tab", { name: "Providers", exact: true }).click();
    await page.getByRole("button", { name: "Undo rename", exact: true }).waitFor();
    assert.equal(await page.locator("#provider-id").inputValue(), "raw-renamed-provider");
    await page.getByRole("tab", { name: "Models & reasoning", exact: true }).click();
    const englishReferenceError = await page.locator("#config-provider-reference-error").innerText();
    assert.notEqual(englishReferenceError, chineseReferenceError);
    assert.match(englishReferenceError, /custom/);
    assert.equal(await ref.getAttribute("aria-describedby"), referenceId);
    assert.equal(await page.getByLabel("Image provider", { exact: true }).isVisible(), true);
    await page.getByRole("button", { name: "Language Chinese", exact: true }).click();
    assert.equal(await page.getByLabel("图片生成 Provider", { exact: true }).isVisible(), true);
    await page.getByRole("button", { name: "Language English", exact: true }).click();
    assert.equal(await uiSelectValue(model), "raw-dirty-model");
    // Leaving the section never prompts: the invalid draft simply stays
    // unsaved, and there is no confirmation dialog to answer.
    await page.getByRole("tab", { name: "Instructions", exact: true }).click();
    assert.equal(await page.getByRole("alertdialog").count(), 0);
    await page.getByRole("button", { name: "Language Chinese", exact: true }).click();
    await page.getByRole("tab", { name: "指令", exact: true }).click();
    await page.getByRole("heading", { name: "First source", exact: true }).waitFor();
    assert.match(await page.getByLabel("来源", { exact: true }).innerText(), /\/home\/instructions/);
    assert.doesNotMatch(await page.getByLabel("所选来源预览").innerText(), /\/home\/instructions\/first.md/);
    await page.getByRole("button", { name: "Toggle resource failure", exact: true }).click();
    await page.getByRole("button", { name: /instructions second/ }).click();
    await page.getByRole("button", { name: "重试读取来源文件", exact: true }).waitFor();
    await page.getByRole("button", { name: "Language English", exact: true }).click();
    assert.equal(await page.locator(".config-resource-open").count(), 0);
    await page.getByRole("button", { name: "Toggle resource failure", exact: true }).click();
    await page.getByRole("button", { name: "Retry source read", exact: true }).click();
    await page.getByRole("heading", { name: "Second source", exact: true }).waitFor();
    await page.getByRole("tab", { name: "Models & reasoning", exact: true }).click();
    // The settings entry is always the local config; a thread's config is
    // opened explicitly from its sidebar row.
    assert.match(await page.locator(".config-workspace-header").innerText(), /Local defaults/);
    assert.equal(await page.getByRole("tab", { name: "Current thread context", exact: true }).count(), 0);
    await page.getByRole("button", { name: "Open thread config", exact: true }).click();
    await page.getByText(/Thread Alpha thread/).waitFor();
    await page.waitForFunction(() => document.querySelector(".config-workspace-header")?.textContent?.includes("/work/A"));
    // A thread's view keeps every navigation item; the local ones stay visible
    // and carry the Local tag while the project-layer items stay untagged.
    assert.deepEqual(
      await page.locator('[role="tablist"] [role="tab"]').evaluateAll((nodes) => nodes.map((node) => node.getAttribute("data-tab-id"))),
      ["config-section-account", "config-section-config", "config-section-providers", "config-sub-execution",
        "config-section-instructions", "config-section-compact", "config-section-skills",
        "config-section-application", "config-sub-terminal", "config-sub-mobile"],
    );
    assert.equal(await page.getByRole("tab", { name: "Cloud account", exact: true }).count(), 1);
    assert.equal(await page.getByRole("tab", { name: "Providers", exact: true }).count(), 1);
    assert.equal(await page.getByRole("tab", { name: "Appearance & language", exact: true }).count(), 1);
    assert.equal(await page.locator(".config-nav-tag").count(), 5);
    await page.getByRole("button", { name: "Language Chinese", exact: true }).click();
    await page.getByText(/Thread Alpha thread/).waitFor();
    assert.match(await page.locator(".config-workspace-header").innerText(), /Thread Alpha thread · 项目层/);
    assert.match(await page.locator(".config-workspace-header").innerText(), /\/work\/A/);
    assert.doesNotMatch(await page.locator(".config-workspace-header").innerText(), /Thread：A/);
    assert.equal(await page.getByRole("tab", { name: "云端账号", exact: true }).count(), 1);
    assert.equal(await page.getByRole("tab", { name: "Provider", exact: true }).count(), 1);
    assert.equal(await page.getByRole("tab", { name: "外观与语言", exact: true }).count(), 1);
    // A local item opened from a thread view says so in its page heading.
    await page.getByRole("tab", { name: "云端账号", exact: true }).click();
    await page.getByRole("heading", { name: "云端账号 · 本机", exact: true }).waitFor();
    await page.getByRole("button", { name: "Open local config", exact: true }).click();
    await page.getByText("本机默认", { exact: true }).waitFor();
    // Back on the local config every item is untagged.
    assert.equal(await page.getByRole("tab", { name: "云端账号", exact: true }).count(), 1);
    assert.equal(await page.getByRole("tab", { name: "Provider", exact: true }).count(), 1);
    assert.equal(await page.getByRole("tab", { name: "外观与语言", exact: true }).count(), 1);
    assert.equal(await page.locator(".config-nav-tag").count(), 0);
    await page.getByRole("tab", { name: "Provider", exact: true }).click();
    await page.getByRole("tab", { name: "Provider", exact: true }).click();
    await page.locator('[data-provider-id="openai"] > button.config-provider-option').click();
    await page.getByLabel("OpenAI API 密钥", { exact: true }).fill("raw-secret-draft");
    await page.getByRole("button", { name: "Language English", exact: true }).click();
    assert.equal(await page.getByLabel("OpenAI API key", { exact: true }).inputValue(), "raw-secret-draft");
    await page.getByRole("tab", { name: "Mobile", exact: true }).click();
    await page.getByLabel("WebSocket endpoint", { exact: true }).fill("https://invalid.test");
    await page.getByRole("button", { name: "Language Chinese", exact: true }).click();
    await page.getByRole("button", { name: "Language English", exact: true }).click();
    assert.equal(await page.getByLabel("WebSocket endpoint", { exact: true }).inputValue(), "https://invalid.test");
    assert.match(await page.locator(".android-connect-card").innerText(), /Endpoint must start with ws:\/\/ or wss:\/\//);
    assert.match(await page.locator(".config-connections").innerText(), /raw listener unavailable/);
    await page.getByRole("button", { name: /^Run configuration, model/ }).click();
    const picker = page.getByRole("dialog");
    await picker.getByRole("radio", { name: "custom", exact: true }).click();
    await picker.getByRole("radio", { name: /Raw Model/ }).click();
    await picker.getByRole("radio", { name: "high", exact: true }).click();
    await page.getByRole("button", { name: "Language Chinese", exact: true }).click();
    await page.getByRole("button", { name: "应用", exact: true }).waitFor();
    assert.equal(await picker.getByRole("radio", { name: "high", exact: true }).getAttribute("aria-checked"), "true");
    assert.match(await picker.innerText(), /推理/);
    await picker.getByRole("button", { name: "返回", exact: true }).click();
    assert.match(await picker.innerText(), /Raw Model/);
    await page.getByRole("button", { name: "取消", exact: true }).click();
    await page.getByRole("button", { name: "Inspect calls", exact: true }).click();
    assert.equal(JSON.parse(await page.locator("output").innerText()).writes.length, 0);
    assert.equal(JSON.parse(await page.locator("output").innerText()).runApplies, 0);

    await page.goto(`${url}&compactSource=file`);
    await page.getByRole("button", { name: "Language English", exact: true }).click();
    await page.getByRole("tab", { name: "Compact", exact: true }).click();
    const compact = page.locator(".config-workspace-resource");
    for (const scope of ["user", "thread"]) {
      if (scope === "thread") await page.getByRole("button", { name: "Open thread config", exact: true }).click();
      await compact.getByText(`/compact/${scope}/COMPACT.md`, { exact: false }).waitFor();
      for (const locale of ["en", "zh"]) {
        await page.getByRole("button", { name: locale === "en" ? "Language English" : "Language Chinese", exact: true }).click();
        const open = compact.getByRole("button", { name: locale === "en" ? "Open file" : "打开文件", exact: true });
        await checkOpenIcon(open, locale === "en" ? "Open file" : "打开文件");
        assert.equal(await compact.getByRole("button").count(), 1);
        for (const width of [1000, 390]) {
          await page.setViewportSize({ width, height: 750 });
          const heading = await compact.locator(".config-compact-heading").boundingBox();
          const button = await open.boundingBox();
          const title = await compact.getByRole("heading", { name: "Compact", exact: true }).boundingBox();
          assert.ok(heading && button && title);
          assert.ok(Math.abs(button.x + button.width - heading.x - heading.width) < 1);
          assert.ok(Math.abs(button.y + button.height / 2 - title.y - title.height / 2) < 1);
          assert.equal(await page.evaluate(() => document.documentElement.scrollWidth <= innerWidth), true);
        }
        await open.focus();
        await page.keyboard.press("Enter");
        assert.equal(await page.locator("output").innerText(), `/compact/${scope}/COMPACT.md`);
      }
      await page.getByRole("button", { name: "Language English", exact: true }).click();
    }
    await page.getByRole("button", { name: "Open local config", exact: true }).click();
    await page.getByText("Local defaults", { exact: true }).waitFor();
    for (const source of ["builtIn", "error"]) {
      await page.goto(`${url}&compactSource=${source}`);
      await page.getByRole("button", { name: "Language English", exact: true }).click();
      await page.getByRole("tab", { name: "Compact", exact: true }).click();
      await compact.getByText(source === "error" ? "RAW_COMPACT_READ_ERROR" : "Fixture compact preview", { exact: true }).waitFor();
      assert.equal(await compact.getByRole("button").count(), 0);
    }

    await page.goto(url);
    await page.getByRole("button", { name: "Language English", exact: true }).click();
    for (const section of ["instructions", "skills"]) {
      for (const scope of ["user", "thread"]) {
        // Switching section keeps the pinned thread config; the local config is
        // restored explicitly before the next section's user pass.
        if (scope === "user") await page.getByRole("button", { name: "Open local config", exact: true }).click();
        else await page.getByRole("button", { name: "Open thread config", exact: true }).click();
        await page.getByRole("tab", { name: section === "instructions" ? "Instructions" : "Skills", exact: true }).click();
        await page.getByRole("heading", { name: "First source", exact: true }).waitFor();
        const first = page.locator(".config-resource-select").first();
        await first.focus();
        await page.keyboard.press("ArrowDown");
        await page.getByRole("heading", { name: "Second source", exact: true }).waitFor();
        const selectedRow = page.locator(".config-resource-row").nth(1);
        for (const locale of ["en", "zh"]) {
          await page.getByRole("button", { name: locale === "en" ? "Language English" : "Language Chinese", exact: true }).click();
          assert.match(await selectedRow.innerText(), new RegExp(`/home/${section}/second.md`));
          assert.equal(await selectedRow.getByRole("button", { name: locale === "en" ? "Open file" : "打开文件", exact: true }).count(), 0);
          for (const width of [1000, 390]) {
            await page.setViewportSize({ width, height: 750 });
            const rowBox = await selectedRow.boundingBox();
            assert.ok(rowBox && rowBox.width > 0);
            assert.equal(await page.evaluate(() => document.documentElement.scrollWidth <= innerWidth), true);
          }
          await selectedRow.locator(".config-resource-select").focus();
          await page.keyboard.press("Tab");
          assert.equal(await page.locator(".config-resource-row button").evaluateAll((nodes) => nodes.some((node) => node === document.activeElement)), false);
        }
        await page.getByRole("button", { name: "Language English", exact: true }).click();
      }
    }

    await page.goto(`${url}&longResources=1`);
    await page.getByRole("button", { name: "Language Chinese", exact: true }).click();
    await page.getByRole("tab", { name: "Skill", exact: true }).click();
    await page.getByRole("heading", { name: "First source", exact: true }).waitFor();
    for (const width of [1000, 410, 390]) {
      await page.setViewportSize({ width, height: 750 });
      const roots = page.locator(".config-resource-roots");
      assert.ok((await roots.boundingBox())!.height <= 90);
      assert.equal(await roots.evaluate((element) => element.scrollHeight > element.clientHeight), true);
      const detail = await page.locator(".config-resource-detail").boundingBox();
      assert.ok(detail && detail.height >= 120 && detail.y + detail.height <= 750);
      assert.equal(await page.evaluate(() => document.documentElement.scrollWidth <= innerWidth), true);
    }
    await page.setViewportSize({ width: 1200, height: 900 });
    await page.goto(`${url}&fullSettings=1`);
    await page.getByRole("button", { name: "Language English", exact: true }).click();
    await page.getByRole("tab", { name: "Mobile", exact: true }).click();
    const settings = page.locator(".config-connections");
    await settings.getByRole("heading", { name: "Android Companion", exact: true }).waitFor();
    assert.equal(await settings.locator(".android-connect-qr img").count(), 0);
    await page.getByRole("tab", { name: "Terminal", exact: true }).click();
    const fontSize = page.getByLabel("Font size", { exact: true });
    await fontSize.fill("16");
    assert.equal(await fontSize.inputValue(), "16");
    await page.getByRole("button", { name: "Language Chinese", exact: true }).click();
    assert.equal(await page.locator('.config-workspace-scroll input[type="number"]').first().inputValue(), "16");
    await page.getByRole("button", { name: "Language English", exact: true }).click();
    await page.getByRole("button", { name: "Inspect calls", exact: true }).click();
    assert.equal(JSON.parse(await page.locator("output").innerText()).settingsReads, 0);
    assert.deepEqual(errors, []);
  } finally { await browser?.close(); await server?.close(); }
});
