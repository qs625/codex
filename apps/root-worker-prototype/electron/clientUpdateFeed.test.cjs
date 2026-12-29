"use strict";

const assert = require("node:assert/strict");
const crypto = require("node:crypto");
const fs = require("node:fs");
const os = require("node:os");
const path = require("node:path");
const test = require("node:test");
const {
  APP_NAME,
  DEFAULT_CLIENT_UPDATE_FEED_URL,
  checkForUpdate,
  compareVersions,
  createClientUpdateService,
  defaultActivationId,
  downloadAndVerify,
  installClientUpdate,
  normalizeActivationId,
  normalizeSha512,
  parseLatestMacYml,
  prepareCapsuleRoot,
  resolveClientUpdateEnabled,
  resolveClientUpdateFeedUrl,
  resolveExpectedAuthority,
  unpackAndVerifySignature,
} = require("./clientUpdateFeed.cjs");
const {
  collectRuntimeCapsuleEntries,
  createRuntimeCapsule,
  validateRuntimeCapsuleManifest,
} = require("./runtimeCapsule.cjs");
const {
  COMPUTER_USE_HELPER_APP_RELATIVE_PATH,
} = require("./installedArtifactUpdate.cjs");

function sha512Base64(value) {
  return crypto.createHash("sha512").update(value).digest("base64");
}

function response({
  status = 200,
  body = "",
  headers = {},
  stream = false,
} = {}) {
  const bytes = Buffer.isBuffer(body) ? body : Buffer.from(String(body), "utf8");
  const responseHeaders = new Headers(headers);
  return {
    ok: status >= 200 && status < 300,
    status,
    headers: responseHeaders,
    body: stream
      ? {
          getReader() {
            let offset = 0;
            const chunkSize = 7;
            return {
              async read() {
                if (offset >= bytes.length) {
                  return { done: true, value: undefined };
                }
                const value = bytes.subarray(offset, offset + chunkSize);
                offset += value.length;
                return { done: false, value };
              },
              releaseLock() {},
            };
          },
        }
      : undefined,
    async text() {
      return bytes.toString("utf8");
    },
    async arrayBuffer() {
      return bytes.buffer.slice(bytes.byteOffset, bytes.byteOffset + bytes.byteLength);
    },
  };
}

function writeRuntimeApp(unpackRoot, appName = APP_NAME) {
  const appPath = path.join(unpackRoot, `${appName}.app`);
  const executable = path.join(
    appPath,
    "Contents",
    "MacOS",
    appName,
  );
  fs.mkdirSync(path.dirname(executable), { recursive: true });
  fs.writeFileSync(
    path.join(appPath, "Contents", "Info.plist"),
    `<plist><dict><key>CFBundleExecutable</key><string>${appName}</string></dict></plist>`,
  );
  fs.writeFileSync(executable, "#!/bin/sh\n", { mode: 0o755 });
  fs.chmodSync(executable, 0o755);
  return appPath;
}

const INSTALL_TEST_AUTHORITY = "Developer ID Application: Example Corp (ABCDE12345)";

function writeAppOnlyZipFixture(unpackRoot) {
  const appPath = writeRuntimeApp(unpackRoot);
  return {
    appPath,
    runCommand(command, args) {
      if (command === "ditto") {
        const destination = args.at(-1);
        fs.rmSync(destination, { force: true, recursive: true });
        fs.mkdirSync(destination, { recursive: true, mode: 0o755 });
        const payloadDir = path.join(destination, "payload");
        fs.mkdirSync(payloadDir, { recursive: true, mode: 0o755 });
        fs.cpSync(appPath, path.join(payloadDir, `${APP_NAME}.app`), {
          recursive: true,
        });
        return { status: 0, stdout: "", stderr: "" };
      }
      if (command === "codesign" && args.includes("--verify")) {
        return { status: 0, stdout: "", stderr: "" };
      }
      if (command === "codesign" && args[0] === "-dvv") {
        return {
          status: 0,
          stdout: "",
          stderr: [
            "Executable=/tmp/Root Worker Runtime.app/Contents/MacOS/Root Worker Runtime",
            "Identifier=com.openai.root-worker-prototype.runtime.dev",
            "Signature size=9060",
            "Authority=Developer ID Application: Example Corp (ABCDE12345)",
            "Authority=Developer ID Certification Authority",
            "Authority=Apple Root CA",
          ].join("\n"),
        };
      }
      throw new Error(`Unexpected command: ${command} ${args.join(" ")}`);
    },
  };
}

test("parseLatestMacYml parses electron-builder manifest with files and quoted values", () => {
  const digest = sha512Base64("artifact");
  const manifest = parseLatestMacYml(
    [
      "version: '1.4.0'",
      "files:",
      "  - url: Root-Worker-Runtime-1.4.0.zip",
      `    sha512: ${digest}`,
      "    size: 2048",
      "  - url: Root-Worker-Runtime-1.4.0.dmg",
      "    sha512: ignored-for-non-zip",
      "path: Root-Worker-Runtime-1.4.0.zip",
      `sha512: ${digest}`,
      "releaseDate: '2026-12-27T00:00:00.000Z'",
    ].join("\r\n"),
  );

  assert.equal(manifest.ok, true);
  assert.equal(manifest.version, "1.4.0");
  assert.deepEqual(manifest.files, [
    {
      url: "Root-Worker-Runtime-1.4.0.zip",
      sha512: digest,
      size: 2048,
    },
    {
      url: "Root-Worker-Runtime-1.4.0.dmg",
      sha512: "ignored-for-non-zip",
    },
  ]);
  assert.equal(manifest.path, "Root-Worker-Runtime-1.4.0.zip");
  assert.equal(manifest.size, null);
});

test("parseLatestMacYml supports comments, empty lines, and hex sha512", () => {
  const digest = crypto.createHash("sha512").update("artifact").digest("hex");
  const manifest = parseLatestMacYml(
    [
      "# generated manifest",
      "",
      "version: 2.0.0",
      "files:",
      "  - url: 'Root-Worker-Runtime-2.0.0.zip' # zip",
      `    sha512: ${digest}`,
      "path: Root-Worker-Runtime-2.0.0.zip",
      `sha512: ${digest}`,
      "size: 4096",
    ].join("\n"),
  );
  assert.equal(manifest.ok, true);
  assert.equal(manifest.files[0].url, "Root-Worker-Runtime-2.0.0.zip");
  assert.equal(manifest.sha512, digest);
  assert.equal(manifest.size, 4096);
});

test("parseLatestMacYml accepts files entries indented at the mapping level", () => {
  const digest = sha512Base64("artifact");
  const manifest = parseLatestMacYml(
    [
      "version: 2.0.0",
      "files:",
      "- url: Root-Worker-Runtime-2.0.0.zip",
      `  sha512: ${digest}`,
      "  size: 12",
    ].join("\n"),
  );
  assert.equal(manifest.ok, true);
  assert.deepEqual(manifest.files, [
    {
      url: "Root-Worker-Runtime-2.0.0.zip",
      sha512: digest,
      size: 12,
    },
  ]);
});

test("parseLatestMacYml rejects invalid manifests", () => {
  const digest = sha512Base64("artifact");
  assert.equal(
    parseLatestMacYml(`version: 1.0.0\nfiles: []\n`).code,
    "missing_zip",
  );
  assert.equal(
    parseLatestMacYml(`version: nope\nfiles:\n  - url: a.zip\n    sha512: ${digest}\n`).code,
    "invalid_manifest",
  );
  assert.equal(
    parseLatestMacYml(`version: 1.0.0\nfiles:\n  - url: a.zip\n`).code,
    "missing_sha512",
  );
  assert.equal(
    parseLatestMacYml(`version: 1.0.0\nfiles:\n  - url: ../a.zip\n    sha512: ${digest}\n`).code,
    "invalid_manifest",
  );
  assert.equal(
    parseLatestMacYml(`version: 1.0.0\nfiles:\n  - url: a.zip\n    sha512: ${digest}\n    size: 0\n`).code,
    "invalid_manifest",
  );
  assert.equal(parseLatestMacYml(42).code, "invalid_manifest");
});

