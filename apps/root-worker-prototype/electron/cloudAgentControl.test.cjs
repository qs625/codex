const assert = require("node:assert/strict");
const fs = require("node:fs");
const os = require("node:os");
const path = require("node:path");
const test = require("node:test");

const {
  DEFAULT_CONTROL_URL,
  createCloudAgentApi,
  resolveControlConfig,
} = require("./cloudAgentControl.cjs");

function jsonResponse(body, { status = 200, headers = {} } = {}) {
  return new Response(JSON.stringify(body), {
    status,
    headers: { "content-type": "application/json", ...headers },
  });
}

function tempHome() {
  return fs.mkdtempSync(path.join(os.tmpdir(), "morpheus-control-"));
}

const CONFIG = { ok: true, url: "https://control.example/morpheus/mcp", apiKey: "k" };

function apiWithSession(fetchImpl, extra = {}) {
  return createCloudAgentApi({
    config: CONFIG,
    getSession: () => "session-cookie",
    fetchImpl,
    ...extra,
  });
}

function recordingFetch(responses) {
  const requests = [];
  let index = 0;
  const fetchImpl = async (url, init) => {
    requests.push({ url, init });
    const next = Array.isArray(responses) ? responses[index++] : responses;
    return typeof next === "function" ? next(url, init) : next;
  };
  return { requests, fetchImpl };
}

test("a configured control URL with credentials, query or fragment is rejected without echoing it", () => {
  const home = tempHome();
  try {
    for (const bad of [
      "https://user:pass@control.example/morpheus",
      "https://user@control.example/morpheus",
      "https://control.example/morpheus?redirect=evil",
      "https://control.example/morpheus#frag",
      "ftp://control.example/morpheus",
    ]) {
      const env = resolveControlConfig({ MORPHEUS_HOME: home, MORPHEUS_CONTROL_URL: bad });
      assert.equal(env.ok, false, `env accepted ${bad}`);
      assert.equal(env.code, "invalid_config");
      assert.equal(env.message.includes(bad), false);
      assert.equal(env.message.includes("pass"), false);
      assert.equal("url" in env, false);

      fs.writeFileSync(path.join(home, "cloud-control.json"), JSON.stringify({ url: bad, apiKey: "k" }));
      const file = resolveControlConfig({ MORPHEUS_HOME: home });
      assert.equal(file.ok, false, `file accepted ${bad}`);
      assert.equal(file.code, "invalid_config");
      assert.equal(file.message.includes(bad), false);
      assert.equal(JSON.stringify(file).includes("pass"), false);
      fs.rmSync(path.join(home, "cloud-control.json"), { force: true });
    }
  } finally {
    fs.rmSync(home, { recursive: true, force: true });
  }
});

test("an invalid configured control URL never reaches fetch", async () => {
  const home = tempHome();
  try {
    let calls = 0;
    const api = createCloudAgentApi({
      env: { MORPHEUS_HOME: home, MORPHEUS_CONTROL_URL: "https://user:pass@control.example/morpheus?x=1" },
      getSession: () => "session-cookie",
      fetchImpl: async () => {
        calls += 1;
        return jsonResponse({ ok: true, instances: [] });
      },
    });
    const result = await api.listInstances();
    assert.equal(result.ok, false);
    assert.equal(result.code, "invalid_config");
    assert.equal(result.message.includes("pass"), false);
    assert.equal(calls, 0);
  } finally {
    fs.rmSync(home, { recursive: true, force: true });
  }
});

test("valid http/https control URLs with a path still resolve normally", () => {
  const home = tempHome();
  try {
    const env = resolveControlConfig({ MORPHEUS_HOME: home, MORPHEUS_CONTROL_URL: "http://127.0.0.1:10078/morpheus" });
    assert.equal(env.ok, true);
    assert.equal(env.url, "http://127.0.0.1:10078/morpheus/mcp");
    fs.writeFileSync(path.join(home, "cloud-control.json"), JSON.stringify({ url: "https://control.example/morpheus/" }));
    const file = resolveControlConfig({ MORPHEUS_HOME: home });
    assert.equal(file.ok, true);
    assert.equal(file.url, "https://control.example/morpheus/mcp");
  } finally {
    fs.rmSync(home, { recursive: true, force: true });
  }
});

test("missing configuration falls back to the default production control URL", () => {
  const home = tempHome();
  const config = resolveControlConfig({ MORPHEUS_HOME: home });
  assert.equal(config.ok, true);
  assert.equal(config.url, `${DEFAULT_CONTROL_URL}/mcp`);
  assert.equal(config.url, "https://sia-workflow.byted.org/morpheus/mcp");
  assert.equal("apiKey" in config, false);
  fs.rmSync(home, { recursive: true, force: true });
});

test("an environment URL wins without a config file or apiKey", () => {
  const home = tempHome();
  const config = resolveControlConfig({
    MORPHEUS_HOME: home,
    MORPHEUS_CONTROL_URL: "http://env-only:10078",
  });
  assert.equal(config.ok, true);
  assert.equal(config.url, "http://env-only:10078/mcp");
  assert.equal("apiKey" in config, false);
  fs.rmSync(home, { recursive: true, force: true });
});

