import test from "node:test";
import assert from "node:assert/strict";
import { existsSync } from "node:fs";
import { resolve } from "node:path";
import { fileURLToPath } from "node:url";

import { chromium, type Browser } from "playwright";
import { createServer, type ViteDevServer } from "vite";

const appRoot = fileURLToPath(new URL("../..", import.meta.url));

function browserExecutable() {
  const configured = process.env.CHROME_EXECUTABLE_PATH?.trim();
  if (configured) {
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
          ]
        : ["/usr/bin/google-chrome", "/usr/bin/chromium"];
  const executable = candidates.find((candidate) => existsSync(candidate));
  assert.ok(executable, "Chrome/Chromium executable not found.");
  return executable;
}

test(
  "Context Inspector retains section state and resets it for a new item",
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
        `http://127.0.0.1:${address.port}/src/testFixtures/contextInspectorHarness.html`,
      );

      const skill = page.getByRole("button", { name: /imagegen/ });
      assert.equal(await skill.getAttribute("aria-expanded"), "false");
      await skill.focus();
      await page.keyboard.press("Enter");
      assert.equal(await skill.getAttribute("aria-expanded"), "true");
      const controlledId = await skill.getAttribute("aria-controls");
      assert.ok(controlledId);
      assert.equal(await page.locator(`#${controlledId}`).isVisible(), true);
      assert.equal(
        await page.getByRole("button", { name: "Collapse all" }).count(),
        1,
      );

      await page.getByRole("button", { name: "Exact" }).click();
      assert.equal(
        await page.getByRole("button", { name: "Exact" }).getAttribute(
          "aria-pressed",
        ),
        "true",
      );
      await page.getByRole("button", { name: "Overview" }).click();
      await page.getByRole("button", { name: /Tools/ }).click();
      await page.getByRole("button", { name: "Overview" }).click();
      await page.getByRole("button", { name: /Skills/ }).click();
      assert.equal(
        await page.getByRole("button", { name: "Exact" }).getAttribute(
          "aria-pressed",
        ),
        "true",
      );
      await page.getByRole("button", { name: "Structured" }).click();
      assert.equal(await skill.getAttribute("aria-expanded"), "true");
      await page.getByRole("button", { name: "Exact" }).click();

      await page.evaluate(() =>
        window.contextInspectorHarness.setItemId("context-2"),
      );
      await page
        .getByTestId("current-item-id")
        .filter({ hasText: "context-2" })
        .waitFor();
      assert.equal(
        await page.getByRole("button", { name: "Structured" }).getAttribute(
          "aria-pressed",
        ),
        "true",
      );
      assert.equal(await skill.getAttribute("aria-expanded"), "false");
      assert.equal(
        await page.getByRole("button", { name: "Collapse all" }).count(),
        0,
      );
    } finally {
      await browser?.close();
      await server?.close();
    }
  },
);