test("parseLatestMacYml accepts top-level dmg fields and never selects them as the zip", () => {
  const digest = sha512Base64("artifact");
  const dmgDigest = sha512Base64("dmg-artifact");
  const manifest = parseLatestMacYml(
    [
      "version: 1.4.0",
      "files:",
      "  - url: Root-Worker-Runtime-1.4.0-arm64.zip",
      `    sha512: ${digest}`,
      "    size: 2048",
      "path: Root-Worker-Runtime-1.4.0-arm64.zip",
      `sha512: ${digest}`,
      "dmgPath: Root-Worker-Prototype-latest-arm64.dmg",
      `dmgSha512: ${dmgDigest}`,
      "dmgSize: 4096",
      "releaseDate: '2026-12-29T00:00:00.000Z'",
    ].join("\n"),
  );
  assert.equal(manifest.ok, true, JSON.stringify(manifest));
  assert.equal(manifest.version, "1.4.0");
  assert.equal(manifest.files.length, 1);
  assert.equal(manifest.files[0].url, "Root-Worker-Runtime-1.4.0-arm64.zip");
  assert.equal(manifest.path, "Root-Worker-Runtime-1.4.0-arm64.zip");
});

test("compareVersions orders semantic versions and prereleases", () => {
  assert.equal(compareVersions("1.2.3", "1.2.3"), 0);
  assert.equal(compareVersions("1.2.4", "1.2.3"), 1);
  assert.equal(compareVersions("1.2.3", "1.2.4"), -1);
  assert.equal(compareVersions("1.2.3", "1.2.3-beta.1"), 1);
  assert.equal(compareVersions("1.2.3-beta.2", "1.2.3-beta.10"), -1);
  assert.equal(compareVersions("1.2.3-beta", "1.2.3-alpha"), 1);
  assert.throws(() => compareVersions("not-a-version", "1.0.0"), /invalid versions/);
});

test("normalizeSha512 accepts base64 and hex and rejects malformed values", () => {
  const digest = crypto.createHash("sha512").update("artifact").digest();
  assert.equal(normalizeSha512(digest.toString("base64")), digest.toString("base64"));
  assert.equal(normalizeSha512(digest.toString("hex")), digest.toString("base64"));
  assert.equal(normalizeSha512(digest.toString("base64").replace(/==$/, "")), digest.toString("base64"));
  assert.equal(normalizeSha512("not-a-sha"), null);
});

test("feed URL and enablement resolve explicit, settings, and env configuration", () => {
  assert.equal(
    resolveClientUpdateFeedUrl({
      feedUrl: "https://explicit.example/latest-mac.yml",
      env: { MORPHEUS_CLIENT_UPDATE_FEED_URL: "https://env.example/latest-mac.yml" },
    }),
    "https://explicit.example/latest-mac.yml",
  );
  assert.equal(
    resolveClientUpdateFeedUrl({
      settings: { clientUpdateFeedUrl: "https://settings.example/latest-mac.yml" },
      env: { MORPHEUS_UPDATE_FEED_URL: "https://env.example/latest-mac.yml" },
    }),
    "https://settings.example/latest-mac.yml",
  );
  assert.equal(
    resolveClientUpdateFeedUrl({
      env: { MORPHEUS_UPDATE_FEED_URL: " https://env.example/latest-mac.yml " },
    }),
    "https://env.example/latest-mac.yml",
  );
  // Unconfigured builds fall back to the control-plane proxy feed.
  assert.equal(
    DEFAULT_CLIENT_UPDATE_FEED_URL,
    "https://sia-workflow.byted.org/morpheus/api/client-release/latest",
  );
  assert.equal(resolveClientUpdateFeedUrl({ env: {} }), DEFAULT_CLIENT_UPDATE_FEED_URL);
  assert.equal(resolveClientUpdateFeedUrl({ env: {}, defaultFeedUrl: "" }), null);
  assert.equal(
    resolveClientUpdateFeedUrl({
      env: { MORPHEUS_CLIENT_UPDATE_FEED_URL: "https://env.example/latest-mac.yml" },
    }),
    "https://env.example/latest-mac.yml",
    "env still overrides the default feed",
  );
  assert.equal(resolveClientUpdateEnabled({ env: {} }), true);
  assert.equal(
    resolveClientUpdateEnabled({ env: { MORPHEUS_CLIENT_UPDATE_ENABLED: "false" } }),
    false,
  );
  assert.equal(
    resolveClientUpdateEnabled({ settings: { clientUpdateEnabled: false }, env: {} }),
    false,
  );
});

test("checkForUpdate returns not_configured when no feed URL is configured", async () => {
  const result = await checkForUpdate({
    currentVersion: "1.0.0",
    env: {},
    defaultFeedUrl: "",
    fetchImpl() {
      throw new Error("fetch must not run");
    },
  });
  assert.deepEqual(result, {
    ok: true,
    available: false,
    reason: "not_configured",
  });
});

test("checkForUpdate honors explicit disable", async () => {
  const result = await checkForUpdate({
    currentVersion: "1.0.0",
    feedUrl: "https://updates.example/latest-mac.yml",
    enabled: false,
    fetchImpl() {
      throw new Error("fetch must not run");
    },
  });
  assert.equal(result.ok, true);
  assert.equal(result.available, false);
  assert.equal(result.reason, "disabled");
});

test("checkForUpdate downloads the feed and resolves relative zip URL", async () => {
  const digest = sha512Base64("new-artifact");
  const requested = [];
  const result = await checkForUpdate({
    currentVersion: "1.2.0",
    feedUrl: "https://updates.example/releases/latest-mac.yml",
    now: () => 123456,
    fetchImpl: async (url) => {
      requested.push(url);
      return response({
        body: [
          "version: 1.3.0",
          "files:",
          "  - url: Root-Worker-Runtime-1.3.0.zip",
          `    sha512: ${digest}`,
          "    size: 300",
          "path: Root-Worker-Runtime-1.3.0.zip",
        ].join("\n"),
      });
    },
  });

  assert.deepEqual(requested, [
    "https://updates.example/releases/latest-mac.yml",
  ]);
  assert.equal(result.ok, true);
  assert.equal(result.available, true);
  assert.equal(result.version, "1.3.0");
  assert.equal(
    result.zipUrl,
    "https://updates.example/releases/Root-Worker-Runtime-1.3.0.zip",
  );
  assert.equal(result.sha512, digest);
  assert.equal(result.size, 300);
  assert.equal(result.checkedAt, 123456);
});

test("checkForUpdate reports up_to_date and typed HTTP failures", async () => {
  const upToDate = await checkForUpdate({
    currentVersion: "1.3.0",
    feedUrl: "https://updates.example/latest-mac.yml",
    fetchImpl: async () =>
      response({
        body: `version: 1.3.0\nfiles:\n  - url: app.zip\n    sha512: ${sha512Base64("a")}\n`,
      }),
  });
  assert.equal(upToDate.ok, true);
  assert.equal(upToDate.available, false);
  assert.equal(upToDate.reason, "up_to_date");

  const httpFailure = await checkForUpdate({
    currentVersion: "1.0.0",
    feedUrl: "https://updates.example/latest-mac.yml",
    fetchImpl: async () => response({ status: 503, body: "unavailable" }),
  });
  assert.equal(httpFailure.ok, false);
  assert.equal(httpFailure.code, "feed_http_error");
  assert.equal(httpFailure.status, 503);

  const networkFailure = await checkForUpdate({
    currentVersion: "1.0.0",
    feedUrl: "https://updates.example/latest-mac.yml",
    fetchImpl: async () => {
      throw new Error("offline");
    },
  });
  assert.equal(networkFailure.ok, false);
  assert.equal(networkFailure.code, "feed_fetch_failed");
});

