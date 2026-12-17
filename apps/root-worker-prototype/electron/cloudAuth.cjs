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
const fs = require("node:fs");
const http = require("node:http");
const os = require("node:os");
const path = require("node:path");

const { resolveControlConfig } = require("./cloudAgentControl.cjs");

const LOGIN_FILE_NAME = "cloud-login.json";
const SESSION_COOKIE_NAME = "morpheus_session";
const DEFAULT_LOGIN_TIMEOUT_MS = 3 * 60_000;
const DEFAULT_CONNECT_TIMEOUT_MS = 20_000;

function trimmed(value) {
  return typeof value === "string" && value.trim() ? value.trim() : "";
}

function typedError(code, message, extra = {}) {
  return { ok: false, code, message, ...extra };
}

/// `$MORPHEUS_HOME/cloud-login.json`, mirroring `controlConfigPath`.
function cloudLoginPath(env = process.env) {
  const home = trimmed(env.MORPHEUS_HOME) || path.join(
    trimmed(env.HOME) || os.homedir(),
    ".morpheus",
  );
  return path.join(home, LOGIN_FILE_NAME);
}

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

/// Removes query strings from any URL-like text before it can reach a message.
/// `wsUrl` carries the user's ByteCloud JWT in `?jwt_token=`.
function redactUrls(text) {
  return String(text ?? "").replace(
    /((?:^|[?&])(?:jwt_token|ticket|token|session)=)[^&\s"'`]+/gi,
    "$1<redacted>",
  );
}

function createCloudAuth(options = {}) {
  const env = options.env ?? process.env;
  const openExternal = options.openExternal;
  const httpImpl = options.http ?? http;
  const timeoutMs = options.timeoutMs ?? DEFAULT_LOGIN_TIMEOUT_MS;
  const now = options.now ?? (() => Date.now());
  const loginPath = options.loginPath ?? cloudLoginPath(env);

  function session() {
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
      url: trimmed(parsed?.url),
      username: trimmed(parsed?.username) || null,
      session: sessionValue,
      savedAt: trimmed(parsed?.savedAt) || null,
    };
  }

  async function logout() {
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
    const config = resolveControlConfig(env);
    if (!config.ok) {
      return typedError(config.code, config.message ?? "control service is not configured", {
        ...(config.missing ? { missing: config.missing } : {}),
        ...(config.path ? { path: config.path } : {}),
      });
    }
    const base = controlWebBase(config.url);
    if (!base) {
      return typedError("not_configured", "control service is not configured");
    }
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
        cause: redactUrls(error instanceof Error ? error.message : String(error)),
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
          cause: redactUrls(error instanceof Error ? error.message : String(error)),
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

  return { login, logout, session, loginPath };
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
  if (!sessionValue) {
    return typedError("login_required", "Sign in to the cloud service first.");
  }
  const config = options.config ?? resolveControlConfig(env);
  if (!config.ok) {
    return typedError(config.code, config.message ?? "control service is not configured", {
      ...(config.missing ? { missing: config.missing } : {}),
      ...(config.path ? { path: config.path } : {}),
    });
  }
  const base = controlWebBase(config.url);
  if (!base) {
    return typedError("not_configured", "control service is not configured");
  }
  const url = `${base}/api/instances/${encodeURIComponent(threadId)}/connect`;
  const controller = new AbortController();
  const timer = setTimeout(() => controller.abort(), timeoutMs);
  let response;
  try {
    response = await fetchImpl(url, {
      method: "POST",
      headers: {
        Accept: "application/json",
        Cookie: `${SESSION_COOKIE_NAME}=${sessionValue}`,
      },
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
    const code =
      (body && typeof body.code === "string" && body.code) || "connect_failed";
    const message =
      (body && typeof body.message === "string" && body.message) ||
      `control service returned HTTP ${response.status}`;
    return typedError(code, redactUrls(message), { status: response.status });
  }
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

module.exports = {
  SESSION_COOKIE_NAME,
  cloudLoginPath,
  controlWebBase,
  createCloudAuth,
  redactUrls,
  requestConnectTicket,
};
