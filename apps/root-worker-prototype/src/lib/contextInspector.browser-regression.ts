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
      const page = await browser.newPage({ locale: "en-US" });
      await page.goto(
        `http://127.0.0.1:${address.port}/src/testFixtures/contextInspectorHarness.html`,
      );
      const tabs = page.getByRole("tablist", { name: "Context section" });
      const tab = (name: RegExp) => tabs.getByRole("tab", { name });
      // The tab strip is the only section list and opens on the first section.
      await tab(/^Permissions/).waitFor();
      assert.equal(await tab(/^Permissions/).getAttribute("aria-selected"), "true");
      assert.equal(await page.locator(".context-inspector-semantic").count(), 1);
      assert.equal(await page.locator(".context-inspector-overview").count(), 0);
      await tab(/^Skills/).click();

      const skill = page.getByRole("button", { name: /imagegen/ });
      assert.equal(await skill.getAttribute("aria-expanded"), "false");
      await skill.focus();
      await page.keyboard.press("Enter");
      assert.equal(await skill.getAttribute("aria-expanded"), "true");
      const controlledId = await skill.getAttribute("aria-controls");
      assert.ok(controlledId);
      assert.equal(await page.locator(`#${controlledId}`).isVisible(), true);
      assert.equal(await page.getByRole("button", { name: "Collapse all" }).count(), 1);
      assert.equal(await tab(/^Skills/).getAttribute("aria-selected"), "true");
      // Section content is focused after switching so keyboard users land in it.
      assert.equal(
        await page.evaluate(() => document.activeElement?.closest(".context-inspector-semantic") != null),
        true,
      );

      await page.getByRole("button", { name: "Exact", exact: true }).click();
      assert.equal(
        await page
          .getByRole("button", { name: "Exact", exact: true })
          .getAttribute("aria-pressed"),
        "true",
      );
      // Arrow keys move between tabs without needing a pointer.
      await tab(/^Skills/).focus();
      await page.keyboard.press("ArrowRight");
      await tab(/^Workflows/).waitFor();
      assert.equal(await tab(/^Workflows/).getAttribute("aria-selected"), "true");
      await tab(/^Tools/).click();
      const tool = page.getByRole("button", {
        name: /functions\.followup_task/,
      });
      await tool.click();
      assert.equal(await tool.getAttribute("aria-expanded"), "true");
      const toolDetailsText = await page
        .locator(".context-inspector-tool-details").first()
        .textContent();
      assert.ok(toolDetailsText);
      assert.match(
        toolDetailsText,
        /Send a follow-up message to another agent/,
      );
      await page.getByRole("button", { name: /Input schema/ }).click();
      const schema = page.getByLabel("Input JSON Schema");
      await schema.waitFor();
      const schemaText = await schema.textContent();
      assert.ok(schemaText);
      assert.match(schemaText, /target/);
      assert.match(schemaText, /required/);
      assert.match(schemaText, /Allowed values/);
      assert.match(schemaText, /Default/);
      assert.match(schemaText, /Array items/);
      assert.match(schemaText, /One Of/);
      assert.match(schemaText, /Additional properties/);
      assert.equal(await schema.locator("pre").count(), 0);
      await page.setViewportSize({ width: 360, height: 700 });
      const viewportFit = await page.evaluate(() => ({
        documentWidth: document.documentElement.scrollWidth,
        viewportWidth: innerWidth,
        offenders: [...document.querySelectorAll<HTMLElement>("body *")]
          .filter(
            (element) => element.getBoundingClientRect().right > innerWidth,
          )
          .slice(0, 5)
          .map((element) => ({
            className: element.className,
            right: element.getBoundingClientRect().right,
            width: element.getBoundingClientRect().width,
          })),
      }));
      assert.equal(
        viewportFit.documentWidth <= viewportFit.viewportWidth,
        true,
        JSON.stringify(viewportFit),
      );
      await tab(/^Skills/).click();
      assert.equal(
        await page
          .getByRole("button", { name: "Exact", exact: true })
          .getAttribute("aria-pressed"),
        "true",
      );
      await page
        .getByRole("button", { name: "Structured", exact: true })
        .click();
      assert.equal(await skill.getAttribute("aria-expanded"), "true");
      await page.getByRole("button", { name: "Exact", exact: true }).click();

      // Change language with the same item/section/disclosure and exact-text DOM.
      const exact = page.locator(".context-inspector-exact pre");
      const exactNode = await exact.elementHandle();
      const exactText = await exact.textContent();
      const selectedTab = await page
        .locator('.context-inspector-tab[aria-selected="true"]')
        .getAttribute("title");
      await page.evaluate(() => window.contextInspectorHarness.setLocale("zh-CN"));
      await page.getByRole("tablist", { name: "上下文部分" }).waitFor();
      assert.equal(
        await page.locator('.context-inspector-tab[aria-selected="true"]').getAttribute("title"),
        selectedTab,
      );
      assert.equal(await exactNode!.evaluate(node => node.isConnected), true);
      assert.equal(await exact.textContent(), exactText);
      assert.equal(await page.getByRole("button", { name: "Exact", exact: true }).getAttribute("aria-pressed"), "true");
      assert.equal(await page.getByText(/已捕获标签|Captured label/).count(), 0);
      await page.getByRole("button", { name: "结构化", exact: true }).click();
      assert.equal(await skill.getAttribute("aria-expanded"), "true");
      assert.match(await page.locator(".context-inspector-panel").textContent() ?? "", /Create images/);
      await page.evaluate(() => window.contextInspectorHarness.setLocale("en"));
      await page.getByRole("button", { name: "Structured", exact: true }).waitFor();
      await page.getByRole("button", { name: "Exact", exact: true }).click();
      // Escape leaves the detail view and returns focus to the selected tab.
      await tab(/^Skills/).focus();
      await page.keyboard.press("Escape");
      assert.equal(await page.locator(".context-inspector-semantic").count(), 0);
      assert.equal(await page.locator(".context-inspector-exact").count(), 0);
      assert.equal(await tab(/^Skills/).getAttribute("aria-selected"), "false");
      assert.equal(
        await page.evaluate(() => document.activeElement?.classList.contains("context-inspector-tab") ?? false),
        true,
      );
      // Re-select the section for the reset check below.
      await tab(/^Skills/).click();

      await page.evaluate(() =>
        window.contextInspectorHarness.setItemId("context-2"),
      );
      await page
        .getByTestId("current-item-id")
        .filter({ hasText: "context-2" })
        .waitFor();
      assert.equal(
        await page
          .getByRole("button", { name: "Structured", exact: true })
          .getAttribute("aria-pressed"),
        "true",
      );
      assert.equal(await skill.getAttribute("aria-expanded"), "false");
      assert.equal(await page.getByRole("button", { name: "Collapse all" }).count(), 0);
    } finally {
      await browser?.close();
      await server?.close();
    }
  },
);