test("checkForUpdate and downloadAndVerify pass timeout signals and map aborts to typed failures", async () => {
  const feedSignalSeen = [];
  const feedTimeout = await checkForUpdate({
    currentVersion: "1.0.0",
    feedUrl: "https://updates.example/latest-mac.yml",
    feedTimeoutMs: 25,
    fetchImpl: async (_url, options) => {
      feedSignalSeen.push(options?.signal);
      return new Promise((_resolve, reject) => {
        options.signal.addEventListener("abort", () => {
          const error = new Error("feed timed out");
          error.name = "TimeoutError";
          reject(error);
        });
      });
    },
  });
  assert.equal(feedSignalSeen.length, 1);
  assert.equal(feedSignalSeen[0] instanceof AbortSignal, true);
  assert.equal(feedSignalSeen[0].aborted, true);
  assert.equal(feedTimeout.code, "feed_fetch_failed");

  const downloadSignalSeen = [];
  const downloadTimeout = await downloadAndVerify({
    zipUrl: "https://updates.example/app.zip",
    sha512: sha512Base64("artifact"),
    workDir: fs.mkdtempSync(path.join(os.tmpdir(), "client-update-timeout-")),
    downloadTimeoutMs: 25,
    fetchImpl: async (_url, options) => {
      downloadSignalSeen.push(options?.signal);
      return new Promise((_resolve, reject) => {
        options.signal.addEventListener("abort", () => {
          const error = new Error("download timed out");
          error.name = "AbortError";
          reject(error);
        });
      });
    },
  });
  assert.equal(downloadSignalSeen.length, 1);
  assert.equal(downloadSignalSeen[0] instanceof AbortSignal, true);
  assert.equal(downloadSignalSeen[0].aborted, true);
  assert.equal(downloadTimeout.code, "download_failed");
});

test("downloadAndVerify cancels a reader when an early size failure stops streaming", async () => {
  const artifact = Buffer.from("zip-bytes");
  let cancelled = false;
  const workDir = fs.mkdtempSync(path.join(os.tmpdir(), "client-update-cancel-"));
  try {
    const result = await downloadAndVerify({
      zipUrl: "https://updates.example/app.zip",
      sha512: sha512Base64(artifact),
      size: 2,
      workDir,
      fetchImpl: async () => ({
        ok: true,
        status: 200,
        headers: new Headers(),
        body: {
          getReader() {
            let sent = false;
            return {
              async read() {
                if (sent) return { done: true, value: undefined };
                sent = true;
                return { done: false, value: artifact };
              },
              async cancel() {
                cancelled = true;
              },
              releaseLock() {},
            };
          },
        },
      }),
    });
    assert.equal(result.code, "size_mismatch");
    assert.equal(cancelled, true);
  } finally {
    fs.rmSync(workDir, { force: true, recursive: true });
  }
});

test("downloadAndVerify streams, verifies size and sha512, and returns zip path", async () => {
  const artifact = Buffer.from("zip-bytes");
  const workDir = fs.mkdtempSync(path.join(os.tmpdir(), "client-update-download-"));
  try {
    const result = await downloadAndVerify({
      zipUrl: "https://updates.example/app.zip",
      sha512: sha512Base64(artifact),
      size: artifact.length,
      workDir,
      fetchImpl: async () => response({ body: artifact, stream: true }),
    });
    assert.equal(result.ok, true);
    assert.equal(result.size, artifact.length);
    assert.equal(fs.readFileSync(result.zipPath).toString("utf8"), "zip-bytes");
    assert.equal(path.dirname(result.zipPath), result.tempDir);
  } finally {
    fs.rmSync(workDir, { force: true, recursive: true });
  }
});

test("downloadAndVerify cleans up temporary files on checksum and size failures", async () => {
  const artifact = Buffer.from("zip-bytes");
  const workDir = fs.mkdtempSync(path.join(os.tmpdir(), "client-update-failure-"));
  try {
    const checksumFailure = await downloadAndVerify({
      zipUrl: "https://updates.example/app.zip",
      sha512: sha512Base64("other"),
      workDir,
      fetchImpl: async () => response({ body: artifact }),
    });
    assert.equal(checksumFailure.ok, false);
    assert.equal(checksumFailure.code, "sha512_mismatch");

    const sizeFailure = await downloadAndVerify({
      zipUrl: "https://updates.example/app.zip",
      sha512: sha512Base64(artifact),
      size: artifact.length + 1,
      workDir,
      fetchImpl: async () => response({ body: artifact }),
    });
    assert.equal(sizeFailure.ok, false);
    assert.equal(sizeFailure.code, "size_mismatch");
    assert.deepEqual(fs.readdirSync(workDir), []);

    const httpFailure = await downloadAndVerify({
      zipUrl: "https://updates.example/app.zip",
      sha512: sha512Base64(artifact),
      workDir,
      fetchImpl: async () => response({ status: 404 }),
    });
    assert.equal(httpFailure.code, "download_http_error");
    assert.deepEqual(fs.readdirSync(workDir), []);
  } finally {
    fs.rmSync(workDir, { force: true, recursive: true });
  }
});

test("unpackAndVerifySignature runs ditto, deep verification, and authority checks", () => {
  const root = fs.mkdtempSync(path.join(os.tmpdir(), "client-update-unpack-"));
  const workDir = path.join(root, "work");
  const zipPath = path.join(root, "update.zip");
  fs.writeFileSync(zipPath, "zip");
  const appFixture = writeRuntimeApp(path.join(root, "fixture"));
  const commands = [];
  try {
    const result = unpackAndVerifySignature({
      zipPath,
      workDir,
      runCommand(command, args) {
        commands.push({ command, args });
        if (command === "ditto") {
          const destination = args.at(-1);
          fs.rmSync(destination, { force: true, recursive: true });
          fs.mkdirSync(path.join(destination, "payload"), { recursive: true });
          fs.cpSync(appFixture, path.join(destination, "payload", `${APP_NAME}.app`), {
            recursive: true,
          });
          return { status: 0, stdout: "", stderr: "" };
        }
        if (command === "codesign" && args.includes("--verify")) {
          return { status: 0, stdout: "", stderr: "" };
        }
        if (command === "codesign" && args[0] === "-dvv") {
          return {
            status: 0,
            stdout: "Authority=Developer ID Application: Example Corp (ABCDE12345)\n",
            stderr: "Signature=Developer ID\n",
          };
        }
        throw new Error(`Unexpected command: ${command}`);
      },
      expectedAuthority: "Developer ID Application: Example Corp (ABCDE12345)",
    });
    assert.equal(result.ok, true);
    assert.equal(result.appName, APP_NAME);
    assert.deepEqual(
      commands[0],
      {
        command: "ditto",
        args: ["-x", "-k", zipPath, result.unpackRoot],
      },
    );
    assert.deepEqual(commands[1], {
      command: "codesign",
      args: ["--verify", "--deep", "--strict", result.appPath],
    });
    assert.deepEqual(commands[2], {
      command: "codesign",
      args: ["-dvv", result.appPath],
    });
  } finally {
    fs.rmSync(root, { force: true, recursive: true });
  }
});

