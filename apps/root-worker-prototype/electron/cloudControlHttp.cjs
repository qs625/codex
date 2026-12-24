// Shared HTTP primitives for talking to the central control service's web
// routes. Both cloudAuth.cjs and cloudAgentControl.cjs require this module
// directly, so neither needs to require the other's HTTP helpers.

const { trimmed, typedError } = require("./textNormalize.cjs");

const SESSION_COOKIE_NAME = "morpheus_session";
const DEFAULT_TIMEOUT_MS = 20_000;

/// Strips the `/mcp` MCP suffix so the same configured control URL can address
/// the web routes (`/api/auth/client/start`, `/api/instances/{id}/connect`).
function controlWebBase(rawUrl) {
  let base = trimmed(rawUrl);
  if (!base) {
    return "";
  }
  base = base.replace(/\/+$/, "");
  if (base.endsWith("/mcp")) {
    base = base.slice(0, -"/mcp".length).replace(/\/+$/, "");
  }
  return base;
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
  const base = controlWebBase(config.url);
  return base || typedError("not_configured", "control service is not configured");
}

/// Removes query strings from any URL-like text before it can reach a message.
/// `wsUrl` carries the user's ByteCloud JWT in `?jwt_token=`.
function redactUrls(text) {
  return String(text ?? "").replace(
    /((?:^|[?&])(?:jwt_token|ticket|token|session)=)[^&\s"'`]+/gi,
    "$1<redacted>",
  );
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
    const error = new Error("control service did not respond in time");
    error.name = "AbortError";
    rejectDeadline(error);
  }, timeoutMs);
  const timeoutFailure = () =>
    typedError("timeout", "control service did not respond in time");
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
      return typedError("login_required", "Cloud sign-in is required or has expired. Sign in again.");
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

module.exports = {
  DEFAULT_TIMEOUT_MS,
  controlWebBase,
  redactUrls,
  resolveControlWebBase,
  requestControlJson,
};

module.exports.__test = {
  SESSION_COOKIE_NAME,
};
