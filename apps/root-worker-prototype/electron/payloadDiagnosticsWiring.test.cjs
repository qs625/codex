const assert = require("node:assert/strict");
const { readFileSync } = require("node:fs");
const { join } = require("node:path");
const test = require("node:test");

const mainSource = readFileSync(join(__dirname, "main.cjs"), "utf8");
const guardSource = readFileSync(join(__dirname, "mainEntryGuard.cjs"), "utf8");
const clientSource = readFileSync(join(__dirname, "appServerClient.cjs"), "utf8");

test("main.cjs configures payload diagnostics early and records payload lifecycle", () => {
  assert.match(
    mainSource,
    /configurePayloadDiagnostics\(resolveMorpheusHome\(\)\)/,
  );
  assert.match(mainSource, /writePayloadLifecycle\("payload_main_loaded"/);
  // Configured before the fatal-shutdown IPC wrapper can run.
  assert.ok(
    mainSource.indexOf("configurePayloadDiagnostics(") <
      mainSource.indexOf("const ipcMain = {"),
  );
});

test("app-server stderr is mirrored into the bounded diagnostics log", () => {
  assert.match(
    clientSource,
    /child\.stderr\.on\("data", \(chunk\) => \{\s*process\.stderr\.write\(chunk\);\s*if \(this\.onStderr\) \{/,
  );
  assert.match(
    mainSource,
    /new AppServerClient\(\{\s*autoStart: false,\s*\/\/[\s\S]*?onStderr: \(chunk, \{ pid \} = \{\}\) =>\s*payloadDiagnostics\.stderr\(chunk, \{ label: "app-server", pid \}\),\s*\}\)/,
  );
});

test("supervisor escalate, relaunch and payload exit write structured lifecycle records", () => {
  const escalateStart = mainSource.indexOf(
    'escalate: async (facts) => {',
  );
  const escalateEnd = mainSource.indexOf(
    '  shouldSuppress: () => {',
    escalateStart,
  );
  assert.ok(escalateStart > 0 && escalateEnd > escalateStart);
  const escalateSource = mainSource.slice(escalateStart, escalateEnd);
  assert.match(escalateSource, /writePayloadLifecycle\("supervisor_escalate"/);
  assert.match(escalateSource, /attempts: facts\?\.attempts/);
  assert.match(escalateSource, /lastExit: \{/);
  assert.match(escalateSource, /releaseId: process\.env\.RUNTIME_CAPSULE_RELEASE_ID/);
  assert.match(escalateSource, /appServerPid: appServerClient\?\.status\?\.pid/);
  assert.match(escalateSource, /writePayloadLifecycle\("supervisor_relaunch_unavailable"/);
  assert.match(
    escalateSource,
    /writeMainDiagnostic\(\s*"\[prototype\] app-server supervision escalating to Host relaunch"/,
  );
  assert.match(
    escalateSource,
    /writeMainDiagnostic\(\s*"\[prototype\] app-server supervision relaunch unavailable; exiting Host"/,
  );

  const relaunchStart = mainSource.indexOf("const appRelaunch = createAppRelaunchAdapter({");
  const relaunchEnd = mainSource.indexOf("// Host supervision", relaunchStart);
  const relaunchSource = mainSource.slice(relaunchStart, relaunchEnd);
  assert.match(relaunchSource, /writePayloadLifecycle\("app_relaunch_exit"/);
  assert.match(escalateSource, /writePayloadLifecycle\("app_relaunch_requested"/);

  const exitStart = mainSource.indexOf(
    "async function exitPayloadAfterOwnedChildrenStopped",
  );
  const exitEnd = mainSource.indexOf("\nconst appServerClient", exitStart);
  const exitSource = mainSource.slice(exitStart, exitEnd);
  assert.match(exitSource, /writePayloadLifecycle\("payload_exit"/);
  assert.match(exitSource, /writePayloadLifecycle\("payload_exit_blocked"/);
  assert.match(exitSource, /writeMainDiagnostic\(\s*"\[prototype\] payload exit blocked by direct child shutdown"/);
});

test("supervisor and computer-use loggers, renderer recovery and fatal guard mirror to the diagnostics log", () => {
  // Supervisor logger: both warn and error write through the bounded log.
  assert.match(
    mainSource,
    /broadcastStatus: broadcastRuntimeStatus,\s*logger: \{\s*error: \(\.\.\.args\) => \{\s*writeMainDiagnostic\(\.\.\.args\);\s*console\.error\(\.\.\.args\);\s*\},\s*warn: \(\.\.\.args\) => \{\s*writeMainDiagnostic\(\.\.\.args\);\s*console\.warn\(\.\.\.args\);\s*\},\s*\},/,
  );
  assert.match(
    mainSource,
    /createComputerUseHttpSupervisor\(\{\s*executablePath: packagedComputerUseHelper\.executablePath,\s*logger: \{\s*error: \(\.\.\.args\) => \{\s*writeMainDiagnostic\(\.\.\.args\);/,
  );
  const recoveryStart = mainSource.indexOf("recordEvidence: (record) => {");
  assert.ok(recoveryStart > 0);
  assert.match(
    mainSource.slice(recoveryStart, recoveryStart + 800),
    /writeMainDiagnostic\(\s*"\[prototype\] renderer process gone"/,
  );
  assert.match(guardSource, /require\("\.\/payloadStderrCapture\.cjs"\)/);
  assert.match(guardSource, /logError = \(\.\.\.args\) => \{\s*writeMainDiagnostic\(\.\.\.args\);\s*console\.error\(\.\.\.args\);/);
});