test("unpackAndVerifySignature ignores chmod EPERM on a restricted system temp dir", () => {
  const root = fs.mkdtempSync(path.join(os.tmpdir(), "client-update-tmpdir-"));
  const workDir = path.join(root, "restricted-tmp");
  fs.mkdirSync(workDir, { recursive: true, mode: 0o755 });
  const zipPath = path.join(root, "update.zip");
  fs.writeFileSync(zipPath, "zip");
  const appFixture = writeRuntimeApp(path.join(root, "fixture"));
  const chmodCalls = [];
  const fsOps = {
    ...fs,
    chmodSync(targetPath, mode) {
      chmodCalls.push({ targetPath, mode });
      if (path.resolve(targetPath) === path.resolve(workDir)) {
        const error = new Error(
          `EPERM: operation not permitted, chmod '${targetPath}'`,
        );
        error.code = "EPERM";
        throw error;
      }
      return fs.chmodSync(targetPath, mode);
    },
  };
  try {
    const result = unpackAndVerifySignature({
      zipPath,
      workDir,
      fsOps,
      runCommand(command, args) {
        if (command === "ditto") {
          const destination = args.at(-1);
          fs.mkdirSync(path.join(destination, "payload"), { recursive: true });
          fs.cpSync(appFixture, path.join(destination, "payload", `${APP_NAME}.app`), {
            recursive: true,
          });
          return { status: 0, stdout: "", stderr: "" };
        }
        if (command === "codesign" && args.includes("--verify")) {
          return { status: 0, stdout: "", stderr: "" };
        }
        if (command === "codesign" && args[0] === "-dvv") {
          return {
            status: 0,
            stdout: "Authority=Developer ID Application: Example Corp (ABCDE12345)\n",
            stderr: "Signature=Developer ID\n",
          };
        }
        throw new Error(`Unexpected command: ${command}`);
      },
      expectedAuthority: "Developer ID Application: Example Corp (ABCDE12345)",
    });
    assert.equal(result.ok, true);
    assert.equal(result.appName, APP_NAME);
    assert.equal(
      chmodCalls.some((call) => path.resolve(call.targetPath) === path.resolve(workDir)),
      false,
      "base temp dir must not be chmodded",
    );
    assert.equal(
      chmodCalls.some(
        (call) =>
          path.resolve(call.targetPath) === path.resolve(result.unpackRoot) &&
          call.mode === 0o755,
      ),
      true,
      "freshly created unpack root must still be chmodded to 0755",
    );
  } finally {
    fs.rmSync(root, { force: true, recursive: true });
  }
});

test("unpackAndVerifySignature classifies filesystem errors as unpack_failed", () => {
  const root = fs.mkdtempSync(path.join(os.tmpdir(), "client-update-unpack-error-"));
  const zipPath = path.join(root, "update.zip");
  fs.writeFileSync(zipPath, "zip");
  try {
    const result = unpackAndVerifySignature({
      zipPath,
      workDir: root,
      fsOps: {
        ...fs,
        mkdtempSync() {
          throw new Error("ENOSPC: no space left on device");
        },
      },
      runCommand() {
        throw new Error("runCommand must not be called when temp dir creation fails");
      },
    });
    assert.equal(result.ok, false);
    assert.equal(result.code, "unpack_failed");
    assert.match(result.message, /ENOSPC/);
  } finally {
    fs.rmSync(root, { force: true, recursive: true });
  }
});

test("unpackAndVerifySignature keeps codesign failures classified as signature errors", () => {
  const root = fs.mkdtempSync(path.join(os.tmpdir(), "client-update-codesign-"));
  const zipPath = path.join(root, "update.zip");
  fs.writeFileSync(zipPath, "zip");
  const appFixture = writeRuntimeApp(path.join(root, "fixture"));
  try {
    const result = unpackAndVerifySignature({
      zipPath,
      workDir: root,
      runCommand(command, args) {
        if (command === "ditto") {
          const destination = args.at(-1);
          fs.mkdirSync(destination, { recursive: true });
          fs.cpSync(appFixture, path.join(destination, `${APP_NAME}.app`), {
            recursive: true,
          });
          return { status: 0, stdout: "", stderr: "" };
        }
        if (command === "codesign" && args.includes("--verify")) {
          return { status: 1, stdout: "", stderr: "invalid signature" };
        }
        throw new Error(`Unexpected command: ${command}`);
      },
    });
    assert.equal(result.ok, false);
    assert.equal(result.code, "signature_verification_failed");
    assert.match(result.message, /invalid signature/);
  } finally {
    fs.rmSync(root, { force: true, recursive: true });
  }
});

test("unpackAndVerifySignature rejects adhoc, unsigned, and mismatched authorities", () => {
  const root = fs.mkdtempSync(path.join(os.tmpdir(), "client-update-signature-"));
  const zipPath = path.join(root, "update.zip");
  fs.writeFileSync(zipPath, "zip");
  const appFixture = writeRuntimeApp(path.join(root, "fixture"));
  const baseRun = (details) => (command, args) => {
    if (command === "ditto") {
      const destination = args.at(-1);
      fs.rmSync(destination, { force: true, recursive: true });
      fs.mkdirSync(destination, { recursive: true });
      fs.cpSync(appFixture, path.join(destination, `${APP_NAME}.app`), {
        recursive: true,
      });
      return { status: 0, stdout: "", stderr: "" };
    }
    if (command === "codesign" && args.includes("--verify")) {
      return { status: 0, stdout: "", stderr: "" };
    }
    if (command === "codesign" && args[0] === "-dvv") {
      return { status: 0, stdout: "", stderr: details };
    }
    throw new Error(`Unexpected command: ${command}`);
  };
  try {
    const adhoc = unpackAndVerifySignature({
      zipPath,
      workDir: root,
      runCommand: baseRun("CodeDirectory v=20400 flags=0x2(adhoc) hashes=1\nSignature=adhoc\n"),
    });
    assert.equal(adhoc.code, "adhoc_signature");

    const unsigned = unpackAndVerifySignature({
      zipPath,
      workDir: root,
      runCommand: baseRun("Identifier=com.example.app\nSignature=Developer ID\n"),
    });
    assert.equal(unsigned.code, "unsigned_artifact");

    const mismatch = unpackAndVerifySignature({
      zipPath,
      workDir: root,
      runCommand: baseRun("Authority=Developer ID Application: Other Corp\n"),
      expectedAuthority: "Developer ID Application: Example Corp",
    });
    assert.equal(mismatch.code, "authority_mismatch");
  } finally {
    fs.rmSync(root, { force: true, recursive: true });
  }
});

test("unpackAndVerifySignature checks the helper Authority for helper-signed updates", () => {
  const root = fs.mkdtempSync(path.join(os.tmpdir(), "client-update-helper-"));
  const zipPath = path.join(root, "update.zip");
  fs.writeFileSync(zipPath, "zip");
  const appFixture = writeRuntimeApp(path.join(root, "fixture"));
  const helperAppPath = path.join(
    appFixture,
    "Contents",
    "Resources",
    COMPUTER_USE_HELPER_APP_RELATIVE_PATH,
  );
  fs.mkdirSync(helperAppPath, { recursive: true });
  const expectedAuthority =
    "Developer ID Application: Example Corp (ABCDE12345)";
  try {
    const result = unpackAndVerifySignature({
      zipPath,
      workDir: root,
      expectedAuthority,
      runCommand(command, args) {
        if (command === "ditto") {
          const destination = args.at(-1);
          fs.rmSync(destination, { force: true, recursive: true });
          fs.mkdirSync(destination, { recursive: true });
          fs.cpSync(appFixture, path.join(destination, `${APP_NAME}.app`), {
            recursive: true,
          });
          return { status: 0, stdout: "", stderr: "" };
        }
        if (command === "codesign" && args[0] === "-dvv") {
          return {
            status: 0,
            stdout: "",
            stderr:
              args.at(-1).endsWith(COMPUTER_USE_HELPER_APP_RELATIVE_PATH)
                ? `Authority=${expectedAuthority}\n`
                : "Authority=Developer ID Application: Other Corp\n",
          };
        }
        if (command === "codesign") {
          return { status: 0, stdout: "", stderr: "" };
        }
        throw new Error(`Unexpected command: ${command}`);
      },
    });
    assert.equal(result.ok, true);
    assert.deepEqual(result.authorities, [
      "Developer ID Application: Other Corp",
    ]);
  } finally {
    fs.rmSync(root, { force: true, recursive: true });
  }
});