test("cloud-control.json supplies url and apiKey when env is absent", () => {
  const home = tempHome();
  fs.writeFileSync(
    path.join(home, "cloud-control.json"),
    JSON.stringify({ url: "http://[::1]:10078", apiKey: "file-key" }),
  );
  const config = resolveControlConfig({ MORPHEUS_HOME: home });
  assert.equal(config.ok, true);
  assert.equal(config.url, "http://[::1]:10078/mcp");
  assert.equal(config.apiKey, "file-key");
  fs.rmSync(home, { recursive: true, force: true });
});

test("environment wins over the config file", () => {
  const home = tempHome();
  fs.writeFileSync(
    path.join(home, "cloud-control.json"),
    JSON.stringify({ url: "http://file-host:10078", apiKey: "file-key" }),
  );
  const config = resolveControlConfig({
    MORPHEUS_HOME: home,
    MORPHEUS_CONTROL_URL: "http://env-host:10078",
    MORPHEUS_CONTROL_API_KEY: "env-key",
  });
  assert.equal(config.ok, true);
  assert.equal(config.url, "http://env-host:10078/mcp");
  assert.equal(config.apiKey, "env-key");
  fs.rmSync(home, { recursive: true, force: true });
});

test("a partial env override fills the rest from the file", () => {
  const home = tempHome();
  fs.writeFileSync(
    path.join(home, "cloud-control.json"),
    JSON.stringify({ url: "http://file-host:10078", apiKey: "file-key" }),
  );
  const config = resolveControlConfig({
    MORPHEUS_HOME: home,
    MORPHEUS_CONTROL_URL: "http://env-host:10078",
  });
  assert.equal(config.ok, true);
  assert.equal(config.url, "http://env-host:10078/mcp");
  assert.equal(config.apiKey, "file-key");
  fs.rmSync(home, { recursive: true, force: true });
});

test("an env URL is a complete configuration even when the config file is broken", () => {
  const home = tempHome();
  const configPath = path.join(home, "cloud-control.json");
  fs.writeFileSync(configPath, "{ not json: secret-file-key }");
  const warnings = [];
  const originalWarn = console.warn;
  console.warn = (...args) => warnings.push(args.map(String).join(" "));
  let config;
  try {
    config = resolveControlConfig({
      MORPHEUS_HOME: home,
      MORPHEUS_CONTROL_URL: "http://env-only:10078",
    });
  } finally {
    console.warn = originalWarn;
  }
  assert.equal(config.ok, true);
  assert.equal(config.url, "http://env-only:10078/mcp");
  assert.equal("apiKey" in config, false);
  assert.equal(JSON.stringify(config).includes("secret-file-key"), false);
  // The stale file is ignored with a warning that names only the path/code.
  assert.equal(warnings.length, 1);
  assert.ok(warnings[0].includes(configPath));
  assert.equal(warnings[0].includes("secret-file-key"), false);
  fs.rmSync(home, { recursive: true, force: true });
});

test("an env URL wins over a valid config file's url and apiKey", () => {
  const home = tempHome();
  fs.writeFileSync(
    path.join(home, "cloud-control.json"),
    JSON.stringify({ url: "http://file-host:10078", apiKey: "file-key" }),
  );
  const config = resolveControlConfig({
    MORPHEUS_HOME: home,
    MORPHEUS_CONTROL_URL: "http://env-host:10078",
  });
  assert.equal(config.ok, true);
  assert.equal(config.url, "http://env-host:10078/mcp");
  // The optional apiKey is still filled from the readable file.
  assert.equal(config.apiKey, "file-key");
  fs.rmSync(home, { recursive: true, force: true });
});

test("invalid JSON is a typed invalid_config naming the path but not the key", () => {
  const home = tempHome();
  const configPath = path.join(home, "cloud-control.json");
  fs.writeFileSync(configPath, "{ not json: secret-file-key }");
  const config = resolveControlConfig({ MORPHEUS_HOME: home });
  assert.equal(config.ok, false);
  assert.equal(config.code, "invalid_config");
  assert.ok(config.message.includes(configPath));
  assert.equal(config.message.includes("secret-file-key"), false);
  assert.equal(JSON.stringify(config).includes("secret-file-key"), false);
  fs.rmSync(home, { recursive: true, force: true });
});

test("non-object JSON and read failures are typed invalid_config", () => {
  const home = tempHome();
  const configPath = path.join(home, "cloud-control.json");

  for (const body of ["[]", "null", "42", '"str"']) {
    fs.writeFileSync(configPath, body);
    const config = resolveControlConfig({ MORPHEUS_HOME: home });
    assert.equal(config.ok, false);
    assert.equal(config.code, "invalid_config");
    assert.ok(config.message.includes(configPath));
  }

  // A directory at the config path is a read failure, not a crash.
  fs.rmSync(configPath, { force: true });
  fs.mkdirSync(configPath);
  const dir = resolveControlConfig({ MORPHEUS_HOME: home });
  assert.equal(dir.ok, false);
  assert.equal(dir.code, "invalid_config");
  assert.ok(dir.message.includes(configPath));
  fs.rmSync(home, { recursive: true, force: true });
});

