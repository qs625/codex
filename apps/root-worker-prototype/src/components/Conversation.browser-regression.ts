import test from "node:test";
import assert from "node:assert/strict";
import { existsSync } from "node:fs";
import { resolve } from "node:path";
import { fileURLToPath } from "node:url";

import { chromium, type Browser, type Page } from "playwright";
import { createServer, type ViteDevServer } from "vite";

const appRoot = fileURLToPath(new URL("../..", import.meta.url));
const browserExecutable = resolveBrowserExecutable();

test("summary observes the coalesced layout and rejects a hidden replacement revision", { timeout: 30_000 }, async () => {
  const server = await createServer({ root: appRoot, logLevel: "silent", server: { host: "127.0.0.1", port: 0 } });
  let browser: Browser | null = null;
  try {
    await server.listen();
    const address = server.httpServer?.address();
    assert.ok(address && typeof address !== "string");
    browser = await chromium.launch({ executablePath: browserExecutable, headless: true });
    for (const mode of ["unchanged", "hidden", "replacement"]) {
      const page = await browser.newPage();
      const prefix = "[morpheus] stream-summary ";
      const summaries: string[] = [];
      page.on("console", (event) => { if (event.text().startsWith(prefix)) summaries.push(event.text()); });
      await page.goto(`http://127.0.0.1:${address.port}/src/testFixtures/conversationLayoutHarness.html?summary`);
      await page.getByRole("button", { name: "Summary start" }).click();
      await page.locator(".markdown-content").waitFor();
      if (mode === "hidden") await page.getByRole("button", { name: "Summary hide" }).click();
      const message = page.waitForEvent("console", { predicate: (event) => event.text().startsWith(prefix), timeout: 8000 });
      await page.getByRole("button", { name: mode === "unchanged" ? "Summary unchanged" : "Summary replace" }).click();
      if (mode === "replacement") {
        await page.evaluate(() => new Promise<void>((resolve) => requestAnimationFrame(() => resolve())));
        assert.equal(summaries.length, 0, "visible stale row shares text but not the terminal revision");
        await page.getByRole("button", { name: "Summary commit replacement" }).click();
      }
      const row = JSON.parse((await message).text().slice(prefix.length));
      assert.equal(row.sourceComplete, mode === "unchanged");
      assert.equal(row.finalCommitObserved, mode !== "hidden");
      assert.equal(row.ingressCount, 2);
      assert.deepEqual(row.checkpoints[0][1], row.checkpoints[1][1]);
      if (mode === "unchanged") {
        assert.ok(row.finalLayout[1] <= row.completion[1]);
        assert.equal(row.finalLayout[0], 512);
      }
      await page.close();
    }
  } finally {
    await browser?.close();
    await server.close();
  }
});

test("output diagnostics pair fixture ingress with visible layout commits", { timeout: 30_000 }, async () => {
  const server = await createServer({ root: appRoot, logLevel: "silent", server: { host: "127.0.0.1", port: 0 } });
  let browser: Browser | null = null;
  try {
    await server.listen();
    const address = server.httpServer?.address();
    assert.ok(address && typeof address !== "string");
    browser = await chromium.launch({ executablePath: browserExecutable, headless: true });
    for (const enabled of [false, true]) {
      const page = await browser.newPage();
      const records: Array<{ boundary: string; itemId: string; textLength: number; monotonicMs: number }> = [];
      const pending: Array<Promise<(typeof records)[number] & { operation: string }>> = [];
      page.on("console", (message) => {
        if (message.text().startsWith("[morpheus] client-performance")) {
          const payload = message.args()[1];
          if (payload) pending.push(payload.jsonValue());
        }
      });
      if (enabled) await page.addInitScript(() => localStorage.setItem("morpheus:client-performance", "1"));
      await page.goto(`http://127.0.0.1:${address.port}/src/testFixtures/conversationLayoutHarness.html`);
      await page.getByRole("button", { name: "Start fixture stream" }).click();
      await page.getByText("Hello", { exact: true }).waitFor({ state: "visible" });
      await page.getByRole("button", { name: "Finish fixture stream" }).click();
      await page.getByText("Hello world", { exact: true }).waitFor({ state: "visible" });
      await page.evaluate(() => new Promise<void>((resolve) => requestAnimationFrame(() => resolve())));
      records.push(...(await Promise.all(pending)).filter((record) => record.operation === "stream_output"));
      if (enabled) {
        assert.ok(records.every((record) => record.itemId === "fixture-stream"));
        assert.deepEqual(records.map(({ boundary, textLength }) => [boundary, textLength]), [
          ["delta_ingress", 5], ["visible_layout_commit", 5],
          ["delta_ingress", 1], ["delta_ingress", 5],
          ["completion_ingress", 11], ["visible_layout_commit", 11],
        ]);
        console.info("Fixture output correlation", JSON.stringify(records));
      } else {
        assert.deepEqual(records, []);
      }
      await page.close();
    }
  } finally {
    await browser?.close();
    await server.close();
  }
});