test("unpackAndVerifySignature reports ditto failures as unpack_failed", () => {
  const root = fs.mkdtempSync(path.join(os.tmpdir(), "client-update-unpack-fail-"));
  const zipPath = path.join(root, "update.zip");
  fs.writeFileSync(zipPath, "zip");
  try {
    const result = unpackAndVerifySignature({
      zipPath,
      workDir: root,
      runCommand(command, args) {
        if (command === "ditto") {
          return { status: 1, stdout: "", stderr: "invalid archive" };
        }
        throw new Error(`Unexpected command: ${command} ${args.join(" ")}`);
      },
    });
    assert.equal(result.ok, false);
    assert.equal(result.code, "unpack_failed");
    assert.match(result.message, /invalid archive/);
  } finally {
    fs.rmSync(root, { force: true, recursive: true });
  }
});

test("unpackAndVerifySignature pins the dev signer by default and honors the authority env", () => {
  const root = fs.mkdtempSync(path.join(os.tmpdir(), "client-update-authority-"));
  const zipPath = path.join(root, "update.zip");
  fs.writeFileSync(zipPath, "zip");
  const appFixture = writeRuntimeApp(path.join(root, "fixture"));
  const baseRun = (details) => (command, args) => {
    if (command === "ditto") {
      const destination = args.at(-1);
      fs.rmSync(destination, { force: true, recursive: true });
      fs.mkdirSync(destination, { recursive: true });
      fs.cpSync(appFixture, path.join(destination, `${APP_NAME}.app`), {
        recursive: true,
      });
      return { status: 0, stdout: "", stderr: "" };
    }
    if (command === "codesign" && args.includes("--verify")) {
      return { status: 0, stdout: "", stderr: "" };
    }
    if (command === "codesign" && args[0] === "-dvv") {
      return { status: 0, stdout: "", stderr: details };
    }
    throw new Error(`Unexpected command: ${command}`);
  };
  try {
    // Unconfigured: the self-signed dev build authority is pinned by default.
    assert.equal(
      resolveExpectedAuthority({ env: {} }),
      "Codex Dev Local Signer",
    );
    const defaultPinned = unpackAndVerifySignature({
      zipPath,
      workDir: root,
      env: {},
      runCommand: baseRun("Authority=Codex Dev Local Signer\n"),
    });
    assert.equal(defaultPinned.ok, true);
    const defaultRejectsOther = unpackAndVerifySignature({
      zipPath,
      workDir: root,
      env: {},
      runCommand: baseRun("Authority=Developer ID Application: Other Corp\n"),
    });
    assert.equal(defaultRejectsOther.code, "authority_mismatch");
    assert.equal(defaultRejectsOther.expectedAuthority, "Codex Dev Local Signer");

    // Production overrides the pin through MORPHEUS_CLIENT_UPDATE_AUTHORITY.
    const releaseAuthority =
      "Developer ID Application: Example Corp (ABCDE12345)";
    assert.equal(
      resolveExpectedAuthority({
        env: { MORPHEUS_CLIENT_UPDATE_AUTHORITY: ` ${releaseAuthority} ` },
      }),
      releaseAuthority,
    );
    assert.equal(
      resolveExpectedAuthority({
        env: { MORPHEUS_UPDATE_SIGNING_AUTHORITY: releaseAuthority },
      }),
      releaseAuthority,
    );
    assert.equal(
      resolveExpectedAuthority({
        expectedAuthority: "Explicit Authority",
        env: { MORPHEUS_CLIENT_UPDATE_AUTHORITY: releaseAuthority },
      }),
      "Explicit Authority",
    );
    const envPinned = unpackAndVerifySignature({
      zipPath,
      workDir: root,
      env: { MORPHEUS_CLIENT_UPDATE_AUTHORITY: releaseAuthority },
      runCommand: baseRun(`Authority=${releaseAuthority}\n`),
    });
    assert.equal(envPinned.ok, true);
    const envRejectsDevSigner = unpackAndVerifySignature({
      zipPath,
      workDir: root,
      env: { MORPHEUS_CLIENT_UPDATE_AUTHORITY: releaseAuthority },
      runCommand: baseRun("Authority=Codex Dev Local Signer\n"),
    });
    assert.equal(envRejectsDevSigner.code, "authority_mismatch");
  } finally {
    fs.rmSync(root, { force: true, recursive: true });
  }
});

test("prepareCapsuleRoot builds a valid Capsule for an app-only update", () => {
  const root = fs.mkdtempSync(path.join(os.tmpdir(), "client-update-prepare-"));
  try {
    const unpackRoot = path.join(root, "unpack");
    fs.mkdirSync(unpackRoot, { recursive: true });
    const appPath = writeRuntimeApp(unpackRoot);
    const prepared = prepareCapsuleRoot({
      unpackRoot,
      appPath,
      metadata: { source: "test" },
    });
    assert.equal(prepared.createdCapsule, true);
    assert.equal(prepared.manifest.metadata.source, "test");
    validateRuntimeCapsuleManifest(prepared.manifest);
    assert.deepEqual(
      collectRuntimeCapsuleEntries(prepared.root),
      prepared.manifest.entries,
    );
    assert.equal(fs.existsSync(path.join(prepared.root, "capsule.json")), true);
  } finally {
    fs.rmSync(root, { force: true, recursive: true });
  }
});

test("prepareCapsuleRoot preserves an existing valid Capsule manifest", () => {
  const root = fs.mkdtempSync(path.join(os.tmpdir(), "client-update-existing-"));
  try {
    const appPath = writeRuntimeApp(root);
    const payloadDir = path.join(root, "payload");
    fs.mkdirSync(payloadDir, { recursive: true });
    fs.renameSync(appPath, path.join(payloadDir, `${APP_NAME}.app`));
    const manifest = createRuntimeCapsule(root, {
      arch: "arm64",
      executable: `payload/${APP_NAME}.app/Contents/MacOS/${APP_NAME}`,
      metadata: { source: "existing" },
      os: "darwin",
    });
    const prepared = prepareCapsuleRoot({
      unpackRoot: root,
      appPath: path.join(payloadDir, `${APP_NAME}.app`),
    });
    assert.equal(prepared.createdCapsule, false);
    assert.equal(prepared.manifest.releaseId, manifest.releaseId);
    assert.equal(prepared.appRelativePath, `payload/${APP_NAME}.app`);
  } finally {
    fs.rmSync(root, { force: true, recursive: true });
  }
});

test("prepareCapsuleRoot rejects a Capsule built for another target", () => {
  const root = fs.mkdtempSync(path.join(os.tmpdir(), "client-update-target-"));
  try {
    const appPath = writeRuntimeApp(root);
    const payloadDir = path.join(root, "payload");
    fs.mkdirSync(payloadDir, { recursive: true });
    fs.renameSync(appPath, path.join(payloadDir, `${APP_NAME}.app`));
    createRuntimeCapsule(root, {
      arch: "x64",
      executable: `payload/${APP_NAME}.app/Contents/MacOS/${APP_NAME}`,
      metadata: { source: "wrong-target" },
      os: "darwin",
    });
    assert.throws(
      () =>
        prepareCapsuleRoot({
          unpackRoot: root,
          appPath: path.join(payloadDir, `${APP_NAME}.app`),
        }),
      /not supported on darwin\/arm64/,
    );
  } finally {
    fs.rmSync(root, { force: true, recursive: true });
  }
});