test("an empty apiKey in the file is optional and does not block configuration", () => {
  const home = tempHome();
  fs.writeFileSync(
    path.join(home, "cloud-control.json"),
    JSON.stringify({ url: "http://file-host:10078", apiKey: "   " }),
  );
  const config = resolveControlConfig({ MORPHEUS_HOME: home });
  assert.equal(config.ok, true);
  assert.equal(config.url, "http://file-host:10078/mcp");
  assert.equal("apiKey" in config, false);
  fs.rmSync(home, { recursive: true, force: true });
});

test("the session-cookie web routes do not require an apiKey", async () => {
  const home = tempHome();
  fs.writeFileSync(
    path.join(home, "cloud-control.json"),
    JSON.stringify({ url: "http://file-host:10078" }),
  );
  const { requests, fetchImpl } = recordingFetch(
    jsonResponse({ ok: true, instances: [] }),
  );
  const api = createCloudAgentApi({
    env: { MORPHEUS_HOME: home },
    getSession: () => "session-cookie",
    fetchImpl,
  });
  const result = await api.listInstances();
  assert.equal(result.ok, true);
  assert.equal(requests[0].url, "http://file-host:10078/api/instances");
  assert.equal(requests[0].init.headers.Cookie, "morpheus_session=session-cookie");
  assert.equal("Authorization" in requests[0].init.headers, false);
  fs.rmSync(home, { recursive: true, force: true });
});

test("listInstances reads GET /api/instances with the session cookie", async () => {
  const { requests, fetchImpl } = recordingFetch(
    jsonResponse({ ok: true, instances: [{ threadId: "t1", name: "客服助手" }] }),
  );
  const result = await apiWithSession(fetchImpl).listInstances();
  assert.equal(result.ok, true);
  assert.deepEqual(result.structured, {
    ok: true,
    instances: [{ threadId: "t1", name: "客服助手" }],
  });
  assert.deepEqual(result.content, []);
  assert.equal(requests.length, 1);
  assert.equal(requests[0].url, "https://control.example/morpheus/api/instances");
  assert.equal(requests[0].init.method, "GET");
  assert.equal(requests[0].init.headers.Cookie, "morpheus_session=session-cookie");
  assert.equal("body" in requests[0].init, false);
});

test("spawnInstance posts name and description without botSetupId", async () => {
  const { requests, fetchImpl } = recordingFetch(jsonResponse({ ok: true, threadId: "thread-1" }));
  const result = await apiWithSession(fetchImpl).spawnInstance({
    name: "客服助手",
    description: "售前咨询",
  });
  assert.equal(result.ok, true);
  assert.deepEqual(result.structured, { threadId: "thread-1", status: "running" });
  assert.deepEqual(result.content, []);
  assert.equal(requests.length, 1);
  assert.equal(requests[0].url, "https://control.example/morpheus/api/instances");
  assert.equal(requests[0].init.method, "POST");
  assert.equal(requests[0].init.headers.Cookie, "morpheus_session=session-cookie");
  assert.deepEqual(JSON.parse(requests[0].init.body), {
    name: "客服助手",
    description: "售前咨询",
  });
});

test("spawnInstance posts botSetupId + newBot when a ready bot is given", async () => {
  const { requests, fetchImpl } = recordingFetch(jsonResponse({ ok: true, threadId: "thread-setup" }));
  const result = await apiWithSession(fetchImpl).spawnInstance({
    name: "客服助手",
    description: "售前咨询",
    botSetupId: "setup-1",
  });
  assert.equal(result.ok, true);
  assert.equal(result.structured.threadId, "thread-setup");
  assert.equal("warnings" in result.structured, false);
  assert.deepEqual(JSON.parse(requests[0].init.body), {
    name: "客服助手",
    description: "售前咨询",
    botSetupId: "setup-1",
    newBot: true,
  });
});

test("spawnInstance forwards builtinModel, reasoningEffort and contextWindow when given", async () => {
  const { requests, fetchImpl } = recordingFetch(jsonResponse({ ok: true, threadId: "thread-model" }));
  const result = await apiWithSession(fetchImpl).spawnInstance({
    name: "客服助手",
    description: "售前咨询",
    builtinModel: " trae-pro ",
    reasoningEffort: "high",
    contextWindow: 128000,
  });
  assert.equal(result.ok, true);
  assert.deepEqual(JSON.parse(requests[0].init.body), {
    name: "客服助手",
    description: "售前咨询",
    builtinModel: "trae-pro",
    reasoningEffort: "high",
    contextWindow: 128000,
  });
});

