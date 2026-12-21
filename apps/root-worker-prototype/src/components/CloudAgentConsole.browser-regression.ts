import assert from "node:assert/strict";
import { existsSync } from "node:fs";
import { fileURLToPath } from "node:url";
import test from "node:test";
import { chromium, type Browser } from "playwright";
import { createServer, type ViteDevServer } from "vite";

const executablePath = [
  "/Applications/Google Chrome.app/Contents/MacOS/Google Chrome",
  "/usr/bin/google-chrome",
  "/usr/bin/chromium",
].find(existsSync);

async function withHarness(
  mode: string,
  width: number,
  run: (page: import("playwright").Page) => Promise<void>,
) {
  let server: ViteDevServer | null = null;
  let browser: Browser | null = null;
  try {
    server = await createServer({
      root: fileURLToPath(new URL("../..", import.meta.url)),
      logLevel: "silent",
      server: { host: "127.0.0.1", port: 0, strictPort: false },
    });
    await server.listen();
    const address = server.httpServer?.address();
    assert.ok(address && typeof address !== "string");
    browser = await chromium.launch({ executablePath, headless: true });
    const page = await browser.newPage({ viewport: { width, height: 900 } });
    const errors: string[] = [];
    page.on("pageerror", (error) => errors.push(error.message));
    await page.goto(
      `http://127.0.0.1:${address.port}/src/testFixtures/cloudAgentHarness.html?mode=${mode}`,
    );
    await run(page);
    assert.deepEqual(errors, []);
  } finally {
    await browser?.close();
    await server?.close();
  }
}

test("list shows all five columns, expired markers, and no stop action (delete lives in the row menu)", { timeout: 90_000 }, async () => {
  await withHarness("list", 1280, async (page) => {
    await page.getByRole("heading", { name: "云端 Agent", exact: true }).waitFor();
    for (const heading of ["Agent", "绑定 bot", "身份", "状态", "创建"]) {
      assert.equal(
        await page.getByRole("columnheader", { name: heading }).count(),
        1,
      );
    }
    assert.equal(
      await page.locator(".cloud-agent-table").getByText("客服小助手", { exact: true }).count(),
      1,
    );
    assert.equal(
      await page.locator(".cloud-agent-table").getByText("user 已过期", { exact: true }).count(),
      1,
    );
    assert.match(
      await page.locator(".cloud-agent-summary").innerText(),
      /1 个 user 授权已过期/,
    );
    // No inline stop/delete buttons: deleting a cloud Agent is a row-menu
    // action (and the sidebar row's hover delete), never a list action.
    assert.equal(
      await page.getByRole("button", { name: /停止|删除/ }).count(),
      0,
    );
    assert.match(
      await page.locator(".cloud-agent-footnote").innerText(),
      /list_instances/,
    );
  });
});

test("filter chips isolate expired authorization only", { timeout: 90_000 }, async () => {
  await withHarness("list", 1280, async (page) => {
    await page.getByRole("tab", { name: /授权需处理/ }).click();
    await page.waitForTimeout(100);
    assert.equal(await page.locator(".cloud-agent-table tbody tr").count(), 1);
    assert.equal(
      await page.locator(".cloud-agent-table").getByText("值班助手", { exact: true }).count(),
      1,
    );
  });
});

test("wizard step 1 disables next until a name is entered", { timeout: 90_000 }, async () => {
  await withHarness("wizard", 1280, async (page) => {
    const next = page.getByRole("button", { name: /下一步：选择模型/ });
    await next.waitFor();
    assert.equal(await next.isDisabled(), true);
    await page.getByRole("textbox", { name: /^名称/ }).fill("客服助手");
    assert.equal(await next.isDisabled(), false);
  });
});

test("430pt list and wizard do not overflow horizontally", { timeout: 120_000 }, async () => {
  for (const mode of ["list", "wizard"]) {
    await withHarness(mode, 430, async (page) => {
      await page.waitForTimeout(150);
      const width = await page.evaluate(() => document.documentElement.scrollWidth);
      assert.equal(width, 430, `${mode} scrollWidth`);
      const bodyWidth = await page.evaluate(() => document.body.scrollWidth);
      assert.equal(bodyWidth, 430, `${mode} body scrollWidth`);
    });
  }
});

