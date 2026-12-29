// Electron main-process implementation of cloud access (T69-32 step 3).
//
// One module owns the desktop cloud implementation: the console HTTP primitives,
// the instance catalog API, the loopback sign-in + connect ticket and the
// assembled `createCloudProvider`. The historical `cloudControlHttp.cjs`,
// `cloudAgentControl.cjs` and `cloudAuth.cjs` modules were merged here (T69-68);
// callers and tests use this module directly. Replacing the cloud implementation
// (single center -> many agent hosts) happens here.

"use strict";

const { errorMessage } = require("../errorMessage.cjs");
const { trimmed, typedError } = require("../textNormalize.cjs");
const { resolveMorpheusHome } = require("../morpheusHome.cjs");
const fs = require("node:fs");
const path = require("node:path");

// --- Console HTTP primitives (previously cloudControlHttp.cjs) ---

const SESSION_COOKIE_NAME = "morpheus_session";
const DEFAULT_TIMEOUT_MS = 20_000;
const SESSION_REFRESH_SKEW_MS = 5 * 60 * 1000;
const SESSION_REFRESH_MIN_MS = 30 * 1000;
const CONTROL_TIMEOUT_MESSAGE = "control service did not respond in time";
const CONTROL_URL_ERROR_MESSAGE =
  "control service URL must be an http(s) URL without credentials, query parameters or a fragment";