test(
  "Context Inspector stays viewport-right at narrow widths without replacing Thread Analysis",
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

      for (const viewportWidth of [1280, 1360]) {
        await page.setViewportSize({ width: viewportWidth, height: 800 });
        await page.setContent(`
          <link rel="stylesheet" href="http://127.0.0.1:${address.port}/src/styles.css">
          <main
            class="workspace has-context-inspector"
            style="--sidebar-width: 280px; --right-panel-width: 392px; grid-template-columns: 280px 4px minmax(0, 1fr) 4px 392px 0px"
          >
            <aside class="sidebar"></aside>
            <div></div>
            <section class="workspace-main"></section>
            <div></div>
            <aside class="right-panel" data-testid="thread-analysis"></aside>
            <aside class="context-inspector-dock"></aside>
          </main>
        `);
        await page.locator(".context-inspector-dock").waitFor();

        const layout = await page.evaluate(() => {
          const inspector = document.querySelector(
            ".context-inspector-dock",
          ) as HTMLElement;
          const threadAnalysis = document.querySelector(
            '[data-testid="thread-analysis"]',
          ) as HTMLElement;
          const inspectorBounds = inspector.getBoundingClientRect();
          return {
            inspectorRight: inspectorBounds.right,
            inspectorWidth: inspectorBounds.width,
            threadAnalysisConnected: threadAnalysis.isConnected,
          };
        });

        assert.equal(layout.inspectorRight, viewportWidth);
        assert.equal(layout.inspectorWidth, 420);
        assert.equal(layout.threadAnalysisConnected, true);
      }

      await page.goto(
        `http://127.0.0.1:${address.port}/src/testFixtures/contextInspectorHarness.html`,
      );
      await page.evaluate(() => {
        document.body.innerHTML = '<div id="identity-harness"></div>';
      });
      await page.evaluate(async () => {
        const reactPath = "/@id/react";
        const reactDomPath = "/@id/react-dom/client";
        const reactModule = await import(reactPath);
        const reactDomModule = await import(reactDomPath);
        const React = reactModule.default ?? reactModule;
        const createRoot =
          reactDomModule.createRoot ?? reactDomModule.default?.createRoot;
        if (typeof createRoot !== "function") {
          throw new Error("React createRoot export is unavailable.");
        }
        const harnessWindow = window as Window & {
          identityReact?: typeof React;
          identityRoot?: ReturnType<typeof createRoot>;
        };
        const root = document.querySelector("#identity-harness");
        if (!root) {
          throw new Error("Identity harness root is missing.");
        }
        harnessWindow.identityReact = React;
        harnessWindow.identityRoot = createRoot(root);
        harnessWindow.identityRoot.render(
          React.createElement(
            React.Fragment,
            null,
            React.createElement(
              "aside",
              { "data-testid": "react-thread-analysis" },
              React.createElement("input", {
                "aria-label": "Thread Analysis state sentinel",
                defaultValue: "",
              }),
            ),
          ),
        );
      });

      const threadAnalysis = page.getByTestId("react-thread-analysis");
      await threadAnalysis.waitFor();
      await page
        .getByRole("textbox", { name: "Thread Analysis state sentinel" })
        .fill("preserved");
      await page.evaluate(() => {
        (
          window as Window & { threadAnalysisNode?: HTMLElement }
        ).threadAnalysisNode = document.querySelector(
          '[data-testid="react-thread-analysis"]',
        ) as HTMLElement;
      });
      await page.evaluate(() => {
        const harnessWindow = window as Window & {
          identityReact?: {
            Fragment: unknown;
            createElement: (...args: unknown[]) => unknown;
          };
          identityRoot?: { render: (node: unknown) => void };
        };
        const React = harnessWindow.identityReact;
        const root = harnessWindow.identityRoot;
        if (!React || !root) {
          throw new Error("Identity harness is not mounted.");
        }
        root.render(
          React.createElement(
            React.Fragment,
            null,
            React.createElement(
              "aside",
              { "data-testid": "react-thread-analysis" },
              React.createElement("input", {
                "aria-label": "Thread Analysis state sentinel",
                defaultValue: "",
              }),
            ),
            React.createElement(
              "aside",
              { "data-testid": "react-context-inspector" },
              "Context Inspector",
            ),
          ),
        );
      });
      await page.getByTestId("react-context-inspector").waitFor();

      const identity = await page.evaluate(() => {
        const harnessWindow = window as Window & {
          threadAnalysisNode?: HTMLElement;
        };
        const currentNode = document.querySelector(
          '[data-testid="react-thread-analysis"]',
        ) as HTMLElement;
        const sentinel = document.querySelector(
          '[aria-label="Thread Analysis state sentinel"]',
        ) as HTMLInputElement;
        return {
          sameNode: currentNode === harnessWindow.threadAnalysisNode,
          connected: harnessWindow.threadAnalysisNode?.isConnected ?? false,
          sentinelValue: sentinel.value,
        };
      });
      assert.deepEqual(identity, {
        sameNode: true,
        connected: true,
        sentinelValue: "preserved",
      });
    } finally {
      await browser?.close();
      await server?.close();
    }
  },
);
