const assert = require("node:assert/strict");
const fs = require("node:fs");
const os = require("node:os");
const path = require("node:path");
const test = require("node:test");

const { createCloudProvider } = require("./provider.cjs");

function tempHome(t) {
  const dir = fs.mkdtempSync(path.join(os.tmpdir(), "morpheus-cloud-provider-"));
  t.after(() => fs.rmSync(dir, { recursive: true, force: true }));
  return dir;
}

function jsonResponse(body, status = 200) {
  return new Response(JSON.stringify(body), {
    status,
    headers: { "content-type": "application/json" },
  });
}

function configFor(home) {
  fs.writeFileSync(
    path.join(home, "cloud-control.json"),
    JSON.stringify({ url: "https://control.example/morpheus" }),
  );
  return { MORPHEUS_HOME: home };
}

test("createCloudProvider assembles auth, catalog API and connect ticket", async (t) => {
  const home = tempHome(t);
  const env = configFor(home);
  const calls = [];
  const fetchImpl = async (url, init) => {
    calls.push({ url, init });
    if (url.endsWith("/api/instances")) {
      return jsonResponse({ instances: [{ thread_id: "t1", status: "running" }] });
    }
    if (url.endsWith("/api/instances/t1/connect")) {
      return jsonResponse({
        ok: true,
        threadId: "t1",
        wsUrl: "wss://sandbox.example/ws?jwt_token=secret",
        ticket: "ticket-1",
        expiresAt: "2026-12-26T00:00:00Z",
        identity: { username: "alice" },
      });
    }
    return jsonResponse({ ok: false }, 404);
  };

  // Signed-out provider: connectTicket refuses before touching the network.
  const signedOut = createCloudProvider({ env, fetchImpl });
  assert.equal(signedOut.auth.session().code, "not_logged_in");
  const refused = await signedOut.connectTicket("t1");
  assert.equal(refused.ok, false);
  assert.equal(refused.code, "login_required");
  assert.equal(calls.length, 0);
  const listedWhileSignedOut = await signedOut.agentApi.listInstances();
  assert.equal(listedWhileSignedOut.ok, false);
  assert.equal(listedWhileSignedOut.code, "login_required");
  assert.equal(calls.length, 0);

  // Signed-in provider (login file in the temp home): both surfaces send the
  // console session cookie and keep the ticket/wsUrl inside main.
  fs.writeFileSync(
    path.join(home, "cloud-login.json"),
    JSON.stringify({ url: "https://control.example/morpheus", username: "alice", session: "session-cookie" }),
  );
  const provider = createCloudProvider({ env, fetchImpl });
  assert.equal(provider.auth.session().ok, true);

  const listed = await provider.agentApi.listInstances();
  assert.equal(listed.ok, true);
  assert.equal(calls.at(-1).url, "https://control.example/morpheus/api/instances");
  assert.equal(calls.at(-1).init.headers.Cookie, "morpheus_session=session-cookie");

  const ticket = await provider.connectTicket("t1");
  assert.equal(ticket.ok, true);
  assert.equal(ticket.threadId, "t1");
  assert.equal(ticket.wsUrl, "wss://sandbox.example/ws?jwt_token=secret");
  assert.equal(ticket.ticket, "ticket-1");
  assert.equal(calls.at(-1).url, "https://control.example/morpheus/api/instances/t1/connect");
  assert.equal(calls.at(-1).init.method, "POST");
  assert.equal(calls.at(-1).init.headers.Cookie, "morpheus_session=session-cookie");

  assert.equal(provider.resolveControlConfig().url, "https://control.example/morpheus/mcp");
});

test("createCloudProvider resolves the control endpoint from the environment first", (t) => {
  const home = tempHome(t);
  const provider = createCloudProvider({
    env: {
      MORPHEUS_HOME: home,
      MORPHEUS_CONTROL_URL: "https://env-control.example/morpheus",
    },
  });
  const config = provider.resolveControlConfig();
  assert.equal(config.ok, true);
  assert.equal(config.url, "https://env-control.example/morpheus/mcp");
});

test("createCloudProvider accepts injected auth/api/connectTicket pieces", async () => {
  const auth = { session: () => ({ ok: true, session: "s", username: "u" }), login: async () => ({ ok: true }), logout: async () => ({ ok: true }) };
  const agentApi = { listInstances: async () => ({ ok: true, structured: { instances: [] } }) };
  const provider = createCloudProvider({
    auth,
    agentApi,
    connectTicket: async (threadId) => ({ ok: true, threadId }),
  });
  assert.equal(provider.auth, auth);
  assert.equal(provider.agentApi, agentApi);
  assert.deepEqual(await provider.connectTicket("t9"), { ok: true, threadId: "t9" });
  assert.equal(provider.session().session, "s");
});

