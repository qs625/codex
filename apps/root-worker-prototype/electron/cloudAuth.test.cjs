const assert = require("node:assert/strict");
const fs = require("node:fs");
const os = require("node:os");
const path = require("node:path");
const test = require("node:test");

const {
  createCloudAuth,
  requestConnectTicket,
  controlWebBase,
  redactUrls,
  resolveControlWebBase,
  validateControlUrl,
  __test: { cloudLoginPath, SESSION_COOKIE_NAME },
} = require("./cloud/provider.cjs");

function tempHome(t) {
  const dir = fs.mkdtempSync(path.join(os.tmpdir(), "morpheus-cloud-auth-"));
  t.after(() => fs.rmSync(dir, { recursive: true, force: true }));
  return dir;
}

function configFor(home) {
  fs.writeFileSync(
    path.join(home, "cloud-control.json"),
    JSON.stringify({ url: "https://control.example/morpheus", apiKey: "api-key" }),
  );
  return { MORPHEUS_HOME: home };
}

/// Runs the real login flow against a fake control endpoint: the fake browser
/// `openExternal` reads `port`/`nonce` from the start URL and calls the
/// loopback callback exactly as the control service would.
function fakeBrowser({ state, session = "session-cookie", username = "alice", mutate } = {}) {
  const opened = [];
  async function openExternal(url) {
    opened.push(url);
    const parsed = new URL(url);
    const port = parsed.searchParams.get("port");
    const nonce = parsed.searchParams.get("nonce");
    const callback = new URL(`http://127.0.0.1:${port}/callback`);
    callback.searchParams.set("state", mutate === "state" ? "wrong-state" : nonce);
    callback.searchParams.set("session", session);
    callback.searchParams.set("username", username);
    const response = await fetch(callback);
    await response.text();
  }
  return { openExternal, opened };
}

test("cloud login stores the session at 0600 and logout removes it", async (t) => {
  const home = tempHome(t);
  const env = configFor(home);
  const browser = fakeBrowser();
  const auth = createCloudAuth({ env, openExternal: browser.openExternal });

  assert.equal(auth.session().code, "not_logged_in");

  const result = await auth.login();
  assert.deepEqual(result, { ok: true, username: "alice" });
  assert.equal(browser.opened.length, 1);
  const start = new URL(browser.opened[0]);
  assert.equal(start.origin + start.pathname, "https://control.example/morpheus/api/auth/client/start");
  assert.ok(Number(start.searchParams.get("port")) >= 1024);
  assert.ok(start.searchParams.get("nonce").length >= 16);

  const file = cloudLoginPath(env);
  assert.equal(fs.statSync(file).mode & 0o777, 0o600);
  const stored = JSON.parse(fs.readFileSync(file, "utf8"));
  assert.equal(stored.session, "session-cookie");
  assert.equal(stored.username, "alice");
  assert.equal(stored.url, "https://control.example/morpheus");
  assert.ok(stored.savedAt);

  const session = auth.session();
  assert.equal(session.ok, true);
  assert.equal(session.session, "session-cookie");
  assert.equal(session.username, "alice");
  assert.equal("url" in session, false);
  assert.equal("savedAt" in session, false);

  assert.deepEqual(await auth.logout(), { ok: true });
  assert.equal(fs.existsSync(file), false);
  assert.equal(auth.session().code, "not_logged_in");
});

test("cloud login rejects a callback whose state does not match the nonce", async (t) => {
  const home = tempHome(t);
  const env = configFor(home);
  const browser = fakeBrowser({ mutate: "state" });
  const auth = createCloudAuth({ env, openExternal: browser.openExternal });

  const result = await auth.login();
  assert.equal(result.ok, false);
  assert.equal(result.code, "state_mismatch");
  assert.equal(fs.existsSync(cloudLoginPath(env)), false);
});

function signedSession(username, expirySeconds) {
  const payload = Buffer.from(`${username}|${expirySeconds}`, "utf8").toString("base64url");
  return `v1.${payload}.fake-mac`;
}

