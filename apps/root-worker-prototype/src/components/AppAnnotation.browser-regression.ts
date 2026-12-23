import assert from "node:assert/strict";
import { existsSync } from "node:fs";
import { resolve } from "node:path";
import test from "node:test";
import { fileURLToPath } from "node:url";

import { chromium, type Browser } from "playwright";
import { createServer, type ViteDevServer } from "vite";

const appRoot = fileURLToPath(new URL("../..", import.meta.url));

test("App annotation identity, opacity and dirty switching stay consistent across batches", { timeout: 45_000 }, async () => {
  const server = await createServer({ root: appRoot, logLevel: "silent",
    server: { host: "127.0.0.1", port: 0 } });
  let browser: Browser | null = null;
  try {
    await server.listen();
    const address = server.httpServer?.address();
    assert.ok(address && typeof address !== "string");
    browser = await chromium.launch({ executablePath: browserExecutable(), headless: true });
    const page = await browser.newPage();
    await page.goto(`http://127.0.0.1:${address.port}/src/testFixtures/appAnnotationHarness.html`);
    await page.evaluate(() => window.appAnnotationHarness.setLocale("en"));
    await page.locator(".app-annotation-trigger").click();
    await page.getByTestId("business-target-1").click();
    await page.getByLabel("Comment for selection #1").fill("Original source comment");
    await page.getByRole("button", { name: "Add to prompt", exact: true }).click();
    await page.waitForFunction(() => !document.querySelector(".app-annotation-editor"));
    await page.getByTestId("business-target-1").hover();
    assert.equal(await page.locator(".app-annotation-outline.prospective").count(), 0);
    assert.deepEqual(await page.locator(".app-annotation-outline.committed").evaluateAll(
      (nodes) => nodes.map((node) => getComputedStyle(node).opacity)), ["1"]);
    const firstSource = await page.evaluate(() => window.appAnnotationHarness.composerSnapshot());
    await page.getByTestId("business-target-2").hover();
    assert.equal(await page.locator(".app-annotation-badge.prospective").textContent(), "2");
    await page.getByTestId("business-target-2").click();
    const pending = page.getByLabel("Comment for selection #2");
    await pending.fill("Pending /path Tool 中文");
    const pendingNode = await pending.elementHandle();
    await page.getByTestId("business-target-1").click();
    await page.getByRole("status").filter({ hasText: "Add the current annotation to the prompt before switching." }).waitFor();
    assert.equal(await pending.inputValue(), "Pending /path Tool 中文");
    assert.equal(await pendingNode!.evaluate((node) => node.isConnected && document.activeElement === node), true);
    assert.equal(await page.evaluate(() => window.appAnnotationHarness.composerSnapshot()), firstSource);
    assert.equal(await page.evaluate(() => window.appAnnotationHarness.addCount()), 1);
    await page.evaluate(() => window.appAnnotationHarness.setLocale("zh-CN"));
    await page.getByRole("status").filter({ hasText: "先将当前标注加入输入框，再切换。" }).waitFor();
    await page.evaluate(() => window.appAnnotationHarness.setLocale("en"));
    await page.getByTestId("business-target-2").click();
    assert.equal(await page.locator(".app-annotation-editor-status").count(), 0, "same active target is not guarded");
    await page.getByRole("button", { name: "Add to prompt", exact: true }).click();
    await page.waitForFunction(() => !document.querySelector(".app-annotation-editor"));
    const source = await page.evaluate(() => window.appAnnotationHarness.composerSnapshot());
    const batches = JSON.parse(source).annotations;
    assert.deepEqual(batches.map((batch: { selections: Array<{ ordinal: number }> }) =>
      batch.selections.map((selection) => selection.ordinal)), [[1], [2]]);
    assert.notEqual(batches[0].id, batches[1].id);
    assert.equal(batches[1].selections[0].comment, "Pending /path Tool 中文");
    await page.getByTestId("business-target-1").click();
    const original = page.getByLabel("Comment for selection #1");
    await original.waitFor();
    assert.equal(await original.inputValue(), "Original source comment");
    assert.equal(await page.getByRole("button", { name: "✓ Added to prompt", exact: true }).isDisabled(), true);
    assert.equal(await page.locator(".app-annotation-outline.committed").count(), 2);
    assert.equal(await page.evaluate(() => window.appAnnotationHarness.composerSnapshot()), source);
    await original.fill("Edited source comment");
    await page.getByTestId("business-target-2").click();
    await page.getByRole("status").filter({ hasText: "Add the current annotation to the prompt before switching." }).waitFor();
    assert.equal(await original.inputValue(), "Edited source comment");
    await page.getByRole("button", { name: "Update prompt", exact: true }).click();
    await page.waitForFunction(() => !document.querySelector(".app-annotation-editor"));
    const updated = JSON.parse(await page.evaluate(() => window.appAnnotationHarness.composerSnapshot())).annotations;
    assert.equal(updated[0].id, batches[0].id);
    assert.equal(updated[0].selections[0].id, batches[0].selections[0].id);
    assert.equal(updated[0].selections[0].ordinal, 1);
    assert.deepEqual(updated[1], batches[1]);
    await page.getByTestId("business-target-2").click();
    await page.getByLabel("Comment for selection #2").waitFor();
    assert.equal(await page.locator(".app-annotation-outline.prospective").count(), 0);
    const beforeDelete = await page.evaluate(() => window.appAnnotationHarness.composerSnapshot());
    await page.locator(".app-annotation-trigger").focus();
    await page.keyboard.press("Delete");
    assert.equal(await page.locator(".app-annotation-editor").count(), 0);
    await page.getByTestId("business-target-1").click();
    await page.locator(".app-annotation-switch-status").filter({
      hasText: "Add the current annotation to the prompt before switching.",
    }).waitFor();
    assert.equal(await page.locator(".app-annotation-editor").count(), 0,
      "deleting all source selections remains a dirty edit rather than a clean empty picking batch");
    assert.equal(await page.evaluate(() => window.appAnnotationHarness.composerSnapshot()), beforeDelete);
  } finally {
    await browser?.close();
    await server.close();
  }
});