test("spawnInstance omits blank model fields and non-positive contextWindow", async () => {
  const { requests, fetchImpl } = recordingFetch(jsonResponse({ ok: true, threadId: "thread-default" }));
  const result = await apiWithSession(fetchImpl).spawnInstance({
    name: "客服助手",
    description: "",
    builtinModel: "  ",
    reasoningEffort: "",
    contextWindow: 0,
  });
  assert.equal(result.ok, true);
  const body = JSON.parse(requests[0].init.body);
  assert.deepEqual(body, { name: "客服助手", description: "" });
  assert.equal("builtinModel" in body, false);
  assert.equal("reasoningEffort" in body, false);
  assert.equal("contextWindow" in body, false);
});

test("listBuiltinModels passes the model proxy body through verbatim", async () => {
  const body = {
    object: "list",
    data: [
      {
        id: "trae-pro",
        display_name: "TRAE Pro",
        context_window: 128000,
        max_context_window: 256000,
      },
      { id: "trae-lite" },
      { id: "  ", display_name: "Broken" },
    ],
    models: [],
    extra: { untouched: true },
  };
  const { requests, fetchImpl } = recordingFetch(jsonResponse(body));
  const result = await apiWithSession(fetchImpl).listBuiltinModels();
  assert.equal(result.ok, true);
  // No projection happens in electron: the renderer bridge owns normalization.
  assert.deepEqual(result.structured, body);
  assert.deepEqual(result.content, []);
  assert.equal(requests[0].url, "https://control.example/morpheus/api/model-proxy/v1/models");
  assert.equal(requests[0].init.method, "GET");
  assert.equal(requests[0].init.headers.Cookie, "morpheus_session=session-cookie");
});

test("listBuiltinModels passes a non-array / missing body through without inventing a catalog", async () => {
  const passthrough = await apiWithSession(async () =>
    jsonResponse({ unexpected: true }),
  ).listBuiltinModels();
  assert.equal(passthrough.ok, true);
  assert.deepEqual(passthrough.structured, { unexpected: true });

  const empty = await apiWithSession(async () => jsonResponse({})).listBuiltinModels();
  assert.equal(empty.ok, true);
  assert.deepEqual(empty.structured, {});
});

test("listBuiltinModels passes typed control-service failures through", async () => {
  const unauthorized = await apiWithSession(async () =>
    jsonResponse({ ok: false, code: "unauthorized", message: "no session" }, { status: 401 }),
  ).listBuiltinModels();
  assert.equal(unauthorized.ok, false);
  assert.equal(unauthorized.code, "login_required");

  const home = tempHome();
  fs.writeFileSync(path.join(home, "cloud-control.json"), "{ invalid json");
  const invalid = await createCloudAgentApi({
    env: { MORPHEUS_HOME: home },
    getSession: () => "session-cookie",
    fetchImpl: async () => jsonResponse({}),
  }).listBuiltinModels();
  assert.equal(invalid.ok, false);
  assert.equal(invalid.code, "invalid_config");
  fs.rmSync(home, { recursive: true, force: true });
});

test("spawnInstance returns a partial success when the web bind stage fails", async () => {
  const api = apiWithSession(async () =>
    jsonResponse({
      ok: false,
      code: "bot_setup_unknown",
      message: "setup expired",
      threadId: "thread-partial",
      stage: "bind",
    }),
  );
  const result = await api.spawnInstance({
    name: "客服助手",
    botSetupId: "setup-1",
  });
  assert.equal(result.ok, false);
  assert.equal(result.code, "bot_setup_unknown");
  assert.equal(result.threadId, "thread-partial");
  assert.equal(result.stage, "bind");
});

test("spawnInstance reports invalid_response when no threadId is returned", async () => {
  const api = apiWithSession(async () => jsonResponse({ ok: true }));
  const result = await api.spawnInstance({ name: "客服助手" });
  assert.equal(result.ok, false);
  assert.equal(result.code, "invalid_response");
});

test("spawnInstance accepts the 202 pending response and returns threadId + status", async () => {
  const { requests, fetchImpl } = recordingFetch(
    jsonResponse(
      { ok: true, threadId: "spawn0123456789abcdef0123456789ab", status: "pending" },
      { status: 202 },
    ),
  );
  const result = await apiWithSession(fetchImpl).spawnInstance({
    name: "客服助手",
    description: "售前咨询",
  });
  assert.equal(result.ok, true);
  assert.deepEqual(result.structured, {
    threadId: "spawn0123456789abcdef0123456789ab",
    status: "pending",
  });
  assert.deepEqual(result.content, []);
  assert.equal(requests.length, 1);
  assert.equal(requests[0].url, "https://control.example/morpheus/api/instances");
  assert.equal(requests[0].init.method, "POST");
});

test("spawnInstance keeps synchronous validation failures typed", async () => {
  const api = apiWithSession(async () =>
    jsonResponse(
      { ok: false, code: "invalid_name", message: "name is required" },
      { status: 400 },
    ),
  );
  const result = await api.spawnInstance({ name: "" });
  assert.equal(result.ok, false);
  assert.equal(result.code, "invalid_name");
  assert.equal(result.message, "name is required");
});

