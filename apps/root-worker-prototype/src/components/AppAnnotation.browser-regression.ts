import assert from "node:assert/strict";
import { existsSync } from "node:fs";
import { resolve } from "node:path";
import test from "node:test";
import { fileURLToPath } from "node:url";

import { chromium, type Browser } from "playwright";
import { createServer, type ViteDevServer } from "vite";

const appRoot = fileURLToPath(new URL("../..", import.meta.url));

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

test(
  "Revision 6 uses global chrome, prospective ordinals, and a normal-flow card",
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

      const trigger = page.locator(".app-annotation-trigger");
      const create = page.getByRole("button", {
        name: "New project or chat",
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
          (element) => element.closest(".project-list-header") === null,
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
            ".app-annotation-mode-bar, .app-annotation-comment-editor, [role=dialog], .modal, .backdrop",
          )
          .count(),
        0,
      );
      assert.equal(await page.getByLabel("Annotation draft").count(), 0);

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
          const badge = getComputedStyle(
            element.querySelector(".app-annotation-badge")!,
          );
          const prospectiveRule = Array.from(document.styleSheets)
            .flatMap((sheet) => Array.from(sheet.cssRules))
            .find(
              (rule) =>
                rule instanceof CSSStyleRule &&
                rule.selectorText === ".app-annotation-outline.prospective",
            ) as CSSStyleRule | undefined;
          return {
            borderStyle: style.borderStyle,
            borderWidth: style.borderTopWidth,
            declaredBorderWidth: prospectiveRule?.style.borderTopWidth,
            borderColor: style.borderTopColor,
            radius: style.borderRadius,
            badgeWidth: badge.width,
          };
        }),
        {
          borderStyle: "solid",
          borderWidth: "1px",
          declaredBorderWidth: "1.5px",
          borderColor: "rgb(96, 165, 250)",
          radius: "4px",
          badgeWidth: "24px",
        },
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
      assert.equal(
        await committed.evaluate((element) => {
          const style = getComputedStyle(element);
          return `${style.borderTopWidth} ${style.borderTopStyle} ${style.borderTopColor}`;
        }),
        "2px solid rgb(11, 87, 208)",
      );
      const card = page.getByLabel("Annotation draft");
      await card.waitFor();
      assert.equal(
        await card.evaluate((element) => getComputedStyle(element).position),
        "static",
      );
      assert.equal(
        await card.evaluate(
          (element) =>
            Boolean(element.closest(".composer-input-shell")) &&
            Boolean(
              element.compareDocumentPosition(
                document.querySelector(".composer-input")!,
              ) & Node.DOCUMENT_POSITION_FOLLOWING,
            ),
        ),
        true,
      );
      assert.equal(
        await page.evaluate(() => window.appAnnotationHarness.pointerDownCount()),
        0,
      );
      await page.getByPlaceholder("Describe what should change…").fill("One");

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
          .getByText(`Comment for selection #${ordinal}`, { exact: true })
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

      await page.getByTestId("business-target-1").click();
      assert.equal(await committed.count(), 3);
      assert.equal(
        await page.getByPlaceholder("Describe what should change…").inputValue(),
        "One",
      );
      await page.getByRole("button", { name: "Remove selection 2" }).click();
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

      const composerBeforeAdd = await page.evaluate(
        () => window.appAnnotationHarness.composerSnapshot(),
      );
      await page.getByRole("button", { name: "Add to prompt" }).click();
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
      assert.equal(await page.getByLabel("Annotation draft").count(), 0);
      await page.getByTestId("composer-annotation-card").waitFor();

      await page.evaluate(() => window.appAnnotationHarness.reopenLatest());
      await page.getByRole("button", { name: "Remove selection 4" }).click();
      await page.getByTestId("business-target-4").hover();
      assert.equal(
        await prospective.locator(".app-annotation-badge").textContent(),
        "5",
      );
      await page.getByTestId("business-target-4").click();
      await page.getByPlaceholder("Describe what should change…").fill("Five");
      assert.deepEqual(
        await page
          .locator(".app-annotation-badge.committed")
          .allTextContents(),
        ["1", "3", "5"],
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
      assert.equal(await committed.count(), 0);
      assert.equal(
        await page.evaluate(() => window.appAnnotationHarness.composerSnapshot()),
        composerBeforeSend,
      );

      await page.getByRole("button", { name: "Annotate Morpheus UI" }).click();
      await page.getByTestId("business-target-1").click();
      await card.waitFor();
      await page.evaluate(() =>
        window.appAnnotationHarness.switchThread("thread-2"),
      );
      await card.waitFor({ state: "detached" });
      await page
        .getByRole("button", { name: "Annotate Morpheus UI" })
        .waitFor();
      assert.equal(await committed.count(), 0);

      await page.evaluate(() =>
        window.appAnnotationHarness.switchThread("thread-1"),
      );
      await page.evaluate(() => window.appAnnotationHarness.reopenLatest());
      await card.waitFor();
      await page.evaluate(() => window.appAnnotationHarness.switchThread(null));
      await card.waitFor({ state: "detached" });
      assert.equal(await trigger.isDisabled(), true);

      await page.evaluate(() =>
        window.appAnnotationHarness.switchThread("thread-1"),
      );
      await page.evaluate(() => window.appAnnotationHarness.reopenLatest());
      await card.waitFor();
      await page.evaluate(() => window.appAnnotationHarness.deferNextSend());
      await page.getByRole("button", { name: "Send now" }).click();
      await page.getByRole("button", { name: "Sending…" }).waitFor();
      await page.evaluate(() =>
        window.appAnnotationHarness.switchThread("thread-2"),
      );
      await card.waitFor({ state: "detached" });
      assert.equal(await committed.count(), 0);
      await page.evaluate(() => window.appAnnotationHarness.rejectDeferredSend());
      await page
        .getByRole("button", { name: "Annotate Morpheus UI" })
        .waitFor();
      await page.waitForFunction(() => {
        const button = document.querySelector<HTMLButtonElement>(
          ".app-annotation-trigger",
        );
        return (
          button &&
          !button.disabled &&
          button.getAttribute("aria-pressed") === "false"
        );
      });
      await page.evaluate(() =>
        window.appAnnotationHarness.switchThread("thread-1"),
      );
      assert.equal(await card.count(), 0);

      await page.evaluate(() => window.appAnnotationHarness.setCollapsed(true));
      await page.setViewportSize({ width: 400, height: 900 });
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

      await page.getByRole("button", { name: "Annotate Morpheus UI" }).click();
      await page.getByTestId("business-target-1").hover();
      assert.equal(
        await prospective.locator(".app-annotation-badge").textContent(),
        "1",
      );
      await page.keyboard.press("Escape");
      await page.waitForFunction(
        () =>
          (document.activeElement as HTMLElement)?.getAttribute("aria-label") ===
          "Annotate Morpheus UI",
      );
      assert.equal(await prospective.count(), 0);
    } finally {
      await browser?.close();
      await server?.close();
    }
  },
);
