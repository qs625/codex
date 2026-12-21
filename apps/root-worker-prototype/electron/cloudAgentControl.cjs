// Desktop cloud-agent control API backed by the central control service's
// console HTTP routes (`/api/*`) with the signed-in `morpheus_session` cookie.
//
// The renderer never talks to the control service directly: it asks this
// module for typed facts, and every failure is a typed result, never a thrown
// error, so the UI can show "capability not available yet" instead of inventing
// data. The session cookie is sent only as a request header and never appears
// in typed errors or logs.

const { trimmed, typedError } = require("./textNormalize.cjs");
const { DEFAULT_TIMEOUT_MS, requestControlJson } = require("./cloudControlHttp.cjs");
const { resolveMorpheusHome } = require("./morpheusHome.cjs");

// Creating an instance is asynchronous on the control service: POST
// /api/instances answers 202 with a pending placeholder id immediately and the
// sandbox is provisioned in the background, so spawn uses the default HTTP
// budget. Resuming a stopped instance still rebuilds the sandbox inline and
// keeps its own long budget.
const RESUME_TIMEOUT_MS = 180_000;
const DEFAULT_MCP_PATH = "/mcp";
const CONTROL_CONFIG_FILE = "cloud-control.json";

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

/// Normalizes the configured control endpoint to include the MCP suffix. The
/// web routes strip it again in `cloudControlHttp.controlWebBase`, so the same
/// `cloud-control.json` value works for both surfaces.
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
  return require("node:path").join(
    resolveMorpheusHome(env),
    CONTROL_CONFIG_FILE,
  );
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

/// Calls one console HTTP endpoint with the signed-in control session cookie.
/// The cookie never leaves this process and never appears in a typed error.
async function callControlHttp(pathname, options = {}) {
  const response = await requestControlJson(pathname, {
    ...options,
    resolveConfig: resolveControlConfig,
    timeoutMs: options.timeoutMs ?? DEFAULT_TIMEOUT_MS,
    defaultErrorCode: "http_error",
  });
  return response.ok ? { ok: true, data: response.body } : response;
}

function createCloudAgentApi(options = {}) {
  const env = options.env ?? process.env;
  const getSession = options.getSession ?? (() => "");

  function call(pathname, callOptions = {}) {
    return callControlHttp(pathname, {
      env,
      fetchImpl: options.fetchImpl,
      config: options.config,
      session: getSession(),
      timeoutMs: options.timeoutMs,
      ...callOptions,
    });
  }

  return {
    listInstances: async () => {
      const response = await call("/api/instances");
      if (!response.ok) {
        return response;
      }
      return { ok: true, structured: response.data, content: [] };
    },
    listProfiles: async () => {
      const response = await call("/api/profiles");
      if (!response.ok) {
        return response;
      }
      return { ok: true, structured: response.data, content: [] };
    },
    // TRAE builtin model catalog served by the control service's model proxy.
    // The proxy answers in the OpenAI list shape: { object: "list", data: [...] }.
    // Only the non-secret catalog fields the wizard needs are projected.
    listBuiltinModels: async () => {
      const response = await call("/api/model-proxy/v1/models");
      if (!response.ok) {
        return response;
      }
      const raw = Array.isArray(response.data?.data)
        ? response.data.data
        : Array.isArray(response.data?.models)
          ? response.data.models
          : [];
      const models = raw
        .map((item) => {
          const id = trimmed(item?.id);
          if (!id) {
            return null;
          }
          return {
            id,
            displayName: trimmed(item?.display_name) || id,
            contextWindow: Number.isFinite(item?.context_window)
              ? item.context_window
              : null,
            maxContextWindow: Number.isFinite(item?.max_context_window)
              ? item.max_context_window
              : null,
          };
        })
        .filter(Boolean);
      return { ok: true, structured: { models }, content: [] };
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
      const id = trimmed(threadId);
      if (!id) {
        return typedError("invalid_thread_id", "A thread id is required.");
      }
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
      const id = trimmed(setupId);
      if (!id) {
        return typedError("invalid_setup_id", "A bot setup id is required.");
      }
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
    sendInput: async (threadId, text) => {
      const id = trimmed(threadId);
      if (!id) {
        return typedError("invalid_thread_id", "A thread id is required.");
      }
      const response = await call(
        `/api/instances/${encodeURIComponent(id)}/input`,
        { method: "POST", body: { text } },
      );
      if (!response.ok) {
        return response;
      }
      return { ok: true, structured: { ok: true }, content: [] };
    },
    readConversation: async (threadId) => {
      const id = trimmed(threadId);
      if (!id) {
        return typedError("invalid_thread_id", "A thread id is required.");
      }
      const response = await call(
        `/api/instances/${encodeURIComponent(id)}/thread`,
      );
      if (!response.ok) {
        return response;
      }
      return { ok: true, structured: response.data, content: [] };
    },
    // Deletes one cloud instance through the control service's protected
    // console route. The session cookie is the only credential: the service
    // enforces ownership (404 for another owner's instance, 401 when signed
    // out) and the delete is idempotent for a missing instance.
    deleteInstance: async (threadId) => {
      const id = trimmed(threadId);
      if (!id) {
        return typedError("invalid_thread_id", "A thread id is required.");
      }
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
          ok: data.ok !== false,
          threadId: trimmed(data.threadId) || id,
          deleted: data.deleted === true,
        },
        content: [],
      };
    },
    // Explicitly rebuilds the sandbox for an existing (stopped) cloud thread
    // through the control service's owner-checked console route. The user
    // triggers this; the client never auto-resumes (sandbox quota).
    resumeInstance: async (threadId) => {
      const id = trimmed(threadId);
      if (!id) {
        return typedError("invalid_thread_id", "A thread id is required.");
      }
      const response = await call(
        `/api/instances/${encodeURIComponent(id)}/resume`,
        { method: "POST", timeoutMs: RESUME_TIMEOUT_MS },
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
          resumed: data.resumed === true,
        },
        content: [],
      };
    },
    // The control service does not expose Feishu user OAuth yet. Keep the
    // typed "not shipped yet" result so the UI can show an unavailable hint.
    beginUserAuth: async () =>
      typedError(
        "tool_unavailable",
        "control service does not expose lark_auth_login yet",
        { tool: "lark_auth_login" },
      ),
    pollUserAuth: async () =>
      typedError(
        "tool_unavailable",
        "control service does not expose lark_auth_login yet",
        { tool: "lark_auth_login" },
      ),
  };
}

module.exports = {
  controlConfigPath,
  controlMcpUrl,
  createCloudAgentApi,
  resolveControlConfig,
};