test("getInstance reads GET /api/instances/{id} with the session cookie", async () => {
  const payload = {
    ok: true,
    threadId: "thread-real",
    spawnId: "spawn-placeholder",
    status: "running",
    error: "",
    name: "客服助手",
  };
  const { requests, fetchImpl } = recordingFetch(jsonResponse(payload));
  const result = await apiWithSession(fetchImpl).getInstance("spawn/placeholder");
  assert.equal(result.ok, true);
  assert.deepEqual(result.structured, payload);
  assert.deepEqual(result.content, []);
  assert.equal(
    requests[0].url,
    "https://control.example/morpheus/api/instances/spawn%2Fplaceholder",
  );
  assert.equal(requests[0].init.method, "GET");
  assert.equal(requests[0].init.headers.Cookie, "morpheus_session=session-cookie");
  assert.equal("body" in requests[0].init, false);
});

test("getInstance maps 404 to a typed failure and rejects an empty id", async () => {
  let calls = 0;
  const notFound = await apiWithSession(async () => {
    calls += 1;
    return jsonResponse(
      { ok: false, code: "not_found", message: "Unknown instance: x" },
      { status: 404 },
    );
  }).getInstance("missing");
  assert.equal(notFound.ok, false);
  assert.equal(notFound.code, "not_found");
  assert.equal(notFound.status, 404);

  const unauthorized = await apiWithSession(async () =>
    jsonResponse({ ok: false, code: "unauthorized", message: "no session" }, { status: 401 }),
  ).getInstance("thread-1");
  assert.equal(unauthorized.ok, false);
  assert.equal(unauthorized.code, "login_required");
  assert.equal(JSON.stringify(unauthorized).includes("session-cookie"), false);

  const empty = await apiWithSession(async () => {
    calls += 1;
    return jsonResponse({});
  }).getInstance("  ");
  assert.equal(empty.ok, false);
  assert.equal(empty.code, "invalid_thread_id");
  assert.equal(calls, 1);
});

test("deleteInstance sends DELETE /api/instances/{id} with the session cookie", async () => {
  const { requests, fetchImpl } = recordingFetch(
    jsonResponse({ ok: true, threadId: "thread/1" }),
  );
  const result = await apiWithSession(fetchImpl).deleteInstance("thread/1");
  assert.equal(result.ok, true);
  assert.deepEqual(result.structured, {
    ok: true,
    threadId: "thread/1",
  });
  assert.deepEqual(result.content, []);
  assert.equal(requests.length, 1);
  assert.equal(
    requests[0].url,
    "https://control.example/morpheus/api/instances/thread%2F1",
  );
  assert.equal(requests[0].init.method, "DELETE");
  assert.equal(
    requests[0].init.headers.Cookie,
    "morpheus_session=session-cookie",
  );
  assert.equal("body" in requests[0].init, false);
});

test("deleteInstance treats an already-missing instance as an idempotent success", async () => {
  const api = apiWithSession(async () =>
    jsonResponse({ ok: true, threadId: "thread-gone" }),
  );
  const result = await api.deleteInstance("thread-gone");
  assert.equal(result.ok, true);
  assert.equal(result.structured.threadId, "thread-gone");
});

test("deleteInstance normalizes a successful response without ok to structured ok:true", async () => {
  const api = apiWithSession(async () =>
    jsonResponse({ threadId: "thread-1" }),
  );
  const result = await api.deleteInstance("thread-1");
  assert.equal(result.ok, true);
  assert.deepEqual(result.structured, {
    ok: true,
    threadId: "thread-1",
  });
});

test("deleteInstance maps 401 to login_required without leaking the session cookie", async () => {
  const api = apiWithSession(async () =>
    jsonResponse({ ok: false, code: "unauthorized", message: "no session" }, { status: 401 }),
  );
  const result = await api.deleteInstance("thread-1");
  assert.equal(result.ok, false);
  assert.equal(result.code, "login_required");
  assert.equal(JSON.stringify(result).includes("session-cookie"), false);
});

test("deleteInstance maps 404 (not owned / missing) to a typed failure", async () => {
  const api = apiWithSession(async () =>
    jsonResponse({ ok: false, code: "not_found", message: "not found" }, { status: 404 }),
  );
  const result = await api.deleteInstance("thread-1");
  assert.equal(result.ok, false);
  assert.equal(result.code, "not_found");
  assert.equal(result.status, 404);
});

test("deleteInstance maps network failures to unreachable and timeouts to timeout", async () => {
  const unreachable = await apiWithSession(async () => {
    throw new TypeError("fetch failed");
  }).deleteInstance("thread-1");
  assert.equal(unreachable.ok, false);
  assert.equal(unreachable.code, "unreachable");

  const timeout = await apiWithSession(
    async (_url, init) =>
      new Promise((_resolve, reject) => {
        init.signal.addEventListener("abort", () => {
          const error = new Error("aborted");
          error.name = "AbortError";
          reject(error);
        });
      }),
    { timeoutMs: 20 },
  ).deleteInstance("thread-1");
  assert.equal(timeout.ok, false);
  assert.equal(timeout.code, "timeout");
});