test("unsent App batches keep ordinary annotation boxes across Add, reopen and composer lifecycle", { timeout: 45_000 }, async () => {
  const server = await createServer({
    root: appRoot, logLevel: "silent", server: { host: "127.0.0.1", port: 0 },
  });
  let browser: Browser | null = null;
  try {
    await server.listen();
    const address = server.httpServer?.address();
    assert.ok(address && typeof address !== "string");
    browser = await chromium.launch({ executablePath: browserExecutable(), headless: true });
    const page = await browser.newPage();
    await page.goto(`http://127.0.0.1:${address.port}/src/testFixtures/appAnnotationHarness.html`);
    await page.evaluate(() => window.appAnnotationHarness.setLocale("en"));
    const trigger = page.locator(".app-annotation-trigger");
    const boxes = page.locator(".app-annotation-outline.committed");
    await trigger.click();
    for (const target of [1, 2]) {
      await page.getByTestId(`business-target-${target}`).click();
      await page.getByLabel(`Comment for selection #${target}`).fill(`Raw batch ${target} /path 中文`);
      await page.getByRole("button", { name: "Add to prompt", exact: true }).click();
      await page.waitForFunction((count) => window.appAnnotationHarness.addCount() === count, target);
      await page.waitForFunction(() => !document.querySelector(".app-annotation-editor"));
      assert.equal(await trigger.getAttribute("aria-pressed"), "true");
      assert.equal(await boxes.count(), target);
      assert.equal(await page.getByRole("button", { name: "Add to prompt", exact: true }).count(), 0);
    }
    const raw = await page.evaluate(() => window.appAnnotationHarness.composerSnapshot());
    const batches = JSON.parse(raw).annotations;
    assert.notEqual(batches[0].id, batches[1].id);
    await page.getByTestId("business-target-1").evaluate((node) => {
      const replacement = node.cloneNode(true) as HTMLElement;
      replacement.style.width = "280px";
      node.replaceWith(replacement);
    });
    const firstBox = page.locator('[data-annotation-origin="composer"]').first();
    await page.waitForFunction(() => {
      const target = document.querySelector('[data-testid="business-target-1"]')!;
      const box = document.querySelector('[data-annotation-origin="composer"]')!;
      return target.getBoundingClientRect().width >= 280 &&
        Math.abs(target.getBoundingClientRect().width - box.getBoundingClientRect().width) < 1;
    });
    await page.getByTestId("business-target-1").evaluate((node) => {
      (node as HTMLElement).style.width = "340px";
    });
    await page.waitForFunction(() => {
      const target = document.querySelector('[data-testid="business-target-1"]')!;
      const box = document.querySelector('[data-annotation-origin="composer"]')!;
      return target.getBoundingClientRect().width >= 340 &&
        Math.abs(target.getBoundingClientRect().width - box.getBoundingClientRect().width) < 1;
    });
    assert.equal(await firstBox.isVisible(), true);
    for (const box of await boxes.elementHandles()) {
      assert.equal(await box.evaluate((node) =>
        node instanceof Element ? getComputedStyle(node).pointerEvents : null), "none");
      const badge = await box.$(".app-annotation-badge");
      assert.ok(badge);
      assert.equal(await badge.evaluate((node) =>
        node instanceof Element ? getComputedStyle(node).pointerEvents : null), "none");
    }
    // Existing targets activate their original batch rather than a duplicate.
    await page.getByTestId("business-target-1").click();
    await page.getByLabel("Comment for selection #1").waitFor();
    assert.equal(await boxes.count(), 2);
    assert.equal(await page.getByRole("button", { name: "✓ Added to prompt", exact: true }).isDisabled(), true);
    assert.equal(await page.evaluate(() => window.appAnnotationHarness.composerSnapshot()), raw);
    await page.evaluate(() => window.appAnnotationHarness.switchThread("thread-2"));
    await page.locator(".app-annotation-overlays").waitFor({ state: "detached" });
    await page.evaluate(() => window.appAnnotationHarness.switchThread("thread-1"));
    await page.locator(".app-annotation-overlays").waitFor();
    assert.equal(await boxes.count(), 2);
    await page.getByTestId("business-target-2").evaluate((node) => {
      node.textContent = "Changed product text";
      node.setAttribute("aria-label", "Changed product label");
    });
    await page.keyboard.press("Escape");
    await page.locator(".app-annotation-overlays").waitFor({ state: "detached" });
    assert.equal(await page.evaluate(() => window.appAnnotationHarness.composerSnapshot()), raw);
    await trigger.click();
    await page.getByLabel("Comment for selection #2").waitFor();
    assert.equal(await boxes.count(), 2, "reopened current batch must not also be projected as another box");
    assert.equal(await page.evaluate(() => window.appAnnotationHarness.composerSnapshot()), raw,
      "rebinding an existing DOM node never rewrites its stored descriptor");
    await page.evaluate(() => window.appAnnotationHarness.reopenLatest());
    await page.getByLabel("Comment for selection #2").waitFor();
    assert.equal(await boxes.count(), 2);
    await page.evaluate(() => window.appAnnotationHarness.switchThread("thread-2"));
    await page.locator(".app-annotation-overlays").waitFor({ state: "detached" });
    await page.evaluate(() => window.appAnnotationHarness.switchThread("thread-1"));
    await page.getByLabel("Comment for selection #2").waitFor();
    assert.equal(await page.getByLabel("Comment for selection #2").inputValue(), "Raw batch 2 /path 中文");
    assert.equal(await boxes.count(), 2, "another thread's source collection must not delete the reopened batch");
    assert.equal(await page.evaluate(() => window.appAnnotationHarness.composerSnapshot()), raw);
    await page.evaluate((id) => window.appAnnotationHarness.removeAnnotation(id), batches[0].id);
    await page.waitForFunction(() => document.querySelectorAll(".app-annotation-outline.committed").length === 1);
    await page.evaluate(() => window.appAnnotationHarness.consumeAnnotations());
    await page.locator(".app-annotation-overlays").waitFor({ state: "detached" });
    assert.equal(await trigger.getAttribute("aria-pressed"), "false");
    assert.equal(await boxes.count(), 0);
    // An untouched reopened card disappears when explicitly removed.
    await trigger.click();
    await page.getByTestId("business-target-3").click();
    await page.getByRole("button", { name: "Add to prompt", exact: true }).click();
    await page.waitForFunction(() => !document.querySelector(".app-annotation-editor"));
    await page.evaluate(() => window.appAnnotationHarness.reopenLatest());
    await page.locator(".app-annotation-editor textarea").waitFor();
    const latest = await page.evaluate(() => window.appAnnotationHarness.lastAdded()!.id);
    await page.evaluate((id) => window.appAnnotationHarness.removeAnnotation(id), latest);
    await page.waitForFunction(() => !document.querySelector(".app-annotation-outline.committed"));
    assert.equal(await trigger.getAttribute("aria-pressed"), "true");
    // A composer send while picking with no pending batch closes and clears.
    await page.getByTestId("business-target-4").click();
    await page.getByRole("button", { name: "Add to prompt", exact: true }).click();
    await page.waitForFunction(() => !document.querySelector(".app-annotation-editor"));
    await page.evaluate(() => window.appAnnotationHarness.consumeAnnotations());
    await page.locator(".app-annotation-overlays").waitFor({ state: "detached" });
    assert.equal(await trigger.getAttribute("aria-pressed"), "false");
  } finally {
    await browser?.close();
    await server.close();
  }
});

