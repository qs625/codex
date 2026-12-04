import { readdirSync } from "node:fs";
import path from "node:path";
import { spawnSync } from "node:child_process";
import { fileURLToPath } from "node:url";

// CI runners have no macOS GUI, so computer-use tests (which drive native
// window APIs) are excluded from the CI run only. The files stay in the repo
// and `pnpm test` still discovers them locally.
const appRoot = path.resolve(path.dirname(fileURLToPath(import.meta.url)), "..");
const isTestFile = (name) => /\.test\.(?:cjs|mjs|js|jsx|ts|tsx)$/.test(name);
const isComputerUseTest = (name) =>
  name.startsWith("computerUse") && name.endsWith(".test.cjs");

function collectTests(dir) {
  const found = [];
  for (const entry of readdirSync(dir, { withFileTypes: true })) {
    if (entry.name === "node_modules" || entry.name.startsWith(".")) continue;
    const full = path.join(dir, entry.name);
    if (entry.isDirectory()) found.push(...collectTests(full));
    else if (isTestFile(entry.name) && !isComputerUseTest(entry.name)) found.push(full);
  }
  return found;
}

const tests = collectTests(appRoot).sort();
if (tests.length === 0) {
  console.error("No test files found");
  process.exit(1);
}

const result = spawnSync("pnpm", ["exec", "tsx", "--test", ...tests], {
  cwd: appRoot,
  stdio: "inherit",
});
if (result.error) {
  console.error(result.error);
  process.exit(1);
}
process.exit(result.status ?? 1);
