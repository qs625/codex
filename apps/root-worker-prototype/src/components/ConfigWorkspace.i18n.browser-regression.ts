import assert from "node:assert/strict";
import { existsSync } from "node:fs";
import { fileURLToPath } from "node:url";
import test from "node:test";
import { chromium, type Browser, type Locator } from "playwright";
import { createServer, type ViteDevServer } from "vite";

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
    await model.selectOption("raw-dirty-model");
    const originalNode = await model.elementHandle();
    await page.getByRole("button", { name: "Language Chinese", exact: true }).click();
    await page.getByRole("heading", { name: "用户 Config", exact: true }).waitFor();
    assert.equal(await originalNode!.evaluate((element) => element.isConnected), true);
    assert.equal(await model.inputValue(), "raw-dirty-model");
    await page.getByRole("button", { name: "Inspect calls", exact: true }).click();
    assert.equal(JSON.parse(await page.locator("output").innerText()).reads.length, initialReadCount);
    assert.match(await page.locator(".config-workspace-target").innerText(), /\/home\/config.toml/);
    await page.getByRole("tab", { name: "Provider", exact: true }).click();
    await page.locator('[data-provider-id="custom"] > button.config-provider-option').click();
    await page.locator("#provider-id").fill("raw-renamed-provider");
    await page.getByRole("tab", { name: "Config", exact: true }).click();
    const ref = page.locator("#config-field-model_provider");
    const referenceId = await ref.getAttribute("aria-describedby");
    assert.equal(await ref.getAttribute("aria-invalid"), "true");
    assert.match(await page.locator("#config-provider-reference-error").innerText(), /custom/);
    const chineseReferenceError = await page.locator("#config-provider-reference-error").innerText();
    await page.getByRole("button", { name: "Language English", exact: true }).click();
    assert.equal(await model.inputValue(), "raw-dirty-model");
    await page.getByRole("tab", { name: "Providers", exact: true }).click();
    await page.getByRole("button", { name: "Undo rename", exact: true }).waitFor();
    assert.equal(await page.locator("#provider-id").inputValue(), "raw-renamed-provider");
    await page.getByRole("tab", { name: "Config", exact: true }).click();
    const englishReferenceError = await page.locator("#config-provider-reference-error").innerText();
    assert.notEqual(englishReferenceError, chineseReferenceError);
    assert.match(englishReferenceError, /custom/);
    assert.equal(await ref.getAttribute("aria-describedby"), referenceId);
    assert.equal(await page.getByLabel("Image provider", { exact: true }).isVisible(), true);
    await page.getByRole("button", { name: "Language Chinese", exact: true }).click();
    assert.equal(await page.getByLabel("图片生成 Provider", { exact: true }).isVisible(), true);
    await page.getByRole("button", { name: "Language English", exact: true }).click();
    assert.equal(await model.inputValue(), "raw-dirty-model");
    await page.getByRole("tab", { name: "Instructions", exact: true }).click();
    await page.getByRole("alertdialog").waitFor();
    await page.getByRole("button", { name: "Language Chinese", exact: true }).click();
    await page.getByRole("button", { name: "保存并继续", exact: true }).waitFor();
    assert.equal(await page.getByRole("button", { name: "保存并继续", exact: true }).isDisabled(), true);
    await page.getByRole("button", { name: "取消", exact: true }).click();
    assert.equal(await model.inputValue(), "raw-dirty-model");
    await page.getByRole("button", { name: "放弃更改", exact: true }).click();
    await page.getByRole("tab", { name: "指令", exact: true }).click();
    await page.getByRole("heading", { name: "First source", exact: true }).waitFor();
    assert.match(await page.getByLabel("来源", { exact: true }).innerText(), /\/home\/instructions/);
    assert.doesNotMatch(await page.getByLabel("所选来源预览").innerText(), /\/home\/instructions\/first.md/);
    await page.getByRole("button", { name: "Toggle resource failure", exact: true }).click();
    await page.getByRole("button", { name: /instructions second/ }).click();
    await page.getByRole("button", { name: "重试读取来源文件", exact: true }).waitFor();
    await page.getByRole("button", { name: "Language English", exact: true }).click();
    assert.equal(await page.locator(".config-resource-row").filter({ has: page.getByRole("button", { pressed: true }) }).getByRole("button", { name: "Open file", exact: true }).isDisabled(), true);
    await page.getByRole("button", { name: "Toggle resource failure", exact: true }).click();
    await page.getByRole("button", { name: "Retry source read", exact: true }).click();
    await page.getByRole("heading", { name: "Second source", exact: true }).waitFor();
    await page.getByRole("tab", { name: "Config", exact: true }).click();
    await page.getByRole("tab", { name: "Current thread context", exact: true }).click();
    await page.getByRole("button", { name: "Show thread", exact: true }).waitFor();
    await page.getByRole("button", { name: "Language Chinese", exact: true }).click();
    await page.getByRole("button", { name: "查看 Thread", exact: true }).waitFor();
    assert.match(await page.locator(".config-workspace-header").innerText(), /\/work\/A/);
    await page.getByRole("tab", { name: "用户默认配置", exact: true }).click();
    await page.getByRole("tab", { name: "Provider", exact: true }).click();
    await page.locator('[data-provider-id="openai"] > button.config-provider-option').click();
    await page.getByLabel("OpenAI API 密钥", { exact: true }).fill("raw-secret-draft");
    await page.getByRole("button", { name: "Language English", exact: true }).click();
    assert.equal(await page.getByLabel("OpenAI API key", { exact: true }).inputValue(), "raw-secret-draft");
    await page.getByRole("tab", { name: "Application", exact: true }).click();
    await page.getByLabel("WebSocket endpoint", { exact: true }).fill("https://invalid.test");
    await page.getByRole("button", { name: "Language Chinese", exact: true }).click();
    await page.getByRole("button", { name: "Language English", exact: true }).click();
    assert.equal(await page.getByLabel("WebSocket endpoint", { exact: true }).inputValue(), "https://invalid.test");
    assert.match(await page.locator(".android-connect-card").innerText(), /Endpoint must start with ws:\/\/ or wss:\/\//);
    assert.match(await page.locator(".config-connections").innerText(), /raw listener unavailable/);
    await page.getByRole("button", { name: /^Run configuration, model/ }).click();
    await page.getByRole("radio", { name: "high", exact: true }).click();
    await page.getByRole("button", { name: "Language Chinese", exact: true }).click();
    await page.getByRole("button", { name: "应用", exact: true }).waitFor();
    assert.equal(await page.getByRole("radio", { name: "high", exact: true }).getAttribute("aria-checked"), "true");
    assert.match(await page.locator(".run-config-popover").innerText(), /Raw Model/);
    await page.getByRole("button", { name: "取消", exact: true }).click();
    await page.getByRole("button", { name: "Inspect calls", exact: true }).click();
    assert.equal(JSON.parse(await page.locator("output").innerText()).writes.length, 0);
    assert.equal(JSON.parse(await page.locator("output").innerText()).runApplies, 0);

    await page.goto(`${url}&compactSource=file`);
    await page.getByRole("button", { name: "Language English", exact: true }).click();
    await page.getByRole("tab", { name: "Compact", exact: true }).click();
    const compact = page.locator(".config-workspace-resource");
    for (const scope of ["user", "thread"]) {
      await page.getByRole("tab", { name: scope === "user" ? "User defaults" : "Current thread context", exact: true }).click();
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
      await page.getByRole("tab", { name: section === "instructions" ? "Instructions" : "Skills", exact: true }).click();
      for (const scope of ["user", "thread"]) {
        await page.getByRole("tab", { name: scope === "user" ? "User defaults" : "Current thread context", exact: true }).click();
        await page.getByRole("heading", { name: "First source", exact: true }).waitFor();
        const first = page.locator(".config-resource-select").first();
        await first.focus();
        await page.keyboard.press("ArrowDown");
        await page.getByRole("heading", { name: "Second source", exact: true }).waitFor();
        const selectedRow = page.locator(".config-resource-row").nth(1);
        for (const locale of ["en", "zh"]) {
          await page.getByRole("button", { name: locale === "en" ? "Language English" : "Language Chinese", exact: true }).click();
          const label = locale === "en" ? "Open file" : "打开文件";
          const open = selectedRow.getByRole("button", { name: label, exact: true });
          const disabled = page.locator(".config-resource-open").first();
          await checkOpenIcon(open, label);
          await checkOpenIcon(disabled, label);
          assert.equal(await disabled.isDisabled(), true);
          assert.match(await selectedRow.innerText(), new RegExp(`/home/${section}/second.md`));
          for (const width of [1000, 390]) {
            await page.setViewportSize({ width, height: 750 });
            const rowBox = await selectedRow.boundingBox();
            const buttonBox = await open.boundingBox();
            assert.ok(rowBox && buttonBox && Math.abs(rowBox.x + rowBox.width - buttonBox.x - buttonBox.width) < 1);
            assert.equal(await page.evaluate(() => document.documentElement.scrollWidth <= innerWidth), true);
          }
          await selectedRow.locator(".config-resource-select").focus();
          await page.keyboard.press("Tab");
          assert.equal(await open.evaluate((element) => element === document.activeElement), true);
          assert.equal(await open.evaluate((element) => getComputedStyle(element).outlineStyle), "solid");
          await page.keyboard.press("Enter");
          assert.equal(await page.locator("output").innerText(), `/home/${section}/second.md`);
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
    await page.getByRole("tab", { name: "Application", exact: true }).click();
    const settings = page.locator(".config-connections");
    await settings.getByRole("heading", { name: "Application", exact: true }).waitFor();
    const fontSize = settings.getByLabel("Font size", { exact: true });
    await fontSize.fill("16");
    assert.equal(await fontSize.inputValue(), "16");
    assert.equal(await settings.locator(".android-connect-qr img").count(), 0);
    await page.getByRole("button", { name: "Language Chinese", exact: true }).click();
    assert.equal(await settings.locator('input[type="number"]').first().inputValue(), "16");
    await page.getByRole("button", { name: "Language English", exact: true }).click();
    await page.getByRole("button", { name: "Inspect calls", exact: true }).click();
    assert.equal(JSON.parse(await page.locator("output").innerText()).settingsReads, 0);
    assert.deepEqual(errors, []);
  } finally { await browser?.close(); await server?.close(); }
});