test("continuous patch group renders patch rows as peers with independent recorded targets", { timeout: 45_000 }, async () => {
  let server: ViteDevServer | null = null;
  let browser: Browser | null = null;
  try {
    server = await createServer({ root: appRoot, logLevel: "silent", server: { host: "127.0.0.1", port: 0 } });
    await server.listen();
    const address = server.httpServer?.address();
    assert.ok(address && typeof address !== "string");
    browser = await chromium.launch({ executablePath: browserExecutable, headless: true });
    const page = await browser.newPage({ locale: "en-US" });
    const errors: string[] = [];
    page.on("pageerror", error => errors.push(error.message));
    await page.addInitScript(() => localStorage.setItem("morpheus.ui.locale", "en"));
    await page.goto(`http://127.0.0.1:${address.port}/src/testFixtures/patchGroupHarness.html`);
    const group = page.locator('article[data-tool-category="group"]');
    const header = group.locator(":scope > .message-main > .tool-v3-header");
    await header.waitFor();
    assert.equal(await header.getAttribute("aria-expanded"), "false");
    const groupId = await header.getAttribute("aria-controls");
    await header.click();
    // Exactly one group header; the three patches are peer rows, not nested groups.
    assert.equal(await group.locator(".tool-v3-header").count(), 1);
    assert.equal(await page.locator("article.tool-v3-group").count(), 1);
    assert.equal(await page.locator("article.tool-row").count(), 1);
    const row = (id: string) => group.locator(`.tool-v3-patch[data-conversation-entry-ids="${id}"] > .tool-v3-patch-row`);
    const files = (id: string) => group.locator(`.tool-v3-patch[data-conversation-entry-ids="${id}"] [data-patch-file-index]`);
    // Ordinary tool rows and patch rows share one row grid: same left edge,
    // same height, and no inner cluster box.
    const before = group.locator('.tool-v3-row[data-tool-transaction-id="before"]');
    const after = group.locator('.tool-v3-row[data-tool-transaction-id="after"]');
    const beforeBox = await before.boundingBox();
    const patchBox = await row("first").boundingBox();
    const afterBox = await after.boundingBox();
    assert.ok(beforeBox && patchBox && afterBox);
    assert.equal(Math.round(patchBox.x), Math.round(beforeBox.x));
    assert.equal(Math.round(patchBox.x), Math.round(afterBox.x));
    assert.equal(Math.round(patchBox.height), Math.round(beforeBox.height));
    assert.equal(Math.round(patchBox.height), Math.round(afterBox.height));
    assert.equal(await group.locator(".tool-v3-patch > .tool-v3-cluster").count(), 0);
    // Consecutive patch wrappers must keep the 1px row separator that
    // `button + button` gives ordinary rows; the wrappers break that sibling
    // selector, so the wrap-specific rule has to cover patch + patch too.
    const borderTop = (selector: string) =>
      page.locator(selector).evaluate((element) =>
        getComputedStyle(element as HTMLElement).borderTopWidth,
      );
    assert.equal(await borderTop('.tool-v3-patch[data-conversation-entry-ids="first"]'), "1px");
    assert.equal(await borderTop('.tool-v3-patch[data-conversation-entry-ids="second"]'), "1px");
    assert.equal(await borderTop('.tool-v3-patch[data-conversation-entry-ids="third"]'), "1px");
    assert.equal(await borderTop('.tool-v3-row[data-tool-transaction-id="after"]'), "1px");
    for (const id of ["first", "second", "third"]) {
      assert.equal(await row(id).getAttribute("aria-expanded"), "false");
      assert.equal(await files(id).first().isVisible(), false);
    }
    await row("first").click();
    assert.equal(await row("first").getAttribute("aria-expanded"), "true");
    assert.equal(await files("first").count(), 2);
    await files("first").nth(1).click();
    const open = async () => JSON.parse(await page.locator("#opened").textContent() ?? "null");
    const firstOnly = await open();
    assert.equal(firstOnly.itemId, "first");
    assert.equal(firstOnly.index, 1);
    assert.equal(firstOnly.triggerPath, "first-only.ts");
    assert.equal(firstOnly.connected, true);
    await row("third").click();
    await files("third").nth(0).click();
    const thirdSamePath = await open();
    assert.equal(thirdSamePath.itemId, "third");
    // Running patch keeps its rows but they are navigation-disabled.
    await row("second").click();
    assert.equal(await files("second").nth(0).getAttribute("aria-disabled"), "true");
    await page.locator("#finish").click();
    assert.equal(await files("second").nth(0).getAttribute("aria-disabled"), "false");
    await page.locator("#revision").click();
    await files("second").nth(0).click();
    assert.equal((await open()).revision, 1);
    assert.equal((await open()).itemId, "second");
    // Appending a fourth patch keeps the group header and its control stable.
    await page.locator("#append").click();
    assert.equal(await header.getAttribute("aria-controls"), groupId);
    assert.equal(await header.getAttribute("aria-expanded"), "true");
    assert.equal(await group.locator(".tool-v3-header").count(), 1);
    assert.equal(await row("fourth").count(), 1);
    // Esc inside an open patch row collapses only that row, not the group.
    await files("first").nth(1).focus();
    await page.keyboard.press("Escape");
    assert.equal(await row("first").getAttribute("aria-expanded"), "false");
    assert.equal(await header.getAttribute("aria-expanded"), "true");
    assert.equal(await page.evaluate(() => document.activeElement?.className ?? ""), "tool-v3-row tool-v3-row-ordinary tool-v3-patch-row done");
    // Collapsing the group hides everything, including still-open patch rows.
    await header.click();
    assert.equal(await group.locator('[data-patch-file-path="third-only.ts"]').isVisible(), false);
    await header.click();
    assert.equal(await row("third").getAttribute("aria-expanded"), "true");
    assert.equal(await group.locator('[data-patch-file-path="third-only.ts"]').isVisible(), true);
    assert.deepEqual(errors, []);
  } finally {
    await Promise.allSettled([...(browser ? [browser.close()] : []), ...(server ? [server.close()] : [])]);
  }
});

