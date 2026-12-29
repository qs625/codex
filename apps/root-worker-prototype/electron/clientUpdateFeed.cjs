"use strict";

const crypto = require("node:crypto");
const fs = require("node:fs");
const os = require("node:os");
const path = require("node:path");
const { spawnSync } = require("node:child_process");
const { errorMessage } = require("./errorMessage.cjs");
const {
  nullableTrimmed: normalizeString,
  typedError,
} = require("./textNormalize.cjs");
const {
  resolveRuntimeLauncherStateRoot,
} = require("./runtimeLauncher.cjs");
const {
  collectRuntimeCapsuleEntries,
  computeRuntimeCapsuleReleaseId,
  createRuntimeCapsule,
  validateRuntimeCapsuleManifest,
} = require("./runtimeCapsule.cjs");
const {
  COMPUTER_USE_HELPER_APP_RELATIVE_PATH,
  assertSignedBundle,
  normalizeRuntimeCapsuleTree,
  verifyRuntimeBundleWithComputerUseHelper,
} = require("./installedArtifactUpdate.cjs");

const APP_NAME = "Root Worker Runtime";
const APP_BUNDLE_NAME = `${APP_NAME}.app`;
const PAYLOAD_RELATIVE_PATH = path.join("payload", APP_BUNDLE_NAME);
const PAYLOAD_EXECUTABLE_RELATIVE_PATH = path.join(
  PAYLOAD_RELATIVE_PATH,
  "Contents",
  "MacOS",
  APP_NAME,
);
const CAPSULE_MANIFEST_FILE = "capsule.json";
const CLIENT_UPDATE_FEED_URL_ENVS = [
  "MORPHEUS_CLIENT_UPDATE_FEED_URL",
  "MORPHEUS_UPDATE_FEED_URL",
];
const CLIENT_UPDATE_ENABLED_ENV = "MORPHEUS_CLIENT_UPDATE_ENABLED";
const CLIENT_UPDATE_AUTHORITY_ENVS = [
  "MORPHEUS_CLIENT_UPDATE_AUTHORITY",
  "MORPHEUS_UPDATE_SIGNING_AUTHORITY",
];
/// Default update feed served by the control-plane proxy. Explicit options,
/// settings (`clientUpdateFeedUrl` / `updateFeedUrl`) and env
/// (`MORPHEUS_CLIENT_UPDATE_FEED_URL` / `MORPHEUS_UPDATE_FEED_URL`) override it.
const DEFAULT_CLIENT_UPDATE_FEED_URL =
  "https://sia-workflow.byted.org/morpheus/api/client-release/latest";
/// Default publisher authority for the self-signed dev build. Production
/// builds must override it through `MORPHEUS_CLIENT_UPDATE_AUTHORITY` (or
/// `MORPHEUS_UPDATE_SIGNING_AUTHORITY`) with the Developer ID authority that
/// signs the release capsules.
const DEFAULT_CLIENT_UPDATE_AUTHORITY = "Codex Dev Local Signer";
const MAX_MANIFEST_BYTES = 256 * 1024;
const MAX_FILES = 8;
const MAX_VERSION_LENGTH = 100;
const MAX_URL_LENGTH = 2048;
const MAX_ARTIFACT_BYTES = 8 * 1024 * 1024 * 1024;
const COMMAND_MAX_BUFFER_BYTES = 64 * 1024 * 1024;
const FEED_FETCH_TIMEOUT_MS = 15_000;
const DOWNLOAD_FETCH_TIMEOUT_MS = 120_000;
const VERSION_PATTERN =
  /^v?(0|[1-9]\d*)\.(0|[1-9]\d*)\.(0|[1-9]\d*)(?:-((?:[0-9A-Za-z-]+)(?:\.(?:[0-9A-Za-z-]+))*))?(?:\+([0-9A-Za-z-]+(?:\.(?:[0-9A-Za-z-]+))*))?$/;

function createFetchTimeoutSignal(timeoutMs) {
  if (!Number.isFinite(timeoutMs) || timeoutMs <= 0) {
    return undefined;
  }
  if (
    typeof AbortSignal === "undefined" ||
    typeof AbortSignal.timeout !== "function"
  ) {
    return undefined;
  }
  return AbortSignal.timeout(timeoutMs);
}

function isAbortError(error, signal) {
  return Boolean(
    signal?.aborted ||
      error?.name === "AbortError" ||
      error?.name === "TimeoutError" ||
      error?.code === "ABORT_ERR",
  );
}