test("Esc closes the wizard and returns focus to the opener", { timeout: 90_000 }, async () => {
  await withHarness("console", 1280, async (page) => {
    const opener = page.getByRole("button", { name: "新建 Agent", exact: true });
    await opener.click();
    await page.getByRole("heading", { name: "新建云端 Agent" }).waitFor();
    await page.keyboard.press("Escape");
    await page
      .getByRole("heading", { name: "新建云端 Agent" })
      .waitFor({ state: "detached" });
    assert.equal(await opener.evaluate((node) => node === document.activeElement), true);
  });
});

test("expired authorization card focuses the regenerate action", { timeout: 90_000 }, async () => {
  await withHarness("authExpired", 1280, async (page) => {
    const regenerate = page.getByRole("button", { name: "重新生成", exact: true });
    await regenerate.waitFor();
    assert.equal(
      await regenerate.evaluate((node) => node === document.activeElement),
      true,
    );
    assert.match(
      await page.locator(".cloud-agent-auth-expired").innerText(),
      /仅 bot 身份|bot 身份/,
    );
  });
});

test("creating a bot opens the authorization flow and shows a QR code", { timeout: 90_000 }, async () => {
  await withHarness("wizard", 1280, async (page) => {
    await page.getByRole("textbox", { name: /^名称/ }).fill("客服助手");
    await page.getByRole("button", { name: "下一步：选择模型" }).click();
    await page.getByRole("button", { name: "下一步：绑定飞书 bot" }).click();
    await page.getByRole("button", { name: "创建并绑定飞书 bot" }).click();
    const waiting = page.locator(".cloud-agent-auth-waiting");
    await waiting.waitFor();
    await waiting.locator("img").waitFor();
    assert.equal(await waiting.locator("img").count(), 1);
    assert.equal(await page.locator(".cloud-agent-bind input[type=\"password\"]").count(), 0);
    assert.equal(await page.getByRole("button", { name: "跳过，稍后绑定" }).isEnabled(), true);
    const created = page.locator(".cloud-agent-saved-bot");
    await created.waitFor();
    assert.match(await created.innerText(), /cli_created_bot/);
    assert.equal(await page.getByRole("button", { name: "下一步：确认启动" }).isEnabled(), true);
  });
});

test("model step loads the TRAE catalog, carries reason/context into the confirm step and spawn payload", { timeout: 90_000 }, async () => {
  await withHarness("wizard", 1280, async (page) => {
    await page.getByRole("textbox", { name: /^名称/ }).fill("客服助手");
    await page.getByRole("button", { name: "下一步：选择模型" }).click();
    const modelSelect = page.locator(".cloud-agent-model-step select").first();
    await modelSelect.waitFor();
    assert.equal(await modelSelect.inputValue(), "trae-pro");
    assert.match(await page.locator(".cloud-agent-model-step").innerText(), /TRAE Pro/);
    assert.match(await page.locator(".cloud-agent-model-step").innerText(), /默认 context 128,000/);

    const contextInput = page.locator(".cloud-agent-model-step input").first();
    assert.match(await contextInput.getAttribute("placeholder") ?? "", /128,000/);
    await contextInput.fill("512000");
    await contextInput.blur();
    assert.equal(
      await page.getByRole("button", { name: "下一步：绑定飞书 bot" }).isDisabled(),
      true,
    );
    assert.match(
      await page.locator(".cloud-agent-model-step").innerText(),
      /context 不能超过 256,000/,
    );
    await contextInput.fill("64000");
    assert.equal(
      await page.getByRole("button", { name: "下一步：绑定飞书 bot" }).isDisabled(),
      false,
    );

    await page.getByRole("button", { name: "下一步：绑定飞书 bot" }).click();
    await page.getByRole("button", { name: "跳过，稍后绑定" }).click();
    const confirm = await page.locator(".cloud-agent-wizard").innerText();
    assert.match(confirm, /TRAE Pro/);
    assert.match(confirm, /high/);
    assert.match(confirm, /64,000/);

    await page.getByRole("button", { name: "启动 Agent" }).click();
    const inputs = await page.evaluate(
      () => (window as unknown as { cloudAgentSpawnInputs: unknown[] }).cloudAgentSpawnInputs,
    );
    assert.deepEqual(inputs, [
      {
        name: "客服助手",
        description: "",
        builtinModel: "trae-pro",
        reasoningEffort: "high",
        contextWindow: 64000,
      },
    ]);
  });
});

