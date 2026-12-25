// Desktop cloud-agent control API backed by the central control service's
// console HTTP routes (`/api/*`) with the signed-in `morpheus_session` cookie.
//
// The renderer never talks to the control service directly: it asks this
// module for typed facts, and every failure is a typed result, never a thrown
// error, so the UI can show "capability not available yet" instead of inventing
// data. The session cookie is sent only as a request header and never appears
// in typed errors or logs. The production control service is the default when
// neither the environment nor `cloud-control.json` configures another URL.

const { trimmed, typedError } = require("./textNormalize.cjs");
const { DEFAULT_TIMEOUT_MS, requestControlJson, validateControlUrl } = require("./cloudControlHttp.cjs");
const { resolveMorpheusHome } = require("./morpheusHome.cjs");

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
    const normalizedDefault = controlMcpUrl(DEFAULT_CONTROL_URL);
    if (!normalizedDefault.ok) {
      return normalizedDefault;
    }
    url = normalizedDefault.url;
  }
  return { ok: true, url, ...(apiKey ? { apiKey } : {}) };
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

module.exports = {
  DEFAULT_CONTROL_URL,
  createCloudAgentApi,
  resolveControlConfig,
};