test("createCloudProvider listServers reads the registry and degrades to the default host", async (t) => {
  const home = tempHome(t);
  const env = configFor(home);
  const calls = [];
  let respond = () => jsonResponse({
    servers: [
      { serverId: "host-b", endpoint: "https://host-b.example", region: "us-east", capacity: 4, capabilities: ["sandbox"], status: "online" },
    ],
  });
  const fetchImpl = async (url, init) => {
    calls.push({ url, init });
    return respond(url, init);
  };

  fs.writeFileSync(
    path.join(home, "cloud-login.json"),
    JSON.stringify({ url: "https://control.example/morpheus", username: "alice", session: "session-cookie" }),
  );
  const provider = createCloudProvider({ env, fetchImpl });

  const listed = await provider.agentApi.listServers();
  assert.equal(listed.ok, true);
  assert.equal(calls.at(-1).url, "https://control.example/morpheus/api/servers");
  assert.equal(calls.at(-1).init.method, "GET");
  assert.equal(calls.at(-1).init.headers.Cookie, "morpheus_session=session-cookie");
  assert.deepEqual(listed.structured.servers.map((server) => server.serverId), ["host-b"]);
  assert.deepEqual(listed.content, []);

  const defaultFallback = {
    serverId: "default",
    endpoint: "",
    region: null,
    capacity: null,
    capabilities: [],
    status: "online",
  };

  // Empty registry still surfaces the single-server default row.
  respond = () => jsonResponse({ servers: [] });
  const empty = await provider.agentApi.listServers();
  assert.equal(empty.ok, true);
  assert.deepEqual(empty.structured.servers, [defaultFallback]);

  // HTTP failures degrade to the same default row instead of an empty host list.
  respond = () => jsonResponse({ error: "boom" }, 500);
  const failed = await provider.agentApi.listServers();
  assert.equal(failed.ok, true);
  assert.deepEqual(failed.structured.servers, [defaultFallback]);

  // A signed-out provider cannot read the registry and keeps the default row.
  fs.rmSync(path.join(home, "cloud-login.json"));
  const signedOut = createCloudProvider({ env, fetchImpl });
  const before = calls.length;
  const offline = await signedOut.agentApi.listServers();
  assert.equal(offline.ok, true);
  assert.deepEqual(offline.structured.servers, [defaultFallback]);
  assert.equal(calls.length, before);
});

test("createCloudProvider refreshes once after a 401 and retries the cloud API call", async (t) => {
  const home = tempHome(t);
  const env = configFor(home);
  const expired = `v1.${Buffer.from("alice|1800001000", "utf8").toString("base64url")}.expired`;
  const fresh = `v1.${Buffer.from("alice|1800004320", "utf8").toString("base64url")}.fresh`;
  fs.writeFileSync(
    path.join(home, "cloud-login.json"),
    JSON.stringify({ url: "https://control.example/morpheus", username: "alice", session: expired }),
  );
  const calls = [];
  const fetchImpl = async (url, init) => {
    calls.push({ url, init });
    if (url.endsWith("/api/auth/client/refresh")) {
      return jsonResponse({ ok: true, username: "alice", session: fresh });
    }
    if (url.endsWith("/api/instances")) {
      return init.headers.Cookie === `morpheus_session=${fresh}`
        ? jsonResponse({ instances: [] })
        : jsonResponse({ code: "unauthorized" }, 401);
    }
    return jsonResponse({ ok: false }, 404);
  };
  const provider = createCloudProvider({ env, fetchImpl, now: () => 1_800_000_000_000 });
  const listed = await provider.agentApi.listInstances();
  assert.equal(listed.ok, true);
  assert.deepEqual(
    calls.map((call) => new URL(call.url).pathname),
    ["/morpheus/api/instances", "/morpheus/api/auth/client/refresh", "/morpheus/api/instances"],
  );
  assert.equal(calls[2].init.headers.Cookie, `morpheus_session=${fresh}`);
  const stored = JSON.parse(fs.readFileSync(path.join(home, "cloud-login.json"), "utf8"));
  assert.equal(stored.session, fresh);
});

test("createCloudProvider reports login_required when a 401 refresh also fails", async (t) => {
  const home = tempHome(t);
  const env = configFor(home);
  const expired = `v1.${Buffer.from("alice|1800001000", "utf8").toString("base64url")}.expired`;
  fs.writeFileSync(
    path.join(home, "cloud-login.json"),
    JSON.stringify({ url: "https://control.example/morpheus", username: "alice", session: expired }),
  );
  const calls = [];
  const fetchImpl = async (url, init) => {
    calls.push({ url, init });
    if (url.endsWith("/api/auth/client/refresh")) {
      return jsonResponse({ code: "refresh_failed", message: "gateway down" }, 502);
    }
    return jsonResponse({ code: "unauthorized" }, 401);
  };
  const provider = createCloudProvider({ env, fetchImpl, now: () => 1_800_000_000_000 });
  const listed = await provider.agentApi.listInstances();
  assert.equal(listed.ok, false);
  assert.equal(listed.code, "login_required");
  assert.equal(provider.auth.session().ok, false);
  assert.deepEqual(
    calls.map((call) => new URL(call.url).pathname),
    ["/morpheus/api/instances", "/morpheus/api/auth/client/refresh"],
  );
});