function resolveBrowserExecutable() {
  const configured = process.env.CHROME_EXECUTABLE_PATH?.trim();
  if (configured) {
    assert.ok(
      existsSync(configured),
      `CHROME_EXECUTABLE_PATH does not exist: ${configured}`,
    );
    return configured;
  }
  const candidates =
    process.platform === "darwin"
      ? ["/Applications/Google Chrome.app/Contents/MacOS/Google Chrome"]
      : process.platform === "win32"
        ? [
            resolve(
              process.env.PROGRAMFILES ?? "C:\\Program Files",
              "Google/Chrome/Application/chrome.exe",
            ),
            resolve(
              process.env["PROGRAMFILES(X86)"] ?? "C:\\Program Files (x86)",
              "Google/Chrome/Application/chrome.exe",
            ),
          ]
        : [
            "/usr/bin/google-chrome",
            "/usr/bin/google-chrome-stable",
            "/usr/bin/chromium",
            "/usr/bin/chromium-browser",
          ];
  const executable = candidates.find((candidate) => existsSync(candidate));
  assert.ok(
    executable,
    "Chrome/Chromium executable not found; set CHROME_EXECUTABLE_PATH.",
  );
  return executable;
}

test(
  "lightweight inter-agent messages preserve interaction state",
  { timeout: 90_000 },
  async () => {
    let server: ViteDevServer | null = null;
    let browser: Browser | null = null;

    try {
      server = await createServer({
        root: appRoot,
        logLevel: "silent",
        server: {
          host: "127.0.0.1",
          port: 0,
        },
      });
      await server.listen();
      const address = server.httpServer?.address();
      assert.ok(address && typeof address !== "string");

      browser = await chromium.launch({
        executablePath: browserExecutable,
        headless: true,
      });
      const page = await browser.newPage({ locale: "en-US" });
      await page.addInitScript(() => localStorage.setItem("morpheus.ui.locale", "en"));
      await page.goto(
        `http://127.0.0.1:${address.port}/src/testFixtures/interAgentCardHarness.html`,
      );
      const message = page.locator(
        '[data-conversation-entry-ids="browser-image"]',
      );
      await message.waitFor();
      const mention = message.locator(".inter-agent-mention");
      assert.equal(await mention.textContent(), "@owner_dev_2");
      assert.equal(
        await mention.getAttribute("data-agent-path"),
        "/self/owner_dev_2",
      );
      const bubble = message.locator(".message-bubble");
      const expand = message.getByRole("button", { name: "Show full message" });
      assert.equal(await message.getAttribute("data-expanded"), "false");
      assert.equal(
        await message.locator(".inter-agent-image-placeholder").count(),
        2,
      );
      await bubble.click();
      assert.equal(
        await page.getByTestId("inspected-entry").textContent(),
        "browser-image",
      );
      assert.equal(await page.getByTestId("inspect-count").textContent(), "1");
      assert.equal(
        await message.getByRole("button", { name: "Inspect message" }).count(),
        0,
      );
      // Only the expand icon remains, and it sits after the message content
      // at the end of the bubble rather than in the outgoing header/byline.
      assert.equal(
        await message.locator(".inter-agent-message-content + .inter-agent-message-controls .inter-agent-expand").count(),
        1,
      );
      assert.equal(
        await message.locator(".inter-agent-outgoing-head .inter-agent-message-controls, .inter-agent-byline .inter-agent-message-controls").count(),
        0,
      );
      assert.equal(await expand.textContent(), "");
      await bubble.click({ position: { x: 120, y: 20 } });
      assert.equal(
        await page.getByTestId("inspected-entry").textContent(),
        "browser-image",
      );
      assert.equal(await page.getByTestId("inspect-count").textContent(), "2");
      const link = message.getByRole("link", { name: "linked evidence" });
      await link.click();
      assert.equal(
        await page.getByTestId("opened-link").textContent(),
        "https://example.com/evidence",
      );
      assert.equal(await page.getByTestId("inspect-count").textContent(), "2");
      await link.focus();
      await page.keyboard.press("Enter");
      assert.equal(await page.getByTestId("inspect-count").textContent(), "2");
      await mention.click();
      assert.equal(
        await page.getByTestId("navigated-thread").textContent(),
        "thread-worker",
      );
      assert.equal(
        await page.getByTestId("navigated-agent-path").textContent(),
        "/self/owner_dev_2",
      );
      await expand.focus();
      await expand.click();
      assert.equal(await message.getAttribute("data-expanded"), "true");
      const expandedToggle = message.getByRole("button", { name: "Show less" });
      assert.equal(
        await expandedToggle.evaluate((element) =>
          element.classList.contains("is-open"),
        ),
        true,
      );
      await page.waitForFunction(() => {
        const toggle = document.querySelector(
          ".inter-agent-expand.is-open svg",
        );
        return (
          toggle != null &&
          getComputedStyle(toggle).transform === "matrix(-1, 0, 0, -1, 0, 0)"
        );
      });
      assert.equal(
        await expandedToggle
          .locator("svg")
          .evaluate((element) => getComputedStyle(element).transform),
        "matrix(-1, 0, 0, -1, 0, 0)",
      );
      // Focus stays on the same icon button; its accessible name flips to the
      // collapsed-state label ("Show less").
      assert.equal(
        await page.evaluate(() =>
          document.activeElement?.getAttribute("aria-label"),
        ),
        "Show less",
      );
      assert.equal(
        await message.getByRole("button", { name: "Show less" }).count(),
        1,
      );
      assert.equal(
        await message.locator(".inter-agent-image-placeholder").textContent(),
        "Image unavailable",
      );
      await page.setViewportSize({ width: 400, height: 900 });
      assert.ok(
        (await message.evaluate(
          (element) => element.getBoundingClientRect().right,
        )) <= 400,
      );
    } finally {
      await Promise.allSettled([
        ...(browser ? [browser.close()] : []),
        ...(server ? [server.close()] : []),
      ]);
    }
  },
);

