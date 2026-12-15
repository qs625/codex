// Spike check: load the built console bundle in a plain browser page and assert
// the real client conversation view renders a fixture thread.
//
// Prerequisites:
//   pnpm --dir apps/root-worker-prototype run build:console
// Run:
//   node console-spike/check.mjs            # from apps/root-worker-prototype
//   CHROME_EXECUTABLE_PATH=/path/to/chrome node console-spike/check.mjs
//
// Exits non-zero if the bundle does not mount or the fixture text is missing.
import { createServer } from "node:http";
import { readFile } from "node:fs/promises";
import { existsSync } from "node:fs";
import { extname, join, normalize, resolve } from "node:path";
import { fileURLToPath } from "node:url";

import { chromium } from "playwright";

const root = fileURLToPath(new URL("..", import.meta.url));
const contentTypes = {
  ".html": "text/html",
  ".js": "text/javascript",
  ".css": "text/css",
};

function resolveBrowserExecutable() {
  const configured = process.env.CHROME_EXECUTABLE_PATH?.trim();
  if (configured) return configured;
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
        : ["/usr/bin/google-chrome", "/usr/bin/chromium", "/usr/bin/chromium-browser"];
  const executable = candidates.find((candidate) => existsSync(candidate));
  if (!executable) {
    throw new Error("Chrome/Chromium not found; set CHROME_EXECUTABLE_PATH.");
  }
  return executable;
}

const server = createServer(async (request, response) => {
  try {
    const pathname = decodeURIComponent((request.url ?? "/").split("?")[0]);
    const filePath = normalize(join(root, pathname));
    if (!filePath.startsWith(root)) {
      response.writeHead(403).end();
      return;
    }
    const body = await readFile(filePath);
    response.writeHead(200, {
      "content-type": contentTypes[extname(filePath)] ?? "application/octet-stream",
    });
    response.end(body);
  } catch (error) {
    response.writeHead(404).end(String(error));
  }
});

await new Promise((resolveListen) => server.listen(0, "127.0.0.1", resolveListen));
const { port } = server.address();

const browser = await chromium.launch({
  executablePath: resolveBrowserExecutable(),
  headless: true,
});

try {
  const page = await browser.newPage({ viewport: { width: 900, height: 700 } });
  const pageErrors = [];
  page.on("pageerror", (error) => pageErrors.push(String(error)));
  await page.goto(`http://127.0.0.1:${port}/console-spike/index.html`);
  await page.waitForSelector(
    "[data-console-thread='thread-console-fixture'] .conversation-virtual-list",
    { timeout: 15_000 },
  );

  const rows = await page.locator(".conversation-virtual-row").count();
  const before = await page.locator("#conversation").innerText();
  // The activity fold hides the agent reply and tool call until expanded.
  await page.locator(".conversation-virtual-row button").first().click();
  await page.waitForTimeout(300);
  const after = await page.locator("#conversation").innerText();
  const stylesheet = await page.evaluate(() =>
    [...document.styleSheets].map((sheet) => sheet.href).filter(Boolean),
  );

  const result = {
    rows,
    hasUserText: before.includes("Render this thread inside the web console"),
    hasActivityFold: /个活动|activities/.test(before),
    agentReplyVisibleAfterExpand: after.includes("mounted the real client view"),
    stylesheet,
    pageErrors,
  };
  console.log(JSON.stringify(result, null, 2));

  const ok =
    result.rows >= 1 &&
    result.hasUserText &&
    result.agentReplyVisibleAfterExpand &&
    result.stylesheet.some((href) => href.endsWith("/dist-console/console.css")) &&
    result.pageErrors.length === 0;
  if (!ok) process.exitCode = 1;
} finally {
  await browser.close();
  server.close();
}