test("creating a bot opens the authorization page in the system browser, not an Electron popup", { timeout: 90_000 }, async () => {
  await withHarness("wizardOpenLink", 1280, async (page) => {
    await page.getByRole("textbox", { name: /^名称/ }).fill("客服助手");
    await page.getByRole("button", { name: "下一步：选择模型" }).click();
    await page.locator(".cloud-agent-model-step select").first().waitFor();
    await page.getByRole("button", { name: "下一步：绑定飞书 bot" }).click();
    await page.getByRole("button", { name: "创建并绑定飞书 bot" }).click();
    await page.locator(".cloud-agent-saved-bot").waitFor();
    const calls = await page.evaluate(
      () => (window as unknown as { cloudAgentCalls: string[] }).cloudAgentCalls,
    );
    assert.equal(
      calls.some((call) => call.startsWith("openLink:https://accounts.feishu.cn/")),
      true,
      `expected openLink call, saw ${calls.join(", ")}`,
    );
    assert.equal(
      calls.some((call) => call.startsWith("windowOpen:")),
      false,
      `unexpected window.open call, saw ${calls.join(", ")}`,
    );
  });
});

test("canceling a dirty wizard closes immediately and skipping bot leaves it unbound", { timeout: 90_000 }, async () => {
  await withHarness("console", 1280, async (page) => {
    await page.getByRole("button", { name: "新建 Agent", exact: true }).click();
    await page.getByRole("textbox", { name: /^名称/ }).fill("客服助手");
    await page.getByRole("button", { name: "取消", exact: true }).click();
    await page
      .getByRole("heading", { name: "新建云端 Agent" })
      .waitFor({ state: "detached" });

    await page.getByRole("button", { name: "新建 Agent", exact: true }).click();
    await page.getByRole("textbox", { name: /^名称/ }).fill("客服助手");
    await page.getByRole("button", { name: "下一步：选择模型" }).click();
    await page.locator(".cloud-agent-model-step select").first().waitFor();
    await page.getByRole("button", { name: "下一步：绑定飞书 bot" }).click();
    await page.getByRole("button", { name: "跳过，稍后绑定" }).click();
    assert.match(await page.locator(".cloud-agent-wizard").innerText(), /未绑定（稍后绑定）/);
    await page.getByRole("button", { name: "启动 Agent" }).click();
    const calls = await page.evaluate(
      () => (window as unknown as { cloudAgentCalls: string[] }).cloudAgentCalls,
    );
    assert.deepEqual(calls, ["spawn"]);
    const inputs = await page.evaluate(
      () => (window as unknown as { cloudAgentSpawnInputs: unknown[] }).cloudAgentSpawnInputs,
    );
    assert.deepEqual(inputs, [
      {
        name: "客服助手",
        description: "",
        builtinModel: "trae-pro",
        reasoningEffort: "high",
      },
    ]);
  });
});

test("a partial failure closes the wizard and warns on the list", { timeout: 90_000 }, async () => {
  await withHarness("consolePartial", 1280, async (page) => {
    await page.getByRole("button", { name: "新建 Agent", exact: true }).click();
    await page.getByRole("textbox", { name: /^名称/ }).fill("客服助手");
    await page.getByRole("button", { name: "下一步：选择模型" }).click();
    await page.locator(".cloud-agent-model-step select").first().waitFor();
    await page.getByRole("button", { name: "下一步：绑定飞书 bot" }).click();
    await page.getByRole("button", { name: "跳过，稍后绑定" }).click();
    await page.getByRole("button", { name: "启动 Agent" }).click();
    const notice = page.locator(".cloud-agent-partial");
    await notice.waitFor();
    assert.match(await notice.innerText(), /thread-partial/);
    assert.equal(
      await page.getByRole("heading", { name: "新建云端 Agent" }).count(),
      0,
    );
    const calls = await page.evaluate(
      () => (window as unknown as { cloudAgentCalls: string[] }).cloudAgentCalls,
    );
    assert.equal(calls.filter((call) => call === "spawn").length, 1);
  });
});