async function settleConversationLayout(page: Page) {
  await page.evaluate(() => new Promise<void>((resolve) => {
    requestAnimationFrame(() => requestAnimationFrame(() =>
      requestAnimationFrame(() => requestAnimationFrame(() => resolve())),
    ));
  }));
}

async function assertConversationRowsDoNotOverlap(page: Page) {
  const rows = await page.locator(".conversation-virtual-row").evaluateAll(
    (elements) => elements.map((element) => {
      const row = element.getBoundingClientRect();
      const content = element.firstElementChild!.getBoundingClientRect();
      return { top: row.top, bottom: Math.max(row.bottom, content.bottom) };
    }),
  );
  assert.ok(rows.length >= 4, "exercise multiple real virtual rows");
  for (let index = 1; index < rows.length; index++) {
    assert.ok(rows[index].top >= rows[index - 1].bottom,
      `rows ${index - 1}/${index} overlap: ${JSON.stringify(rows)}`);
  }
}

test("user message rows mirror assistant columns with visible avatars", { timeout: 45_000 }, async () => {
  let server: ViteDevServer | null = null;
  let browser: Browser | null = null;
  try {
    server = await createServer({ root: appRoot, logLevel: "silent", server: { host: "127.0.0.1", port: 0 } });
    await server.listen();
    const address = server.httpServer?.address();
    assert.ok(address && typeof address !== "string");
    browser = await chromium.launch({ executablePath: browserExecutable, headless: true });
    const page = await browser.newPage({ viewport: { width: 1500, height: 850 } });
    await page.goto(`http://127.0.0.1:${address.port}/src/testFixtures/conversationLayoutHarness.html?alignment=1`);
    await page.locator('[data-conversation-entry-ids="alignment-user"]').waitFor();
    await settleConversationLayout(page);

    const measure = async () => page.evaluate(() => {
      const selectors = {
        agentRow: '[data-conversation-entry-ids="alignment-agent"]',
        agentAvatar: '[data-conversation-entry-ids="alignment-agent"] .message-avatar',
        agentMain: '[data-conversation-entry-ids="alignment-agent"] .message-main',
        userRow: '[data-conversation-entry-ids="alignment-user"]',
        userAvatar: '[data-conversation-entry-ids="alignment-user"] .message-avatar',
        userMain: '[data-conversation-entry-ids="alignment-user"] .message-main',
        userBubble: '[data-conversation-entry-ids="alignment-user"] .message-bubble',
        mcpRow: '[data-conversation-entry-ids="alignment-mcp"]',
        mcpMain: '[data-conversation-entry-ids="alignment-mcp"] .mcp-input-main',
        clientRow: '[data-conversation-entry-ids="alignment-client"]',
        clientAvatar: '[data-conversation-entry-ids="alignment-client"] .message-avatar',
        clientMain: '[data-conversation-entry-ids="alignment-client"] .mcp-input-main',
      };
      const result: Record<string, {
        left: number;
        right: number;
        width: number;
        visible: boolean;
      } | number> = { viewportWidth: window.innerWidth };
      for (const [name, selector] of Object.entries(selectors)) {
        const element = document.querySelector(selector);
        if (!element) throw new Error(`missing ${selector}`);
        const rect = element.getBoundingClientRect();
        result[name] = {
          left: rect.left,
          right: rect.right,
          width: rect.width,
          visible: getComputedStyle(element).display !== "none",
        };
      }
      return result;
    });

    const assertAligned = async (width: number) => {
      const geometry = await measure();
      const agentRow = geometry.agentRow as {
        left: number; right: number; width: number; visible: boolean;
      };
      const agentAvatar = geometry.agentAvatar as {
        left: number; right: number; width: number; visible: boolean;
      };
      const agentMain = geometry.agentMain as {
        left: number; right: number; width: number; visible: boolean;
      };
      const userRow = geometry.userRow as {
        left: number; right: number; width: number; visible: boolean;
      };
      const userAvatar = geometry.userAvatar as {
        left: number; right: number; width: number; visible: boolean;
      };
      const userMain = geometry.userMain as {
        left: number; right: number; width: number; visible: boolean;
      };
      const userBubble = geometry.userBubble as {
        left: number; right: number; width: number; visible: boolean;
      };
      const mcpMain = geometry.mcpMain as {
        left: number; right: number; width: number; visible: boolean;
      };
      const mcpRow = geometry.mcpRow as {
        left: number; right: number; width: number; visible: boolean;
      };
      const clientRow = geometry.clientRow as {
        left: number; right: number; width: number; visible: boolean;
      };
      const clientAvatar = geometry.clientAvatar as {
        left: number; right: number; width: number; visible: boolean;
      };
      const clientMain = geometry.clientMain as {
        left: number; right: number; width: number; visible: boolean;
      };
      const viewportWidth = geometry.viewportWidth as number;
      assert.ok(userAvatar.visible, `${width}: user avatar must be visible`);
      assert.ok(agentAvatar.visible, `${width}: assistant avatar must be visible`);
      assert.ok(Math.abs(userAvatar.width - agentAvatar.width) <= 1);
      assert.ok(Math.abs(userMain.width - agentMain.width) <= 1,
        `${width}: user/assistant main columns must share width: ${JSON.stringify(geometry)}`);
      assert.ok(Math.abs(userAvatar.right - userRow.right) <= 1,
        `${width}: user avatar must sit on the far right`);
      assert.ok(Math.abs(agentAvatar.left - agentRow.left) <= 1,
        `${width}: assistant avatar must sit on the far left`);
      assert.ok(Math.abs(userMain.left - userRow.left) <= 1,
        `${width}: user main column must start at the row's left edge`);
      assert.ok(Math.abs(agentMain.right - agentRow.right) <= 1,
        `${width}: assistant main column must end at the row's right edge`);
      assert.ok(Math.abs(agentMain.left - (agentAvatar.right + 14)) <= 1,
        `${width}: assistant avatar/main gap must stay 14px`);
      assert.ok(Math.abs(userAvatar.left - (userMain.right + 14)) <= 1,
        `${width}: user main/avatar gap must stay 14px`);
      assert.ok(userMain.left <= userBubble.left + 1);
      assert.ok(userBubble.right <= userMain.right + 1);
      assert.ok(mcpMain.width < userMain.width,
        `${width}: inbound input cluster keeps its narrower geometry`);
      assert.ok(Math.abs(mcpMain.right - mcpRow.right) <= 1,
        `${width}: inbound input cluster stays right-aligned`);
      assert.ok(clientAvatar.visible, `${width}: client avatar must be visible`);
      assert.ok(Math.abs(clientAvatar.width - agentAvatar.width) <= 1,
        `${width}: client avatar must match the ordinary avatar size`);
      assert.ok(Math.abs(clientAvatar.right - clientRow.right) <= 1,
        `${width}: client avatar must sit on the far right`);
      assert.ok(Math.abs(clientMain.width - userMain.width) <= 1,
        `${width}: client input main column must mirror the user main column`);
      assert.ok(Math.abs(clientMain.left - userMain.left) <= 1,
        `${width}: client input main column must share the user left edge`);
      assert.ok(Math.abs(clientAvatar.left - (clientMain.right + 14)) <= 1,
        `${width}: client main/avatar gap must stay 14px`);
      assert.ok(userMain.right <= viewportWidth);
      assert.ok(mcpMain.right <= viewportWidth);
      assert.ok(clientMain.right <= viewportWidth);
    };

    await assertAligned(1500);
    await page.setViewportSize({ width: 680, height: 850 });
    await settleConversationLayout(page);
    await assertAligned(680);
    await page.setViewportSize({ width: 400, height: 850 });
    await settleConversationLayout(page);
    await assertAligned(400);
  } finally {
    await Promise.allSettled([
      ...(browser ? [browser.close()] : []),
      ...(server ? [server.close()] : []),
    ]);
  }
});