function parseLatestMacYml(text) {
  if (typeof text !== "string") {
    return typedError("invalid_manifest", "latest-mac.yml must be text");
  }
  if (Buffer.byteLength(text, "utf8") > MAX_MANIFEST_BYTES) {
    return typedError("invalid_manifest", "latest-mac.yml is too large");
  }

  const source = text.replace(/^\uFEFF/, "").replace(/\r\n?/g, "\n");
  const lines = source.split("\n");
  const topLevel = new Map();
  const files = [];
  let inFiles = false;
  let filesIndent = null;
  let currentFile = null;
  let currentFileIndent = null;

  const flushFile = () => {
    if (currentFile) {
      files.push(currentFile);
      currentFile = null;
      currentFileIndent = null;
    }
  };

  for (let index = 0; index < lines.length; index += 1) {
    const rawLine = lines[index];
    if (/^[ \t]*\t/.test(rawLine)) {
      return typedError(
        "invalid_yaml",
        `latest-mac.yml uses a tab for indentation on line ${index + 1}`,
      );
    }
    const withoutComment = stripYamlComment(rawLine).replace(/\s+$/, "");
    if (!withoutComment.trim()) {
      continue;
    }
    const indent = withoutComment.match(/^ */)[0].length;
    const content = withoutComment.slice(indent);
    if (content === "---" || content === "...") {
      continue;
    }

    if (
      inFiles &&
      (indent > filesIndent ||
        (indent === filesIndent &&
          (content === "-" || content.startsWith("- "))))
    ) {
      if (content === "-" || content.startsWith("- ")) {
        flushFile();
        currentFile = {};
        currentFileIndent = indent;
        const remainder = content.slice(1).trim();
        if (remainder) {
          const entry = parseYamlKeyValue(remainder);
          if (!entry.ok) {
            return typedError(
              "invalid_yaml",
              `latest-mac.yml has an invalid file entry on line ${index + 1}`,
            );
          }
          const scalar = parseYamlScalar(entry.rawValue);
          if (!scalar.ok) {
            return typedError(
              "invalid_yaml",
              `latest-mac.yml has an invalid file value on line ${index + 1}`,
            );
          }
          currentFile[entry.key] = scalar.value;
        }
        continue;
      }
      if (currentFile && indent > currentFileIndent) {
        const entry = parseYamlKeyValue(content);
        if (!entry.ok) {
          return typedError(
            "invalid_yaml",
            `latest-mac.yml has an invalid file field on line ${index + 1}`,
          );
        }
        const scalar = parseYamlScalar(entry.rawValue);
        if (!scalar.ok) {
          return typedError(
            "invalid_yaml",
            `latest-mac.yml has an invalid file field value on line ${index + 1}`,
          );
        }
        currentFile[entry.key] = scalar.value;
        continue;
      }
    }

    if (inFiles && indent <= filesIndent) {
      flushFile();
      inFiles = false;
      filesIndent = null;
    }

    if (indent === 0) {
      const entry = parseYamlKeyValue(content);
      if (!entry.ok) {
        return typedError(
          "invalid_yaml",
          `latest-mac.yml has an invalid mapping on line ${index + 1}`,
        );
      }
      if (entry.key === "files") {
        if (entry.rawValue === "[]") {
          topLevel.set("files", []);
          continue;
        }
        if (entry.rawValue !== "") {
          return typedError(
            "invalid_yaml",
            `latest-mac.yml files must be a block sequence on line ${index + 1}`,
          );
        }
        inFiles = true;
        filesIndent = 0;
        continue;
      }
      const scalar = parseYamlScalar(entry.rawValue);
      if (!scalar.ok) {
        return typedError(
          "invalid_yaml",
          `latest-mac.yml has an invalid value on line ${index + 1}`,
        );
      }
      topLevel.set(entry.key, scalar.value);
      continue;
    }
  }
  flushFile();

  const version = topLevel.get("version");
  if (
    typeof version !== "string" ||
    version.length === 0 ||
    version.length > MAX_VERSION_LENGTH ||
    !VERSION_PATTERN.test(version)
  ) {
    return typedError("invalid_manifest", "latest-mac.yml has an invalid version");
  }

  const rawFiles = files.length > 0 ? files : topLevel.get("files");
  if (rawFiles !== undefined) {
    if (!Array.isArray(rawFiles) || rawFiles.length > MAX_FILES) {
      return typedError(
        "invalid_manifest",
        "latest-mac.yml files must contain at most 8 entries",
      );
    }
  }
  const fileEntries = Array.isArray(rawFiles) ? rawFiles : [];
  if (fileEntries.length === 0) {
    const pathValue = topLevel.get("path");
    if (typeof pathValue !== "string" || !isZipReference(pathValue)) {
      return typedError(
        "missing_zip",
        "latest-mac.yml does not contain a macOS ZIP artifact",
      );
    }
  }

  const normalizedFiles = [];
  for (const file of fileEntries) {
    if (!file || typeof file !== "object" || Array.isArray(file)) {
      return typedError("invalid_manifest", "latest-mac.yml has an invalid file entry");
    }
    const url = typeof file.url === "string" ? file.url.trim() : "";
    if (!url) {
      return typedError("invalid_manifest", "latest-mac.yml file entry is missing url");
    }
    const urlValidation = validateReferenceUrl(url, "file url");
    if (!urlValidation.ok) {
      return urlValidation;
    }
    const isZip = isZipReference(url);
    let sha512 = null;
    if (file.sha512 !== undefined && file.sha512 !== null && file.sha512 !== "") {
      const normalizedFileSha512 = normalizeSha512(file.sha512);
      if (isZip && normalizedFileSha512 === null) {
        return typedError(
          "invalid_manifest",
          `latest-mac.yml file ${url} has an invalid sha512`,
        );
      }
      sha512 = String(file.sha512).trim();
    }
    if (isZip && !sha512) {
      return typedError(
        "missing_sha512",
        `latest-mac.yml file ${url} is missing sha512`,
      );
    }
    const sizeResult = parseOptionalPositiveInteger(file.size, `file ${url} size`);
    if (!sizeResult.ok) {
      return sizeResult;
    }
    const entry = { url };
    if (sha512) {
      entry.sha512 = sha512;
    }
    if (sizeResult.value !== undefined) {
      entry.size = sizeResult.value;
    }
    normalizedFiles.push(entry);
  }

  let pathValue = null;
  if (topLevel.has("path")) {
    const rawPath = topLevel.get("path");
    if (typeof rawPath !== "string" || rawPath.trim().length === 0) {
      return typedError("invalid_manifest", "latest-mac.yml path is invalid");
    }
    pathValue = rawPath.trim();
    const pathValidation = validateReferenceUrl(pathValue, "path");
    if (!pathValidation.ok) {
      return pathValidation;
    }
  }

  let topSha512 = null;
  if (topLevel.has("sha512")) {
    const rawSha512 = topLevel.get("sha512");
    if (normalizeSha512(rawSha512) === null) {
      return typedError("invalid_manifest", "latest-mac.yml sha512 is invalid");
    }
    topSha512 = String(rawSha512).trim();
  }
  const topSizeResult = parseOptionalPositiveInteger(
    topLevel.get("size"),
    "latest-mac.yml size",
  );
  if (!topSizeResult.ok) {
    return topSizeResult;
  }

  const hasZip =
    normalizedFiles.some((entry) => isZipReference(entry.url)) ||
    (pathValue !== null && isZipReference(pathValue));
  if (!hasZip) {
    return typedError(
      "missing_zip",
      "latest-mac.yml does not contain a macOS ZIP artifact",
    );
  }

  return {
    ok: true,
    version,
    files: normalizedFiles,
    path: pathValue,
    sha512: topSha512,
    size: topSizeResult.value ?? null,
  };
}

function stripYamlComment(line) {
  let inSingle = false;
  let inDouble = false;
  for (let index = 0; index < line.length; index += 1) {
    const character = line[index];
    if (inDouble) {
      if (character === "\\") {
        index += 1;
        continue;
      }
      if (character === '"') {
        inDouble = false;
      }
      continue;
    }
    if (inSingle) {
      if (character === "'") {
        if (line[index + 1] === "'") {
          index += 1;
          continue;
        }
        inSingle = false;
      }
      continue;
    }
    if (character === '"') {
      inDouble = true;
      continue;
    }
    if (character === "'") {
      inSingle = true;
      continue;
    }
    if (character === "#" && (index === 0 || /\s/.test(line[index - 1]))) {
      return line.slice(0, index);
    }
  }
  return line;
}

function parseYamlKeyValue(content) {
  const match = /^([A-Za-z0-9_.-]+):(?:[ \t]*(.*))?$/.exec(content);
  if (!match) {
    return { ok: false };
  }
  return {
    ok: true,
    key: match[1],
    rawValue: (match[2] ?? "").trim(),
  };
}

function parseYamlScalar(rawValue) {
  const value = rawValue.trim();
  if (!value) {
    return { ok: true, value: "" };
  }
  if (value.startsWith('"')) {
    if (value.length < 2 || !value.endsWith('"')) {
      return { ok: false };
    }
    try {
      return { ok: true, value: JSON.parse(value) };
    } catch {
      return { ok: false };
    }
  }
  if (value.startsWith("'")) {
    if (value.length < 2 || !value.endsWith("'")) {
      return { ok: false };
    }
    return {
      ok: true,
      value: value.slice(1, -1).replace(/''/g, "'"),
    };
  }
  if (value === "null" || value === "~") {
    return { ok: true, value: null };
  }
  return { ok: true, value };
}

function parseOptionalPositiveInteger(value, label) {
  if (value === undefined || value === null || value === "") {
    return { ok: true, value: undefined };
  }
  let parsed;
  if (typeof value === "number") {
    parsed = value;
  } else if (typeof value === "string" && /^[1-9]\d*$/.test(value.trim())) {
    parsed = Number(value.trim());
  } else {
    return typedError("invalid_manifest", `${label} must be a positive integer`);
  }
  if (!Number.isSafeInteger(parsed) || parsed <= 0 || parsed > MAX_ARTIFACT_BYTES) {
    return typedError("invalid_manifest", `${label} must be a positive integer`);
  }
  return { ok: true, value: parsed };
}

function validateReferenceUrl(value, label) {
  if (
    typeof value !== "string" ||
    value.length === 0 ||
    value.length > MAX_URL_LENGTH ||
    /[\u0000-\u001f\u007f]/.test(value)
  ) {
    return typedError("invalid_manifest", `latest-mac.yml ${label} is invalid`);
  }
  if (/^[A-Za-z][A-Za-z0-9+.-]*:/.test(value)) {
    let parsed;
    try {
      parsed = new URL(value);
    } catch {
      return typedError("invalid_manifest", `latest-mac.yml ${label} is invalid`);
    }
    if (parsed.protocol !== "https:" && parsed.protocol !== "http:") {
      return typedError(
        "invalid_manifest",
        `latest-mac.yml ${label} must use HTTP or HTTPS`,
      );
    }
    return { ok: true, value: parsed.toString() };
  }
  if (value.includes("\\") || value.split("/").includes("..")) {
    return typedError("invalid_manifest", `latest-mac.yml ${label} is invalid`);
  }
  return { ok: true, value };
}