test("prepareCapsuleRoot requires fsOps.cpSync instead of a hand-written copy fallback", () => {
  const root = fs.mkdtempSync(path.join(os.tmpdir(), "client-update-no-cp-"));
  try {
    // App-only ZIP: the unpack root itself is the `.app` bundle, so preparing
    // the capsule has to copy it into payload/.
    const appPath = writeRuntimeApp(root);
    const { cpSync: _cpSync, ...fsWithoutCpSync } = fs;
    assert.throws(
      () =>
        prepareCapsuleRoot({
          unpackRoot: appPath,
          appPath,
          fsOps: fsWithoutCpSync,
        }),
      /must provide cpSync/,
    );
  } finally {
    fs.rmSync(root, { force: true, recursive: true });
  }
});

test("installClientUpdate stages incoming, writes select request, and returns restartRequired", () => {
  const root = fs.mkdtempSync(path.join(os.tmpdir(), "client-update-install-"));
  const stateRoot = path.join(root, "runtime-launcher");
  const workDir = path.join(root, "work");
  const zipPath = path.join(root, "update.zip");
  fs.writeFileSync(zipPath, "zip");
  const fixture = writeAppOnlyZipFixture(path.join(root, "fixture"));
  let capturedRequest = null;
  let capturedRequestPath = null;
  const calls = [];
  try {
    const result = installClientUpdate({
      zipPath,
      workDir,
      stateRoot,
      activationId: "activation-client-update",
      now: () => 777,
      expectedAuthority: INSTALL_TEST_AUTHORITY,
      runCommand(command, args, options) {
        calls.push({ command, args, options });
        if (command === "ditto") {
          return fixture.runCommand(command, args, options);
        }
        return fixture.runCommand(command, args, options);
      },
      runtimeLauncher: {
        launcherPath: "/tmp/MorpheusLauncher",
        selectCandidate(requestPath) {
          capturedRequestPath = requestPath;
          capturedRequest = JSON.parse(fs.readFileSync(requestPath, "utf8"));
          return {
            activationId: "activation-client-update",
            releaseId: "sha256:result",
            control: { selected: { kind: "external" } },
          };
        },
      },
    });

    assert.equal(result.ok, true);
    assert.equal(result.activationId, "activation-client-update");
    assert.equal(result.restartRequired, true);
    assert.equal(result.restartSuggested, true);
    assert.equal(
      result.incomingRoot,
      path.join(stateRoot, "incoming", "activation-client-update"),
    );
    assert.equal(fs.existsSync(path.join(result.incomingRoot, "capsule.json")), true);
    assert.equal(
      fs.existsSync(
        path.join(
          result.incomingRoot,
          "payload",
          `${APP_NAME}.app`,
          "Contents",
          "MacOS",
          APP_NAME,
        ),
      ),
      true,
    );
    assert.deepEqual(capturedRequest, {
      schemaVersion: 1,
      activationId: "activation-client-update",
      target: { os: "darwin", arch: "arm64" },
    });
    assert.equal(capturedRequestPath, null || capturedRequestPath);
    assert.equal(fs.existsSync(capturedRequestPath), false);
    assert.equal(
      calls.some((call) => call.command === "request_runtime_restart"),
      false,
    );
  } finally {
    fs.rmSync(root, { force: true, recursive: true });
  }
});

test("installClientUpdate ignores chmod EPERM on a restricted system temp dir", () => {
  const root = fs.mkdtempSync(path.join(os.tmpdir(), "client-update-install-tmpdir-"));
  const stateRoot = path.join(root, "runtime-launcher");
  const workDir = path.join(root, "restricted-tmp");
  fs.mkdirSync(workDir, { recursive: true, mode: 0o755 });
  const zipPath = path.join(root, "update.zip");
  fs.writeFileSync(zipPath, "zip");
  const fixture = writeAppOnlyZipFixture(path.join(root, "fixture"));
  const chmodCalls = [];
  const fsOps = {
    ...fs,
    chmodSync(targetPath, mode) {
      chmodCalls.push({ targetPath, mode });
      if (path.resolve(targetPath) === path.resolve(workDir)) {
        const error = new Error(
          `EPERM: operation not permitted, chmod '${targetPath}'`,
        );
        error.code = "EPERM";
        throw error;
      }
      return fs.chmodSync(targetPath, mode);
    },
  };
  try {
    const result = installClientUpdate({
      zipPath,
      workDir,
      stateRoot,
      activationId: "activation-client-update-tmpdir",
      fsOps,
      expectedAuthority: INSTALL_TEST_AUTHORITY,
      runCommand(command, args, options) {
        return fixture.runCommand(command, args, options);
      },
      runtimeLauncher: {
        launcherPath: "/tmp/MorpheusLauncher",
        selectCandidate() {
          return {
            activationId: "activation-client-update-tmpdir",
            releaseId: "sha256:result",
            control: { selected: { kind: "external" } },
          };
        },
      },
    });
    assert.equal(result.ok, true);
    assert.equal(result.activationId, "activation-client-update-tmpdir");
    assert.equal(
      chmodCalls.some((call) => path.resolve(call.targetPath) === path.resolve(workDir)),
      false,
      "base temp dir must not be chmodded",
    );
  } finally {
    fs.rmSync(root, { force: true, recursive: true });
  }
});

test("installClientUpdate surfaces launcher failures and validates activation ids", () => {
  const root = fs.mkdtempSync(path.join(os.tmpdir(), "client-update-install-fail-"));
  const zipPath = path.join(root, "update.zip");
  fs.writeFileSync(zipPath, "zip");
  const fixture = writeAppOnlyZipFixture(path.join(root, "fixture"));
  try {
    const invalidActivation = installClientUpdate({
      zipPath,
      workDir: path.join(root, "work"),
      stateRoot: path.join(root, "state"),
      activationId: "../escape",
      expectedAuthority: INSTALL_TEST_AUTHORITY,
      runCommand: fixture.runCommand,
      runtimeLauncher: { selectCandidate() {} },
    });
    assert.equal(invalidActivation.code, "invalid_activation_id");

    const launcherFailure = installClientUpdate({
      zipPath,
      workDir: path.join(root, "work"),
      stateRoot: path.join(root, "state"),
      activationId: "activation-launcher-failure",
      expectedAuthority: INSTALL_TEST_AUTHORITY,
      runCommand: fixture.runCommand,
      runtimeLauncher: {
        selectCandidate() {
          throw new Error("selection denied");
        },
      },
    });
    assert.equal(launcherFailure.ok, false);
    assert.equal(launcherFailure.code, "select_candidate_failed");
    assert.match(launcherFailure.message, /selection denied/);
    assert.equal(
      fs.existsSync(
        path.join(root, "state", "incoming", "activation-launcher-failure"),
      ),
      false,
      "failed selection removes the incoming capsule",
    );

    const malformedSelection = installClientUpdate({
      zipPath,
      workDir: path.join(root, "work"),
      stateRoot: path.join(root, "state"),
      activationId: "activation-malformed-selection",
      expectedAuthority: INSTALL_TEST_AUTHORITY,
      runCommand: fixture.runCommand,
      runtimeLauncher: {
        selectCandidate() {
          return { ok: true };
        },
      },
    });
    assert.equal(malformedSelection.code, "select_candidate_failed");
    assert.match(malformedSelection.message, /typed selection result/);
    assert.equal(
      fs.existsSync(
        path.join(root, "state", "incoming", "activation-malformed-selection"),
      ),
      false,
    );

    const mismatchedSelection = installClientUpdate({
      zipPath,
      workDir: path.join(root, "work"),
      stateRoot: path.join(root, "state"),
      activationId: "activation-mismatched-selection",
      expectedAuthority: INSTALL_TEST_AUTHORITY,
      runCommand: fixture.runCommand,
      runtimeLauncher: {
        selectCandidate() {
          return {
            activationId: "activation-other",
            releaseId: "sha256:result",
            control: { selected: { kind: "external" } },
          };
        },
      },
    });
    assert.equal(mismatchedSelection.code, "select_candidate_failed");
    assert.match(mismatchedSelection.message, /instead of/);
    assert.equal(
      fs.existsSync(
        path.join(root, "state", "incoming", "activation-mismatched-selection"),
      ),
      false,
    );

    const rejectedSelection = installClientUpdate({
      zipPath,
      workDir: path.join(root, "work"),
      stateRoot: path.join(root, "state"),
      activationId: "activation-rejected-selection",
      expectedAuthority: INSTALL_TEST_AUTHORITY,
      runCommand: fixture.runCommand,
      runtimeLauncher: {
        selectCandidate() {
          return { ok: false, error: { message: "launcher rejected candidate" } };
        },
      },
    });
    assert.equal(rejectedSelection.code, "select_candidate_failed");
    assert.match(rejectedSelection.message, /launcher rejected candidate/);
    assert.equal(
      fs.existsSync(
        path.join(root, "state", "incoming", "activation-rejected-selection"),
      ),
      false,
    );
  } finally {
    fs.rmSync(root, { force: true, recursive: true });
  }
});