test("an expired v1 session is reported as login_required", (t) => {
  const home = tempHome(t);
  const env = { MORPHEUS_HOME: home };
  const expirySeconds = 1_800_000_000;
  fs.writeFileSync(
    cloudLoginPath(env),
    JSON.stringify({
      url: "https://control.example/morpheus",
      username: "alice",
      session: signedSession("alice", expirySeconds),
      savedAt: "2026-12-18T00:00:00.000Z",
    }),
  );

  const before = createCloudAuth({ env, now: () => expirySeconds * 1000 - 1 }).session();
  assert.equal(before.ok, true);
  assert.equal(before.username, "alice");

  const expired = createCloudAuth({ env, now: () => expirySeconds * 1000 }).session();
  assert.equal(expired.ok, false);
  assert.equal(expired.code, "login_required");
  assert.equal(expired.message, "Cloud sign-in has expired. Sign in again.");
  assert.equal(JSON.stringify(expired).includes("fake-mac"), false);
});

test("a session value without a v1 expiry is accepted as-is", (t) => {
  const home = tempHome(t);
  const env = { MORPHEUS_HOME: home };
  fs.writeFileSync(
    cloudLoginPath(env),
    JSON.stringify({
      url: "https://control.example/morpheus",
      username: "alice",
      session: "session-cookie",
    }),
  );
  const session = createCloudAuth({ env, now: () => Date.now() }).session();
  assert.equal(session.ok, true);
  assert.equal(session.session, "session-cookie");
});

test("cloud login times out, closes its listener, and writes nothing", async (t) => {
  const home = tempHome(t);
  const env = configFor(home);
  let openedUrl = null;
  const auth = createCloudAuth({
    env,
    timeoutMs: 50,
    openExternal: async (url) => {
      openedUrl = url;
    },
  });
  const started = Date.now();
  const result = await auth.login();
  assert.equal(result.ok, false);
  assert.equal(result.code, "timeout");
  assert.ok(Date.now() - started < 2_000);
  assert.equal(fs.existsSync(cloudLoginPath(env)), false);
  // The one-shot listener is gone: the callback port no longer accepts.
  const port = new URL(openedUrl).searchParams.get("port");
  await assert.rejects(fetch(`http://127.0.0.1:${port}/callback?state=x&session=y&username=z`));
});

test("cloud login uses the default production control URL when no config is present", async (t) => {
  const home = tempHome(t);
  const browser = fakeBrowser();
  const auth = createCloudAuth({
    env: { MORPHEUS_HOME: home },
    openExternal: browser.openExternal,
  });
  const result = await auth.login();
  assert.deepEqual(result, { ok: true, username: "alice" });
  assert.equal(browser.opened.length, 1);
  const start = new URL(browser.opened[0]);
  assert.equal(
    start.origin + start.pathname,
    "https://sia-workflow.byted.org/morpheus/api/auth/client/start",
  );
});

test("control web base strips the MCP suffix from the configured control URL", () => {
  assert.equal(controlWebBase("https://host/morpheus"), "https://host/morpheus");
  assert.equal(controlWebBase("https://host/morpheus/mcp"), "https://host/morpheus");
  assert.equal(controlWebBase("https://host/morpheus/"), "https://host/morpheus");
  assert.equal(controlWebBase(""), "");
});

test("cloudLoginPath trims MORPHEUS_HOME and falls back to HOME", () => {
  assert.equal(
    cloudLoginPath({ HOME: "/Users/alice", MORPHEUS_HOME: "  /tmp/custom-home  " }),
    path.join("/tmp/custom-home", "cloud-login.json"),
  );
  assert.equal(
    cloudLoginPath({ HOME: "/Users/alice", MORPHEUS_HOME: "   " }),
    path.join("/Users/alice", ".morpheus", "cloud-login.json"),
  );
});

test("secrets in URL query strings are redacted from messages", () => {
  assert.equal(
    redactUrls("connect wss://sandbox/?jwt_token=secret-value&x=1 failed"),
    "connect wss://sandbox/?jwt_token=<redacted>&x=1 failed",
  );
  assert.equal(redactUrls("ticket=abc&session=def"), "ticket=<redacted>&session=<redacted>");
});