function isZipReference(value) {
  if (typeof value !== "string") {
    return false;
  }
  const pathname = value.split(/[?#]/, 1)[0];
  return /\.zip$/i.test(pathname);
}

function normalizeSha512(value) {
  if (typeof value !== "string") {
    return null;
  }
  const trimmed = value.trim();
  if (/^[0-9a-fA-F]{128}$/.test(trimmed)) {
    return Buffer.from(trimmed, "hex").toString("base64");
  }
  if (/^[A-Za-z0-9+/]{86}==$/.test(trimmed) || /^[A-Za-z0-9+/]{86}$/.test(trimmed)) {
    const padded = trimmed.endsWith("==") ? trimmed : `${trimmed}==`;
    const bytes = Buffer.from(padded, "base64");
    return bytes.length === 64 ? bytes.toString("base64") : null;
  }
  return null;
}

function parseVersion(value) {
  if (typeof value !== "string") {
    return null;
  }
  const match = VERSION_PATTERN.exec(value.trim());
  if (!match) {
    return null;
  }
  return {
    major: Number(match[1]),
    minor: Number(match[2]),
    patch: Number(match[3]),
    prerelease: match[4] ? match[4].split(".") : [],
    build: match[5] ? match[5].split(".") : [],
  };
}

function compareVersions(left, right) {
  const leftVersion = parseVersion(left);
  const rightVersion = parseVersion(right);
  if (!leftVersion || !rightVersion) {
    throw new TypeError(
      `Cannot compare invalid versions: ${String(left)} and ${String(right)}`,
    );
  }
  for (const field of ["major", "minor", "patch"]) {
    if (leftVersion[field] !== rightVersion[field]) {
      return leftVersion[field] < rightVersion[field] ? -1 : 1;
    }
  }
  const leftPre = leftVersion.prerelease;
  const rightPre = rightVersion.prerelease;
  if (leftPre.length === 0 && rightPre.length === 0) {
    return 0;
  }
  if (leftPre.length === 0) {
    return 1;
  }
  if (rightPre.length === 0) {
    return -1;
  }
  const length = Math.max(leftPre.length, rightPre.length);
  for (let index = 0; index < length; index += 1) {
    if (index >= leftPre.length) {
      return -1;
    }
    if (index >= rightPre.length) {
      return 1;
    }
    const leftIdentifier = leftPre[index];
    const rightIdentifier = rightPre[index];
    if (leftIdentifier === rightIdentifier) {
      continue;
    }
    const leftNumeric = /^\d+$/.test(leftIdentifier);
    const rightNumeric = /^\d+$/.test(rightIdentifier);
    if (leftNumeric && rightNumeric) {
      const leftNumber = Number(leftIdentifier);
      const rightNumber = Number(rightIdentifier);
      if (leftNumber !== rightNumber) {
        return leftNumber < rightNumber ? -1 : 1;
      }
      continue;
    }
    if (leftNumeric !== rightNumeric) {
      return leftNumeric ? -1 : 1;
    }
    return leftIdentifier < rightIdentifier ? -1 : 1;
  }
  return 0;
}

/// Shared "explicit → settings → env" fallback used by the update settings
/// resolvers. The `settings` layer is test/future-only: main constructs the
/// service without settings, so production always resolves explicit → env →
/// default.
function resolveConfiguredValue({
  explicit,
  settings,
  settingKeys = [],
  env,
  envKeys = [],
}) {
  const explicitValue = normalizeString(explicit);
  if (explicitValue) {
    return explicitValue;
  }
  for (const key of settingKeys) {
    const configured = normalizeString(settings?.[key]);
    if (configured) {
      return configured;
    }
  }
  for (const key of envKeys) {
    const configured = normalizeString(env?.[key]);
    if (configured) {
      return configured;
    }
  }
  return null;
}

function resolveClientUpdateFeedUrl({
  feedUrl,
  env = process.env,
  settings,
  defaultFeedUrl = DEFAULT_CLIENT_UPDATE_FEED_URL,
} = {}) {
  return (
    resolveConfiguredValue({
      explicit: feedUrl,
      settings,
      settingKeys: ["clientUpdateFeedUrl", "updateFeedUrl"],
      env,
      envKeys: CLIENT_UPDATE_FEED_URL_ENVS,
    }) ?? normalizeString(defaultFeedUrl)
  );
}

function resolveClientUpdateEnabled({
  enabled,
  env = process.env,
  settings,
} = {}) {
  if (typeof enabled === "boolean") {
    return enabled;
  }
  if (typeof settings?.clientUpdateEnabled === "boolean") {
    return settings.clientUpdateEnabled;
  }
  const raw = resolveConfiguredValue({
    env,
    envKeys: [CLIENT_UPDATE_ENABLED_ENV],
  });
  if (!raw) {
    return true;
  }
  const normalized = raw.toLowerCase();
  if (["0", "false", "off", "no", "disabled"].includes(normalized)) {
    return false;
  }
  if (["1", "true", "on", "yes", "enabled"].includes(normalized)) {
    return true;
  }
  return false;
}

function resolveExpectedAuthority({ expectedAuthority, env = process.env } = {}) {
  return (
    resolveConfiguredValue({
      explicit: expectedAuthority,
      env,
      envKeys: CLIENT_UPDATE_AUTHORITY_ENVS,
    }) ?? DEFAULT_CLIENT_UPDATE_AUTHORITY
  );
}

function validateAbsoluteHttpUrl(value, label) {
  const normalized = normalizeString(value);
  if (!normalized || normalized.length > MAX_URL_LENGTH) {
    return typedError("invalid_url", `${label} is invalid`);
  }
  let parsed;
  try {
    parsed = new URL(normalized);
  } catch {
    return typedError("invalid_url", `${label} is invalid`);
  }
  if (parsed.protocol !== "https:" && parsed.protocol !== "http:") {
    return typedError("invalid_url", `${label} must use HTTP or HTTPS`);
  }
  return { ok: true, url: parsed.toString() };
}

function selectZipArtifact(manifest) {
  // parseLatestMacYml already requires a sha512 for every ZIP entry and at
  // least one ZIP artifact, so the first ZIP entry is always selectable.
  const zipEntry = manifest.files.find((entry) => isZipReference(entry.url));
  if (zipEntry) {
    return {
      ok: true,
      zipUrl: zipEntry.url,
      sha512: zipEntry.sha512,
      size: zipEntry.size,
    };
  }
  if (manifest.path && isZipReference(manifest.path)) {
    return {
      ok: true,
      zipUrl: manifest.path,
      sha512: manifest.sha512,
      size: manifest.size ?? undefined,
    };
  }
  return typedError(
    "missing_zip",
    "latest-mac.yml does not contain a macOS ZIP artifact",
  );
}

function isSuccessfulResponse(response) {
  if (!response || typeof response !== "object") {
    return false;
  }
  if (typeof response.ok === "boolean") {
    return response.ok;
  }
  if (typeof response.status === "number") {
    return response.status >= 200 && response.status < 300;
  }
  return false;
}

function responseHeader(response, name) {
  const headers = response?.headers;
  if (!headers) {
    return null;
  }
  if (typeof headers.get === "function") {
    return headers.get(name);
  }
  const key = Object.keys(headers).find(
    (candidate) => candidate.toLowerCase() === name.toLowerCase(),
  );
  return key ? headers[key] : null;
}

function toResponseBuffer(chunk) {
  if (Buffer.isBuffer(chunk)) {
    return chunk;
  }
  if (chunk instanceof Uint8Array) {
    return Buffer.from(chunk.buffer, chunk.byteOffset, chunk.byteLength);
  }
  if (typeof chunk === "string") {
    return Buffer.from(chunk, "utf8");
  }
  if (chunk?.type === "Buffer" && Array.isArray(chunk.data)) {
    return Buffer.from(chunk.data);
  }
  throw new Error("Response body chunk must contain bytes or text");
}

async function* responseBodyChunks(response) {
  const body = response?.body;
  if (body != null) {
    if (typeof body.getReader === "function") {
      const reader = body.getReader();
      let completed = false;
      try {
        while (true) {
          const { done, value } = await reader.read();
          if (done) {
            completed = true;
            break;
          }
          if (value != null) {
            yield toResponseBuffer(value);
          }
        }
      } finally {
        if (!completed) {
          try {
            await reader.cancel?.();
          } catch {}
        }
        try {
          reader.releaseLock?.();
        } catch {}
      }
      return;
    }
    if (typeof body[Symbol.asyncIterator] === "function") {
      for await (const chunk of body) {
        if (chunk != null) {
          yield toResponseBuffer(chunk);
        }
      }
      return;
    }
    if (
      Buffer.isBuffer(body) ||
      body instanceof Uint8Array ||
      typeof body === "string"
    ) {
      yield toResponseBuffer(body);
      return;
    }
    if (typeof body.arrayBuffer === "function") {
      yield Buffer.from(await body.arrayBuffer());
      return;
    }
  }
  if (typeof response?.arrayBuffer === "function") {
    yield Buffer.from(await response.arrayBuffer());
    return;
  }
  if (typeof response?.text === "function") {
    yield Buffer.from(await response.text(), "utf8");
    return;
  }
  throw new Error("Response did not provide a readable body");
}

async function readResponseText(response, maxBytes = MAX_MANIFEST_BYTES) {
  const contentLength = Number(responseHeader(response, "content-length"));
  if (Number.isFinite(contentLength) && contentLength > maxBytes) {
    throw new Error("Response body is too large");
  }
  const chunks = [];
  let total = 0;
  for await (const chunk of responseBodyChunks(response)) {
    total += chunk.length;
    if (total > maxBytes) {
      throw new Error("Response body is too large");
    }
    chunks.push(chunk);
  }
  return Buffer.concat(chunks).toString("utf8");
}

async function checkForUpdate({
  currentVersion,
  feedUrl,
  fetchImpl = globalThis.fetch,
  feedTimeoutMs = FEED_FETCH_TIMEOUT_MS,
  now = () => Date.now(),
  env = process.env,
  settings,
  enabled,
  defaultFeedUrl,
} = {}) {
  const resolvedFeedUrl = resolveClientUpdateFeedUrl({
    feedUrl,
    env,
    settings,
    defaultFeedUrl,
  });
  if (!resolvedFeedUrl) {
    return {
      ok: true,
      available: false,
      reason: "not_configured",
    };
  }
  if (!resolveClientUpdateEnabled({ enabled, env, settings })) {
    return {
      ok: true,
      available: false,
      reason: "disabled",
      feedUrl: resolvedFeedUrl,
    };
  }
  const feedUrlValidation = validateAbsoluteHttpUrl(resolvedFeedUrl, "Update feed URL");
  if (!feedUrlValidation.ok) {
    return feedUrlValidation;
  }
  const normalizedCurrentVersion =
    normalizeString(currentVersion) ?? normalizeString(env?.MORPHEUS_CLIENT_VERSION);
  if (
    !normalizedCurrentVersion ||
    normalizedCurrentVersion.length > MAX_VERSION_LENGTH ||
    !VERSION_PATTERN.test(normalizedCurrentVersion)
  ) {
    return typedError(
      "invalid_current_version",
      "Current client version must be a valid semantic version",
    );
  }
  if (typeof fetchImpl !== "function") {
    return typedError("fetch_unavailable", "No HTTP fetch implementation is available");
  }

  let response;
  const fetchSignal = createFetchTimeoutSignal(feedTimeoutMs);
  try {
    response = await fetchImpl(feedUrlValidation.url, {
      method: "GET",
      headers: {
        Accept: "application/yaml, text/yaml, text/plain, */*",
      },
      redirect: "follow",
      signal: fetchSignal,
    });
  } catch (error) {
    return typedError("feed_fetch_failed", errorMessage(error));
  }
  if (!isSuccessfulResponse(response)) {
    return typedError(
      "feed_http_error",
      `Update feed request failed with HTTP ${String(response?.status ?? "unknown")}`,
      { status: response?.status ?? null },
    );
  }

  let text;
  try {
    text = await readResponseText(response);
  } catch (error) {
    return typedError(
      isAbortError(error, fetchSignal) ? "feed_fetch_failed" : "feed_read_failed",
      errorMessage(error),
    );
  }
  const manifest = parseLatestMacYml(text);
  if (!manifest.ok) {
    return manifest;
  }
  const selected = selectZipArtifact(manifest);
  if (!selected.ok) {
    return selected;
  }
  const normalizedSha512 = normalizeSha512(selected.sha512);
  if (!normalizedSha512) {
    return typedError("invalid_sha512", "Update artifact sha512 is invalid");
  }

  let zipUrl;
  try {
    const resolved = new URL(selected.zipUrl, feedUrlValidation.url);
    if (resolved.protocol !== "https:" && resolved.protocol !== "http:") {
      return typedError("invalid_zip_url", "Update ZIP URL must use HTTP or HTTPS");
    }
    zipUrl = resolved.toString();
  } catch {
    return typedError("invalid_zip_url", "Update ZIP URL is invalid");
  }

  let comparison;
  try {
    comparison = compareVersions(manifest.version, normalizedCurrentVersion);
  } catch (error) {
    return typedError("invalid_version", errorMessage(error));
  }
  if (comparison <= 0) {
    return {
      ok: true,
      available: false,
      reason: "up_to_date",
      currentVersion: normalizedCurrentVersion,
      version: manifest.version,
      feedUrl: feedUrlValidation.url,
    };
  }
  return {
    ok: true,
    available: true,
    currentVersion: normalizedCurrentVersion,
    version: manifest.version,
    feedUrl: feedUrlValidation.url,
    zipUrl,
    sha512: normalizedSha512,
    size: selected.size,
    checkedAt: now(),
  };
}

const CLIENT_UPDATE_TEMP_DIR_PREFIX = "morpheus-client-update-";
const CLIENT_UPDATE_UNPACK_TEMP_DIR_PREFIX = "morpheus-client-update-unpack-";
const CLIENT_UPDATE_STALE_TEMP_MS = 24 * 60 * 60 * 1000;

/// Best-effort startup cleanup for crash-leftover update temp dirs under the
/// base temp dir. Only directories with our prefixes older than 24h are
/// removed, so a concurrently running download/install is never touched.
function cleanupStaleClientUpdateTempDirs({
  fsOps = fs,
  baseDir,
  now = () => Date.now(),
} = {}) {
  if (!baseDir) {
    return;
  }
  let names;
  try {
    names = fsOps.readdirSync(baseDir);
  } catch {
    return;
  }
  for (const name of names) {
    if (
      !name.startsWith(CLIENT_UPDATE_TEMP_DIR_PREFIX) &&
      !name.startsWith(CLIENT_UPDATE_UNPACK_TEMP_DIR_PREFIX)
    ) {
      continue;
    }
    const target = path.join(baseDir, name);
    try {
      const stat = fsOps.lstatSync(target);
      if (!stat.isDirectory() || stat.isSymbolicLink()) {
        continue;
      }
      if (now() - stat.mtimeMs < CLIENT_UPDATE_STALE_TEMP_MS) {
        continue;
      }
      fsOps.rmSync(target, { force: true, recursive: true });
    } catch {}
  }
}

async function downloadAndVerify({
  zipUrl,
  sha512,
  size,
  workDir,
  fetchImpl = globalThis.fetch,
  downloadTimeoutMs = DOWNLOAD_FETCH_TIMEOUT_MS,
  fsOps = fs,
  maxBytes = MAX_ARTIFACT_BYTES,
  now = () => Date.now(),
} = {}) {
  const expectedSha512 = normalizeSha512(sha512);
  if (!expectedSha512) {
    return typedError("invalid_sha512", "Update artifact sha512 is invalid");
  }
  if (!Number.isSafeInteger(maxBytes) || maxBytes <= 0) {
    return typedError("invalid_size", "Maximum artifact size is invalid");
  }
  if (size !== undefined && size !== null) {
    if (!Number.isSafeInteger(size) || size <= 0 || size > maxBytes) {
      return typedError("invalid_size", "Update artifact size is invalid");
    }
  }
  const zipUrlValidation = validateAbsoluteHttpUrl(zipUrl, "Update ZIP URL");
  if (!zipUrlValidation.ok) {
    return zipUrlValidation;
  }
  if (typeof fetchImpl !== "function") {
    return typedError("fetch_unavailable", "No HTTP fetch implementation is available");
  }

  const baseDir = workDir ? path.resolve(workDir) : os.tmpdir();
  let tempDir = null;
  let keepTempDir = false;
  const fetchSignal = createFetchTimeoutSignal(downloadTimeoutMs);
  try {
    fsOps.mkdirSync(baseDir, { recursive: true, mode: 0o755 });
    cleanupStaleClientUpdateTempDirs({ fsOps, baseDir, now });
    tempDir = fsOps.mkdtempSync(path.join(baseDir, "morpheus-client-update-"));
    const zipPath = path.join(tempDir, "artifact.zip");

    let response;
    try {
      response = await fetchImpl(zipUrlValidation.url, {
        method: "GET",
        redirect: "follow",
        signal: fetchSignal,
      });
    } catch (error) {
      return typedError("download_failed", errorMessage(error));
    }
    if (!isSuccessfulResponse(response)) {
      return typedError(
        "download_http_error",
        `Update download failed with HTTP ${String(response?.status ?? "unknown")}`,
        { status: response?.status ?? null },
      );
    }

    const fd = fsOps.openSync(zipPath, "wx", 0o600);
    const hash = crypto.createHash("sha512");
    let actualSize = 0;
    try {
      for await (const chunk of responseBodyChunks(response)) {
        actualSize += chunk.length;
        if (actualSize > maxBytes) {
          return typedError(
            "artifact_too_large",
            "Update artifact exceeds the maximum allowed size",
          );
        }
        if (size !== undefined && size !== null && actualSize > size) {
          return typedError(
            "size_mismatch",
            `Update artifact size mismatch: expected ${size} bytes, received at least ${actualSize}`,
            { expectedSize: size, actualSize },
          );
        }
        hash.update(chunk);
        let offset = 0;
        while (offset < chunk.length) {
          const written = fsOps.writeSync(
            fd,
            chunk,
            offset,
            chunk.length - offset,
          );
          if (!written) {
            throw new Error("Failed to write update artifact");
          }
          offset += written;
        }
      }
    } finally {
      fsOps.closeSync(fd);
    }

    if (size !== undefined && size !== null && actualSize !== size) {
      return typedError(
        "size_mismatch",
        `Update artifact size mismatch: expected ${size} bytes, received ${actualSize}`,
        { expectedSize: size, actualSize },
      );
    }
    const digest = hash.digest();
    const expectedDigest = Buffer.from(expectedSha512, "base64");
    if (
      digest.length !== expectedDigest.length ||
      !crypto.timingSafeEqual(digest, expectedDigest)
    ) {
      return typedError(
        "sha512_mismatch",
        "Update artifact sha512 verification failed",
      );
    }

    keepTempDir = true;
    return {
      ok: true,
      zipPath,
      tempDir,
      size: actualSize,
      sha512: digest.toString("base64"),
    };
  } catch (error) {
    return typedError("download_failed", errorMessage(error));
  } finally {
    if (!keepTempDir && tempDir) {
      try {
        fsOps.rmSync(tempDir, { force: true, recursive: true });
      } catch {}
    }
  }
}

function runCommandWithCapture(command, args, options = {}) {
  const runner =
    options.runCommand ??
    options.runner ??
    runSyncCommandWithCapture;
  const runnerOptions = {
    cwd: options.cwd,
    env: options.env ?? process.env,
  };
  if (options.capture !== undefined) {
    runnerOptions.capture = options.capture;
  }
  if (options.captureStderr !== undefined) {
    runnerOptions.captureStderr = options.captureStderr;
  }
  const result = runner(command, args, runnerOptions);
  if (result === undefined || result === null) {
    return { stdout: "", stderr: "", status: 0 };
  }
  if (typeof result === "string") {
    return { stdout: result, stderr: "", status: 0 };
  }
  if (typeof result !== "object") {
    throw new Error(`${command} returned an unsupported command result`);
  }
  if (result.error) {
    throw result.error;
  }
  if (typeof result.status === "number" && result.status !== 0) {
    const stderr = normalizeString(result.stderr);
    throw new Error(
      `${command} ${args.join(" ")} exited with ${result.status}${stderr ? `: ${stderr}` : ""}`,
    );
  }
  return result;
}

function runSyncCommandWithCapture(command, args, options = {}) {
  const result = spawnSync(command, args, {
    cwd: options.cwd,
    encoding: "utf8",
    env: options.env ?? process.env,
    maxBuffer: COMMAND_MAX_BUFFER_BYTES,
    stdio: "pipe",
  });
  if (result.error) {
    throw result.error;
  }
  if (result.status !== 0) {
    const stderr = normalizeString(result.stderr);
    throw new Error(
      `${command} ${args.join(" ")} exited with ${String(result.status)}${stderr ? `: ${stderr}` : ""}`,
    );
  }
  return result;
}

function normalizeCommandResult(result) {
  // Production runners return an object; the string branch only supports
  // test runCommand fakes that return stdout directly.
  if (typeof result === "string") {
    return { stdout: result, stderr: "", status: 0 };
  }
  return {
    stdout: String(result?.stdout ?? ""),
    stderr: String(result?.stderr ?? ""),
    status: result?.status ?? 0,
  };
}

function extractCodesignAuthorities(output) {
  const authorities = [];
  for (const line of String(output ?? "").split(/\r?\n/)) {
    const match = /^\s*Authority=(.*)$/.exec(line);
    if (match) {
      const authority = match[1].trim();
      if (authority) {
        authorities.push(authority);
      }
    }
  }
  return authorities;
}

function findAppBundle(root, appName = APP_NAME, fsOps = fs) {
  const expectedName = `${appName}.app`;
  const expectedPath = path.join(root, expectedName);
  if (isDirectory(expectedPath, fsOps)) {
    return expectedPath;
  }
  const payloadPath = path.join(root, "payload", expectedName);
  if (isDirectory(payloadPath, fsOps)) {
    return payloadPath;
  }
  const matches = findAppBundles(root, fsOps);
  if (matches.length === 1) {
    return matches[0];
  }
  if (matches.length === 0) {
    throw new Error(
      `Update ZIP does not contain ${expectedName}`,
    );
  }
  throw new Error(
    `Update ZIP contains multiple application bundles and no ${expectedName}`,
  );
}

function findAppBundles(root, fsOps = fs, relativePath = "") {
  const directory = relativePath
    ? path.join(root, ...relativePath.split("/"))
    : root;
  let children;
  try {
    children = fsOps.readdirSync(directory, { withFileTypes: true });
  } catch {
    return [];
  }
  const matches = [];
  for (const child of children) {
    const childRelative = relativePath
      ? `${relativePath}/${child.name}`
      : child.name;
    const childPath = path.join(root, ...childRelative.split("/"));
    if (child.name.endsWith(".app") && child.isDirectory()) {
      matches.push(childPath);
      continue;
    }
    if (child.isDirectory()) {
      matches.push(...findAppBundles(root, fsOps, childRelative));
    }
  }
  return matches;
}

function isDirectory(targetPath, fsOps = fs) {
  try {
    return fsOps.lstatSync(targetPath).isDirectory();
  } catch {
    return false;
  }
}

function unpackAndVerifySignature({
  zipPath,
  appName = APP_NAME,
  runCommand,
  fsOps = fs,
  workDir,
  env = process.env,
  expectedAuthority,
  now = () => Date.now(),
} = {}) {
  if (!normalizeString(zipPath)) {
    return typedError("invalid_zip", "Update ZIP path is required");
  }
  const sourceZipPath = path.resolve(zipPath);
  if (!fsOps.existsSync(sourceZipPath)) {
    return typedError("invalid_zip", `Update ZIP does not exist: ${sourceZipPath}`);
  }
  let unpackRoot = null;
  let keepUnpackRoot = false;
  try {
    const baseDir = workDir ? path.resolve(workDir) : os.tmpdir();
    fsOps.mkdirSync(baseDir, { recursive: true, mode: 0o755 });
    cleanupStaleClientUpdateTempDirs({ fsOps, baseDir, now });
    unpackRoot = fsOps.mkdtempSync(
      path.join(baseDir, "morpheus-client-update-unpack-"),
    );
    fsOps.chmodSync(unpackRoot, 0o755);
    let dittoResult;
    try {
      dittoResult = runCommandWithCapture(
        "ditto",
        ["-x", "-k", sourceZipPath, unpackRoot],
        {
          cwd: baseDir,
          env,
          runner: runCommand,
        },
      );
    } catch (error) {
      return typedError("unpack_failed", errorMessage(error));
    }
    const dittoOutput = normalizeCommandResult(dittoResult);
    let appPath;
    try {
      appPath = findAppBundle(unpackRoot, appName, fsOps);
    } catch (error) {
      return typedError("unpack_failed", errorMessage(error));
    }

    const helperAppPath = path.join(
      appPath,
      "Contents",
      "Resources",
      COMPUTER_USE_HELPER_APP_RELATIVE_PATH,
    );
    const detailsRunCommand = (command, args, options = {}) =>
      runCommandWithCapture(command, args, {
        ...options,
        runner: runCommand,
        env,
      });
    // `assertSignedBundle` / `verifyRuntimeBundleWithComputerUseHelper` run
    // codesign --verify --deep --strict and codesign -dvv exactly once, reject
    // ad-hoc/unsigned bundles, and return the -dvv output for authority pinning.
    let combinedDetails;
    let helperCombinedDetails = "";
    try {
      if (isDirectory(helperAppPath, fsOps)) {
        const verified = verifyRuntimeBundleWithComputerUseHelper({
          helperAppPath,
          outerAppPath: appPath,
          cwd: baseDir,
          requireSigned: true,
          runCommand: detailsRunCommand,
        });
        helperCombinedDetails = verified.helperDvvOutput;
        combinedDetails = verified.outerDvvOutput;
      } else {
        combinedDetails = assertSignedBundle({
          appPath,
          cwd: baseDir,
          runCommand: detailsRunCommand,
        });
      }
    } catch (error) {
      const message = errorMessage(error);
      if (/adhoc-signed bundle/i.test(message)) {
        return typedError(
          "adhoc_signature",
          "Update application is ad-hoc signed and cannot be installed",
        );
      }
      if (/without a signing Authority/i.test(message)) {
        return typedError(
          "unsigned_artifact",
          "Update application has no signing Authority",
        );
      }
      return typedError("signature_verification_failed", message);
    }
    const detailsLines = combinedDetails.split(/\r?\n/);
    const flagsLine = detailsLines.find((line) => /\bflags=/.test(line));
    const signatureLine = detailsLines.find((line) =>
      /^\s*Signature=/.test(line),
    );
    const authorities = extractCodesignAuthorities(combinedDetails);
    const requiredAuthority = resolveExpectedAuthority({
      expectedAuthority,
      env,
    });
    const helperAuthorities = extractCodesignAuthorities(helperCombinedDetails);
    if (
      !authorities.some((authority) => authority === requiredAuthority) &&
      !helperAuthorities.some((authority) => authority === requiredAuthority)
    ) {
      return typedError(
        "authority_mismatch",
        `Update application Authority does not match ${requiredAuthority}`,
        {
          authorities,
          helperAuthorities,
          expectedAuthority: requiredAuthority,
        },
      );
    }

    keepUnpackRoot = true;
    return {
      ok: true,
      appPath,
      appName: path.basename(appPath, ".app"),
      unpackRoot,
      tempDir: unpackRoot,
      authorities,
      verification: {
        dittoStdout: dittoOutput.stdout,
        dittoStderr: dittoOutput.stderr,
        signature: signatureLine?.trim() ?? null,
        flags: flagsLine?.trim() ?? null,
      },
    };
  } catch (error) {
    return typedError("unpack_failed", errorMessage(error));
  } finally {
    if (!keepUnpackRoot && unpackRoot) {
      try {
        fsOps.rmSync(unpackRoot, { force: true, recursive: true });
      } catch {}
    }
  }
}

function defaultActivationId(releaseId, timestamp) {
  const digest = crypto
    .createHash("sha256")
    .update(`${releaseId}\0${String(timestamp)}`)
    .digest("hex")
    .slice(0, 16);
  return `capsule-${timestamp}-${digest}`;
}

function normalizeActivationId(value) {
  if (value === undefined || value === null || value === "") {
    return null;
  }
  if (typeof value !== "string") {
    return typedError(
      "invalid_activation_id",
      `Invalid Runtime Capsule activation id: ${String(value)}`,
    );
  }
  const normalized = value.trim();
  if (
    normalized.length === 0 ||
    normalized.length > 96 ||
    !/^[\x00-\x7f]*$/.test(normalized) ||
    normalized === "." ||
    normalized === ".." ||
    !/^[A-Za-z0-9_.-]+$/.test(normalized)
  ) {
    return typedError(
      "invalid_activation_id",
      `Invalid Runtime Capsule activation id: ${String(value)}`,
    );
  }
  return normalized;
}

/// Copy a staged capsule tree into its final location. Electron 37 (Node 22+)
/// always provides `fs.cpSync`, so there is a single copy path; an injected
/// `fsOps` without it is a programming error rather than a fallback trigger.
function copyDirectorySync(source, target, fsOps = fs) {
  if (typeof fsOps.cpSync !== "function") {
    throw new Error("File system operations must provide cpSync");
  }
  fsOps.cpSync(source, target, {
    recursive: true,
    force: false,
    errorOnExist: true,
    dereference: false,
    verbatimSymlinks: true,
  });
}

function assertValidCapsuleRoot(root, { expectedManifest, fsOps = fs } = {}) {
  const manifestPath = path.join(root, CAPSULE_MANIFEST_FILE);
  if (!fsOps.existsSync(manifestPath)) {
    throw new Error(`Runtime Capsule is missing ${CAPSULE_MANIFEST_FILE}`);
  }
  const manifest = JSON.parse(fsOps.readFileSync(manifestPath, "utf8"));
  validateRuntimeCapsuleManifest(manifest);
  if (manifest.target.os !== "darwin" || manifest.target.arch !== "arm64") {
    throw new Error(
      `Runtime Capsule target ${manifest.target.os}/${manifest.target.arch} is not supported on darwin/arm64`,
    );
  }
  if (computeRuntimeCapsuleReleaseId(manifest) !== manifest.releaseId) {
    throw new Error("Runtime Capsule releaseId does not match manifest");
  }
  if (expectedManifest && JSON.stringify(manifest) !== JSON.stringify(expectedManifest)) {
    throw new Error("Runtime Capsule manifest changed during staging");
  }
  const entries = collectRuntimeCapsuleEntries(root, { fsOps });
  if (JSON.stringify(entries) !== JSON.stringify(manifest.entries)) {
    throw new Error(
      "Runtime Capsule files do not match manifest hashes and metadata",
    );
  }
  return manifest;
}

function prepareCapsuleRoot({
  unpackRoot,
  appPath,
  fsOps = fs,
  appName = APP_NAME,
  metadata = {},
} = {}) {
  if (!unpackRoot || !appPath) {
    throw new Error("Update unpack directory and application path are required");
  }
  const normalizedAppPath = path.resolve(appPath);
  const normalizedUnpackRoot = path.resolve(unpackRoot);
  const appBundleName = path.basename(normalizedAppPath);
  const expectedBundleName = `${appName}.app`;
  if (appBundleName !== expectedBundleName) {
    throw new Error(
      `Update application must be named ${expectedBundleName}, received ${appBundleName}`,
    );
  }

  const manifestPath = path.join(normalizedUnpackRoot, CAPSULE_MANIFEST_FILE);
  if (fsOps.existsSync(manifestPath)) {
    const manifest = assertValidCapsuleRoot(normalizedUnpackRoot, { fsOps });
    const relativeAppPath = toPortablePath(
      path.relative(normalizedUnpackRoot, normalizedAppPath),
    );
    const declaredEntry = manifest.entries.find(
      (entry) => entry.path === relativeAppPath,
    );
    if (declaredEntry?.type !== "directory") {
      throw new Error(
        `Runtime Capsule does not declare ${relativeAppPath} as an entry`,
      );
    }
    return {
      root: normalizedUnpackRoot,
      manifest,
      createdCapsule: false,
      appRelativePath: relativeAppPath,
    };
  }

  const normalizeStagingDirectory = (directory) => {
    fsOps.chmodSync(directory, 0o755);
  };
  const normalizeTreeWithoutRoot = (directory) => {
    normalizeRuntimeCapsuleTree(directory, fsOps);
    normalizeStagingDirectory(directory);
  };
  const finalizeCapsule = (root) => {
    const manifest = createRuntimeCapsule(root, {
      arch: "arm64",
      executable: PAYLOAD_EXECUTABLE_RELATIVE_PATH.split(path.sep).join("/"),
      metadata,
      os: "darwin",
      fsOps,
    });
    assertValidCapsuleRoot(root, { expectedManifest: manifest, fsOps });
    return {
      root,
      manifest,
      createdCapsule: true,
      appRelativePath: "payload/" + appBundleName,
    };
  };

  if (path.basename(normalizedUnpackRoot) === appBundleName) {
    const stagedRoot = path.join(
      path.dirname(normalizedUnpackRoot),
      `morpheus-capsule-root-${process.pid}-${crypto.randomUUID()}`,
    );
    fsOps.mkdirSync(stagedRoot, { recursive: false, mode: 0o755 });
    const payloadDir = path.join(stagedRoot, "payload");
    fsOps.mkdirSync(payloadDir, { recursive: true, mode: 0o755 });
    copyDirectorySync(normalizedAppPath, path.join(payloadDir, appBundleName), fsOps);
    normalizeTreeWithoutRoot(stagedRoot);
    return finalizeCapsule(stagedRoot);
  }

  const payloadAppPath = path.join(
    normalizedUnpackRoot,
    "payload",
    appBundleName,
  );
  if (normalizedAppPath === payloadAppPath) {
    const payloadDir = path.join(normalizedUnpackRoot, "payload");
    if (fsOps.readdirSync(payloadDir, { withFileTypes: true }).length !== 1) {
      throw new Error(
        `Update payload directory must contain only ${appBundleName}`,
      );
    }
    normalizeTreeWithoutRoot(normalizedUnpackRoot);
    return finalizeCapsule(normalizedUnpackRoot);
  }

  const appDirectories = fsOps
    .readdirSync(normalizedUnpackRoot, { withFileTypes: true })
    .filter((entry) => entry.isDirectory());
  if (
    appDirectories.length === 1 &&
    appDirectories[0].name === appBundleName &&
    path.dirname(normalizedAppPath) === normalizedUnpackRoot
  ) {
    const payloadDir = path.join(normalizedUnpackRoot, "payload");
    if (fsOps.existsSync(payloadDir)) {
      throw new Error(
        "Update ZIP contains an unexpected payload directory alongside the application",
      );
    }
    fsOps.mkdirSync(payloadDir, { recursive: true, mode: 0o755 });
    const payloadAppPath = path.join(payloadDir, appBundleName);
    fsOps.renameSync(normalizedAppPath, payloadAppPath);
    normalizeTreeWithoutRoot(normalizedUnpackRoot);
    return finalizeCapsule(normalizedUnpackRoot);
  }

  throw new Error(
    `Update ZIP must contain ${CAPSULE_MANIFEST_FILE}, payload/${appBundleName}, or ${appBundleName} at its root`,
  );
}

function toPortablePath(relativePath) {
  const portable = relativePath.split(path.sep).join("/");
  if (
    !portable ||
    portable.startsWith("/") ||
    portable.includes("\\") ||
    portable.split("/").some((part) => part === ".." || part === ".")
  ) {
    throw new Error(`Invalid Capsule relative path: ${relativePath}`);
  }
  return portable;
}

function writeJsonFileAtomic(targetPath, value, fsOps = fs) {
  const temporaryPath = `${targetPath}.${process.pid}.${crypto.randomUUID()}.tmp`;
  fsOps.writeFileSync(
    temporaryPath,
    `${JSON.stringify(value, null, 2)}\n`,
    { encoding: "utf8", mode: 0o600, flag: "wx" },
  );
  try {
    fsOps.renameSync(temporaryPath, targetPath);
  } catch (error) {
    try {
      fsOps.rmSync(temporaryPath, { force: true });
    } catch {}
    throw error;
  }
}

function installClientUpdate({
  zipPath,
  workDir,
  stateRoot,
  env = process.env,
  fsOps = fs,
  runCommand,
  runtimeLauncher,
  expectedAuthority,
  activationId,
  now = () => Date.now(),
  metadata = {},
  appName = APP_NAME,
  launcherPath,
} = {}) {
  if (!normalizeString(zipPath)) {
    return typedError("invalid_zip", "Update ZIP path is required");
  }
  const resolvedStateRoot =
    normalizeString(stateRoot) ??
    normalizeString(runtimeLauncher?.stateRoot) ??
    resolveRuntimeLauncherStateRoot(env);
  const resolvedLauncherPath =
    normalizeString(launcherPath) ?? runtimeLauncher?.launcherPath ?? null;
  const selectCandidate =
    runtimeLauncher?.selectCandidate ??
    (resolvedLauncherPath
      ? (requestPath) =>
          runRuntimeLauncherSelectCandidate(
            resolvedLauncherPath,
            resolvedStateRoot,
            requestPath,
            { env, runCommand },
          )
      : null);
  if (typeof selectCandidate !== "function") {
    return typedError(
      "launcher_unavailable",
      "Runtime Capsule launcher is unavailable",
    );
  }
  const normalizedActivationId = normalizeActivationId(activationId);
  if (
    normalizedActivationId &&
    typeof normalizedActivationId === "object"
  ) {
    return normalizedActivationId;
  }

  let unpacked = null;
  let stagedCapsuleRoot = null;
  let incomingRoot = null;
  // `incomingRoot` is only removed when this call owns it and the launcher did
  // not accept the selection. A valid existing incoming is reused for an
  // idempotent retry; an invalid one is cleared and recreated.
  let incomingCreated = false;
  let incomingSelected = false;
  try {
    unpacked = unpackAndVerifySignature({
      zipPath,
      appName,
      runCommand,
      fsOps,
      workDir,
      env,
      expectedAuthority,
    });
    if (!unpacked.ok) {
      return unpacked;
    }

    const prepared = prepareCapsuleRoot({
      unpackRoot: unpacked.unpackRoot,
      appPath: unpacked.appPath,
      fsOps,
      appName,
      metadata,
    });
    stagedCapsuleRoot = prepared.root;
    const manifest = prepared.manifest;
    const resolvedActivationId =
      normalizedActivationId ??
      defaultActivationId(manifest.releaseId, now());
    const request = {
      schemaVersion: 1,
      activationId: resolvedActivationId,
      target: {
        os: manifest.target.os,
        arch: manifest.target.arch,
      },
    };

    const incomingParent = path.join(resolvedStateRoot, "incoming");
    fsOps.mkdirSync(incomingParent, { recursive: true, mode: 0o755 });
    fsOps.chmodSync(incomingParent, 0o755);
    const temporaryIncoming = path.join(
      incomingParent,
      `.${resolvedActivationId}.${process.pid}.${crypto.randomUUID()}.tmp`,
    );
    incomingRoot = path.join(incomingParent, resolvedActivationId);
    let reuseExistingIncoming = false;
    if (fsOps.existsSync(incomingRoot)) {
      try {
        assertValidCapsuleRoot(incomingRoot, {
          expectedManifest: manifest,
          fsOps,
        });
        reuseExistingIncoming = true;
      } catch {
        try {
          fsOps.rmSync(incomingRoot, { force: true, recursive: true });
        } catch (error) {
          return typedError(
            "incoming_already_exists",
            `Could not clear invalid incoming Runtime Capsule for activation ${resolvedActivationId}: ${errorMessage(error)}`,
            { activationId: resolvedActivationId },
          );
        }
      }
    }
    if (!reuseExistingIncoming) {
      try {
        copyDirectorySync(stagedCapsuleRoot, temporaryIncoming, fsOps);
        if (typeof runCommand !== "function") {
          try {
            runSyncCommandWithCapture(
              "xattr",
              ["-cr", temporaryIncoming],
              { cwd: path.dirname(temporaryIncoming), env },
            );
          } catch {}
        }
        normalizeRuntimeCapsuleTree(temporaryIncoming, fsOps);
        fsOps.chmodSync(temporaryIncoming, 0o755);
        assertValidCapsuleRoot(temporaryIncoming, {
          expectedManifest: manifest,
          fsOps,
        });
        fsOps.renameSync(temporaryIncoming, incomingRoot);
        incomingCreated = true;
      } catch (error) {
        try {
          fsOps.rmSync(temporaryIncoming, { force: true, recursive: true });
        } catch {}
        try {
          if (incomingRoot && fsOps.existsSync(incomingRoot)) {
            fsOps.rmSync(incomingRoot, { force: true, recursive: true });
          }
        } catch {}
        throw error;
      }
    }

    const requestPath = path.join(
      path.dirname(incomingRoot),
      `.select-candidate-${resolvedActivationId}-${process.pid}-${crypto.randomUUID()}.json`,
    );
    let selection;
    try {
      writeJsonFileAtomic(requestPath, request, fsOps);
      selection = selectCandidate(requestPath);
    } catch (error) {
      return typedError(
        "select_candidate_failed",
        errorMessage(error),
        { activationId: resolvedActivationId },
      );
    } finally {
      try {
        fsOps.rmSync(requestPath, { force: true });
      } catch {}
    }
    const selected = selection?.result ?? selection;
    if (selected?.ok === false) {
      return typedError(
        "select_candidate_failed",
        normalizeString(selected?.error?.message) ??
          normalizeString(selected?.error) ??
          "Runtime Capsule selection failed",
        { activationId: resolvedActivationId },
      );
    }
    if (
      !selected ||
      typeof selected !== "object" ||
      typeof selected.activationId !== "string" ||
      selected.activationId.trim().length === 0 ||
      typeof selected.releaseId !== "string" ||
      selected.releaseId.trim().length === 0 ||
      !selected.control ||
      typeof selected.control !== "object"
    ) {
      return typedError(
        "select_candidate_failed",
        "Runtime launcher select-candidate did not return a typed selection result",
        { activationId: resolvedActivationId },
      );
    }
    if (selected.activationId !== resolvedActivationId) {
      return typedError(
        "select_candidate_failed",
        `Runtime launcher selected ${selected.activationId} instead of ${resolvedActivationId}`,
        { activationId: resolvedActivationId, selectedActivationId: selected.activationId },
      );
    }
    incomingSelected = true;
    return {
      ok: true,
      activationId: resolvedActivationId,
      releaseId: manifest.releaseId,
      incomingRoot,
      request,
      selected,
      restartRequired: true,
      restartSuggested: true,
      authorities: unpacked.authorities,
    };
  } catch (error) {
    return typedError("install_failed", errorMessage(error));
  } finally {
    if (unpacked?.tempDir) {
      try {
        fsOps.rmSync(unpacked.tempDir, { force: true, recursive: true });
      } catch {}
    }
    if (stagedCapsuleRoot && stagedCapsuleRoot !== unpacked?.unpackRoot) {
      try {
        fsOps.rmSync(stagedCapsuleRoot, { force: true, recursive: true });
      } catch {}
    }
    if (incomingRoot && incomingCreated && !incomingSelected) {
      try {
        fsOps.rmSync(incomingRoot, { force: true, recursive: true });
      } catch {}
    }
  }
}

function runRuntimeLauncherSelectCandidate(
  launcherPath,
  stateRoot,
  requestPath,
  { env = process.env, runCommand } = {},
) {
  const result = runCommandWithCapture(
    launcherPath,
    [
      "--state-root",
      stateRoot,
      "select-candidate",
      "--request",
      requestPath,
    ],
    {
      cwd: path.dirname(stateRoot),
      env,
      runner: runCommand,
    },
  );
  const output = normalizeCommandResult(result);
  const parsed = JSON.parse(output.stdout.trim() || "null");
  if (!parsed?.ok) {
    throw new Error(
      normalizeString(parsed?.error?.message) ??
        normalizeString(parsed?.error) ??
        normalizeString(output.stderr) ??
        "Runtime launcher select-candidate failed",
    );
  }
  return parsed.result ?? parsed;
}

function createClientUpdateService({
  env = process.env,
  settings = null,
  currentVersion,
  feedUrl,
  fetchImpl = globalThis.fetch,
  fsOps = fs,
  runCommand,
  runtimeLauncher,
  stateRoot,
  workDir,
  launcherPath,
  now = () => Date.now(),
  expectedAuthority,
} = {}) {
  const resolvedStateRoot =
    normalizeString(stateRoot) ??
    runtimeLauncher?.stateRoot ??
    resolveRuntimeLauncherStateRoot(env);

  return {
    check: (options = {}) =>
      checkForUpdate({
        currentVersion: options.currentVersion ?? currentVersion,
        feedUrl: options.feedUrl ?? feedUrl,
        fetchImpl: options.fetchImpl ?? fetchImpl,
        feedTimeoutMs: options.feedTimeoutMs,
        now: options.now ?? now,
        env: options.env ?? env,
        settings: options.settings ?? settings,
        enabled: options.enabled,
        defaultFeedUrl: options.defaultFeedUrl,
      }),
    download: (options = {}) =>
      downloadAndVerify({
        zipUrl: options.zipUrl,
        sha512: options.sha512,
        size: options.size,
        workDir: options.workDir ?? workDir,
        fetchImpl: options.fetchImpl ?? fetchImpl,
        downloadTimeoutMs: options.downloadTimeoutMs,
        fsOps: options.fsOps ?? fsOps,
      }),
    install: (options = {}) =>
      installClientUpdate({
        zipPath: options.zipPath,
        workDir: options.workDir ?? workDir,
        stateRoot: options.stateRoot ?? resolvedStateRoot,
        env: options.env ?? env,
        fsOps: options.fsOps ?? fsOps,
        runCommand: options.runCommand ?? runCommand,
        runtimeLauncher: options.runtimeLauncher ?? runtimeLauncher,
        expectedAuthority: options.expectedAuthority ?? expectedAuthority,
        activationId: options.activationId,
        now: options.now ?? now,
        metadata: options.metadata,
        appName: options.appName,
        launcherPath: options.launcherPath ?? launcherPath,
      }),
  };
}

// Only `createClientUpdateService` is consumed by production (main.cjs); the
// remaining exports are the test contract used by clientUpdateFeed.test.cjs
// and upload-client-release-to-tos.test.cjs.
module.exports = {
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
};