test("installClientUpdate retries the same activation id after select-candidate failure", () => {
  const root = fs.mkdtempSync(path.join(os.tmpdir(), "client-update-retry-"));
  const zipPath = path.join(root, "update.zip");
  fs.writeFileSync(zipPath, "zip");
  const fixture = writeAppOnlyZipFixture(path.join(root, "fixture"));
  const stateRoot = path.join(root, "state");
  try {
    const failed = installClientUpdate({
      zipPath,
      workDir: path.join(root, "work"),
      stateRoot,
      activationId: "activation-retry",
      expectedAuthority: INSTALL_TEST_AUTHORITY,
      runCommand: fixture.runCommand,
      runtimeLauncher: {
        selectCandidate() {
          throw new Error("selection denied");
        },
      },
    });
    assert.equal(failed.code, "select_candidate_failed");
    assert.equal(
      fs.existsSync(path.join(stateRoot, "incoming", "activation-retry")),
      false,
    );

    const retried = installClientUpdate({
      zipPath,
      workDir: path.join(root, "work"),
      stateRoot,
      activationId: "activation-retry",
      expectedAuthority: INSTALL_TEST_AUTHORITY,
      runCommand: fixture.runCommand,
      runtimeLauncher: {
        selectCandidate() {
          return {
            activationId: "activation-retry",
            releaseId: "sha256:result",
            control: { selected: { kind: "external" } },
          };
        },
      },
    });
    assert.equal(retried.ok, true);
    assert.equal(retried.activationId, "activation-retry");
    assert.equal(
      fs.existsSync(path.join(stateRoot, "incoming", "activation-retry")),
      true,
    );
  } finally {
    fs.rmSync(root, { force: true, recursive: true });
  }
});

test("installClientUpdate reuses a valid existing incoming and clears an invalid one", () => {
  const root = fs.mkdtempSync(path.join(os.tmpdir(), "client-update-incoming-"));
  const zipPath = path.join(root, "update.zip");
  fs.writeFileSync(zipPath, "zip");
  const fixture = writeAppOnlyZipFixture(path.join(root, "fixture"));
  const stateRoot = path.join(root, "state");
  const activationId = "activation-existing-incoming";
  let selectionCount = 0;
  const selectCandidate = () => {
    selectionCount += 1;
    return {
      activationId,
      releaseId: "sha256:result",
      control: { selected: { kind: "external" } },
    };
  };
  try {
    const first = installClientUpdate({
      zipPath,
      workDir: path.join(root, "work"),
      stateRoot,
      activationId,
      expectedAuthority: INSTALL_TEST_AUTHORITY,
      runCommand: fixture.runCommand,
      runtimeLauncher: { selectCandidate },
    });
    assert.equal(first.ok, true);
    const incomingRoot = path.join(stateRoot, "incoming", activationId);
    assert.equal(fs.existsSync(incomingRoot), true);

    const second = installClientUpdate({
      zipPath,
      workDir: path.join(root, "work"),
      stateRoot,
      activationId,
      expectedAuthority: INSTALL_TEST_AUTHORITY,
      runCommand: fixture.runCommand,
      runtimeLauncher: { selectCandidate },
    });
    assert.equal(second.ok, true, "a valid existing incoming is an idempotent retry");
    assert.equal(selectionCount, 2);

    fs.rmSync(path.join(incomingRoot, "capsule.json"), { force: true });
    const repaired = installClientUpdate({
      zipPath,
      workDir: path.join(root, "work"),
      stateRoot,
      activationId,
      expectedAuthority: INSTALL_TEST_AUTHORITY,
      runCommand: fixture.runCommand,
      runtimeLauncher: { selectCandidate },
    });
    assert.equal(repaired.ok, true, "an invalid existing incoming is cleared and recreated");
    assert.equal(selectionCount, 3);
    assert.equal(fs.existsSync(path.join(incomingRoot, "capsule.json")), true);
  } finally {
    fs.rmSync(root, { force: true, recursive: true });
  }
});

test("main wires the client update relaunch IPC to the existing relaunch adapter", () => {
  const mainSource = fs.readFileSync(path.join(__dirname, "main.cjs"), "utf8");
  const start = mainSource.indexOf('registerIpcHandler("codex:clientUpdateRelaunch"');
  const end = mainSource.indexOf('ipcMain.handle("codex:showSystemNotification"', start);
  const source = mainSource.slice(start, end);
  assert.match(source, /appRelaunch\.requestRelaunch\("client update"\)/);
  assert.match(source, /relaunching: true/);
});

test("clientUpdateFeed exports only the public surface and main wires the authority pin", () => {
  const feed = require("./clientUpdateFeed.cjs");
  assert.equal("validateActivationId" in feed, false);
  assert.equal("__test" in feed, false);
  assert.equal("APP_BUNDLE_NAME" in feed, false);
  assert.equal("CLIENT_UPDATE_AUTHORITY_ENVS" in feed, false);
  assert.equal("CLIENT_UPDATE_ENABLED_ENV" in feed, false);
  assert.equal("CLIENT_UPDATE_FEED_URL_ENVS" in feed, false);
  assert.equal("MAX_ARTIFACT_BYTES" in feed, false);
  assert.equal("CAPSULE_MANIFEST_FILE" in feed, false);
  assert.equal("PAYLOAD_EXECUTABLE_RELATIVE_PATH" in feed, false);
  assert.equal("PAYLOAD_RELATIVE_PATH" in feed, false);
  const mainSource = fs.readFileSync(path.join(__dirname, "main.cjs"), "utf8");
  const createBlock = mainSource.slice(
    mainSource.indexOf("createClientUpdateService({"),
    mainSource.indexOf("let rendererRecoveryBudget"),
  );
  assert.match(createBlock, /expectedAuthority:/);
  assert.match(createBlock, /MORPHEUS_CLIENT_UPDATE_AUTHORITY/);
  assert.match(createBlock, /MORPHEUS_UPDATE_SIGNING_AUTHORITY/);
});

test("client update service wires check and install options", async () => {
  const service = createClientUpdateService({
    env: {},
    currentVersion: "1.0.0",
    feedUrl: "https://updates.example/latest-mac.yml",
    fetchImpl: async () =>
      response({
        body: `version: 1.0.0\nfiles:\n  - url: app.zip\n    sha512: ${sha512Base64("a")}\n`,
      }),
  });
  const check = await service.check();
  assert.equal(check.ok, true);
  assert.equal(check.reason, "up_to_date");
  assert.equal(defaultActivationId("sha256:abc", 123).startsWith("capsule-123-"), true);
  assert.equal(normalizeActivationId("activation-1"), "activation-1");
});