test("redactUrls strips URL userinfo, fragment secrets and token-ish query keys without touching plain text", () => {
  assert.equal(
    redactUrls("https://user:pass@control.example/morpheus"),
    "https://<redacted>@control.example/morpheus",
  );
  assert.equal(
    redactUrls("http://u:p@[::1]:10078/morpheus"),
    "http://<redacted>@[::1]:10078/morpheus",
  );
  assert.equal(
    redactUrls("connect wss://sandbox/#access_token=tok&x=1 failed"),
    "connect wss://sandbox/#access_token=<redacted>&x=1 failed",
  );
  assert.equal(
    redactUrls("see https://host/morpheus?api_key=k&token=t and done"),
    "see https://host/morpheus?api_key=<redacted>&token=<redacted> and done",
  );
  // Ordinary text and unrelated query keys stay untouched.
  assert.equal(redactUrls("plain text, no secrets here; path=foo&x=1"), "plain text, no secrets here; path=foo&x=1");
  assert.equal(redactUrls(""), "");
});

test("control URLs reject credentials, query strings and fragments with a message that never echoes the URL", () => {
  assert.equal(validateControlUrl("https://sia-workflow.byted.org/morpheus").ok, true);
  assert.equal(validateControlUrl("http://env-only:10078").ok, true);
  assert.equal(validateControlUrl("http://[::1]:10078").ok, true);
  assert.equal(validateControlUrl("https://host/morpheus/mcp").ok, true);
  for (const bad of [
    "https://user:pass@host/morpheus",
    "https://user@host/morpheus",
    "https://host/morpheus?redirect=evil",
    "https://host/morpheus#fragment",
    "ftp://host/morpheus",
    "not a url",
  ]) {
    const result = validateControlUrl(bad);
    assert.equal(result.ok, false, `accepted ${bad}`);
    assert.equal(result.code, "invalid_config");
    assert.equal(result.message.includes("pass"), false);
    assert.equal(result.message.includes(bad), false);
  }
  assert.equal(validateControlUrl("").code, "not_configured");

  // The web base path and the shared resolver apply the same validation.
  assert.equal(controlWebBase("https://user:pass@host/morpheus/mcp"), "");
  assert.equal(controlWebBase("https://host/morpheus/mcp?x=1"), "");
  for (const bad of [
    "https://user:pass@host/morpheus",
    "https://host/morpheus?x=1",
    "https://host/morpheus#frag",
  ]) {
    const resolved = resolveControlWebBase({ ok: true, url: bad });
    assert.equal(typeof resolved, "object");
    assert.equal(resolved.ok, false);
    assert.equal(resolved.code, "invalid_config");
    assert.equal(resolved.message.includes(bad), false);
  }
  assert.equal(resolveControlWebBase({ ok: true, url: "https://host/morpheus/mcp" }), "https://host/morpheus");
});

test("connect ticket posts the session cookie and returns the connection facts", async () => {
  const calls = [];
  const result = await requestConnectTicket({
    env: {},
    threadId: "thread/with space",
    session: "session-cookie",
    config: { ok: true, url: "https://control.example/morpheus/mcp", apiKey: "k" },
    fetchImpl: async (url, init) => {
      calls.push({ url, init });
      return new Response(
        JSON.stringify({
          ok: true,
          threadId: "thread/with space",
          wsUrl: "wss://sandbox/?jwt_token=jwt",
          ticket: "ticket-value",
          expiresAt: "2026-12-18T00:05:00Z",
          identity: "user",
        }),
        { status: 200, headers: { "content-type": "application/json" } },
      );
    },
  });
  assert.equal(calls.length, 1);
  assert.equal(
    calls[0].url,
    "https://control.example/morpheus/api/instances/thread%2Fwith%20space/connect",
  );
  assert.equal(calls[0].init.method, "POST");
  assert.equal(
    calls[0].init.headers.Cookie,
    `${SESSION_COOKIE_NAME}=session-cookie`,
  );
  assert.equal(result.ok, true);
  assert.equal(result.wsUrl, "wss://sandbox/?jwt_token=jwt");
  assert.equal(result.ticket, "ticket-value");
  assert.equal(result.identity, "user");
});

