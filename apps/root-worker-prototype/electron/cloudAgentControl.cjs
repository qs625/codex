// Minimal MCP streamable-HTTP client for the central control service.
//
// The renderer never talks to the control service, TAE or Feishu directly: it
// asks this module for typed facts, and this module speaks MCP to
// `sia.cp.morpheus_control`. Every failure is a typed result, never a thrown
// error, so the UI can show "capability not available yet" instead of inventing
// data.

const { errorMessage } = require("./errorMessage.cjs");
const { trimmed, typedError } = require("./textNormalize.cjs");

const DEFAULT_TIMEOUT_MS = 20_000;
// Sandbox provisioning can take well over a minute (observed ~5-13s startup,
// plus queueing). Give spawn its own budget so a slow start is not reported as
// a failure that the user then retries into a duplicate instance.
const SPAWN_TIMEOUT_MS = 180_000;
const DEFAULT_MCP_PATH = "/mcp";
const PROTOCOL_VERSION = "2025-06-18";
const CONTROL_CONFIG_FILE = "cloud-control.json";

function sessionExpiredError() {
  return Object.assign(
    new Error("control service session could not be re-established"),
    { controlCode: "session_expired" },
  );
}

function readSecret(env, name) {
  const fileVar = `${name}_FILE`;
  const filePath = trimmed(env[fileVar]);
  if (filePath) {
    try {
      return require("node:fs").readFileSync(filePath, "utf8").trim();
    } catch {
      return "";
    }
  }
  return trimmed(env[name]);
}

function controlMcpUrl(rawUrl) {
  const url = trimmed(rawUrl);
  if (!url) {
    return "";
  }
  const withoutSlash = url.replace(/\/+$/, "");
  if (withoutSlash.endsWith(DEFAULT_MCP_PATH)) {
    return withoutSlash;
  }
  return `${withoutSlash}${DEFAULT_MCP_PATH}`;
}

function controlConfigPath(env = process.env) {
  const home = trimmed(env.MORPHEUS_HOME) || require("node:path").join(
    trimmed(env.HOME) || require("node:os").homedir(),
    ".morpheus",
  );
  return require("node:path").join(home, CONTROL_CONFIG_FILE);
}