/// Validates a configured control service URL: http/https only, with a host and
/// optional path, and never userinfo, query parameters or a fragment. The
/// returned error never echoes the configured URL (it may carry credentials).
/// Mirrors the `host_browser_http_server` URL checks in `mcp_config.rs`.
function validateControlUrl(rawUrl) {
  const url = trimmed(rawUrl);
  if (!url) {
    return typedError("not_configured", "control service is not configured");
  }
  let parsed;
  try {
    parsed = new URL(url);
  } catch {
    return typedError("invalid_config", CONTROL_URL_ERROR_MESSAGE);
  }
  const invalid =
    (parsed.protocol !== "http:" && parsed.protocol !== "https:") ||
    !parsed.hostname ||
    parsed.username !== "" ||
    parsed.password !== "" ||
    parsed.search !== "" ||
    parsed.hash !== "" ||
    /[?#]/.test(url);
  if (invalid) {
    return typedError("invalid_config", CONTROL_URL_ERROR_MESSAGE);
  }
  return { ok: true, url };
}

function controlWebBaseFromValidatedUrl(url) {
  let base = url;
  base = base.replace(/\/+$/, "");
  if (base.endsWith("/mcp")) {
    base = base.slice(0, -"/mcp".length).replace(/\/+$/, "");
  }
  return base;
}

/// Strips the `/mcp` MCP suffix so the same configured control URL can address
/// the web routes (`/api/auth/client/start`, `/api/instances/{id}/connect`).
function controlWebBase(rawUrl) {
  const validated = validateControlUrl(rawUrl);
  return validated.ok ? controlWebBaseFromValidatedUrl(validated.url) : "";
}

/// Turns a resolved control config into the web base URL, or a typed error
/// when the config is absent/invalid (`!config.ok`, or an empty base). The
/// resolver normally supplies the production default, so this is a defensive
/// guard for callers that pass an explicit config. Shared by `cloudAuth.login`
/// and `requestControlJson` so both report the same typed failure.
function resolveControlWebBase(config) {
  if (!config) {
    return typedError("not_configured", "control service is not configured");
  }
  if (!config.ok) {
    return typedError(config.code, config.message ?? "control service is not configured", {
      ...(config.missing ? { missing: config.missing } : {}),
      ...(config.path ? { path: config.path } : {}),
    });
  }
  const validated = validateControlUrl(config.url);
  if (!validated.ok) {
    return validated;
  }
  const base = controlWebBaseFromValidatedUrl(validated.url);
  return base || typedError("not_configured", "control service is not configured");
}

/// Redacts credentials from URL-like text before it can reach a message:
/// - `scheme://user:pass@host` userinfo (the host is kept);
/// - `key=value` pairs for token-ish keys after `?`, `&` or `#` (or at the
///   start of the text). `wsUrl` carries the user's ByteCloud JWT in
///   `?jwt_token=`, and a fragment may carry the same shape.
const SECRET_PAIR_PATTERN =
  /((?:^|[?&#])(?:jwt_token|ticket|token|session|api_key|apikey|access_token|refresh_token|password|secret)=)[^&\s"'`#]+/gi;
function redactUrls(text) {
  return String(text ?? "")
    .replace(
      /\b([a-z][a-z0-9+.-]*:\/\/)[^\s"'`/@]+@/gi,
      "$1<redacted>@",
    )
    .replace(SECRET_PAIR_PATTERN, "$1<redacted>");
}

/// Calls one console HTTP endpoint with the signed-in control session cookie.
/// The cookie never leaves this process and never appears in a typed error.
async function requestControlJson(pathname, options = {}) {
  const env = options.env ?? process.env;
  const fetchImpl = options.fetchImpl ?? fetch;
  const timeoutMs = options.timeoutMs ?? DEFAULT_TIMEOUT_MS;
  const session = options.session ?? "";
  if (!session) {
    return typedError("login_required", "Sign in to the cloud service first.");
  }
  const config = options.config ?? options.resolveConfig?.(env);
  const base = resolveControlWebBase(config);
  if (typeof base !== "string") {
    return base;
  }
  const controller = new AbortController();
  // The timeout covers the whole exchange, not just the response headers: a
  // proxy can deliver 200 headers and then stall the body forever. The same
  // deadline races both fetch() and response.json(), and the AbortController
  // stays armed until the body has been read.
  let timedOut = false;
  let rejectDeadline;
  const deadline = new Promise((_resolve, reject) => {
    rejectDeadline = reject;
  });
  // Prevent an unhandled rejection when the request finishes before the timer.
  deadline.catch(() => {});
  const timer = setTimeout(() => {
    timedOut = true;
    controller.abort();
    const error = new Error(CONTROL_TIMEOUT_MESSAGE);
    error.name = "AbortError";
    rejectDeadline(error);
  }, timeoutMs);
  const timeoutFailure = () =>
    typedError("timeout", CONTROL_TIMEOUT_MESSAGE);
  try {
    let response;
    try {
      response = await Promise.race([
        fetchImpl(`${base}${pathname}`, {
          method: options.method ?? "GET",
          headers: {
            Accept: "application/json",
            ...(options.body !== undefined
              ? { "Content-Type": "application/json" }
              : {}),
            Cookie: `${SESSION_COOKIE_NAME}=${session}`,
          },
          ...(options.body !== undefined ? { body: JSON.stringify(options.body) } : {}),
          signal: controller.signal,
        }),
        deadline,
      ]);
    } catch (error) {
      if (timedOut || error?.name === "AbortError") {
        return timeoutFailure();
      }
      return typedError("unreachable", "Could not reach the control service");
    }
    let body = null;
    try {
      body = await Promise.race([response.json(), deadline]);
    } catch (error) {
      if (timedOut || error?.name === "AbortError") {
        return timeoutFailure();
      }
      // A malformed body is not fatal: status handling still runs below.
      body = null;
    }
    if (response.status === 401) {
      return typedError(
        "login_required",
        "Cloud sign-in is required or has expired. Sign in again.",
        { status: 401 },
      );
    }
    if (!response.ok) {
      return typedError(
        (body && typeof body.code === "string" && body.code) || options.defaultErrorCode || "http_error",
        redactUrls(
          (body && typeof body.message === "string" && body.message) ||
            `control service returned HTTP ${response.status}`,
        ),
        { status: response.status },
      );
    }
    return { ok: true, body };
  } finally {
    clearTimeout(timer);
  }
}

// --- Instance catalog API (previously cloudAgentControl.cjs) ---
//
// Desktop cloud-agent control API backed by the central control service's
// console HTTP routes (`/api/*`) with the signed-in `morpheus_session` cookie.
//
// The renderer never talks to the control service directly: it asks this
// module for typed facts, and every failure is a typed result, never a thrown
// error, so the UI can show "capability not available yet" instead of inventing
// data. The session cookie is sent only as a request header and never appears
// in typed errors or logs. The production control service is the default when
// neither the environment nor `cloud-control.json` configures another URL.


// Creating and rebuilding an instance are asynchronous on the control service:
// POST /api/instances and POST /api/instances/{id}/resume answer 202 with a
// pending row immediately and the sandbox is provisioned or rebuilt in the
// background, so both use the default HTTP budget. Callers poll
// GET /api/instances/{id} until the row leaves pending.
const DEFAULT_MCP_PATH = "/mcp";
const CONTROL_CONFIG_FILE = "cloud-control.json";
/// Production control service used when neither the environment nor
/// `$MORPHEUS_HOME/cloud-control.json` supplies a URL.
const DEFAULT_CONTROL_URL = "https://sia-workflow.byted.org/morpheus";
const DEFAULT_CONTROL_MCP_URL = `${DEFAULT_CONTROL_URL}${DEFAULT_MCP_PATH}`;
/// The single-server host every deployment has (matches the control plane's
/// `DEFAULT_SERVER_ID`). Returned by `listServers` when the registry has no
/// rows or the request fails.
const DEFAULT_SERVER_DESCRIPTOR = {
  serverId: "default",
  endpoint: "",
  region: null,
  capacity: null,
  capabilities: [],
  status: "online",
};

function readSecret(env, name) {
  const fileVar = `${name}_FILE`;
  const filePath = trimmed(env[fileVar]);
  if (filePath) {
    try {
      return fs.readFileSync(filePath, "utf8").trim();
    } catch {
      return "";
    }
  }
  return trimmed(env[name]);
}

function requireTrimmedId(value, code, message) {
  const id = trimmed(value);
  return id ? { ok: true, id } : typedError(code, message);
}

/// Normalizes the configured control endpoint to include the MCP suffix. The
/// web routes strip it again in `cloudControlHttp.controlWebBase`, so the same
/// `cloud-control.json` value works for both surfaces.
function controlMcpUrl(rawUrl) {
  if (!trimmed(rawUrl)) {
    return { ok: true, url: "" };
  }
  // Reject credentials, query strings and fragments before any normalization:
  // appending `/mcp` after a query/fragment would hide the injected tail. The
  // typed error never echoes the configured URL.
  const validated = validateControlUrl(rawUrl);
  if (!validated.ok) {
    return validated;
  }
  const withoutSlash = validated.url.replace(/\/+$/, "");
  if (withoutSlash.endsWith(DEFAULT_MCP_PATH)) {
    return { ok: true, url: withoutSlash };
  }
  return { ok: true, url: `${withoutSlash}${DEFAULT_MCP_PATH}` };
}

function controlConfigPath(env = process.env) {
  return path.join(resolveMorpheusHome(env), CONTROL_CONFIG_FILE);
}

/// Reads the optional on-disk config. Returns `{}` when the file is absent and
/// a typed error when it exists but cannot be used. The api key is never echoed
/// into the message.
function readConfigFile(configPath) {
  let raw;
  try {
    raw = fs.readFileSync(configPath, "utf8");
  } catch (error) {
    if (error && error.code === "ENOENT") {
      return { found: false };
    }
    return {
      error: typedError(
        "invalid_config",
        `cannot read control service config at ${configPath}`,
        { path: configPath },
      ),
    };
  }
  let parsed;
  try {
    parsed = JSON.parse(raw);
  } catch {
    return {
      error: typedError(
        "invalid_config",
        `control service config at ${configPath} is not valid JSON`,
        { path: configPath },
      ),
    };
  }
  if (!parsed || typeof parsed !== "object" || Array.isArray(parsed)) {
    return {
      error: typedError(
        "invalid_config",
        `control service config at ${configPath} must be a JSON object`,
        { path: configPath },
      ),
    };
  }
  return {
    found: true,
    url: trimmed(parsed.url),
    apiKey: trimmed(parsed.apiKey),
  };
}

/// Resolves the control endpoint from the environment first, then
/// `$MORPHEUS_HOME/cloud-control.json`, then the built-in production default.
/// An explicitly configured URL always wins; an unreadable or malformed config
/// file is still reported as `invalid_config` instead of being hidden by the
/// default. The console `/api` routes authenticate with the session cookie, so
/// an API key is optional here; it is only kept when present for older `/mcp`
/// configurations.
function resolveControlConfig(env = process.env) {
  const normalizedEnvUrl = controlMcpUrl(env.MORPHEUS_CONTROL_URL);
  if (!normalizedEnvUrl.ok) {
    return normalizedEnvUrl;
  }
  const envUrl = normalizedEnvUrl.url;
  const envApiKey = readSecret(env, "MORPHEUS_CONTROL_API_KEY");
  let url = envUrl;
  let apiKey = envApiKey;
  let configPath = null;

  // Only touch the file when the environment does not fully configure us, so
  // an env override (CI/dev) is never affected by a stale file.
  // The console `/api` routes authenticate with the session cookie, so an env
  // URL alone is a complete configuration: a broken/stale config file must
  // not turn it into `invalid_config`. We still read a valid file to fill in
  // an optional apiKey.
  if (!url || !apiKey) {
    configPath = controlConfigPath(env);
    const file = readConfigFile(configPath);
    if (file.error) {
      if (!url) {
        return file.error;
      }
      console.warn(
        `[cloud] ignoring control service config at ${configPath}: ${file.error.code}`,
      );
    } else if (file.found) {
      if (!url) {
        // An explicitly configured URL always wins: an invalid one is a typed
        // error instead of silently falling back to the production default.
        const normalizedFileUrl = controlMcpUrl(file.url);
        if (!normalizedFileUrl.ok) {
          return normalizedFileUrl;
        }
        url = normalizedFileUrl.url;
      }
      if (!apiKey) {
        apiKey = file.apiKey;
      }
    }
  }

  if (!url) {
    url = DEFAULT_CONTROL_MCP_URL;
  }
  return { ok: true, url, ...(apiKey ? { apiKey } : {}) };
}

/// Calls one console HTTP endpoint with the signed-in control session cookie.
/// The cookie never leaves this process and never appears in a typed error.
async function callControlHttp(pathname, options = {}) {
  const response = await requestControlJson(pathname, {
    ...options,
    resolveConfig: resolveControlConfig,
  });
  return response.ok ? { ok: true, data: response.body } : response;
}

function createCloudAgentApi(options = {}) {
  const env = options.env ?? process.env;
  const getSession = options.getSession ?? (() => "");
  const refreshSession = options.refreshSession;

  async function call(pathname, callOptions = {}, retryOnLoginRequired = true) {
    const sessionUsed = getSession();
    const response = await callControlHttp(pathname, {
      env,
      fetchImpl: options.fetchImpl,
      config: options.config,
      session: sessionUsed,
      timeoutMs: options.timeoutMs,
      ...callOptions,
    });
    if (response.ok || response.code !== "login_required" || !retryOnLoginRequired) {
      return response;
    }
    if (typeof refreshSession !== "function") {
      return response;
    }
    let refreshed;
    try {
      refreshed = await refreshSession(sessionUsed);
    } catch {
      return response;
    }
    if (!refreshed?.ok) {
      return refreshed || response;
    }
    return call(pathname, callOptions, false);
  }

  return {
    listInstances: async () => {
      const response = await call("/api/instances");
      if (!response.ok) {
        return response;
      }
      return { ok: true, structured: response.data, content: [] };
    },
    // TRAE builtin model catalog served by the control service's model proxy
    // (GET /api/model-proxy/v1/models). The response body is passed through
    // verbatim: this process only handles HTTP and typed ok/error results; the
    // renderer bridge owns the single catalog normalization layer.
    listBuiltinModels: async () => {
      const response = await call("/api/model-proxy/v1/models");
      if (!response.ok) {
        return response;
      }
      return { ok: true, structured: response.data, content: [] };
    },
    // Agent host directory (GET /api/servers, T69-32 step 5). A single-server
    // deployment gets one synthesized `default` row from the center; a failed
    // request degrades to the same fallback so the renderer never sees an empty
    // host list.
    listServers: async () => {
      const response = await call("/api/servers");
      if (!response.ok) {
        return { ok: true, structured: { servers: [DEFAULT_SERVER_DESCRIPTOR] }, content: [] };
      }
      const data = response.data ?? {};
      const servers = Array.isArray(data.servers) ? data.servers : [];
      return {
        ok: true,
        structured: { servers: servers.length > 0 ? servers : [DEFAULT_SERVER_DESCRIPTOR] },
        content: [],
      };
    },
    spawnInstance: async (input) => {
      const botSetupId = trimmed(input?.botSetupId);
      const builtinModel = trimmed(input?.builtinModel);
      const reasoningEffort = trimmed(input?.reasoningEffort);
      const contextWindow =
        typeof input?.contextWindow === "number" &&
        Number.isFinite(input.contextWindow) &&
        input.contextWindow > 0
          ? input.contextWindow
          : null;
      const response = await call("/api/instances", {
        method: "POST",
        body: {
          name: trimmed(input?.name),
          description: trimmed(input?.description),
          ...(botSetupId ? { botSetupId, newBot: true } : {}),
          ...(builtinModel ? { builtinModel } : {}),
          ...(reasoningEffort ? { reasoningEffort } : {}),
          ...(contextWindow !== null ? { contextWindow } : {}),
        },
      });
      if (!response.ok) {
        return response;
      }
      const data = response.data ?? {};
      if (data.ok === false) {
        return typedError(
          trimmed(data.code) || "bind_failed",
          trimmed(data.message) || "bot binding failed",
          {
            threadId: trimmed(data.threadId) || undefined,
            stage: trimmed(data.stage) || "bind",
          },
        );
      }
      const threadId = trimmed(data.threadId);
      if (!threadId) {
        return typedError("invalid_response", "control service returned no threadId");
      }
      // 202 { ok, threadId, status: "pending" } is the async spawn contract:
      // the sandbox is still provisioning and the caller polls getInstance
      // until the row leaves pending. A legacy synchronous response carries no
      // status and means the instance is already running.
      return {
        ok: true,
        structured: {
          threadId,
          status: trimmed(data.status) || "running",
        },
        content: [],
      };
    },
    // Reads one instance row (GET /api/instances/{id}). Used to poll a pending
    // spawn until the control service reports running or failed. While the
    // spawn is pending `threadId` is the placeholder spawn id; once running it
    // is the real sandbox thread id.
    getInstance: async (threadId) => {
      const required = requireTrimmedId(
        threadId,
        "invalid_thread_id",
        "A thread id is required.",
      );
      if (!required.ok) {
        return required;
      }
      const { id } = required;
      const response = await call(`/api/instances/${encodeURIComponent(id)}`);
      if (!response.ok) {
        return response;
      }
      return { ok: true, structured: response.data ?? {}, content: [] };
    },
    startBotSetup: async (name) => {
      const response = await call("/api/bots/new", {
        method: "POST",
        body: { ...(trimmed(name) ? { name: trimmed(name) } : {}) },
      });
      if (!response.ok) {
        return response;
      }
      const setupId = trimmed(response.data?.setupId);
      const url = trimmed(response.data?.url);
      if (!setupId || !url) {
        return typedError("invalid_response", "control service returned no bot setup");
      }
      return { ok: true, structured: { setupId, url }, content: [] };
    },
    pollBotSetup: async (setupId) => {
      const required = requireTrimmedId(
        setupId,
        "invalid_setup_id",
        "A bot setup id is required.",
      );
      if (!required.ok) {
        return required;
      }
      const { id } = required;
      const response = await call(`/api/bots/new/${encodeURIComponent(id)}`);
      if (!response.ok) {
        return response;
      }
      return {
        ok: true,
        structured: response.data ?? {},
        content: [],
      };
    },
    // Deletes one cloud instance through the control service's protected
    // console route. The session cookie is the only credential: the service
    // enforces ownership (404 for another owner's instance, 401 when signed
    // out) and the delete is idempotent for a missing instance.
    deleteInstance: async (threadId) => {
      const required = requireTrimmedId(
        threadId,
        "invalid_thread_id",
        "A thread id is required.",
      );
      if (!required.ok) {
        return required;
      }
      const { id } = required;
      const response = await call(
        `/api/instances/${encodeURIComponent(id)}`,
        { method: "DELETE" },
      );
      if (!response.ok) {
        return response;
      }
      const data = response.data ?? {};
      return {
        ok: true,
        structured: {
          ok: true,
          threadId: trimmed(data.threadId) || id,
        },
        content: [],
      };
    },
    // Explicitly rebuilds the sandbox for an existing (stopped) cloud thread
    // through the control service's owner-checked console route. The user
    // triggers this; the client never auto-resumes (sandbox quota).
    resumeInstance: async (threadId) => {
      const required = requireTrimmedId(
        threadId,
        "invalid_thread_id",
        "A thread id is required.",
      );
      if (!required.ok) {
        return required;
      }
      const { id } = required;
      const response = await call(
        `/api/instances/${encodeURIComponent(id)}/resume`,
        { method: "POST" },
      );
      if (!response.ok) {
        return response;
      }
      const data = response.data ?? {};
      if (data.ok === false) {
        return typedError(
          trimmed(data.code) || "resume_failed",
          trimmed(data.message) || "could not resume the cloud instance",
          { threadId: trimmed(data.threadId) || id },
        );
      }
      return {
        ok: true,
        structured: {
          ok: true,
          threadId: trimmed(data.threadId) || id,
          status: trimmed(data.status),
        },
        content: [],
      };
    },
    // Cloud task board: the control service owns the per-project board and
    // filters the snapshot to the calling instance's thread (own tasks plus,
    // for the project root thread, pre-scope history). The renderer gets the
    // exact `{ok, version, projectPath, tasks}` snapshot shape it already uses
    // for the local board.
    projectTasksSnapshot: async (threadId) => {
      const required = requireTrimmedId(
        threadId,
        "invalid_thread_id",
        "A thread id is required.",
      );
      if (!required.ok) {
        return required;
      }
      const { id } = required;
      const response = await call(
        `/api/instances/${encodeURIComponent(id)}/project-tasks`,
      );
      if (!response.ok) {
        return response;
      }
      const data = response.data ?? {};
      if (data.ok === false) {
        return typedError(
          trimmed(data.code) || "project_tasks_failed",
          trimmed(data.message) || "could not read the project task board",
        );
      }
      return { ok: true, structured: data, content: [] };
    },
    projectTasksCreate: async (threadId, payload) => {
      const required = requireTrimmedId(
        threadId,
        "invalid_thread_id",
        "A thread id is required.",
      );
      if (!required.ok) {
        return required;
      }
      const { id } = required;
      const response = await call(
        `/api/instances/${encodeURIComponent(id)}/project-tasks`,
        {
          method: "POST",
          body: {
            title: trimmed(payload?.title),
            description: trimmed(payload?.description),
            idempotencyKey: trimmed(payload?.idempotencyKey),
          },
        },
      );
      if (!response.ok) {
        return response;
      }
      const data = response.data ?? {};
      if (data.ok === false) {
        return typedError(
          trimmed(data.code) || "project_tasks_failed",
          trimmed(data.message) || "could not create the task",
        );
      }
      return { ok: true, structured: data, content: [] };
    },
  };
}

// --- Sign-in and connect ticket (previously cloudAuth.cjs) ---
//
// Desktop client sign-in for the central control service, plus the HTTP calls
// that need the resulting console session.
//
// The browser finishes the ByteCloud SSO round trip on the control service and
// is redirected back to a one-shot loopback listener owned by this process:
//
//   GET <controlBase>/api/auth/client/start?port=<loopback port>&nonce=<random>
//   -> 302 http://127.0.0.1:<port>/callback?state=<nonce>&session=<cookie>&username=<user>
//
// The session value is a bearer-equivalent console cookie. It is stored only in
// `$MORPHEUS_HOME/cloud-login.json` (0600) and never logged, echoed in typed
// errors, or returned to the renderer.


const crypto = require("node:crypto");
const http = require("node:http");


const LOGIN_FILE_NAME = "cloud-login.json";
const DEFAULT_LOGIN_TIMEOUT_MS = 3 * 60_000;
const DEFAULT_CONNECT_TIMEOUT_MS = DEFAULT_TIMEOUT_MS;

/// Parses the expiry (seconds since the Unix epoch) out of a signed
/// `v1.<payload>.<mac>` session value. The payload is base64url of
/// `username|expiry`. Anything that is not a well-formed v1 session (including
/// test placeholders like `session-cookie`) yields `null`, which callers treat
/// as "no local expiry to enforce".
function sessionExpirySeconds(sessionValue) {
  const parts = sessionValue.split(".");
  if (parts.length !== 3 || parts[0] !== "v1") {
    return null;
  }
  let payload;
  try {
    payload = Buffer.from(parts[1], "base64url").toString("utf8");
  } catch {
    return null;
  }
  const separator = payload.lastIndexOf("|");
  if (separator < 0) {
    return null;
  }
  const expiry = Number(payload.slice(separator + 1));
  if (!Number.isFinite(expiry) || expiry <= 0) {
    return null;
  }
  return expiry;
}

/// `$MORPHEUS_HOME/cloud-login.json`, mirroring `controlConfigPath`.
function cloudLoginPath(env = process.env) {
  return path.join(resolveMorpheusHome(env), LOGIN_FILE_NAME);
}

function writeLoginFile(filePath, record) {
  fs.mkdirSync(path.dirname(filePath), { recursive: true });
  const temp = `${filePath}.${process.pid}.tmp`;
  try {
    fs.writeFileSync(temp, `${JSON.stringify(record, null, 2)}\n`, { mode: 0o600 });
    try {
      fs.chmodSync(temp, 0o600);
    } catch {
      // Best effort on filesystems without POSIX modes.
    }
    fs.renameSync(temp, filePath);
    try {
      fs.chmodSync(filePath, 0o600);
    } catch {
      // Best effort; the temp file already carried 0600.
    }
  } catch (error) {
    try {
      fs.unlinkSync(temp);
    } catch {
      // The original error is what matters.
    }
    throw error;
  }
}

function createCloudAuth(options = {}) {
  const env = options.env ?? process.env;
  const openExternal = options.openExternal;
  const httpImpl = options.http ?? http;
  const timeoutMs = options.timeoutMs ?? DEFAULT_LOGIN_TIMEOUT_MS;
  const now = options.now ?? (() => Date.now());
  const loginPath = options.loginPath ?? cloudLoginPath(env);
  const fetchImpl = options.fetchImpl ?? fetch;
  const refreshTimeoutMs = options.refreshTimeoutMs ?? DEFAULT_TIMEOUT_MS;
  let refreshInFlight = null;
  let authInvalidated = false;

  function readStoredLogin() {
    let raw;
    try {
      raw = fs.readFileSync(loginPath, "utf8");
    } catch (error) {
      if (error && error.code === "ENOENT") {
        return typedError("not_logged_in", "Not signed in to the control service.");
      }
      return typedError("invalid_login_file", "Could not read the cloud login file.");
    }
    let parsed;
    try {
      parsed = JSON.parse(raw);
    } catch {
      return typedError("invalid_login_file", "The cloud login file is not valid JSON.");
    }
    const sessionValue = trimmed(parsed?.session);
    if (!sessionValue) {
      return typedError("invalid_login_file", "The cloud login file has no session.");
    }
    return {
      ok: true,
      username: trimmed(parsed?.username) || null,
      session: sessionValue,
      url: trimmed(parsed?.url) || null,
      savedAt: trimmed(parsed?.savedAt) || null,
    };
  }

  function session() {
    const stored = readStoredLogin();
    if (!stored.ok) {
      return stored;
    }
    if (authInvalidated) {
      return typedError(
        "login_required",
        "Cloud sign-in has expired. Sign in again.",
      );
    }
    const expirySeconds = sessionExpirySeconds(stored.session);
    if (expirySeconds !== null && now() >= expirySeconds * 1000) {
      return typedError(
        "login_required",
        "Cloud sign-in has expired. Sign in again.",
      );
    }
    return {
      ok: true,
      username: stored.username,
      session: stored.session,
    };
  }

  function sessionExpiresSoon(stored, skewMs = SESSION_REFRESH_SKEW_MS) {
    const expirySeconds = sessionExpirySeconds(stored.session);
    return expirySeconds !== null && now() >= expirySeconds * 1000 - skewMs;
  }

  function nextRefreshDelayMs(stored) {
    const expirySeconds = sessionExpirySeconds(stored.session);
    if (expirySeconds === null) {
      return 60 * 60 * 1000;
    }
    const remaining = expirySeconds * 1000 - now();
    return Math.max(
      SESSION_REFRESH_MIN_MS,
      Math.min(remaining - SESSION_REFRESH_SKEW_MS, 60 * 60 * 1000),
    );
  }

  async function performRefresh(stored) {
    const config = resolveControlConfig(env);
    const base = resolveControlWebBase(config);
    if (typeof base !== "string") {
      return base;
    }
    const response = await requestControlJson("/api/auth/client/refresh", {
      env,
      fetchImpl,
      config,
      session: stored.session,
      timeoutMs: refreshTimeoutMs,
      method: "POST",
      defaultErrorCode: "refresh_failed",
    });
    if (!response.ok) {
      if (response.code === "login_required" || response.code === "refresh_failed") {
        authInvalidated = true;
        return typedError(
          "login_required",
          "Cloud sign-in has expired. Sign in again.",
          { reason: response.code },
        );
      }
      return typedError(
        response.code || "refresh_unavailable",
        response.message || "Cloud session refresh is temporarily unavailable.",
      );
    }
    const body = response.body ?? {};
    const refreshedSession = trimmed(body.session);
    const refreshedUsername = trimmed(body.username) || stored.username;
    if (!refreshedSession || !refreshedUsername) {
      return typedError("invalid_response", "control service returned no refreshed session.");
    }
    const current = readStoredLogin();
    if (!current.ok) {
      return typedError("login_required", "Cloud sign-in is required. Sign in again.");
    }
    if (current.session !== stored.session) {
      return { ok: true, username: current.username, session: current.session };
    }
    authInvalidated = false;
    try {
      writeLoginFile(loginPath, {
        url: base,
        username: refreshedUsername,
        session: refreshedSession,
        savedAt: new Date(now()).toISOString(),
      });
    } catch {
      return typedError("write_failed", "Could not save the refreshed cloud login.");
    }
    return {
      ok: true,
      username: refreshedUsername,
      session: refreshedSession,
    };
  }

  async function refreshSession(expectedSession) {
    const stored = readStoredLogin();
    if (!stored.ok) {
      return stored.code === "not_logged_in"
        ? typedError("login_required", "Cloud sign-in is required. Sign in again.")
        : stored;
    }
    if (expectedSession && stored.session !== expectedSession) {
      return { ok: true, username: stored.username, session: stored.session };
    }
    if (refreshInFlight) {
      return refreshInFlight;
    }
    const pending = performRefresh(stored).finally(() => {
      if (refreshInFlight === pending) {
        refreshInFlight = null;
      }
    });
    refreshInFlight = pending;
    return pending;
  }

  async function ensureSession() {
    const stored = readStoredLogin();
    if (!stored.ok) {
      return stored.code === "not_logged_in"
        ? typedError("login_required", "Cloud sign-in is required. Sign in again.")
        : stored;
    }
    if (authInvalidated) {
      return typedError("login_required", "Cloud sign-in has expired. Sign in again.");
    }
    if (!sessionExpiresSoon(stored)) {
      return {
        ok: true,
        username: stored.username,
        session: stored.session,
      };
    }
    return refreshSession();
  }

  async function logout() {
    authInvalidated = false;
    if (refreshInFlight) {
      const pending = refreshInFlight;
      refreshInFlight = null;
      void pending.catch(() => {});
    }
    try {
      fs.unlinkSync(loginPath);
    } catch (error) {
      if (!error || error.code !== "ENOENT") {
        return typedError("logout_failed", "Could not remove the cloud login file.");
      }
    }
    return { ok: true };
  }

  async function login() {
    if (typeof openExternal !== "function") {
      return typedError("open_failed", "This build cannot open a browser for cloud sign-in.");
    }
    if (refreshInFlight) {
      const pending = refreshInFlight;
      refreshInFlight = null;
      void pending.catch(() => {});
    }
    const config = resolveControlConfig(env);
    const base = resolveControlWebBase(config);
    if (typeof base !== "string") return base;
    const nonce = crypto.randomBytes(18).toString("base64url");

    let resolveCallback;
    let rejectCallback;
    const callbackPromise = new Promise((resolve, reject) => {
      resolveCallback = resolve;
      rejectCallback = reject;
    });
    // The loser of the callback/timeout race must not surface as unhandled.
    callbackPromise.catch(() => {});

    const server = httpImpl.createServer((request, response) => {
      let parsed;
      try {
        parsed = new URL(request.url ?? "/", "http://127.0.0.1");
      } catch {
        response.writeHead(400, { "Content-Type": "text/plain; charset=utf-8" });
        response.end("Bad request");
        return;
      }
      if (parsed.pathname !== "/callback") {
        response.writeHead(404, { "Content-Type": "text/plain; charset=utf-8" });
        response.end("Not found");
        return;
      }
      const state = parsed.searchParams.get("state") ?? "";
      const sessionValue = parsed.searchParams.get("session") ?? "";
      const username = parsed.searchParams.get("username") ?? "";
      if (state !== nonce) {
        response.writeHead(400, { "Content-Type": "text/plain; charset=utf-8" });
        response.end("Sign-in state mismatch. Return to the app and try again.");
        rejectCallback(typedError("state_mismatch", "Cloud sign-in returned an unexpected state."));
        return;
      }
      if (!sessionValue || !username) {
        response.writeHead(400, { "Content-Type": "text/plain; charset=utf-8" });
        response.end("Sign-in callback is incomplete. Return to the app and try again.");
        rejectCallback(typedError("invalid_callback", "Cloud sign-in callback was incomplete."));
        return;
      }
      response.writeHead(200, {
        "Content-Type": "text/html; charset=utf-8",
        "Cache-Control": "no-store",
      });
      response.end(
        "<!doctype html><meta charset=\"utf-8\"><title>Signed in</title>" +
          "<p>Signed in. You can close this tab and return to the app.</p>",
      );
      resolveCallback({ session: sessionValue, username });
    });

    const listening = new Promise((resolve, reject) => {
      server.once("error", reject);
      server.listen(0, "127.0.0.1", () => resolve());
    });
    try {
      await listening;
    } catch (error) {
      return typedError("listen_failed", "Could not open a local sign-in callback listener.", {
        cause: redactUrls(errorMessage(error)),
      });
    }
    const port = server.address().port;
    const startUrl = `${base}/api/auth/client/start?port=${port}&nonce=${encodeURIComponent(nonce)}`;

    let timer = null;
    const timeout = new Promise((resolve) => {
      timer = setTimeout(() => {
        resolve(typedError("timeout", "Cloud sign-in timed out. Try again."));
      }, timeoutMs);
      timer.unref?.();
    });
    const closed = new Promise((resolve) => {
      server.once("close", () => resolve(null));
    });

    try {
      try {
        await openExternal(startUrl);
      } catch (error) {
        return typedError("open_failed", "Could not open the browser for cloud sign-in.", {
          cause: redactUrls(errorMessage(error)),
        });
      }
    const outcome = await Promise.race([
      callbackPromise.then(
        (value) => ({ kind: "callback", value }),
          (error) => ({ kind: "error", error }),
        ),
        timeout.then((value) => ({ kind: "timeout", value })),
      ]);
      if (outcome.kind === "timeout") {
        return outcome.value;
      }
      if (outcome.kind === "error") {
        return outcome.error;
      }
      const { session: sessionValue, username } = outcome.value;
      authInvalidated = false;
      try {
        writeLoginFile(loginPath, {
          url: base,
          username,
          session: sessionValue,
          savedAt: new Date(now()).toISOString(),
        });
      } catch {
        return typedError("write_failed", "Could not save the cloud login.");
      }
      return { ok: true, username };
    } finally {
      if (timer) {
        clearTimeout(timer);
      }
      try {
        server.close();
      } catch {
        // Already closed.
      }
      await Promise.race([closed, new Promise((resolve) => setTimeout(resolve, 250).unref?.())]);
    }
  }

  return { login, logout, session, refresh: refreshSession, ensureSession, nextRefreshDelayMs };
}

/// `POST <controlBase>/api/instances/{threadId}/connect` with the console
/// session cookie. Returns `{ok, threadId, wsUrl, ticket, expiresAt, identity}`
/// or a typed error. The session cookie and ticket never appear in errors.
async function requestConnectTicket(options = {}) {
  const env = options.env ?? process.env;
  const fetchImpl = options.fetchImpl ?? fetch;
  const timeoutMs = options.timeoutMs ?? DEFAULT_CONNECT_TIMEOUT_MS;
  const threadId = trimmed(options.threadId);
  const sessionValue = trimmed(options.session);
  if (!threadId) {
    return typedError("invalid_thread_id", "A thread id is required to connect.");
  }
  const response = await requestControlJson(
    `/api/instances/${encodeURIComponent(threadId)}/connect`,
    {
      env,
      fetchImpl,
      timeoutMs,
      session: sessionValue,
      config: options.config,
      resolveConfig: resolveControlConfig,
      method: "POST",
      defaultErrorCode: "connect_failed",
    },
  );
  if (!response.ok) {
    return response;
  }
  const body = response.body;
  const wsUrl = trimmed(body?.wsUrl);
  const ticket = trimmed(body?.ticket);
  if (!wsUrl || !ticket) {
    return typedError("invalid_response", "control service returned no connection ticket.");
  }
  return {
    ok: true,
    threadId: trimmed(body?.threadId) || threadId,
    wsUrl,
    ticket,
    expiresAt: body?.expiresAt ?? null,
    identity: body?.identity ?? null,
  };
}

// ------------------------------------------------------------------ provider

/// Assembles the desktop cloud implementation: sign-in, the instance catalog
/// API and the per-thread connect ticket. Every dependency is injectable so
/// tests (and a future multi-server provider) can substitute one piece without
/// touching the others. Behavior is identical to the previous per-module
/// wiring in `main.cjs`; only the construction site moved here.
function createCloudProvider(options = {}) {
  const env = options.env ?? process.env;
  const cloudAuth = options.auth ?? createCloudAuth({
    env,
    openExternal: options.openExternal,
    loginPath: options.loginPath,
    now: options.now,
    timeoutMs: options.loginTimeoutMs,
    http: options.http,
    fetchImpl: options.fetchImpl,
    refreshTimeoutMs: options.timeoutMs,
  });
  const session = () => cloudAuth.session();
  const refreshSession = async (expectedSession) => {
    if (typeof cloudAuth.refresh === "function") {
      return cloudAuth.refresh(expectedSession);
    }
    return typedError("login_required", "Cloud sign-in has expired. Sign in again.");
  };
  const getSession = options.getSession ?? (() => {
    const current = session();
    return current.ok ? current.session : "";
  });
  const cloudAgentApi = options.agentApi ?? createCloudAgentApi({
    env,
    fetchImpl: options.fetchImpl,
    config: options.config,
    getSession,
    refreshSession,
    timeoutMs: options.timeoutMs,
  });
  // The renderer never sees the session cookie, the connect ticket or the
  // `?jwt_token=` wsUrl: `connectTicket` is consumed by the main-process
  // remote thread registry only.
  const connectTicket = options.connectTicket ?? (async (threadId) => {
    const ensured = typeof cloudAuth.ensureSession === "function"
      ? await cloudAuth.ensureSession()
      : session();
    if (!ensured.ok) {
      return ensured;
    }
    const request = (sessionValue) => requestConnectTicket({
      env,
      fetchImpl: options.fetchImpl,
      config: options.config,
      threadId,
      session: sessionValue,
      timeoutMs: options.connectTimeoutMs,
    });
    const first = await request(ensured.session);
    if (first.ok || first.code !== "login_required") {
      return first;
    }
    const refreshed = await refreshSession(ensured.session);
    if (!refreshed.ok) {
      return refreshed;
    }
    return request(refreshed.session);
  });
  return {
    auth: cloudAuth,
    agentApi: cloudAgentApi,
    connectTicket,
    session,
    resolveControlConfig: () => resolveControlConfig(env),
  };
}

module.exports = {
  // Console HTTP primitives.
  CONTROL_URL_ERROR_MESSAGE,
  DEFAULT_TIMEOUT_MS,
  controlWebBase,
  redactUrls,
  resolveControlWebBase,
  requestControlJson,
  validateControlUrl,
  // Instance catalog API.
  DEFAULT_CONTROL_URL,
  createCloudAgentApi,
  resolveControlConfig,
  // Loopback sign-in + connect ticket.
  createCloudAuth,
  requestConnectTicket,
  // Provider assembly.
  createCloudProvider,
};

module.exports.__test = {
  SESSION_COOKIE_NAME,
  cloudLoginPath,
};