function browserExecutable() {
  const candidates =
    process.platform === "darwin"
      ? ["/Applications/Google Chrome.app/Contents/MacOS/Google Chrome"]
      : process.platform === "win32"
        ? [
            resolve(
              process.env.PROGRAMFILES ?? "C:\\Program Files",
              "Google/Chrome/Application/chrome.exe",
            ),
          ]
        : ["/usr/bin/google-chrome", "/usr/bin/chromium"];
  const executable = candidates.find(existsSync);
  assert.ok(executable, "Chrome/Chromium executable not found.");
  return executable;
}

test("Annotate stays idle with Markdown and preserves DOM across parent renders", { timeout: 30_000 }, async () => {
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
    browser = await chromium.launch({ executablePath: browserExecutable(), headless: true });
    const page = await browser.newPage();
    // Bound the original implementation's feedback loop so a regression fails
    // with evidence rather than starving the test browser's event loop.
    await page.addInitScript(() => {
      const NativeObserver = window.MutationObserver;
      const audit = { callbacks: 0, tripped: false };
      Object.assign(window, { annotationMutationAudit: audit });
      window.MutationObserver = class extends NativeObserver {
        constructor(callback: MutationCallback) {
          super((records, observer) => {
            audit.callbacks += 1;
            if (audit.callbacks > 64) {
              audit.tripped = true;
              observer.disconnect();
              return;
            }
            callback(records, observer);
          });
        }
      };
    });
    await page.goto(`http://127.0.0.1:${address.port}/src/testFixtures/appAnnotationHarness.html`);
    await page.evaluate(() => window.appAnnotationHarness.setLocale("en"));
    await page.getByRole("button", { name: "Annotate Morpheus UI", exact: true }).waitFor();
    const snapshot = await page.evaluate(() => window.appAnnotationHarness.composerSnapshot());
    const link = await page.getByTestId("long-markdown").locator("a").first().elementHandle();
    const code = await page.getByTestId("long-markdown").locator("pre").first().elementHandle();
    const readOnlyCode = await page.getByTestId("config-source-markdown").locator("pre").elementHandle();
    assert.ok(link && code && readOnlyCode);
    for (let cycle = 0; cycle < 3; cycle++) {
      await page.getByRole("button", { name: "Annotate Morpheus UI", exact: true }).click();
      await page.waitForTimeout(120);
      const before = await page.evaluate(() => (window as unknown as {
        annotationMutationAudit: { callbacks: number; tripped: boolean };
      }).annotationMutationAudit);
      assert.equal(before.tripped, false, JSON.stringify(before));
      await page.waitForTimeout(120);
      assert.deepEqual(await page.evaluate(() => (window as unknown as {
        annotationMutationAudit: { callbacks: number; tripped: boolean };
      }).annotationMutationAudit), before, "idle annotation must stop producing mutations");
      assert.equal(await link.evaluate((element) => element.isConnected), true);
      assert.equal(await code.evaluate((element) => element.isConnected), true);
      assert.equal(await readOnlyCode.evaluate((element) => element.isConnected), true);
      // Browser iframe clicks stay in their own document, not app selections.
      await page.frameLocator("iframe").getByRole("button").click();
      assert.equal(await page.locator(".app-annotation-editor").count(), 0);
      await page.getByTestId("business-target-1").click();
      assert.equal(await page.locator(".app-annotation-editor").count(), 1);
      await page.getByTestId("projects-header").click();
      await page.waitForFunction(() => document.querySelector(".app-annotation-editor") === null);
      assert.equal(await page.locator(".app-annotation-overlays").count(), 0);
      await page.getByTestId("business-target-1").click();
      assert.equal(await page.locator(".app-annotation-editor").count(), 1);
      if (cycle === 0) {
        const editor = await page.locator(".app-annotation-editor").elementHandle();
        const summary = await page.locator(".app-annotation-editor-summary").textContent();
        await page.getByLabel("Comment for selection #1").fill("Raw comment Tool /path 中文");
        await page.evaluate(() => window.appAnnotationHarness.setLocale("zh-CN"));
        const comment = page.getByLabel("选区 #1 的说明");
        await comment.waitFor();
        assert.equal(await comment.inputValue(), "Raw comment Tool /path 中文");
        assert.equal(await page.locator(".app-annotation-editor-summary").textContent(), summary);
        assert.equal(await editor!.evaluate((node) => node.isConnected), true);
        await page.locator(".app-annotation-trigger").focus();
        await page.keyboard.press("Delete");
        assert.equal(await page.locator(".app-annotation-outline.committed").count(), 0, "Delete is a protocol key in Chinese too");
        assert.equal(await page.locator(".app-annotation-trigger").getAttribute("aria-pressed"), "true");
        await page.evaluate(() => window.appAnnotationHarness.setLocale("en"));
        await page.getByRole("button", { name: "Stop annotating Morpheus UI (Esc)", exact: true }).waitFor();
      }
      await page.keyboard.press("Escape");
      assert.equal(await page.locator(".app-annotation-overlays").count(), 0);
    }
    // A fresh callback and tab index must reach the existing link node.
    await page.evaluate(() => window.appAnnotationHarness.setMarkdownVersion(2));
    await page.waitForFunction(() =>
      document.querySelector('[data-testid="long-markdown"] a')?.getAttribute("tabindex") === "2");
    assert.equal(await link.evaluate((element) => element.isConnected), true);
    assert.equal(await link.getAttribute("tabindex"), "2");
    await link.click();
    assert.deepEqual(await page.evaluate(() => window.appAnnotationHarness.markdownLinkCalls()), ["2:./file-0.md"]);
    assert.equal(await page.getByTestId("config-source-markdown").locator("a,img").count(), 0);
    assert.equal(await page.evaluate(() => window.appAnnotationHarness.composerSnapshot()), snapshot);
    const pointerBefore = await page.evaluate(() => window.appAnnotationHarness.pointerDownCount());
    await page.getByTestId("business-target-1").click();
    assert.equal(await page.evaluate(() => window.appAnnotationHarness.pointerDownCount()), pointerBefore + 1);
    await page.getByRole("button", { name: "Annotate Morpheus UI", exact: true }).click();
    for (const [target, comment] of [[1, "First batch"], [2, "Second batch"]] as const) {
      await page.getByTestId(`business-target-${target}`).click();
      await page.getByLabel(`Comment for selection #${target}`).fill(comment);
      if (target === 1) {
        const editor = await page.locator(".app-annotation-editor").elementHandle();
        const summary = await page.locator(".app-annotation-editor-summary").textContent();
        const beforeSwitch = await page.evaluate(() => window.appAnnotationHarness.composerSnapshot());
        for (const locale of ["zh-CN", "en"] as const) {
          await page.evaluate((locale) => window.appAnnotationHarness.setLocale(locale), locale);
          const input = page.getByLabel(locale === "en" ? "Comment for selection #1" : "选区 #1 的说明");
          await input.waitFor();
          assert.equal(await input.inputValue(), comment);
          assert.equal(await input.evaluate((node) => document.activeElement === node), true,
            "locale changes preserve the active comment editor");
          assert.equal(await page.locator(".app-annotation-editor-summary").textContent(), summary);
          assert.equal(await editor!.evaluate((node) => node.isConnected), true);
          assert.equal(await page.evaluate(() => window.appAnnotationHarness.composerSnapshot()), beforeSwitch);
        }
      }
      if (target === 2) {
        await page.evaluate(() => window.appAnnotationHarness.failNextAdd());
        await page.getByRole("button", { name: "Add to prompt", exact: true }).click();
        await page.getByRole("alert").waitFor();
        const failedInput = page.getByLabel("Comment for selection #2");
        await failedInput.focus();
        const failedInputNode = await failedInput.elementHandle();
        for (const locale of ["zh-CN", "en"] as const) {
          await page.evaluate((locale) => window.appAnnotationHarness.setLocale(locale), locale);
          await page.getByRole("alert").filter({
            hasText: locale === "en" ? "Synthetic add failure" : "模拟添加失败",
          }).waitFor();
          assert.equal(await failedInputNode!.evaluate((node) => document.activeElement === node), true,
            "reprojecting a cached UiError must not steal focus");
        }
        assert.equal(await page.getByLabel("Comment for selection #2").inputValue(), comment);
        assert.equal(await page.getByTestId("composer-annotation-card").count(), 1);
        await page.evaluate(() => window.appAnnotationHarness.deferNextAdd());
      }
      await page.getByRole("button", { name: "Add to prompt", exact: true }).click();
      if (target === 2) {
        await page.getByRole("button", { name: "Adding…" }).waitFor();
        await page.keyboard.press("Escape");
        assert.equal(await page.locator(".app-annotation-editor").count(), 1);
        await page.evaluate(() => window.appAnnotationHarness.switchThread("thread-2"));
        await page.locator(".app-annotation-overlays").waitFor({ state: "detached" });
        assert.equal(await page.locator(".app-annotation-overlays").count(), 0);
        assert.equal(await page.locator(".app-annotation-trigger").isDisabled(), true);
        await page.evaluate(() => window.appAnnotationHarness.resolveDeferredAdd());
        await page.waitForFunction(() => window.appAnnotationHarness.addCount() === 2);
        assert.equal(await page.locator(".app-annotation-overlays").count(), 0);
        await page.evaluate(() => window.appAnnotationHarness.switchThread("thread-1"));
        await page.locator(".app-annotation-overlays").waitFor();
      }
      await page.waitForFunction(() => !document.querySelector(".app-annotation-editor"));
      assert.equal(await page.locator(".app-annotation-trigger").getAttribute("aria-pressed"), "true");
      assert.equal(await page.locator('.app-annotation-outline.committed:not([data-annotation-origin="composer"])').count(), 0);
      assert.equal(await page.locator(".app-annotation-outline.committed").count(), target,
        "all unsent batches keep ordinary annotation outlines while picking continues");
      assert.equal(await page.getByRole("button", { name: "Add to prompt", exact: true }).count(), 0);
    }
    const completed = JSON.parse(await page.evaluate(() => window.appAnnotationHarness.composerSnapshot()));
    const original = JSON.parse(snapshot);
    assert.equal(completed.text, original.text);
    assert.deepEqual(completed.images, original.images);
    assert.deepEqual(completed.skills, original.skills);
    assert.equal(completed.annotations.length, 2);
    assert.notEqual(completed.annotations[0].id, completed.annotations[1].id);
    assert.deepEqual(completed.annotations.map((item: { comment: string }) => item.comment),
      ["#1 First batch", "#2 Second batch"]);
    assert.equal(await page.evaluate(() => window.appAnnotationHarness.sendCount()), 0);
    await page.evaluate(() => window.appAnnotationHarness.switchThread("thread-2"));
    await page.locator(".app-annotation-overlays").waitFor({ state: "detached" });
    assert.equal(await page.locator(".app-annotation-overlays").count(), 0);
    await page.evaluate(() => window.appAnnotationHarness.switchThread("thread-1"));
    await page.locator(".app-annotation-overlays").waitFor();
    assert.equal(await page.locator(".app-annotation-trigger").getAttribute("aria-pressed"), "true");
    await page.keyboard.press("Escape");
    assert.equal(await page.locator(".app-annotation-trigger").getAttribute("aria-pressed"), "false");
    assert.equal(await page.getByTestId("composer-annotation-card").count(), 2);
  } finally {
    await browser?.close();
    await server?.close();
  }
});