test("activity fold child tool groups expand independently", { timeout: 45_000 }, async () => {
  let server: ViteDevServer | null = null;
  let browser: Browser | null = null;
  try {
    server = await createServer({ root: appRoot, logLevel: "silent", server: { host: "127.0.0.1", port: 0 } });
    await server.listen();
    const address = server.httpServer?.address();
    assert.ok(address && typeof address !== "string");
    browser = await chromium.launch({ executablePath: browserExecutable, headless: true });
    const page = await browser.newPage({ viewport: { width: 1500, height: 850 } });
    await page.goto(`http://127.0.0.1:${address.port}/src/testFixtures/conversationLayoutHarness.html?fold-child`);
    const foldHeader = page.locator('[data-conversation-row="activity-fold"] .fold-head');
    await foldHeader.waitFor();
    await settleConversationLayout(page);

    const first = page.locator('[data-tool-group-entry-ids="fold-tool-1"]');
    const second = page.locator('[data-tool-group-entry-ids="fold-tool-2"]');
    assert.equal(await foldHeader.getAttribute("aria-expanded"), "false");
    await foldHeader.click();
    await settleConversationLayout(page);
    assert.equal(await foldHeader.getAttribute("aria-expanded"), "true");
    assert.equal(await first.getAttribute("aria-expanded"), "false");
    assert.equal(await second.getAttribute("aria-expanded"), "false");

    await first.click();
    await settleConversationLayout(page);
    assert.equal(await first.getAttribute("aria-expanded"), "true");
    assert.equal(await second.getAttribute("aria-expanded"), "false");

    await foldHeader.click();
    await settleConversationLayout(page);
    assert.equal(await foldHeader.getAttribute("aria-expanded"), "false");
    await foldHeader.click();
    await settleConversationLayout(page);
    assert.equal(await first.getAttribute("aria-expanded"), "true");
    assert.equal(await second.getAttribute("aria-expanded"), "false");
  } finally {
    await Promise.allSettled([
      ...(browser ? [browser.close()] : []),
      ...(server ? [server.close()] : []),
    ]);
  }
});