test("createCloudProvider reuses a newer session when a stale 401 finishes after refresh", async (t) => {
  const home = tempHome(t);
  const env = configFor(home);
  const expired = `v1.${Buffer.from("alice|1800001000", "utf8").toString("base64url")}.expired`;
  const fresh = `v1.${Buffer.from("alice|1800004320", "utf8").toString("base64url")}.fresh`;
  fs.writeFileSync(
    path.join(home, "cloud-login.json"),
    JSON.stringify({ url: "https://control.example/morpheus", username: "alice", session: expired }),
  );
  let refreshCalls = 0;
  let oldInstanceRequests = 0;
  let refreshStarted;
  const refreshStartedPromise = new Promise((resolve) => {
    refreshStarted = resolve;
  });
  let releaseFirstRefresh;
  const firstRefreshGate = new Promise((resolve) => {
    releaseFirstRefresh = resolve;
  });
  let secondRequestStarted;
  const secondRequestStartedPromise = new Promise((resolve) => {
    secondRequestStarted = resolve;
  });
  let releaseSecond401;
  const second401Gate = new Promise((resolve) => {
    releaseSecond401 = resolve;
  });
  const fetchImpl = async (url, init) => {
    if (url.endsWith("/api/auth/client/refresh")) {
      refreshCalls += 1;
      if (refreshCalls === 1) {
        refreshStarted();
        await firstRefreshGate;
        return jsonResponse({ ok: true, username: "alice", session: fresh });
      }
      return jsonResponse({ code: "refresh_failed", message: "stale refresh" }, 502);
    }
    if (url.endsWith("/api/instances")) {
      if (init.headers.Cookie === `morpheus_session=${fresh}`) {
        return jsonResponse({ instances: [] });
      }
      oldInstanceRequests += 1;
      if (oldInstanceRequests === 2) {
        secondRequestStarted();
        await second401Gate;
      }
      return jsonResponse({ code: "unauthorized" }, 401);
    }
    return jsonResponse({ ok: false }, 404);
  };
  const provider = createCloudProvider({ env, fetchImpl, now: () => 1_800_000_000_000 });

  const first = provider.agentApi.listInstances();
  await refreshStartedPromise;
  const second = provider.agentApi.listInstances();
  await secondRequestStartedPromise;
  releaseFirstRefresh();
  assert.equal((await first).ok, true);
  assert.equal(refreshCalls, 1);
  releaseSecond401();
  assert.equal((await second).ok, true);
  assert.equal(refreshCalls, 1, "stale 401 must reuse the refreshed session");
  assert.equal(provider.auth.session().ok, true);
});

test("createCloudProvider refreshes a locally expired session before requesting a connect ticket", async (t) => {
  const home = tempHome(t);
  const env = configFor(home);
  const expired = `v1.${Buffer.from("alice|1799999000", "utf8").toString("base64url")}.expired`;
  const fresh = `v1.${Buffer.from("alice|1800004320", "utf8").toString("base64url")}.fresh`;
  fs.writeFileSync(
    path.join(home, "cloud-login.json"),
    JSON.stringify({ url: "https://control.example/morpheus", username: "alice", session: expired }),
  );
  const calls = [];
  const fetchImpl = async (url, init) => {
    calls.push({ url, init });
    if (url.endsWith("/api/auth/client/refresh")) {
      return jsonResponse({ ok: true, username: "alice", session: fresh });
    }
    if (url.endsWith("/api/instances/t1/connect")) {
      return init.headers.Cookie === `morpheus_session=${fresh}`
        ? jsonResponse({
            ok: true,
            threadId: "t1",
            wsUrl: "wss://sandbox.example/ws?jwt_token=secret",
            ticket: "ticket-1",
          })
        : jsonResponse({ code: "unauthorized" }, 401);
    }
    return jsonResponse({ ok: false }, 404);
  };
  const provider = createCloudProvider({ env, fetchImpl, now: () => 1_800_000_000_000 });
  const ticket = await provider.connectTicket("t1");
  assert.equal(ticket.ok, true);
  assert.deepEqual(
    calls.map((call) => new URL(call.url).pathname),
    [
      "/morpheus/api/auth/client/refresh",
      "/morpheus/api/instances/t1/connect",
    ],
  );
  assert.equal(calls[1].init.headers.Cookie, `morpheus_session=${fresh}`);
});