/// Reads the optional on-disk config. Returns `{}` when the file is absent and
/// a typed error when it exists but cannot be used. The api key is never echoed
/// into the message.
function readConfigFile(configPath) {
  const fs = require("node:fs");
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
/// `$MORPHEUS_HOME/cloud-control.json`. Missing configuration is reported, not
/// guessed: there is no hard-coded production URL.
function resolveControlConfig(env = process.env) {
  const envUrl = controlMcpUrl(env.MORPHEUS_CONTROL_URL);
  const envApiKey = readSecret(env, "MORPHEUS_CONTROL_API_KEY");
  let url = envUrl;
  let apiKey = envApiKey;
  let configPath = null;

  // Only touch the file when the environment does not fully configure us, so
  // an env override (CI/dev) is never affected by a stale file.
  if (!url || !apiKey) {
    configPath = controlConfigPath(env);
    const file = readConfigFile(configPath);
    if (file.error) {
      return file.error;
    }
    if (file.found) {
      if (!url) {
        url = controlMcpUrl(file.url);
      }
      if (!apiKey) {
        apiKey = file.apiKey;
      }
    }
  }

  const missing = [];
  if (!url) {
    missing.push("MORPHEUS_CONTROL_URL");
  }
  if (!apiKey) {
    missing.push("MORPHEUS_CONTROL_API_KEY");
  }
  if (missing.length > 0) {
    return {
      ok: false,
      code: "not_configured",
      missing,
      message: configPath
        ? `control service is not configured (checked env and ${configPath})`
        : "control service is not configured",
      ...(configPath ? { path: configPath } : {}),
    };
  }
  return { ok: true, url, apiKey };
}

function extractSseJson(text, requestId) {
  const events = text.split(/\r?\n\r?\n/);
  for (const event of events) {
    const dataLines = event
      .split(/\r?\n/)
      .filter((line) => line.startsWith("data:"))
      .map((line) => line.slice(5).trimStart());
    if (dataLines.length === 0) {
      continue;
    }
    try {
      const parsed = JSON.parse(dataLines.join("\n"));
      if (requestId === undefined || parsed.id === requestId) {
        return parsed;
      }
    } catch {
      // A non-JSON SSE event (progress/log) is irrelevant to the RPC result.
    }
  }
  return null;
}

async function readJsonRpcResponse(response, requestId) {
  const contentType = response.headers.get("content-type") || "";
  const text = await response.text();
  if (contentType.includes("text/event-stream")) {
    const parsed = extractSseJson(text, requestId);
    if (!parsed) {
      throw new Error("event stream ended without a JSON-RPC result");
    }
    return parsed;
  }
  if (!text.trim()) {
    throw new Error("empty response body");
  }
  return JSON.parse(text);
}

/// A 401 can mean "your key is wrong" or "this MCP session no longer exists"
/// (the control pod restarted and lost its in-memory sessions). Only the
/// response body can tell them apart, so it is always read — callers reuse it
/// for the error message rather than reading the body twice.
function classifyUnauthorized(bodyText) {
  const text = unauthorizedDetail(bodyText);
  return /session\s+not\s+found|session\s+(?:expired|invalid|unknown)|会话.*(?:失效|过期|不存在)/i.test(
    text,
  )
    ? "session_expired"
    : "unauthorized";
}

/// Flattens the 401 body into searchable text. The control service returns a
/// plain string today, but a JSON envelope (`message`/`error`) must not hide
/// the session detail.
function unauthorizedDetail(bodyText) {
  const raw = bodyText || "";
  const trimmedBody = raw.trim();
  if (!trimmedBody.startsWith("{") && !trimmedBody.startsWith("[")) {
    return raw;
  }
  try {
    const parsed = JSON.parse(trimmedBody);
    return [parsed?.message, parsed?.error, parsed?.detail, parsed?.code]
      .filter((value) => typeof value === "string")
      .join("\n");
  } catch {
    return raw;
  }
}

class ControlMcpClient {
  constructor({ url, apiKey, fetchImpl = fetch, timeoutMs = DEFAULT_TIMEOUT_MS }) {
    this.url = url;
    this.apiKey = apiKey;
    this.fetchImpl = fetchImpl;
    this.timeoutMs = timeoutMs;
    this.nextId = 1;
    this.sessionId = null;
    this.initialized = false;
    this.tools = null;
    // Single-flight reconnect: concurrent requests that hit the same dead
    // session must share one initialize instead of clobbering each other's
    // session id.
    this.reconnectPromise = null;
    // Same for the very first connect: two cold callers must not both
    // initialize and overwrite each other's session.
    this.connectPromise = null;
  }

  async post(body) {
    const headers = {
      "Content-Type": "application/json",
      Accept: "application/json, text/event-stream",
      Authorization: `Bearer ${this.apiKey}`,
    };
    if (this.sessionId) {
      headers["Mcp-Session-Id"] = this.sessionId;
    }
    const controller = new AbortController();
    const timer = setTimeout(() => controller.abort(), this.timeoutMs);
    try {
      return await this.fetchImpl(this.url, {
        method: "POST",
        headers,
        body: JSON.stringify(body),
        signal: controller.signal,
      });
    } finally {
      clearTimeout(timer);
    }
  }

  /// Drops every cached session-scoped fact so the next call initializes from
  /// scratch. Used when the server reports that the session id is gone.
  resetSession() {
    this.sessionId = null;
    this.initialized = false;
    this.tools = null;
  }

  async rpc(method, params) {
    try {
      return await this.rpcOnce(method, params);
    } catch (error) {
      if (error?.controlCode !== "session_expired") {
        throw error;
      }
      // If another request already replaced the dead session while this one
      // was in flight, reconnecting again would only churn session ids; retry
      // against the current session instead.
      const alreadyReplaced =
        error.usedSession && this.sessionId && this.sessionId !== error.usedSession;
      if (!alreadyReplaced) {
        await this.reconnect();
      }
      try {
        return await this.rpcOnce(method, params);
      } catch (retryError) {
        if (retryError?.controlCode === "session_expired") {
          throw sessionExpiredError();
        }
        throw retryError;
      }
    }
  }

  /// Rebuilds the session exactly once across concurrent callers. A second
  /// session_expired after this resolves means recovery itself is failing.
  async reconnect() {
    if (this.reconnectPromise) {
      return this.reconnectPromise;
    }
    this.reconnectPromise = (async () => {
      this.resetSession();
      try {
        await this.connect();
      } catch (reconnectError) {
        if (reconnectError?.controlCode === "session_expired") {
          throw sessionExpiredError();
        }
        throw reconnectError;
      }
    })();
    try {
      return await this.reconnectPromise;
    } finally {
      this.reconnectPromise = null;
    }
  }

  async rpcOnce(method, params) {
    const id = this.nextId++;
    const usedSession = this.sessionId;
    const response = await this.post({
      jsonrpc: "2.0",
      id,
      method,
      params,
    });
    if (response.status === 401) {
      const body = await response.text();
      const code = classifyUnauthorized(body);
      throw Object.assign(
        new Error(
          code === "session_expired"
            ? "control service session expired"
            : "control service rejected the API key",
        ),
        { controlCode: code, usedSession },
      );
    }
    if (!response.ok) {
      throw Object.assign(
        new Error(`control service returned HTTP ${response.status}`),
        { controlCode: "http_error", status: response.status },
      );
    }
    const sessionId = response.headers.get("mcp-session-id");
    if (sessionId) {
      this.sessionId = sessionId;
    }
    const message = await readJsonRpcResponse(response, id);
    if (message.error) {
      throw Object.assign(
        new Error(message.error.message || "control service JSON-RPC error"),
        {
          controlCode: "protocol_error",
          rpcCode: message.error.code,
          rpcData: message.error.data,
        },
      );
    }
    return message.result;
  }

  async connect() {
    if (this.initialized) {
      return;
    }
    if (this.connectPromise) {
      return this.connectPromise;
    }
    this.connectPromise = (async () => {
      await this.rpcOnce("initialize", {
        protocolVersion: PROTOCOL_VERSION,
        capabilities: {},
        clientInfo: { name: "morpheus-client", version: "0.0.0" },
      });
      const notification = await this.post({
        jsonrpc: "2.0",
        method: "notifications/initialized",
      });
      if (notification.status === 401) {
        const body = await notification.text();
        const code = classifyUnauthorized(body);
        throw Object.assign(
          new Error(
            code === "session_expired"
              ? "control service session expired"
              : "control service rejected the API key",
          ),
          { controlCode: code },
        );
      }
      this.initialized = true;
    })();
    try {
      return await this.connectPromise;
    } finally {
      this.connectPromise = null;
    }
  }

  async listTools() {
    if (this.tools) {
      return this.tools;
    }
    await this.connect();
    const result = await this.rpc("tools/list", {});
    this.tools = Array.isArray(result?.tools) ? result.tools : [];
    return this.tools;
  }

  async callTool(name, args) {
    const tools = await this.listTools();
    const tool = tools.find((candidate) => candidate?.name === name);
    if (!tool) {
      return typedError(
        "tool_unavailable",
        `control service does not expose ${name} yet`,
        {
          tool: name,
          available: tools.map((candidate) => candidate?.name).filter(Boolean),
        },
      );
    }
    // The control service declares `additionalProperties: false`, so sending a
    // field it has not shipped yet is a hard invalid-params error. Forward only
    // the properties the tool actually declares.
    const declared =
      tool.inputSchema && typeof tool.inputSchema === "object"
        ? tool.inputSchema.properties
        : null;
    const filtered = {};
    for (const [key, value] of Object.entries(args ?? {})) {
      if (value === undefined) {
        continue;
      }
      if (!declared || Object.prototype.hasOwnProperty.call(declared, key)) {
        filtered[key] = value;
      }
    }
    const result = await this.rpc("tools/call", {
      name,
      arguments: filtered,
    });
    if (result?.isError) {
      const structured = result.structuredContent;
      const code =
        (structured && typeof structured.code === "string" && structured.code) ||
        "tool_error";
      const message =
        (structured && typeof structured.message === "string" && structured.message) ||
        firstTextContent(result) ||
        `${name} failed`;
      return typedError(code, message, { tool: name });
    }
    const structured =
      result?.structuredContent ??
      parseStructuredContent(result) ??
      null;
    return {
      ok: true,
      tool: name,
      structured,
      content: Array.isArray(result?.content) ? result.content : [],
      inputSchema: tool.inputSchema ?? null,
    };
  }
}

/// Some MCP servers only put JSON in `content[].text` instead of
/// `structuredContent`. Parse it so callers never silently get `null` (which
/// would render as "no instances" rather than an error).
function parseStructuredContent(result) {
  const text = firstTextContent(result);
  if (!text) {
    return null;
  }
  try {
    return JSON.parse(text);
  } catch {
    return null;
  }
}

function firstTextContent(result) {
  if (!Array.isArray(result?.content)) {
    return "";
  }
  return result.content
    .filter((block) => block?.type === "text" && typeof block.text === "string")
    .map((block) => block.text)
    .join("\n")
    .trim();
}

function mapThrownError(error) {
  if (error?.controlCode) {
    return typedError(error.controlCode, error.message, {
      status: error.status,
      rpcCode: error.rpcCode,
    });
  }
  if (error?.name === "AbortError") {
    return typedError("timeout", "control service did not respond in time");
  }
  return typedError(
    "unreachable",
    errorMessage(error),
  );
}

/// Calls one console HTTP endpoint with the signed-in control session cookie.
/// The cookie never leaves this process and never appears in a typed error.
async function callControlHttp(pathname, options = {}) {
  const { SESSION_COOKIE_NAME, controlWebBase, redactUrls } = require("./cloudAuth.cjs");
  const env = options.env ?? process.env;
  const fetchImpl = options.fetchImpl ?? fetch;
  const timeoutMs = options.timeoutMs ?? DEFAULT_TIMEOUT_MS;
  const session = options.session ?? "";
  if (!session) {
    return typedError("login_required", "Sign in to the cloud service first.");
  }
  const config = options.config ?? resolveControlConfig(env);
  if (!config.ok) {
    return typedError(config.code, config.message ?? "control service is not configured", {
      missing: config.missing,
      ...(config.path ? { path: config.path } : {}),
    });
  }
  const base = controlWebBase(config.url);
  if (!base) {
    return typedError("not_configured", "control service is not configured");
  }
  const controller = new AbortController();
  const timer = setTimeout(() => controller.abort(), timeoutMs);
  let response;
  try {
    response = await fetchImpl(`${base}${pathname}`, {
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
    });
  } catch (error) {
    return typedError(
      error?.name === "AbortError" ? "timeout" : "unreachable",
      error?.name === "AbortError"
        ? "control service did not respond in time"
        : "Could not reach the control service",
    );
  } finally {
    clearTimeout(timer);
  }
  let body = null;
  try {
    body = await response.json();
  } catch {
    body = null;
  }
  if (response.status === 401) {
    return typedError("login_required", "Cloud sign-in is required or has expired. Sign in again.");
  }
  if (!response.ok) {
    return typedError(
      (body && typeof body.code === "string" && body.code) || "http_error",
      redactUrls(
        (body && typeof body.message === "string" && body.message) ||
          `control service returned HTTP ${response.status}`,
      ),
      { status: response.status },
    );
  }
  return { ok: true, data: body };
}

/// Calls one control tool. Always resolves; never throws.
async function callControlTool(tool, args, options = {}) {
  const config = options.config ?? resolveControlConfig(options.env ?? process.env);
  if (!config.ok) {
    return typedError(
      config.code,
      config.message ?? "control service is not configured",
      {
        missing: config.missing,
        ...(config.path ? { path: config.path } : {}),
      },
    );
  }
  const client =
    options.client ??
    new ControlMcpClient({
      url: config.url,
      apiKey: config.apiKey,
      fetchImpl: options.fetchImpl,
      timeoutMs: options.timeoutMs,
    });
  try {
    return await client.callTool(tool, args);
  } catch (error) {
    return mapThrownError(error);
  }
}

function createCloudAgentApi(options = {}) {
  const env = options.env ?? process.env;
  const getSession = options.getSession ?? (() => "");
  const clients = new Map();
  let cachedConfig = null;
  let cachedStamp = null;

  // The config may be added while the app is running (that is the whole point
  // of the file source), so re-resolve lazily instead of freezing the result
  // at startup. Re-read only when the file's stat changes.
  function configStamp() {
    if (options.config) {
      return "explicit";
    }
    if (trimmed(env.MORPHEUS_CONTROL_URL) && readSecret(env, "MORPHEUS_CONTROL_API_KEY")) {
      return "env";
    }
    try {
      const stat = require("node:fs").statSync(controlConfigPath(env));
      return `${stat.mtimeMs}:${stat.size}`;
    } catch {
      return "missing";
    }
  }

  function currentConfig() {
    if (options.config) {
      return options.config;
    }
    const stamp = configStamp();
    if (cachedConfig && cachedStamp === stamp) {
      return cachedConfig;
    }
    cachedConfig = resolveControlConfig(env);
    cachedStamp = stamp;
    return cachedConfig;
  }

  // One client per (endpoint, key, timeout): initialize + tools/list are cached
  // so list/bind/send/spawn share a session instead of three round trips each.
  function clientFor(config, timeoutMs) {
    if (options.client) {
      return options.client;
    }
    const key = `${config.url}\u0000${config.apiKey}\u0000${timeoutMs ?? ""}`;
    let client = clients.get(key);
    if (!client) {
      client = new ControlMcpClient({
        url: config.url,
        apiKey: config.apiKey,
        fetchImpl: options.fetchImpl,
        timeoutMs,
      });
      clients.set(key, client);
    }
    return client;
  }

  function call(tool, args, callOptions = {}) {
    const config = currentConfig();
    if (!config.ok) {
      return callControlTool(tool, args, { ...options, config });
    }
    return callControlTool(tool, args, {
      ...options,
      config,
      client: clientFor(config, callOptions.timeoutMs ?? options.timeoutMs),
    });
  }

  // Sandbox provisioning routinely outlives the default 20s RPC timeout; a
  // timeout here would look like a failure while the instance is still coming
  // up, inviting a duplicate spawn. Always use the spawn budget, even when the
  // config arrived after startup.
  const callSpawn = (tool, args) =>
    call(tool, args, { timeoutMs: SPAWN_TIMEOUT_MS });

  async function callStructured(tool, args) {
    const result = await call(tool, args);
    return result;
  }

  return {
    listInstances: () => callStructured("list_instances", {}),
    listProfiles: () => callStructured("lark_list_profiles", {}),
    spawnInstance: async (input) => {
      const appId = trimmed(input?.appId);
      const appSecret = typeof input?.appSecret === "string" ? input.appSecret : "";
      const profileName = trimmed(input?.profileName);
      const botSetupId = trimmed(input?.botSetupId);
      // The control service's spawn_instance only takes `cwd` today, so the bot
      // binding is a second, explicit call. No credentials means an unbound
      // instance, which is valid: binding can be done later from the console.
      if (botSetupId && (appId || appSecret)) {
        return typedError(
          "conflicting_bot_source",
          "Send either botSetupId or appId + appSecret, not both.",
          { tool: "lark_bind_profile" },
        );
      }
      if (botSetupId) {
        const session = getSession();
        if (!session) {
          return typedError("login_required", "Sign in to the cloud service first.");
        }
        const response = await callControlHttp("/api/instances", {
          ...options,
          method: "POST",
          body: {
            name: trimmed(input?.name),
            description: trimmed(input?.description),
            botSetupId,
            newBot: true,
          },
          session,
          timeoutMs: SPAWN_TIMEOUT_MS,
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
        return {
          ok: true,
          structured: { threadId, warnings: Array.isArray(data.warnings) ? data.warnings : [] },
          content: [],
        };
      }
      const spawned = await callSpawn("spawn_instance", {});
      if (!spawned.ok) {
        return spawned;
      }
      const threadId = spawned.structured?.threadId;
      if (typeof threadId !== "string" || !threadId) {
        return typedError("invalid_response", "spawn_instance returned no threadId", {
          tool: "spawn_instance",
        });
      }
      if (appId && appSecret) {
        const bound = await callStructured("lark_bind_profile", {
          threadId,
          appId,
          appSecret,
          ...(profileName ? { name: profileName } : {}),
        });
        if (!bound.ok) {
          return typedError(
            bound.code,
            `实例已创建（thread ${threadId}），但绑定 bot 失败：${bound.message}`,
            { tool: "lark_bind_profile", threadId, stage: "bind" },
          );
        }
      }
      return spawned;
    },
    startBotSetup: async (name) => {
      const session = getSession();
      if (!session) {
        return typedError("login_required", "Sign in to the cloud service first.");
      }
      const response = await callControlHttp("/api/bots/new", {
        ...options,
        method: "POST",
        body: { ...(trimmed(name) ? { name: trimmed(name) } : {}) },
        session,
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
      const id = trimmed(setupId);
      if (!id) {
        return typedError("invalid_setup_id", "A bot setup id is required.");
      }
      const session = getSession();
      if (!session) {
        return typedError("login_required", "Sign in to the cloud service first.");
      }
      const response = await callControlHttp(
        `/api/bots/new/${encodeURIComponent(id)}`,
        { ...options, method: "GET", session },
      );
      if (!response.ok) {
        return response;
      }
      return {
        ok: true,
        structured: response.data ?? {},
        content: [],
      };
    },
    sendInput: (threadId, text) =>
      callStructured("send_input", {
        threadId,
        input: [{ type: "text", text }],
      }),
    // The design's "retry start" maps to one spawn_instance call; there is no
    // delete/rebuild tool, so this always creates a fresh instance.
    readConversation: (threadId) =>
      callStructured("read_thread", { threadId, includeTurns: true }),
    beginUserAuth: (profileName) =>
      callStructured("lark_auth_login", { profile: profileName }),
    pollUserAuth: (profileName) =>
      callStructured("lark_auth_poll", { profile: profileName }),
  };
}

module.exports = {
  ControlMcpClient,
  callControlTool,
  controlConfigPath,
  controlMcpUrl,
  createCloudAgentApi,
  extractSseJson,
  resolveControlConfig,
};