test("connect ticket maps 401 to a login_required typed error without leaking secrets", async () => {
  const result = await requestConnectTicket({
    env: {},
    threadId: "thread-1",
    session: "session-cookie",
    config: { ok: true, url: "https://control.example/morpheus", apiKey: "k" },
    fetchImpl: async () =>
      new Response(JSON.stringify({ ok: false, code: "unauthorized", message: "no" }), {
        status: 401,
      }),
  });
  assert.equal(result.ok, false);
  assert.equal(result.code, "login_required");
  assert.doesNotMatch(result.message, /session-cookie/);
});

test("connect ticket requires a session before calling the control service", async () => {
  let calls = 0;
  const result = await requestConnectTicket({
    env: {},
    threadId: "thread-1",
    session: "",
    config: { ok: true, url: "https://control.example/morpheus", apiKey: "k" },
    fetchImpl: async () => {
      calls += 1;
      return new Response("{}");
    },
  });
  assert.equal(result.ok, false);
  assert.equal(result.code, "login_required");
  assert.equal(calls, 0);
});

test("connect ticket keeps the control service typed failure code and redacts URLs", async () => {
  const result = await requestConnectTicket({
    env: {},
    threadId: "thread-1",
    session: "session-cookie",
    config: { ok: true, url: "https://control.example/morpheus", apiKey: "k" },
    fetchImpl: async () =>
      new Response(
        JSON.stringify({
          ok: false,
          code: "instance_not_running",
          message: "sandbox wss://x/?jwt_token=secret is stopped",
        }),
        { status: 409 },
      ),
  });
  assert.equal(result.ok, false);
  assert.equal(result.code, "instance_not_running");
  assert.equal(result.status, 409);
  assert.doesNotMatch(result.message, /secret/);
});

function jsonResponse(body, status = 200) {
  return new Response(JSON.stringify(body), {
    status,
    headers: { "content-type": "application/json" },
  });
}

function writeExpiredLogin(home, { expirySeconds = 1_800_000_000 } = {}) {
  const env = { MORPHEUS_HOME: home };
  configFor(home);
  fs.writeFileSync(
    cloudLoginPath(env),
    JSON.stringify({
      url: "https://control.example/morpheus",
      username: "alice",
      session: signedSession("alice", expirySeconds),
      savedAt: "2026-12-18T00:00:00.000Z",
    }),
  );
  return env;
}

test("an expired session refreshes through the control endpoint and rewrites the login file", async (t) => {
  const home = tempHome(t);
  const expirySeconds = 1_800_000_000;
  const env = writeExpiredLogin(home, { expirySeconds });
  const calls = [];
  const auth = createCloudAuth({
    env,
    now: () => expirySeconds * 1000 + 1,
    fetchImpl: async (url, init) => {
      calls.push({ url, init });
      return jsonResponse({
        ok: true,
        username: "alice",
        session: signedSession("alice", expirySeconds + 43200),
      });
    },
  });

  assert.equal(auth.session().code, "login_required");
  const refreshed = await auth.ensureSession();
  assert.equal(refreshed.ok, true);
  assert.equal(refreshed.username, "alice");
  assert.equal(calls.length, 1);
  assert.equal(calls[0].url, "https://control.example/morpheus/api/auth/client/refresh");
  assert.equal(calls[0].init.method, "POST");
  assert.match(calls[0].init.headers.Cookie, /^morpheus_session=v1\./);
  assert.equal(calls[0].init.body, undefined);

  const stored = JSON.parse(fs.readFileSync(cloudLoginPath(env), "utf8"));
  assert.equal(stored.username, "alice");
  assert.equal(stored.url, "https://control.example/morpheus");
  assert.notEqual(stored.session, signedSession("alice", expirySeconds));
  assert.equal(fs.statSync(cloudLoginPath(env)).mode & 0o777, 0o600);
  assert.equal(JSON.stringify(refreshed).includes(signedSession("alice", expirySeconds)), false);
});

test("a rejected refresh maps to login_required without deleting the retryable login file", async (t) => {
  const home = tempHome(t);
  const expirySeconds = 1_800_000_000;
  const env = writeExpiredLogin(home, { expirySeconds });
  const auth = createCloudAuth({
    env,
    now: () => expirySeconds * 1000 + 1,
    fetchImpl: async () =>
      jsonResponse({ ok: false, code: "refresh_failed", message: "gateway rejected" }, 502),
  });

  const failed = await auth.refresh();
  assert.equal(failed.ok, false);
  assert.equal(failed.code, "login_required");
  assert.equal(failed.reason, "refresh_failed");
  assert.doesNotMatch(JSON.stringify(failed), /fake-mac/);
  assert.equal(fs.existsSync(cloudLoginPath(env)), true);
  assert.equal(auth.session().code, "login_required");
});