for (const diagnostics of [false, true]) test(`virtual transcript retains visible heights across hidden tabs and incremental layout changes (diagnostics ${diagnostics})`,
  { timeout: 90_000 }, async () => {
    let server: ViteDevServer | null = null;
    let browser: Browser | null = null;
    try {
      server = await createServer({
        root: appRoot, logLevel: "silent",
        server: { host: "127.0.0.1", port: 0 },
      });
      await server.listen();
      const address = server.httpServer?.address();
      assert.ok(address && typeof address !== "string");
      browser = await chromium.launch({ executablePath: browserExecutable, headless: true });
      const page = await browser.newPage({ viewport: { width: 1500, height: 850 } });
      await page.addInitScript((enabled) => {
        localStorage.setItem("morpheus:client-performance", enabled ? "1" : "0");
        const summaries: unknown[] = [];
        Object.assign(window, { clientPerformanceSummaries: summaries });
        const original = console.info;
        console.info = (...args) => {
          if (args[0] === "[morpheus] client-performance") summaries.push(args[1]);
          original(...args);
        };
      }, diagnostics);
      const errors: string[] = [];
      page.on("pageerror", (error) => errors.push(error.message));
      page.on("console", (message) => {
        if (/ResizeObserver loop|flushSync was called/.test(message.text())) {
          errors.push(message.text());
        }
      });
      await page.goto(`http://127.0.0.1:${address.port}/src/testFixtures/conversationLayoutHarness.html`);
      await page.locator('[data-conversation-entry-ids="tool-4"]').waitFor();
      await settleConversationLayout(page);
      const scroller = page.locator(".conversation-scroll");
      const tool = (id: string) => page.locator(`[data-conversation-entry-ids="${id}"] .tool-v3-header`);
      await assertConversationRowsDoNotOverlap(page);
      assert.equal(await page.locator(".tool-v3-header[aria-expanded=false]").count(), 4);
      assert.equal(await page.locator('[data-conversation-entry-ids="failure"]').count(), 1);

      // Hide long enough for ResizeObserver and its measurement batch to run.
      await page.getByTestId("transcript-panel").evaluate((element) => { element.style.display = "none"; });
      await settleConversationLayout(page);
      await page.getByRole("button", { name: "Append tool", exact: true }).click();
      await settleConversationLayout(page);
      // Observe the very first visible layout, before ResizeObserver can repair it.
      const restored = await page.getByTestId("transcript-panel").evaluate((element) => {
        element.style.display = "flex";
        return [...element.querySelectorAll(".conversation-virtual-row")].map((row) => {
          const rect = row.getBoundingClientRect();
          return {
            top: rect.top,
            bottom: Math.max(rect.bottom, row.firstElementChild!.getBoundingClientRect().bottom),
            id: row.firstElementChild!.getAttribute("data-conversation-entry-ids"),
          };
        });
      });
      assert.ok(restored.length >= 4);
      for (const id of ["tool-2", "tool-3", "tool-4", "failure"]) {
        assert.ok(restored.some((row) => row.id === id), `missing first-visible ${id}`);
      }
      for (let index = 1; index < restored.length; index++) {
        assert.ok(restored[index].top >= restored[index - 1].bottom,
          `first visible layout overlaps: ${JSON.stringify(restored)}`);
      }
      await settleConversationLayout(page);
      await assertConversationRowsDoNotOverlap(page);
      assert.ok(await scroller.evaluate((element) =>
        element.scrollHeight - element.clientHeight - element.scrollTop) < 2,
      "bottom follower resumes after hidden append");

      await tool("tool-2").click();
      await settleConversationLayout(page);
      await assertConversationRowsDoNotOverlap(page);
      await page.getByRole("button", { name: "Deliver result", exact: true }).click();
      await settleConversationLayout(page);
      await assertConversationRowsDoNotOverlap(page);
      assert.equal(await page.locator('[data-tool-transaction-id="async-result"]').count(), 1);
      await page.locator('[data-tool-group-entry-ids="tool-2 async-result"]').click();
      await settleConversationLayout(page);
      await assertConversationRowsDoNotOverlap(page);
      await page.getByRole("button", { name: "Append tool", exact: true }).click();
      await settleConversationLayout(page);
      await assertConversationRowsDoNotOverlap(page);
      const bottomDistance = () => scroller.evaluate((element) =>
        element.scrollHeight - element.clientHeight - element.scrollTop);
      assert.ok(await bottomDistance() < 2, "append preserves bottom follow");
      await page.setViewportSize({ width: 680, height: 850 });
      await settleConversationLayout(page);
      await assertConversationRowsDoNotOverlap(page);
      assert.ok(await bottomDistance() < 2, "resize preserves bottom follow");

      // Read older history, then resize a mounted row above the viewport.
      for (let index = 0; index < 8; index++) {
        await page.getByRole("button", { name: "Append tool", exact: true }).click();
      }
      await settleConversationLayout(page);
      const bottomTop = await scroller.evaluate((element) => element.scrollTop);
      await scroller.hover();
      await page.mouse.wheel(0, -250);
      await page.waitForFunction((previousTop) => {
        const element = document.querySelector(".conversation-scroll")!;
        return element.scrollTop <= previousTop - 249;
      }, bottomTop);
      await settleConversationLayout(page);
      const anchor = page.locator('[data-conversation-entry-ids="tool-4"]');
      const before = await anchor.evaluate((element) => element.getBoundingClientRect().top);
      await tool("tool-1").evaluate((element: HTMLElement) => element.click());
      await settleConversationLayout(page);
      const after = await anchor.evaluate((element) => element.getBoundingClientRect().top);
      assert.ok(Math.abs(after - before) <= 2, `scroll anchor moved ${after - before}px`);
      await assertConversationRowsDoNotOverlap(page);
      const historyTop = await scroller.evaluate((element) => element.scrollTop);
      await page.getByTestId("transcript-panel").evaluate((element) => { element.style.display = "none"; });
      await settleConversationLayout(page);
      await page.getByRole("button", { name: "Append tool", exact: true }).click();
      await settleConversationLayout(page);
      await page.getByTestId("transcript-panel").evaluate((element) => { element.style.display = "flex"; });
      await settleConversationLayout(page);
      assert.ok(Math.abs(await scroller.evaluate((element) => element.scrollTop) - historyTop) <= 2,
        "hidden history reader retains scroll position");
      assert.ok(Math.abs(await anchor.evaluate((element) => element.getBoundingClientRect().top) - after) <= 2,
        "hidden history reader retains the visible anchor");
      await page.getByRole("button", { name: "Append tool", exact: true }).click();
      await settleConversationLayout(page);
      assert.ok(await bottomDistance() > 24, "history reader is not pulled to bottom");
      const readerTop = await scroller.evaluate((element) => element.scrollTop);
      const readerAnchor = await anchor.evaluate((element) => element.getBoundingClientRect().top);
      for (const height of ["300px", "440px"]) {
        await page.getByTestId("transcript-panel").evaluate((element, value) => {
          element.style.height = value;
        }, height);
        await settleConversationLayout(page);
        assert.ok(Math.abs(await scroller.evaluate((element) => element.scrollTop) - readerTop) <= 2,
          "height resize does not pull a history reader to bottom");
        assert.ok(Math.abs(await anchor.evaluate((element) => element.getBoundingClientRect().top) - readerAnchor) <= 2,
          "height resize preserves the history reading anchor");
      }

      await page.getByRole("button", { name: "Switch thread", exact: true }).click();
      await settleConversationLayout(page);
      await assertConversationRowsDoNotOverlap(page);
      assert.equal(await page.locator(".conversation-virtual-list").getAttribute("data-conversation-key"), "b");
      assert.equal(await tool("tool-1").getAttribute("aria-expanded"), "false");
      assert.equal(await page.locator('[data-tool-transaction-id="async-result"]').count(), 0);
      const zeroRow = page.locator('[data-conversation-entry-ids="tool-2"]');
      await zeroRow.evaluate((element: HTMLElement) => {
        element.style.display = "none";
      });
      await settleConversationLayout(page);
      const zeroBounds = await zeroRow.evaluate((element) => {
        const row = element.parentElement!;
        return { boxes: row.getClientRects().length, height: row.getBoundingClientRect().height };
      });
      assert.equal(zeroBounds.boxes, 1, "legitimate zero-height wrapper still has a layout box");
      assert.equal(zeroBounds.height, 0);
      const zeroGap = await page.evaluate(() => {
        const previous = document.querySelector('[data-conversation-entry-ids="tool-2"]')!.parentElement!;
        const next = document.querySelector('[data-conversation-entry-ids="tool-3"]')!.parentElement!;
        return next.getBoundingClientRect().top - previous.getBoundingClientRect().top;
      });
      assert.equal(zeroGap, 18, "legitimate zero height replaces the previous cached height");
      await page.getByRole("button", { name: "Load collapsed history", exact: true }).click();
      await settleConversationLayout(page);
      const collapsedHistory = await scroller.evaluate((element) => {
        const rows = [...element.querySelectorAll(".conversation-virtual-row")];
        const viewport = element.getBoundingClientRect();
        return {
          scrollHeight: element.scrollHeight,
          expanded: element.querySelectorAll('.tool-v3-header[aria-expanded="true"]').length,
          visibleRows: rows.filter((row) => {
            const rect = row.getBoundingClientRect();
            return rect.bottom > viewport.top && rect.top < viewport.bottom;
          }).length,
        };
      });
      assert.equal(collapsedHistory.expanded, 0);
      assert.ok(collapsedHistory.scrollHeight < 20 * 200,
        `collapsed details must not create enormous unmeasured placeholders: ${JSON.stringify(collapsedHistory)}`);
      assert.ok(collapsedHistory.visibleRows >= 2,
        `collapsed history fills its viewport: ${JSON.stringify(collapsedHistory)}`);
      const tailGroup = page.locator('[data-tool-group-entry-ids="long-tool-19-0 long-tool-19-1"]');
      const collapsedHeight = await scroller.evaluate((element) => element.scrollHeight);
      await tailGroup.click();
      await settleConversationLayout(page);
      assert.ok(await scroller.evaluate((element) => element.scrollHeight) > collapsedHeight,
        "opening a measured tool group still grows the scroll range");
      await tailGroup.click();
      await settleConversationLayout(page);
      assert.ok(Math.abs(await scroller.evaluate((element) => element.scrollHeight) - collapsedHeight) <= 2,
        "collapsing the measured tail restores its scroll range");
      assert.ok(await bottomDistance() < 2, "tail collapse preserves bottom follow");
      await page.getByTestId("transcript-panel").evaluate((element) => {
        element.style.height = "300px";
      });
      await settleConversationLayout(page);
      assert.ok(await bottomDistance() < 2, "height resize preserves bottom follow");
      // First measure expanded rows, then change their state while hidden.
      // Exercise both reused and distinct ids across thread switches.
      for (const mode of ["hidden collapse", "reused ids", "new ids"]) {
        const panel = page.getByTestId("transcript-panel");
        await page.getByRole("button", { name: "Load pair reused ids", exact: true }).click();
        await settleConversationLayout(page);
        const headers = page.locator(".tool-v3-header");
        await headers.first().evaluate((element: HTMLElement) => element.click());
        await settleConversationLayout(page);
        assert.ok(await scroller.evaluate((element) => element.scrollHeight) > 1200,
          "first record large expanded measurements");
        assert.ok(await page.locator(".conversation-virtual-list").evaluate((element) =>
          element.getBoundingClientRect().height) > 1200,
        "expanded height is recorded in the virtual layout, not only DOM overflow");
        await panel.evaluate((element) => { element.style.display = "none"; });
        await settleConversationLayout(page);
        if (mode === "hidden collapse") {
          await headers.first().evaluate((element: HTMLElement) => element.click());
        } else {
          await page.getByRole("button", {
            name: mode === "reused ids" ? "Load pair reused ids" : "Load pair new ids", exact: true,
          }).click();
        }
        await settleConversationLayout(page);
        const firstVisible = await panel.evaluate(async (element) => {
          element.style.display = "flex";
          const samples = [];
          for (let index = 0; index < 3; index++) {
            if (index > 0) {
              await new Promise<void>((resolve) => requestAnimationFrame(() => resolve()));
            }
            samples.push({
              timestamp: Date.now(),
              rows: [...element.querySelectorAll(".conversation-virtual-row")].map((row) => {
                const rect = row.getBoundingClientRect();
                return { top: rect.top, bottom: rect.bottom };
              }),
            });
          }
          return samples;
        });
        await settleConversationLayout(page);
        if (mode === "hidden collapse") {
          const restoredRows = firstVisible[2].rows;
          assert.ok(Math.abs(restoredRows[1].top - restoredRows[0].bottom - 18) <= 1,
            `restored offsets remain stale across frames: ${JSON.stringify(firstVisible)}`);
        }
        const result = await scroller.evaluate((element) => {
          const rows = [...element.querySelectorAll(".conversation-virtual-row")];
          return {
            expanded: element.querySelectorAll('.tool-v3-header[aria-expanded="true"]').length,
            height: element.querySelector(".conversation-virtual-list")!.getBoundingClientRect().height,
            rows: rows.map((row) => {
              const rect = row.getBoundingClientRect();
              return { top: rect.top, height: rect.height, bottom: rect.bottom };
            }),
          };
        });
        assert.equal(result.expanded, 0, mode);
        assert.equal(result.rows.length, 2, mode);
        assert.ok(result.height < 250, `${mode}: ${JSON.stringify(result)}`);
        assert.ok(Math.abs(result.rows[1].top - result.rows[0].bottom - 18) <= 1,
          `${mode}: stale expanded offset ${JSON.stringify(result)}`);
      }
      const summaries = await page.evaluate(() =>
        (window as unknown as { clientPerformanceSummaries: { operation: string; boundary: string }[] }).clientPerformanceSummaries);
      assert.equal(summaries.length > 0, diagnostics);
      if (diagnostics) {
        assert.ok(summaries.some((summary) => summary.operation === "hidden_restore" && summary.boundary === "next_frame_callback"));
        assert.ok(summaries.every((summary) => !JSON.stringify(summary).includes("paint")));
        assert.ok(summaries.length < 30, "bounded summaries, not row/frame logs");
      }
      assert.deepEqual(errors, []);
    } finally {
      await Promise.allSettled([
        ...(browser ? [browser.close()] : []),
        ...(server ? [server.close()] : []),
      ]);
    }
  });