test(
  "Revision 7 matches Browser overlays and uses one anchored editor",
  { timeout: 90_000 },
  async () => {
    let server: ViteDevServer | null = null;
    let browser: Browser | null = null;
    try {
      server = await createServer({
        root: appRoot,
        logLevel: "silent",
        server: { host: "127.0.0.1", port: 0 },
      });
      await server.listen();
      const address = server.httpServer?.address();
      assert.ok(address && typeof address !== "string");
      browser = await chromium.launch({
        executablePath: browserExecutable(),
        headless: true,
      });
      const page = await browser.newPage();
      await page.goto(
        `http://127.0.0.1:${address.port}/src/testFixtures/appAnnotationHarness.html`,
      );
      await page.evaluate(() => window.appAnnotationHarness.setLocale("en"));
      await page.getByRole("button", { name: "Annotate Morpheus UI", exact: true }).waitFor();

      const trigger = page.locator(".app-annotation-trigger");
      const create = page.getByRole("button", {
        name: "New thread",
      });
      assert.equal(
        await page.getByRole("button", { name: "Annotate Morpheus UI" }).count(),
        1,
      );
      assert.equal(
        await trigger.evaluate(
          (element) => element.closest(".sidebar-global-actions")?.className,
        ),
        "sidebar-global-actions",
      );
      assert.equal(
        await trigger.evaluate(
          (element) => element.closest(".sidebar-tree-header") === null,
        ),
        true,
      );
      assert.equal(
        await trigger.evaluate(
          (element) =>
            element
              .closest(".sidebar-global-chrome")
              ?.nextElementSibling?.classList.contains("project-list-header"),
        ),
        true,
      );
      for (const button of [trigger, create]) {
        const box = await button.boundingBox();
        assert.ok(box);
        assert.equal(box.width, 24);
        assert.equal(box.height, 24);
      }

      await trigger.hover();
      assert.equal(await trigger.getAttribute("title"), "Annotate Morpheus UI");
      await trigger.focus();
      assert.equal(
        await trigger.evaluate(
          (element) => getComputedStyle(element).outlineStyle,
        ),
        "solid",
      );
      await trigger.click();
      assert.equal(await trigger.getAttribute("aria-pressed"), "true");
      assert.equal(
        await trigger.getAttribute("aria-label"),
        "Stop annotating Morpheus UI (Esc)",
      );
      assert.equal(
        await page
          .locator(
            ".app-annotation-mode-bar, .app-annotation-status, .app-annotation-editor, [role=dialog], .modal, .backdrop",
          )
          .count(),
        0,
      );
      assert.equal(await page.getByLabel("Annotation draft").count(), 0);
      assert.equal(
        await page
          .locator(
            ".composer-input-shell .app-annotation-editor, .composer-input-shell .app-annotation-selection-list",
          )
          .count(),
        0,
      );

      await page.getByTestId("business-target-1").hover();
      const prospective = page.locator(".app-annotation-outline.prospective");
      await prospective.waitFor();
      assert.equal(
        await prospective.locator(".app-annotation-badge").textContent(),
        "1",
      );
      assert.deepEqual(
        await prospective.evaluate((element) => {
          const style = getComputedStyle(element);
          const badgeElement = element.querySelector(
            ".app-annotation-badge",
          ) as HTMLElement;
          const badge = getComputedStyle(badgeElement);
          const target = document.querySelector(
            '[data-testid="business-target-1"]',
          )!.getBoundingClientRect();
          const badgeRect = badgeElement.getBoundingClientRect();
          return {
            border: `${style.borderTopWidth} ${style.borderTopStyle} ${style.borderTopColor}`,
            radius: style.borderRadius,
            background: style.backgroundColor,
            badgeWidth: badge.width,
            badgeHeight: badge.height,
            badgeRadius: badge.borderRadius,
            badgeBackground: badge.backgroundColor,
            badgeColor: badge.color,
            badgeFont: `${badge.fontWeight} ${badge.fontSize}/${badge.lineHeight}`,
            badgeOffset: {
              x: badgeRect.x - target.x,
              y: badgeRect.y - target.y,
            },
          };
        }),
        {
          border: "2px solid rgb(37, 99, 235)",
          radius: "3px",
          background: "rgba(37, 99, 235, 0.04)",
          badgeWidth: "20px",
          badgeHeight: "20px",
          badgeRadius: "999px",
          badgeBackground: "rgb(37, 99, 235)",
          badgeColor: "rgb(255, 255, 255)",
          badgeFont: "600 11px/20px",
          badgeOffset: { x: -10, y: -10 },
        },
      );
      const pointerDownBeforeVisualChrome = await page.evaluate(
        () => window.appAnnotationHarness.pointerDownCount(),
      );
      await prospective.locator(".app-annotation-badge").hover();
      await prospective.locator(".app-annotation-badge").click();
      assert.equal(
        await page.locator(".app-annotation-outline.committed").count(),
        0,
      );
      assert.equal(
        await prospective.locator(".app-annotation-badge").textContent(),
        "1",
      );
      await prospective.locator(".app-annotation-outline-hit.top").click();
      assert.equal(
        await page.locator(".app-annotation-outline.committed").count(),
        0,
      );
      assert.equal(
        await page.evaluate(() => window.appAnnotationHarness.pointerDownCount()),
        pointerDownBeforeVisualChrome,
      );
      await page.getByTestId("business-target-2").hover();
      assert.equal(
        await prospective.locator(".app-annotation-badge").textContent(),
        "1",
      );
      await trigger.hover();
      await prospective.waitFor({ state: "detached" });
      await page.getByTestId("business-target-1").hover();
      assert.equal(
        await prospective.locator(".app-annotation-badge").textContent(),
        "1",
      );

      await page.getByTestId("business-target-1").click();
      const committed = page.locator(".app-annotation-outline.committed");
      await committed.waitFor();
      assert.deepEqual(await committed.locator(".app-annotation-badge").allTextContents(), [
        "1",
      ]);
      assert.deepEqual(
        await committed.evaluate((element) => {
          const style = getComputedStyle(element);
          return {
            border: `${style.borderTopWidth} ${style.borderTopStyle} ${style.borderTopColor}`,
            background: style.backgroundColor,
            opacity: style.opacity,
          };
        }),
        {
          border: "2px solid rgb(37, 99, 235)",
          background: "rgba(37, 99, 235, 0.08)",
          opacity: "1",
        },
      );
      const editor = page.getByRole("form", {
        name: "App annotation comment",
      });
      await editor.waitFor();
      assert.equal(await editor.count(), 1);
      assert.equal(await editor.getAttribute("data-placement"), "below");
      const initialEditorText = await editor.textContent();
      assert.ok(initialEditorText !== null, "Expected annotation editor text.");
      assert.match(initialEditorText, /#1 · Business target 1/);
      assert.deepEqual(
        await editor.evaluate((element) => {
          const style = getComputedStyle(element);
          const textarea = getComputedStyle(
            element.querySelector("textarea")!,
          );
          const primary = getComputedStyle(
            element.querySelector('button[type="submit"]')!,
          );
          return {
            background: style.backgroundColor,
            radius: style.borderRadius,
            border: `${style.borderTopWidth} ${style.borderTopStyle} ${style.borderTopColor}`,
            shadow: style.boxShadow,
            padding: style.padding,
            gap: style.gap,
            textareaBackground: textarea.backgroundColor,
            textareaMinHeight: textarea.minHeight,
            textareaFont: `${textarea.fontSize}/${textarea.lineHeight}`,
            primaryBackground: primary.backgroundColor,
          };
        }),
        {
          background: "rgb(32, 33, 36)",
          radius: "9px",
          border: "1px solid rgba(255, 255, 255, 0.14)",
          shadow: "rgba(15, 23, 42, 0.32) 0px 12px 30px 0px",
          padding: "12px",
          gap: "8px",
          textareaBackground: "rgb(41, 42, 45)",
          textareaMinHeight: "72px",
          textareaFont: "13px/18.2px",
          primaryBackground: "rgb(37, 99, 235)",
        },
      );
      const targetOneBox = await page.getByTestId("business-target-1").boundingBox();
      const editorBox = await editor.boundingBox();
      const arrowBox = await editor
        .locator(".app-annotation-editor-arrow")
        .boundingBox();
      assert.ok(targetOneBox && editorBox);
      assert.ok(arrowBox);
      assert.equal(editorBox.y, targetOneBox.y + targetOneBox.height + 8);
      assert.ok(
        Math.abs(
          arrowBox.x + arrowBox.width / 2 -
            (targetOneBox.x + targetOneBox.width / 2),
        ) < 1,
      );
      assert.equal(
        await editor.evaluate((element) => {
          const arrow = element.querySelector(
            ".app-annotation-editor-arrow",
          ) as HTMLElement;
          const previousPointerEvents = arrow.style.pointerEvents;
          arrow.style.pointerEvents = "auto";
          const rect = arrow.getBoundingClientRect();
          const hit = document.elementFromPoint(
            rect.x + rect.width / 2,
            rect.y + rect.height / 2,
          );
          arrow.style.pointerEvents = previousPointerEvents;
          return hit === arrow;
        }),
        true,
      );
      assert.equal(
        await page.evaluate(() => window.appAnnotationHarness.pointerDownCount()),
        0,
      );
      const comment = page.getByPlaceholder("Describe what should change…");
      assert.equal(await comment.evaluate((element) => document.activeElement === element), true);
      assert.equal(
        await page.getByRole("button", { name: "Add to prompt" }).isEnabled(),
        true,
      );
      assert.equal(
        await page.getByRole("button", { name: "Send now" }).isEnabled(),
        true,
      );
      await comment.fill("One");

      for (const [target, ordinal, comment] of [
        [2, 2, "Two"],
        [3, 3, "Three"],
      ] as const) {
        await page.getByTestId(`business-target-${target}`).hover();
        assert.equal(
          await prospective.locator(".app-annotation-badge").textContent(),
          String(ordinal),
        );
        await page.getByTestId(`business-target-${target}`).click();
        await page
          .getByLabel(`Comment for selection #${ordinal}`)
          .waitFor();
        await page
          .getByPlaceholder("Describe what should change…")
          .fill(comment);
      }
      assert.deepEqual(
        await page
          .locator(".app-annotation-badge.committed")
          .allTextContents(),
        ["1", "2", "3"],
      );
      assert.deepEqual(
        await committed.evaluateAll((elements) =>
          elements.map((element) => getComputedStyle(element).opacity),
        ),
        ["1", "1", "1"],
      );
      assert.equal(await editor.count(), 1);
      assert.equal(
        await page
          .locator(
            ".composer-input-shell .app-annotation-editor, .composer-input-shell .app-annotation-selection-list, .composer-input-shell .app-annotation-draft-card",
          )
          .count(),
        0,
      );

      await page.getByTestId("business-target-1").click();
      assert.equal(await committed.count(), 3);
      assert.equal(
        await page.getByPlaceholder("Describe what should change…").inputValue(),
        "One",
      );
      await page.getByTestId("business-target-2").click();
      await page.evaluate(() => {
        (document.activeElement as HTMLElement | null)?.blur();
        document.body.tabIndex = -1;
        document.body.focus();
      });
      await page.keyboard.press("Delete");
      await page.getByTestId("business-target-4").hover();
      assert.equal(
        await prospective.locator(".app-annotation-badge").textContent(),
        "4",
      );
      await trigger.hover();
      await page.getByTestId("business-target-4").hover();
      assert.equal(
        await prospective.locator(".app-annotation-badge").textContent(),
        "4",
      );
      await page.getByTestId("business-target-4").click();
      await page.getByPlaceholder("Describe what should change…").fill("Four");
      assert.deepEqual(
        await page
          .locator(".app-annotation-badge.committed")
          .allTextContents(),
        ["1", "3", "4"],
      );
      assert.equal(await editor.count(), 1);
      const updatedEditorText = await editor.textContent();
      assert.ok(updatedEditorText !== null, "Expected annotation editor text.");
      assert.match(updatedEditorText, /#4 · Business target 4/);
      await page.getByRole("button", { name: "Add to prompt" }).hover();
      assert.equal(await prospective.count(), 0);

      const composerBeforeAdd = await page.evaluate(
        () => window.appAnnotationHarness.composerSnapshot(),
      );
      await page.evaluate(() => window.appAnnotationHarness.failNextAdd());
      await page.getByRole("button", { name: "Add to prompt" }).click();
      await page.getByRole("alert").waitFor();
      assert.equal(
        await page.getByRole("alert").textContent(),
        "Synthetic add failure",
      );
      assert.equal(await editor.count(), 1);
      assert.equal(
        await page.getByPlaceholder("Describe what should change…").inputValue(),
        "Four",
      );
      assert.equal(
        await page.evaluate(() => window.appAnnotationHarness.addCount()),
        0,
      );
      assert.equal(
        await page.evaluate(() => window.appAnnotationHarness.composerSnapshot()),
        composerBeforeAdd,
      );

      await page.getByRole("button", { name: "Add to prompt" }).click();
      await page.getByTestId("composer-annotation-card").waitFor();
      assert.equal(
        await page.evaluate(() => window.appAnnotationHarness.addCount()),
        1,
      );
      assert.equal(
        await page.evaluate(() => window.appAnnotationHarness.sendCount()),
        0,
      );
      const added = await page.evaluate(
        () => window.appAnnotationHarness.lastAdded(),
      );
      assert.deepEqual(
        added?.selections.map(({ ordinal, comment }) => ({ ordinal, comment })),
        [
          { ordinal: 1, comment: "One" },
          { ordinal: 3, comment: "Three" },
          { ordinal: 4, comment: "Four" },
        ],
      );
      const composerAfterAdd = JSON.parse(
        await page.evaluate(() => window.appAnnotationHarness.composerSnapshot()),
      );
      const composerBefore = JSON.parse(composerBeforeAdd);
      assert.equal(composerAfterAdd.text, composerBefore.text);
      assert.deepEqual(composerAfterAdd.images, composerBefore.images);
      assert.deepEqual(composerAfterAdd.skills, composerBefore.skills);
      assert.equal(composerAfterAdd.annotations.length, 1);
      assert.equal(await page.getByLabel("Annotation draft").count(), 0);
      assert.equal(await editor.count(), 0);
      assert.equal(await committed.count(), 3);
      assert.equal(await page.locator('.app-annotation-outline.committed:not([data-annotation-origin="composer"])').count(), 0);
      assert.deepEqual(await committed.locator(".app-annotation-badge").allTextContents(), ["1", "3", "4"]);
      assert.equal(await trigger.getAttribute("aria-pressed"), "true");

      await page.evaluate(() => window.appAnnotationHarness.reopenLatest());
      await editor.waitFor();
      await page.waitForFunction(
        () =>
          document.activeElement?.getAttribute("aria-label") ===
          "Comment for selection #1",
      );
      assert.equal(await committed.count(), 3);
      await page.getByTestId("business-target-4").click();
      await page.evaluate(() => {
        (document.activeElement as HTMLElement | null)?.blur();
        document.body.focus();
      });
      await page.keyboard.press("Delete");
      await page.getByTestId("business-target-4").hover();
      assert.equal(
        await prospective.locator(".app-annotation-badge").textContent(),
        "5",
      );
      await page.getByTestId("business-target-4").click();
      await page.getByPlaceholder("Describe what should change…").fill("Five");
      await page.getByRole("button", { name: "Update prompt" }).waitFor();
      assert.deepEqual(
        await page
          .locator(".app-annotation-badge.committed")
          .allTextContents(),
        ["1", "3", "5"],
      );
      await page.getByRole("button", { name: "Update prompt" }).click();
      await page.waitForFunction(
        () => document.querySelector(".app-annotation-editor") === null,
      );
      assert.equal(await editor.count(), 0);
      await page.evaluate(() => window.appAnnotationHarness.reopenLatest());
      await editor.waitFor();
      assert.equal(
        await page.getByPlaceholder("Describe what should change…").inputValue(),
        "One",
      );
      await page.getByTestId("business-target-4").click();
      assert.equal(
        await page.getByPlaceholder("Describe what should change…").inputValue(),
        "Five",
      );

      await page.evaluate(() => window.appAnnotationHarness.deferNextSend());
      const composerBeforeSend = await page.evaluate(
        () => window.appAnnotationHarness.composerSnapshot(),
      );
      await page.getByRole("button", { name: "Send now" }).click();
      await page.getByRole("button", { name: "Sending…" }).waitFor();
      assert.equal(await trigger.isDisabled(), true);
      assert.equal(
        await page.getByRole("button", { name: "Cancel" }).isDisabled(),
        true,
      );
      await page.keyboard.press("Delete");
      await page.keyboard.press("Escape");
      const pointerDownBefore = await page.evaluate(
        () => window.appAnnotationHarness.pointerDownCount(),
      );
      await page.getByTestId("business-target-2").click();
      assert.equal(
        await page.evaluate(() => window.appAnnotationHarness.pointerDownCount()),
        pointerDownBefore + 1,
      );
      assert.deepEqual(
        await page
          .locator(".app-annotation-badge.committed")
          .allTextContents(),
        ["1", "3", "5"],
      );
      await page.evaluate(() => window.appAnnotationHarness.rejectDeferredSend());
      await page.getByRole("alert").waitFor();
      await page.waitForFunction(
        () => document.activeElement?.textContent === "Send now",
      );
      assert.equal(
        await page.getByPlaceholder("Describe what should change…").inputValue(),
        "Five",
      );
      assert.equal(
        await page.evaluate(() => window.appAnnotationHarness.composerSnapshot()),
        composerBeforeSend,
      );
      await page.getByTestId("business-target-2").hover();
      assert.equal(
        await prospective.locator(".app-annotation-badge").textContent(),
        "6",
      );

      await page.getByRole("button", { name: "Send now" }).click();
      await page
        .getByRole("button", { name: "Annotate Morpheus UI" })
        .waitFor();
      assert.equal(await page.getByLabel("Annotation draft").count(), 0);
      assert.equal(await editor.count(), 0);
      assert.equal(await committed.count(), 0);
      assert.equal(
        await page.evaluate(() => window.appAnnotationHarness.composerSnapshot()),
        composerBeforeSend,
      );

      await page.getByRole("button", { name: "Annotate Morpheus UI" }).click();
      await page.getByTestId("business-target-1").click();
      await page.getByRole("button", { name: "Cancel" }).click();
      await page.waitForFunction(
        () =>
          (document.activeElement as HTMLElement)?.getAttribute("aria-label") ===
          "Annotate Morpheus UI",
      );
      assert.equal(await editor.count(), 0);
      assert.equal(await committed.count(), 0);

      await page.getByRole("button", { name: "Annotate Morpheus UI" }).click();
      await page.getByTestId("business-target-2").click();
      await page.getByTestId("business-target-1").click();
      await editor.waitFor();
      assert.equal(await committed.count(), 4);
      await page.evaluate(() =>
        window.appAnnotationHarness.switchThread("thread-2"),
      );
      await editor.waitFor({ state: "detached" });
      await page
        .getByRole("button", { name: "Annotate Morpheus UI" })
        .waitFor();
      assert.equal(await committed.count(), 0);
      const pointerCountOnOtherThread = await page.evaluate(
        () => window.appAnnotationHarness.pointerDownCount(),
      );
      await page.getByTestId("business-target-2").click();
      assert.equal(
        await page.evaluate(() => window.appAnnotationHarness.pointerDownCount()),
        pointerCountOnOtherThread + 1,
      );

      await page.evaluate(() =>
        window.appAnnotationHarness.switchThread("thread-1"),
      );
      await editor.waitFor();
      assert.equal(await committed.count(), 4);
      const restoredEditorText = await editor.textContent();
      assert.ok(
        restoredEditorText !== null,
        "Expected annotation editor text.",
      );
      assert.match(restoredEditorText, /#1 · Business target 1/);
      await page.evaluate(() => window.appAnnotationHarness.switchThread(null));
      await editor.waitFor({ state: "detached" });
      assert.equal(await trigger.isDisabled(), true);

      await page.evaluate(() =>
        window.appAnnotationHarness.switchThread("thread-1"),
      );
      await editor.waitFor();
      await page.evaluate(() => window.appAnnotationHarness.deferNextSend());
      await page.getByRole("button", { name: "Send now" }).click();
      await page.getByRole("button", { name: "Sending…" }).waitFor();
      await page.evaluate(() =>
        window.appAnnotationHarness.switchThread("thread-2"),
      );
      await editor.waitFor({ state: "detached" });
      assert.equal(await committed.count(), 0);
      await page.evaluate(() => window.appAnnotationHarness.rejectDeferredSend());
      assert.equal(await trigger.isDisabled(), true);
      await page.evaluate(() =>
        window.appAnnotationHarness.switchThread("thread-1"),
      );
      await editor.waitFor();
      await page.getByRole("alert").waitFor();
      assert.equal(await committed.count(), 4);
      await page.waitForFunction(
        () => document.activeElement?.textContent === "Send now",
      );
      await page.getByRole("button", { name: "Cancel" }).click();
      await editor.waitFor({ state: "detached" });

      await page.evaluate(() =>
        window.appAnnotationHarness.setStaleTargetVisible(true),
      );
      await page.getByRole("button", { name: "Annotate Morpheus UI" }).click();
      await page.getByTestId("business-target-stale").click();
      await editor.waitFor();
      await page.evaluate(() =>
        window.appAnnotationHarness.setStaleTargetVisible(false),
      );
      await editor.waitFor({ state: "detached" });
      assert.equal(await trigger.getAttribute("aria-pressed"), "true");
      await page.evaluate(() =>
        window.appAnnotationHarness.setStaleTargetVisible(true),
      );
      await editor.waitFor();
      await page.getByRole("button", { name: "Cancel" }).click();
      await editor.waitFor({ state: "detached" });

      await page.getByRole("button", { name: "Annotate Morpheus UI" }).click();
      await page.getByTestId("business-target-stale").click();
      await page
        .getByPlaceholder("Describe what should change…")
        .fill("Stale while sending");
      await page.evaluate(() => window.appAnnotationHarness.deferNextSend());
      await page.getByRole("button", { name: "Send now" }).click();
      await page.getByRole("button", { name: "Sending…" }).waitFor();
      await page.evaluate(() =>
        window.appAnnotationHarness.setStaleTargetVisible(false),
      );
      await editor.waitFor({ state: "detached" });
      await page.evaluate(() => window.appAnnotationHarness.rejectDeferredSend());
      assert.equal(await trigger.getAttribute("aria-pressed"), "true");
      assert.equal(await committed.count(), 3);
      assert.equal(await editor.count(), 0);
      await page.evaluate(() =>
        window.appAnnotationHarness.setStaleTargetVisible(true),
      );
      await editor.waitFor();
      await page.getByRole("alert").waitFor();
      await page.waitForFunction(
        () => document.activeElement?.textContent === "Send now",
      );
      await page.getByRole("button", { name: "Cancel" }).click();
      await editor.waitFor({ state: "detached" });

      await page.evaluate(() => window.appAnnotationHarness.setCollapsed(true));
      await page.setViewportSize({ width: 400, height: 900 });
      await page.getByRole("button", { name: "Annotate Morpheus UI" }).click();
      await page.getByTestId("business-target-edge").click();
      await editor.waitFor();
      assert.equal(await editor.getAttribute("data-placement"), "above");
      const narrowEditorBox = await editor.boundingBox();
      assert.ok(narrowEditorBox);
      assert.ok(narrowEditorBox.x >= 12);
      assert.ok(narrowEditorBox.x + narrowEditorBox.width <= 388);
      assert.ok(narrowEditorBox.y >= 12);
      assert.ok(narrowEditorBox.y + narrowEditorBox.height <= 888);
      const narrowComment = page.getByPlaceholder(
        "Describe what should change…",
      );
      await narrowComment.waitFor();
      await page.waitForFunction(
        () =>
          document.activeElement?.getAttribute("placeholder") ===
          "Describe what should change…",
      );

      const cdp = await page.context().newCDPSession(page);
      await cdp.send("Emulation.setDeviceMetricsOverride", {
        width: 200,
        height: 450,
        screenWidth: 400,
        screenHeight: 900,
        deviceScaleFactor: 2,
        mobile: false,
      });
      const globalActionBox = await page
        .getByTestId("sidebar-global-actions")
        .boundingBox();
      assert.ok(globalActionBox);
      assert.ok(globalActionBox.x >= 0);
      assert.ok(globalActionBox.x + globalActionBox.width <= 200);
      assert.equal(
        await page.evaluate(
          () => document.documentElement.scrollWidth <= innerWidth,
        ),
        true,
      );
      await page.waitForFunction(() => {
        const editorElement = document.querySelector(
          ".app-annotation-editor",
        );
        return (
          editorElement &&
          editorElement.getBoundingClientRect().right <= innerWidth - 12
        );
      });
      const zoomedEditorBox = await editor.boundingBox();
      assert.ok(zoomedEditorBox);
      assert.ok(zoomedEditorBox.x >= 12);
      assert.ok(zoomedEditorBox.x + zoomedEditorBox.width <= 188);
      assert.ok(zoomedEditorBox.y >= 12);
      assert.ok(zoomedEditorBox.y + zoomedEditorBox.height <= 438);
      assert.equal(await editor.getAttribute("data-placement"), "above");
      await narrowComment.evaluate((element) => {
        (element as HTMLTextAreaElement).style.height = "1000px";
      });
      await page.waitForFunction(() => {
        const editorElement = document.querySelector(
          ".app-annotation-editor",
        );
        return (
          editorElement &&
          editorElement.getBoundingClientRect().bottom <= innerHeight - 12
        );
      });
      const saturatedEditorBox = await editor.boundingBox();
      assert.ok(saturatedEditorBox);
      assert.ok(
        saturatedEditorBox.y + saturatedEditorBox.height <= 438,
      );
      assert.equal(
        await editor.evaluate((element) => {
          const arrow = element.querySelector(
            ".app-annotation-editor-arrow",
          ) as HTMLElement;
          const previousPointerEvents = arrow.style.pointerEvents;
          arrow.style.pointerEvents = "auto";
          const rect = arrow.getBoundingClientRect();
          const hit = document.elementFromPoint(
            rect.x + rect.width / 2,
            rect.y + rect.height / 2,
          );
          arrow.style.pointerEvents = previousPointerEvents;
          return hit === arrow;
        }),
        true,
      );
      await page.keyboard.press("Escape");
      await page.waitForFunction(
        () =>
          (document.activeElement as HTMLElement)?.getAttribute("aria-label") ===
          "Annotate Morpheus UI",
      );
      assert.equal(await prospective.count(), 0);
      assert.equal(await editor.count(), 0);
    } finally {
      await browser?.close();
      await server?.close();
    }
  },
);