test("concurrent session refreshes are coalesced into one control request", async (t) => {
  const home = tempHome(t);
  const expirySeconds = 1_800_000_000;
  const env = writeExpiredLogin(home, { expirySeconds });
  let calls = 0;
  let release;
  const gate = new Promise((resolve) => {
    release = resolve;
  });
  const auth = createCloudAuth({
    env,
    now: () => expirySeconds * 1000 + 1,
    fetchImpl: async () => {
      calls += 1;
      await gate;
      return jsonResponse({
        ok: true,
        username: "alice",
        session: signedSession("alice", expirySeconds + 43200),
      });
    },
  });

  const first = auth.ensureSession();
  const second = auth.ensureSession();
  release();
  const [a, b] = await Promise.all([first, second]);
  assert.equal(calls, 1);
  assert.equal(a.ok, true);
  assert.equal(b.ok, true);
});

test("a refreshed session writes back through the existing file mode and preserves credentials", async (t) => {
  const home = tempHome(t);
  const expirySeconds = 1_800_000_000;
  const env = writeExpiredLogin(home, { expirySeconds });
  const auth = createCloudAuth({
    env,
    now: () => expirySeconds * 1000 + 1,
    fetchImpl: async () =>
      jsonResponse({
        ok: true,
        username: "alice",
        session: signedSession("alice", expirySeconds + 43200),
      }),
  });
  const refreshed = await auth.refresh();
  assert.equal(refreshed.ok, true);
  const stored = JSON.parse(fs.readFileSync(cloudLoginPath(env), "utf8"));
  assert.equal(stored.session, refreshed.session);
  assert.equal(fs.statSync(cloudLoginPath(env)).mode & 0o777, 0o600);
});

test("a control outage reports the typed transient error instead of claiming login", async (t) => {
  const home = tempHome(t);
  const expirySeconds = 1_800_000_000;
  const env = writeExpiredLogin(home, { expirySeconds });
  const auth = createCloudAuth({
    env,
    now: () => expirySeconds * 1000 + 1,
    fetchImpl: async () => {
      throw new Error("network down");
    },
  });
  const failed = await auth.refresh();
  assert.equal(failed.ok, false);
  assert.equal(failed.code, "unreachable");
  assert.equal(auth.session().code, "login_required");
});

test("a session well before expiry is valid without touching the control service", async (t) => {
  const home = tempHome(t);
  const expirySeconds = 1_800_000_000;
  const env = writeExpiredLogin(home, { expirySeconds });
  let calls = 0;
  const auth = createCloudAuth({
    env,
    now: () => expirySeconds * 1000 - 10 * 60 * 1000,
    fetchImpl: async () => {
      calls += 1;
      return jsonResponse({ ok: true, username: "alice", session: "new" });
    },
  });
  assert.equal(auth.session().ok, true);
  const ensured = await auth.ensureSession();
  assert.equal(ensured.ok, true);
  assert.equal(calls, 0);
});

test("logout during an in-flight refresh does not resurrect the old login file", async (t) => {
  const home = tempHome(t);
  const expirySeconds = 1_800_000_000;
  const env = writeExpiredLogin(home, { expirySeconds });
  let release;
  const gate = new Promise((resolve) => {
    release = resolve;
  });
  const auth = createCloudAuth({
    env,
    now: () => expirySeconds * 1000 + 1,
    fetchImpl: async () => {
      await gate;
      return jsonResponse({
        ok: true,
        username: "alice",
        session: signedSession("alice", expirySeconds + 43200),
      });
    },
  });

  const refreshing = auth.refresh();
  const loggedOut = auth.logout();
  release();
  await loggedOut;
  await refreshing;
  assert.equal(fs.existsSync(cloudLoginPath(env)), false);
  assert.equal(auth.session().code, "not_logged_in");
});