test("a stalled response body still times out instead of hanging forever", async () => {
  const api = apiWithSession(
    async () => ({
      status: 200,
      ok: true,
      json: () => new Promise(() => {}),
    }),
    { timeoutMs: 30 },
  );
  const started = Date.now();
  const result = await api.deleteInstance("thread-1");
  assert.equal(result.ok, false);
  assert.equal(result.code, "timeout");
  assert.ok(Date.now() - started < 2_000, "body read must be bounded by the timeout");
});

test("deleteInstance rejects an empty thread id before calling the service", async () => {
  let calls = 0;
  const api = apiWithSession(async () => {
    calls += 1;
    return jsonResponse({});
  });
  assert.equal((await api.deleteInstance("")).code, "invalid_thread_id");
  assert.equal((await api.deleteInstance("   ")).code, "invalid_thread_id");
  assert.equal(calls, 0);
});

test("resumeInstance posts to /api/instances/{id}/resume with the session cookie", async () => {
  const { requests, fetchImpl } = recordingFetch(
    jsonResponse({ ok: true, threadId: "thread/1", status: "running" }),
  );
  const result = await apiWithSession(fetchImpl).resumeInstance("thread/1");
  assert.equal(result.ok, true);
  assert.deepEqual(result.structured, {
    ok: true,
    threadId: "thread/1",
    status: "running",
  });
  assert.deepEqual(result.content, []);
  assert.equal(requests.length, 1);
  assert.equal(
    requests[0].url,
    "https://control.example/morpheus/api/instances/thread%2F1/resume",
  );
  assert.equal(requests[0].init.method, "POST");
  assert.equal(
    requests[0].init.headers.Cookie,
    "morpheus_session=session-cookie",
  );
  assert.equal("body" in requests[0].init, false);
});

test("resumeInstance uses the default HTTP budget because the control plane answers 202", async () => {
  const delays = [];
  const realSetTimeout = global.setTimeout;
  global.setTimeout = (fn, delay, ...rest) => {
    delays.push(delay);
    return realSetTimeout(fn, delay, ...rest);
  };
  let result;
  try {
    result = await apiWithSession(async () =>
      jsonResponse(
        { ok: true, threadId: "thread-1", status: "pending", resumed: true },
        { status: 202 },
      ),
    ).resumeInstance("thread-1");
  } finally {
    global.setTimeout = realSetTimeout;
  }
  assert.equal(result.ok, true);
  assert.ok(delays.includes(20_000), `expected default 20s timeout, saw ${delays}`);
  assert.equal(delays.includes(180_000), false);
  assert.equal(result.structured.status, "pending");
});

test("resumeInstance treats an already-running instance as success", async () => {
  const api = apiWithSession(async () =>
    jsonResponse({ ok: true, threadId: "thread-1", status: "running" }),
  );
  const result = await api.resumeInstance("thread-1");
  assert.equal(result.ok, true);
  assert.equal(result.structured.status, "running");
});

test("resumeInstance maps 401 to login_required and 404 to not_found", async () => {
  const unauthorized = await apiWithSession(async () =>
    jsonResponse({ ok: false, code: "unauthorized", message: "no session" }, { status: 401 }),
  ).resumeInstance("thread-1");
  assert.equal(unauthorized.ok, false);
  assert.equal(unauthorized.code, "login_required");
  assert.equal(JSON.stringify(unauthorized).includes("session-cookie"), false);

  const notFound = await apiWithSession(async () =>
    jsonResponse({ ok: false, code: "not_found", message: "not owned" }, { status: 404 }),
  ).resumeInstance("thread-1");
  assert.equal(notFound.ok, false);
  assert.equal(notFound.code, "not_found");
  assert.equal(notFound.status, 404);
});

test("resumeInstance maps network failure to unreachable", async () => {
  const unreachable = await apiWithSession(async () => {
    throw new TypeError("fetch failed");
  }).resumeInstance("thread-1");
  assert.equal(unreachable.ok, false);
  assert.equal(unreachable.code, "unreachable");
});

test("resumeInstance surfaces a typed failure when the service answers ok:false", async () => {
  const api = apiWithSession(async () =>
    jsonResponse({ ok: false, code: "resume_busy", message: "already rebuilding", threadId: "thread-1" }),
  );
  const result = await api.resumeInstance("thread-1");
  assert.equal(result.ok, false);
  assert.equal(result.code, "resume_busy");
  assert.equal(result.threadId, "thread-1");
});

test("resumeInstance rejects an empty thread id before calling the service", async () => {
  let calls = 0;
  const api = apiWithSession(async () => {
    calls += 1;
    return jsonResponse({});
  });
  assert.equal((await api.resumeInstance("")).code, "invalid_thread_id");
  assert.equal((await api.resumeInstance("  ")).code, "invalid_thread_id");
  assert.equal(calls, 0);
});