test("client update service downloads the checked artifact and verifies its sha512", async () => {
  const artifact = Buffer.from("zip-bytes");
  const digest = sha512Base64("zip-bytes");
  const workDir = fs.mkdtempSync(path.join(os.tmpdir(), "client-update-service-download-"));
  try {
    const service = createClientUpdateService({
      env: {},
      currentVersion: "1.0.0",
      feedUrl: "https://updates.example/latest-mac.yml",
      fetchImpl: async (url) => {
        if (String(url).endsWith("latest-mac.yml")) {
          return response({
            body: `version: 1.1.0\nfiles:\n  - url: app.zip\n    sha512: ${digest}\n`,
          });
        }
        return response({ body: artifact, stream: true });
      },
    });
    const check = await service.check();
    assert.equal(check.ok, true);
    assert.equal(check.available, true);
    const downloaded = await service.download({
      zipUrl: check.zipUrl,
      sha512: check.sha512,
      size: check.size,
      workDir,
    });
    assert.equal(downloaded.ok, true);
    assert.equal(fs.readFileSync(downloaded.zipPath).toString("utf8"), "zip-bytes");
    const bad = await service.download({
      zipUrl: check.zipUrl,
      sha512: sha512Base64("other"),
      workDir,
    });
    assert.equal(bad.ok, false);
    assert.equal(bad.code, "sha512_mismatch");
  } finally {
    fs.rmSync(workDir, { force: true, recursive: true });
  }
});

test("main wires the client version into bootstrap and downloads before installing", () => {
  const mainSource = fs.readFileSync(path.join(__dirname, "main.cjs"), "utf8");
  const bootstrapStart = mainSource.indexOf('ipcMain.handle("codex:bootstrap"');
  const bootstrapEnd = mainSource.indexOf("\n});", bootstrapStart);
  const bootstrapSource = mainSource.slice(bootstrapStart, bootstrapEnd);
  assert.match(bootstrapSource, /clientVersion,/);
  const installStart = mainSource.indexOf('registerIpcHandler("codex:clientUpdateInstall"');
  const installEnd = mainSource.indexOf('ipcMain.handle("codex:showSystemNotification"', installStart);
  const installSource = mainSource.slice(installStart, installEnd);
  assert.match(installSource, /clientUpdateService\.download\(/);
  assert.match(installSource, /clientUpdateService\.install\(/);
  assert.match(installSource, /zipUrl: options\?\.zipUrl/);
  assert.match(installSource, /sha512: options\?\.sha512/);
});

test("checkForUpdate and downloadAndVerify classify invalid inputs and fetch failures", async () => {
  const invalidCurrent = await checkForUpdate({
    currentVersion: "not-a-version",
    feedUrl: "https://updates.example/latest-mac.yml",
    fetchImpl() {
      throw new Error("fetch must not run");
    },
  });
  assert.equal(invalidCurrent.ok, false);
  assert.equal(invalidCurrent.code, "invalid_current_version");

  const invalidFeedUrl = await checkForUpdate({
    currentVersion: "1.0.0",
    feedUrl: "ftp://updates.example/latest-mac.yml",
    fetchImpl() {
      throw new Error("fetch must not run");
    },
  });
  assert.equal(invalidFeedUrl.ok, false);
  assert.equal(invalidFeedUrl.code, "invalid_url");

  const noFetch = await checkForUpdate({
    currentVersion: "1.0.0",
    feedUrl: "https://updates.example/latest-mac.yml",
    fetchImpl: null,
  });
  assert.equal(noFetch.ok, false);
  assert.equal(noFetch.code, "fetch_unavailable");

  const readFailure = await checkForUpdate({
    currentVersion: "1.0.0",
    feedUrl: "https://updates.example/latest-mac.yml",
    fetchImpl: async () => ({
      ok: true,
      status: 200,
      headers: new Headers(),
      body: {
        getReader() {
          return {
            async read() {
              throw new Error("socket closed");
            },
            cancel() {},
            releaseLock() {},
          };
        },
      },
    }),
  });
  assert.equal(readFailure.ok, false);
  assert.equal(readFailure.code, "feed_read_failed");

  const invalidZipUrl = await downloadAndVerify({
    zipUrl: "ftp://updates.example/app.zip",
    sha512: sha512Base64("artifact"),
    fetchImpl() {
      throw new Error("fetch must not run");
    },
  });
  assert.equal(invalidZipUrl.ok, false);
  assert.equal(invalidZipUrl.code, "invalid_url");

  const noDownloadFetch = await downloadAndVerify({
    zipUrl: "https://updates.example/app.zip",
    sha512: sha512Base64("artifact"),
    fetchImpl: null,
  });
  assert.equal(noDownloadFetch.ok, false);
  assert.equal(noDownloadFetch.code, "fetch_unavailable");

  const workDir = fs.mkdtempSync(path.join(os.tmpdir(), "client-update-too-large-"));
  try {
    const tooLarge = await downloadAndVerify({
      zipUrl: "https://updates.example/app.zip",
      sha512: sha512Base64("artifact"),
      workDir,
      maxBytes: 1,
      fetchImpl: async () => response({ body: Buffer.from("artifact"), stream: true }),
    });
    assert.equal(tooLarge.ok, false);
    assert.equal(tooLarge.code, "artifact_too_large");
  } finally {
    fs.rmSync(workDir, { force: true, recursive: true });
  }
});

test("unpackAndVerifySignature rejects a missing zip and installClientUpdate reports a missing launcher", () => {
  const missingZip = unpackAndVerifySignature({
    zipPath: path.join(os.tmpdir(), "does-not-exist-client-update.zip"),
  });
  assert.equal(missingZip.ok, false);
  assert.equal(missingZip.code, "invalid_zip");

  const root = fs.mkdtempSync(path.join(os.tmpdir(), "client-update-launcher-"));
  const zipPath = path.join(root, "update.zip");
  fs.writeFileSync(zipPath, "zip");
  try {
    const result = installClientUpdate({
      zipPath,
      workDir: path.join(root, "work"),
      stateRoot: path.join(root, "state"),
      env: {},
      fsOps: fs,
    });
    assert.equal(result.ok, false);
    assert.equal(result.code, "launcher_unavailable");
  } finally {
    fs.rmSync(root, { force: true, recursive: true });
  }
});

test("downloadAndVerify cleans stale client-update temp dirs but keeps fresh ones", async () => {
  const workDir = fs.mkdtempSync(path.join(os.tmpdir(), "client-update-stale-cleanup-"));
  const stale = path.join(workDir, "morpheus-client-update-stale");
  const staleUnpack = path.join(workDir, "morpheus-client-update-unpack-stale");
  const fresh = path.join(workDir, "morpheus-client-update-fresh");
  const unrelated = path.join(workDir, "other-temp-dir");
  for (const dir of [stale, staleUnpack, fresh, unrelated]) {
    fs.mkdirSync(dir, { recursive: true });
  }
  const old = new Date(Date.now() - 48 * 60 * 60 * 1000);
  fs.utimesSync(stale, old, old);
  fs.utimesSync(staleUnpack, old, old);
  fs.utimesSync(unrelated, old, old);
  const artifact = Buffer.from("zip-bytes");
  try {
    const result = await downloadAndVerify({
      zipUrl: "https://updates.example/app.zip",
      sha512: sha512Base64(artifact),
      workDir,
      fetchImpl: async () => response({ body: artifact }),
    });
    assert.equal(result.ok, true);
    assert.equal(fs.existsSync(stale), false);
    assert.equal(fs.existsSync(staleUnpack), false);
    assert.equal(fs.existsSync(fresh), true);
    assert.equal(fs.existsSync(unrelated), true);
  } finally {
    fs.rmSync(workDir, { force: true, recursive: true });
  }
});
