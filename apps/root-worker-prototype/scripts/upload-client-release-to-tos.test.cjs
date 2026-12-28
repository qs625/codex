"use strict";

const assert = require("node:assert/strict");
const crypto = require("node:crypto");
const fs = require("node:fs");
const os = require("node:os");
const path = require("node:path");
const { spawnSync } = require("node:child_process");
const test = require("node:test");
const { parseLatestMacYml, checkForUpdate } = require("../electron/clientUpdateFeed.cjs");

const SCRIPT = path.join(__dirname, "upload-client-release-to-tos.py");

function hasPython3() {
  const result = spawnSync("python3", ["--version"], { encoding: "utf8" });
  return !result.error && result.status === 0;
}

function runScript(args, options = {}) {
  return spawnSync("python3", [SCRIPT, ...args], {
    encoding: "utf8",
    env: { ...process.env, ...options.env },
  });
}

test("upload-client-release-to-tos.py renders latest-mac.yml the client accepts", (t) => {
  if (!hasPython3()) {
    t.skip("python3 is not available");
    return;
  }
  const dir = fs.mkdtempSync(path.join(os.tmpdir(), "client-release-"));
  t.after(() => fs.rmSync(dir, { recursive: true, force: true }));
  const zipPath = path.join(dir, "Root-Worker-Runtime-1.4.0-arm64.zip");
  const zipBytes = crypto.randomBytes(4096);
  fs.writeFileSync(zipPath, zipBytes);
  const manifestPath = path.join(dir, "latest-mac.yml");

  const result = runScript(
    [
      "--zip",
      zipPath,
      "--version",
      "1.4.0",
      "--manifest-out",
      manifestPath,
      "--dry-run",
    ],
    { env: { TOS_ACCESS_KEY_ID: "", TOS_SECRET_ACCESS_KEY: "" } },
  );
  assert.equal(result.status, 0, result.stderr);
  assert.match(result.stderr, /dry-run: would PUT .*\/client-release\/Root-Worker-Runtime-1\.4\.0-arm64\.zip/);
  assert.match(result.stderr, /dry-run: would PUT .*\/client-release\/latest-mac\.yml/);

  const manifestText = fs.readFileSync(manifestPath, "utf8");
  const expectedSha512 = crypto.createHash("sha512").update(zipBytes).digest("base64");
  const parsed = parseLatestMacYml(manifestText);
  assert.equal(parsed.ok, true, JSON.stringify(parsed));
  assert.equal(parsed.version, "1.4.0");
  assert.equal(parsed.files.length, 1);
  assert.equal(
    parsed.files[0].url,
    "https://sia-workflow.byted.org/morpheus/api/client-release/download/Root-Worker-Runtime-1.4.0-arm64.zip",
  );
  assert.equal(parsed.files[0].sha512, expectedSha512);
  assert.equal(parsed.files[0].size, zipBytes.length);
  assert.equal(parsed.path, "Root-Worker-Runtime-1.4.0-arm64.zip");
  assert.equal(parsed.sha512, expectedSha512);
});

test("generated manifest drives checkForUpdate through the control-plane feed", async (t) => {
  if (!hasPython3()) {
    t.skip("python3 is not available");
    return;
  }
  const dir = fs.mkdtempSync(path.join(os.tmpdir(), "client-release-"));
  t.after(() => fs.rmSync(dir, { recursive: true, force: true }));
  const zipPath = path.join(dir, "Root-Worker-Runtime-2.0.0-arm64.zip");
  fs.writeFileSync(zipPath, crypto.randomBytes(1024));
  const manifestPath = path.join(dir, "latest-mac.yml");
  const result = runScript([
    "--zip",
    zipPath,
    "--version",
    "2.0.0",
    "--manifest-out",
    manifestPath,
    "--dry-run",
  ]);
  assert.equal(result.status, 0, result.stderr);

  const check = await checkForUpdate({
    currentVersion: "1.0.0",
    feedUrl: "https://sia-workflow.byted.org/morpheus/api/client-release/latest",
    env: {},
    fetchImpl: async () => ({
      ok: true,
      status: 200,
      async text() {
        return fs.readFileSync(manifestPath, "utf8");
      },
    }),
  });
  assert.equal(check.ok, true, JSON.stringify(check));
  assert.equal(check.available, true);
  assert.equal(check.version, "2.0.0");
  assert.equal(
    check.zipUrl,
    "https://sia-workflow.byted.org/morpheus/api/client-release/download/Root-Worker-Runtime-2.0.0-arm64.zip",
  );
});

test("upload script rejects unsafe names and missing credentials", (t) => {
  if (!hasPython3()) {
    t.skip("python3 is not available");
    return;
  }
  const dir = fs.mkdtempSync(path.join(os.tmpdir(), "client-release-"));
  t.after(() => fs.rmSync(dir, { recursive: true, force: true }));
  const zipPath = path.join(dir, "Root-Worker-Runtime-1.0.0-arm64.zip");
  fs.writeFileSync(zipPath, "zip-bytes");

  const unsafe = runScript([
    "--zip",
    zipPath,
    "--version",
    "1.0.0",
    "--zip-name",
    "bad name.zip",
    "--dry-run",
  ]);
  assert.notEqual(unsafe.status, 0);
  assert.match(unsafe.stderr, /release file name/);

  const missingCredentials = runScript(
    ["--zip", zipPath, "--version", "1.0.0"],
    { env: { TOS_ACCESS_KEY_ID: "", TOS_SECRET_ACCESS_KEY: "" } },
  );
  assert.notEqual(missingCredentials.status, 0);
  assert.match(missingCredentials.stderr, /TOS credentials missing/);
});

test("upload script ignores http_proxy/https_proxy when talking to TOS", (t) => {
  if (!hasPython3()) {
    t.skip("python3 is not available");
    return;
  }
  // The Bits macOS runner exports the internal relay proxy for cargo/npm; the
  // relay 403s CONNECT tunnels to the TOS S3 endpoint, so the upload must use
  // a no-proxy opener even when https_proxy is set in the environment.
  const probe = `
import importlib.util, os, sys
import http.server, threading
os.environ["http_proxy"] = "http://proxy.invalid:8118"
os.environ["https_proxy"] = "http://proxy.invalid:8118"
spec = importlib.util.spec_from_file_location("upload_client_release_to_tos", sys.argv[1])
mod = importlib.util.module_from_spec(spec)
spec.loader.exec_module(mod)
class Handler(http.server.BaseHTTPRequestHandler):
    def do_GET(self):
        self.send_response(200)
        self.end_headers()
        self.wfile.write(b"direct")
    def log_message(self, *args):
        pass
server = http.server.HTTPServer(("127.0.0.1", 0), Handler)
threading.Thread(target=server.serve_forever, daemon=True).start()
try:
    url = "http://127.0.0.1:%d/" % server.server_port
    with mod._direct_opener().open(url, timeout=5) as response:
        assert response.read() == b"direct"
finally:
    server.shutdown()
print("no-proxy-opener-ok")
`;
  const result = spawnSync("python3", ["-c", probe, SCRIPT], { encoding: "utf8" });
  assert.equal(result.status, 0, result.stderr);
  assert.match(result.stdout, /no-proxy-opener-ok/);
});