test("bot setup endpoints use the console session cookie and never leak it in errors", async () => {
  const requests = [];
  const fetchImpl = async (url, init) => {
    requests.push({ url, init });
    if (url.endsWith("/api/bots/new")) {
      return jsonResponse({ ok: true, setupId: "setup-2", url: "https://feishu.example/verify" });
    }
    return jsonResponse({
      ok: true,
      state: "ready",
      appId: "cli_ready",
      profileName: "profile-ready",
      warnings: [],
    });
  };
  const api = apiWithSession(fetchImpl);
  const started = await api.startBotSetup("客服助手");
  assert.equal(started.ok, true);
  assert.equal(started.structured.setupId, "setup-2");
  assert.equal(started.structured.url, "https://feishu.example/verify");
  assert.equal(requests[0].url, "https://control.example/morpheus/api/bots/new");
  assert.equal(requests[0].init.method, "POST");
  assert.equal(requests[0].init.headers.Cookie, "morpheus_session=session-cookie");
  assert.deepEqual(JSON.parse(requests[0].init.body), { name: "客服助手" });

  const polled = await api.pollBotSetup("setup/2");
  assert.equal(polled.ok, true);
  assert.equal(polled.structured.state, "ready");
  assert.equal(polled.structured.appId, "cli_ready");
  assert.equal(
    requests[1].url,
    "https://control.example/morpheus/api/bots/new/setup%2F2",
  );
  assert.equal(requests[1].init.method, "GET");
  assert.equal(requests[1].init.headers.Cookie, "morpheus_session=session-cookie");
});

test("bot setup requires a signed-in session", async () => {
  let calls = 0;
  const api = createCloudAgentApi({
    config: CONFIG,
    getSession: () => "",
    fetchImpl: async () => {
      calls += 1;
      return jsonResponse({});
    },
  });
  const started = await api.startBotSetup("客服助手");
  assert.equal(started.ok, false);
  assert.equal(started.code, "login_required");
  const polled = await api.pollBotSetup("setup-1");
  assert.equal(polled.ok, false);
  assert.equal(polled.code, "login_required");
  assert.equal(calls, 0);
});

test("every route reports login_required without a session and never calls the service", async () => {
  let calls = 0;
  const api = createCloudAgentApi({
    config: CONFIG,
    getSession: () => "",
    fetchImpl: async () => {
      calls += 1;
      return jsonResponse({});
    },
  });
  const results = await Promise.all([
    api.listInstances(),
    api.listBuiltinModels(),
    api.spawnInstance({ name: "客服助手" }),
  ]);
  for (const result of results) {
    assert.equal(result.ok, false);
    assert.equal(result.code, "login_required");
  }
  assert.equal(calls, 0);
});

test("a 401 maps to login_required without leaking the session cookie", async () => {
  const api = apiWithSession(async () =>
    jsonResponse({ code: "unauthorized", message: "session expired" }, { status: 401 }),
  );
  const result = await api.listInstances();
  assert.equal(result.ok, false);
  assert.equal(result.code, "login_required");
  assert.equal(JSON.stringify(result).includes("session-cookie"), false);
});

test("HTTP failures map to typed http_error and keep the service code and message", async () => {
  const api = apiWithSession(async () =>
    jsonResponse({ code: "instance_not_found", message: "no such instance" }, { status: 404 }),
  );
  const result = await api.getInstance("thread-1");
  assert.equal(result.ok, false);
  assert.equal(result.code, "instance_not_found");
  assert.equal(result.message, "no such instance");
  assert.equal(result.status, 404);
  assert.equal(JSON.stringify(result).includes("session-cookie"), false);
});

test("a timeout maps to a typed timeout error", async () => {
  const api = apiWithSession(
    async (_url, init) =>
      new Promise((_resolve, reject) => {
        init.signal.addEventListener("abort", () => {
          const error = new Error("aborted");
          error.name = "AbortError";
          reject(error);
        });
      }),
    { timeoutMs: 20 },
  );
  const result = await api.listInstances();
  assert.equal(result.ok, false);
  assert.equal(result.code, "timeout");
});

test("network failures map to a typed unreachable error", async () => {
  const api = apiWithSession(async () => {
    throw new TypeError("fetch failed");
  });
  const result = await api.listInstances();
  assert.equal(result.ok, false);
  assert.equal(result.code, "unreachable");
  assert.equal(JSON.stringify(result).includes("session-cookie"), false);
});

test("a config file added after startup is picked up by spawn and uses the default HTTP budget", async () => {
  const home = tempHome();
  const requests = [];
  const fetchImpl = async (url, init) => {
    requests.push({ url, init });
    return jsonResponse({ ok: true, threadId: "thread-late" });
  };

  const api = createCloudAgentApi({
    env: { MORPHEUS_HOME: home },
    getSession: () => "session-cookie",
    fetchImpl,
  });
  // Before the file exists, requests use the default production control URL.
  const before = await api.listInstances();
  assert.equal(before.ok, true);
  assert.equal(requests[0].url, "https://sia-workflow.byted.org/morpheus/api/instances");

  fs.writeFileSync(
    path.join(home, "cloud-control.json"),
    JSON.stringify({ url: "http://[::1]:10078", apiKey: "late-key" }),
  );

  // Record the request timeout the client arms; async spawn returns 202 right
  // away, so it must use the default HTTP budget rather than a long spawn one.
  const delays = [];
  const realSetTimeout = global.setTimeout;
  global.setTimeout = (fn, delay, ...rest) => {
    delays.push(delay);
    return realSetTimeout(fn, delay, ...rest);
  };
  let spawned;
  try {
    spawned = await api.spawnInstance({ name: "客服助手" });
  } finally {
    global.setTimeout = realSetTimeout;
  }

  assert.equal(spawned.ok, true);
  assert.equal(spawned.structured.threadId, "thread-late");
  assert.equal(requests[1].url, "http://[::1]:10078/api/instances");
  assert.equal(delays.includes(180_000), false, `spawn must not arm 180s: ${delays}`);
  assert.ok(delays.includes(20_000), `expected default 20s timeout, saw ${delays}`);
  fs.rmSync(home, { recursive: true, force: true });
});

test("projectTasksSnapshot reads GET /api/instances/{id}/project-tasks with the session cookie", async () => {
  const payload = {
    ok: true,
    version: 3,
    projectPath: "/qs_bot",
    tasks: [{ id: "t1", title: "Ship it", status: "doing", progress: [] }],
  };
  const { requests, fetchImpl } = recordingFetch(jsonResponse(payload));
  const result = await apiWithSession(fetchImpl).projectTasksSnapshot("thread/1");
  assert.equal(result.ok, true);
  assert.deepEqual(result.structured, payload);
  assert.deepEqual(result.content, []);
  assert.equal(
    requests[0].url,
    "https://control.example/morpheus/api/instances/thread%2F1/project-tasks",
  );
  assert.equal(requests[0].init.method, "GET");
  assert.equal(requests[0].init.headers.Cookie, "morpheus_session=session-cookie");
  assert.equal("body" in requests[0].init, false);
});

test("projectTasksSnapshot surfaces typed failures and rejects an empty id", async () => {
  const missing = await apiWithSession(async () =>
    jsonResponse({ ok: false, code: "not_found", message: "Unknown instance: x" }, { status: 404 }),
  ).projectTasksSnapshot("missing");
  assert.equal(missing.ok, false);
  assert.equal(missing.code, "not_found");
  assert.equal(missing.status, 404);

  const bodyFailure = await apiWithSession(async () =>
    jsonResponse({ ok: false, code: "project_unavailable", message: "no project board" }),
  ).projectTasksSnapshot("thread-1");
  assert.equal(bodyFailure.ok, false);
  assert.equal(bodyFailure.code, "project_unavailable");

  let calls = 0;
  const empty = await apiWithSession(async () => {
    calls += 1;
    return jsonResponse({});
  }).projectTasksSnapshot("  ");
  assert.equal(empty.ok, false);
  assert.equal(empty.code, "invalid_thread_id");
  assert.equal(calls, 0);
});

test("projectTasksCreate posts title/description/idempotencyKey to the instance route", async () => {
  const payload = {
    ok: true,
    version: 4,
    task: { id: "t2", title: "New task", status: "todo", progress: [] },
  };
  const { requests, fetchImpl } = recordingFetch(jsonResponse(payload, { status: 201 }));
  const result = await apiWithSession(fetchImpl).projectTasksCreate("thread-1", {
    title: "  New task  ",
    description: "  details  ",
    idempotencyKey: " key-1 ",
  });
  assert.equal(result.ok, true);
  assert.deepEqual(result.structured, payload);
  assert.equal(
    requests[0].url,
    "https://control.example/morpheus/api/instances/thread-1/project-tasks",
  );
  assert.equal(requests[0].init.method, "POST");
  assert.equal(requests[0].init.headers.Cookie, "morpheus_session=session-cookie");
  assert.deepEqual(JSON.parse(requests[0].init.body), {
    title: "New task",
    description: "details",
    idempotencyKey: "key-1",
  });
});

test("projectTasksCreate maps 401 to login_required and rejects an empty id", async () => {
  const unauthorized = await apiWithSession(async () =>
    jsonResponse({ ok: false, code: "unauthorized", message: "no session" }, { status: 401 }),
  ).projectTasksCreate("thread-1", { title: "t", description: "", idempotencyKey: "k" });
  assert.equal(unauthorized.ok, false);
  assert.equal(unauthorized.code, "login_required");

  let calls = 0;
  const empty = await apiWithSession(async () => {
    calls += 1;
    return jsonResponse({});
  }).projectTasksCreate("", { title: "t" });
  assert.equal(empty.ok, false);
  assert.equal(empty.code, "invalid_thread_id");
  assert.equal(calls, 0);
});
