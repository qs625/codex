const assert = require("node:assert/strict");
const fs = require("node:fs");
const os = require("node:os");
const path = require("node:path");
const test = require("node:test");

const {
  controlConfigPath,
  controlMcpUrl,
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

test("control URL gets the /mcp suffix exactly once", () => {
  assert.equal(controlMcpUrl("https://host/path"), "https://host/path/mcp");
  assert.equal(controlMcpUrl("https://host/path/"), "https://host/path/mcp");
  assert.equal(controlMcpUrl("https://host/path/mcp"), "https://host/path/mcp");
  assert.equal(controlMcpUrl(""), "");
});

test("missing configuration is typed, never guessed", () => {
  const home = tempHome();
  const config = resolveControlConfig({ MORPHEUS_HOME: home });
  assert.equal(config.ok, false);
  assert.equal(config.code, "not_configured");
  assert.deepEqual(config.missing.sort(), [
    "MORPHEUS_CONTROL_API_KEY",
    "MORPHEUS_CONTROL_URL",
  ]);
  assert.match(config.message, /cloud-control\.json/);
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

test("an empty apiKey in the file is not_configured", () => {
  const home = tempHome();
  fs.writeFileSync(
    path.join(home, "cloud-control.json"),
    JSON.stringify({ url: "http://file-host:10078", apiKey: "   " }),
  );
  const config = resolveControlConfig({ MORPHEUS_HOME: home });
  assert.equal(config.ok, false);
  assert.equal(config.code, "not_configured");
  assert.deepEqual(config.missing, ["MORPHEUS_CONTROL_API_KEY"]);
  fs.rmSync(home, { recursive: true, force: true });
});

test("controlConfigPath defaults to ~/.morpheus", () => {
  assert.equal(
    controlConfigPath({ HOME: "/Users/alice" }),
    path.join("/Users/alice", ".morpheus", "cloud-control.json"),
  );
  assert.equal(
    controlConfigPath({ HOME: "/Users/alice", MORPHEUS_HOME: "/custom" }),
    path.join("/custom", "cloud-control.json"),
  );
  assert.equal(
    controlConfigPath({ HOME: "/Users/alice", MORPHEUS_HOME: "  /trimmed  " }),
    path.join("/trimmed", "cloud-control.json"),
  );
  assert.equal(
    controlConfigPath({ HOME: "/Users/alice", MORPHEUS_HOME: "   " }),
    path.join("/Users/alice", ".morpheus", "cloud-control.json"),
  );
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

test("listProfiles reads GET /api/profiles with the session cookie", async () => {
  const { requests, fetchImpl } = recordingFetch(
    jsonResponse({ ok: true, profiles: [{ name: "profile-1", appId: "cli_1" }] }),
  );
  const result = await apiWithSession(fetchImpl).listProfiles();
  assert.equal(result.ok, true);
  assert.deepEqual(result.structured, {
    ok: true,
    profiles: [{ name: "profile-1", appId: "cli_1" }],
  });
  assert.equal(requests[0].url, "https://control.example/morpheus/api/profiles");
  assert.equal(requests[0].init.method, "GET");
  assert.equal(requests[0].init.headers.Cookie, "morpheus_session=session-cookie");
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

test("listBuiltinModels maps the model proxy catalog and drops empty ids", async () => {
  const { requests, fetchImpl } = recordingFetch(
    jsonResponse({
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
    }),
  );
  const result = await apiWithSession(fetchImpl).listBuiltinModels();
  assert.equal(result.ok, true);
  assert.deepEqual(result.structured, {
    models: [
      {
        id: "trae-pro",
        displayName: "TRAE Pro",
        contextWindow: 128000,
        maxContextWindow: 256000,
      },
      {
        id: "trae-lite",
        displayName: "trae-lite",
        contextWindow: null,
        maxContextWindow: null,
      },
    ],
  });
  assert.deepEqual(result.content, []);
  assert.equal(requests[0].url, "https://control.example/morpheus/api/model-proxy/v1/models");
  assert.equal(requests[0].init.method, "GET");
  assert.equal(requests[0].init.headers.Cookie, "morpheus_session=session-cookie");
});

test("listBuiltinModels passes typed control-service failures through", async () => {
  const unauthorized = await apiWithSession(async () =>
    jsonResponse({ ok: false, code: "unauthorized", message: "no session" }, { status: 401 }),
  ).listBuiltinModels();
  assert.equal(unauthorized.ok, false);
  assert.equal(unauthorized.code, "login_required");

  const notConfigured = await createCloudAgentApi({
    env: { MORPHEUS_HOME: tempHome() },
    getSession: () => "session-cookie",
    fetchImpl: async () => jsonResponse({}),
  }).listBuiltinModels();
  assert.equal(notConfigured.ok, false);
  assert.equal(notConfigured.code, "not_configured");
});

test("spawnInstance ignores legacy appId/appSecret and never calls MCP", async () => {
  const { requests, fetchImpl } = recordingFetch(jsonResponse({ ok: true, threadId: "thread-2" }));
  const result = await apiWithSession(fetchImpl).spawnInstance({
    appId: "cli_x",
    appSecret: "secret",
    profileName: "客服助手",
    name: "客服助手",
    description: "售前咨询",
  });
  assert.equal(result.ok, true);
  assert.equal(result.structured.threadId, "thread-2");
  assert.equal(requests.length, 1);
  assert.equal(requests[0].url, "https://control.example/morpheus/api/instances");
  assert.deepEqual(JSON.parse(requests[0].init.body), {
    name: "客服助手",
    description: "售前咨询",
  });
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

test("sendInput posts the text to /api/instances/{id}/input", async () => {
  const { requests, fetchImpl } = recordingFetch(jsonResponse({ ok: true }));
  const result = await apiWithSession(fetchImpl).sendInput("thread/1", "你好");
  assert.equal(result.ok, true);
  assert.deepEqual(result.structured, { ok: true });
  assert.equal(requests[0].url, "https://control.example/morpheus/api/instances/thread%2F1/input");
  assert.equal(requests[0].init.method, "POST");
  assert.equal(requests[0].init.headers.Cookie, "morpheus_session=session-cookie");
  assert.deepEqual(JSON.parse(requests[0].init.body), { text: "你好" });
});

test("readConversation reads GET /api/instances/{id}/thread", async () => {
  const threadPayload = { ok: true, threadId: "thread-1", thread: { id: "thread-1", turns: [] } };
  const { requests, fetchImpl } = recordingFetch(jsonResponse(threadPayload));
  const result = await apiWithSession(fetchImpl).readConversation("thread-1");
  assert.equal(result.ok, true);
  assert.deepEqual(result.structured, threadPayload);
  assert.deepEqual(result.content, []);
  assert.equal(requests[0].url, "https://control.example/morpheus/api/instances/thread-1/thread");
  assert.equal(requests[0].init.method, "GET");
  assert.equal(requests[0].init.headers.Cookie, "morpheus_session=session-cookie");
});

test("sendInput and readConversation reject an empty thread id before calling the service", async () => {
  let calls = 0;
  const api = apiWithSession(async () => {
    calls += 1;
    return jsonResponse({});
  });
  assert.equal((await api.sendInput("", "hi")).code, "invalid_thread_id");
  assert.equal((await api.readConversation("  ")).code, "invalid_thread_id");
  assert.equal(calls, 0);
});

test("deleteInstance sends DELETE /api/instances/{id} with the session cookie", async () => {
  const { requests, fetchImpl } = recordingFetch(
    jsonResponse({ ok: true, threadId: "thread/1", deleted: true }),
  );
  const result = await apiWithSession(fetchImpl).deleteInstance("thread/1");
  assert.equal(result.ok, true);
  assert.deepEqual(result.structured, {
    ok: true,
    threadId: "thread/1",
    deleted: true,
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
    jsonResponse({ ok: true, threadId: "thread-gone", deleted: false }),
  );
  const result = await api.deleteInstance("thread-gone");
  assert.equal(result.ok, true);
  assert.equal(result.structured.deleted, false);
  assert.equal(result.structured.threadId, "thread-gone");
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
    jsonResponse({ ok: true, threadId: "thread/1", status: "running", resumed: true }),
  );
  const result = await apiWithSession(fetchImpl).resumeInstance("thread/1");
  assert.equal(result.ok, true);
  assert.deepEqual(result.structured, {
    ok: true,
    threadId: "thread/1",
    status: "running",
    resumed: true,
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

test("resumeInstance gives the rebuild the long spawn budget", async () => {
  const delays = [];
  const realSetTimeout = global.setTimeout;
  global.setTimeout = (fn, delay, ...rest) => {
    delays.push(delay);
    return realSetTimeout(fn, delay, ...rest);
  };
  let result;
  try {
    result = await apiWithSession(async () =>
      jsonResponse({ ok: true, threadId: "thread-1", status: "running", resumed: true }),
    ).resumeInstance("thread-1");
  } finally {
    global.setTimeout = realSetTimeout;
  }
  assert.equal(result.ok, true);
  assert.ok(delays.includes(180_000), `expected 180s timeout, saw ${delays}`);
});

test("resumeInstance treats an already-running instance as success with resumed:false", async () => {
  const api = apiWithSession(async () =>
    jsonResponse({ ok: true, threadId: "thread-1", status: "running", resumed: false }),
  );
  const result = await api.resumeInstance("thread-1");
  assert.equal(result.ok, true);
  assert.equal(result.structured.resumed, false);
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

test("user auth tools report tool_unavailable without calling the control service", async () => {
  let calls = 0;
  const api = apiWithSession(async () => {
    calls += 1;
    return jsonResponse({});
  });
  for (const result of [
    await api.beginUserAuth("profile-1"),
    await api.pollUserAuth("profile-1"),
  ]) {
    assert.equal(result.ok, false);
    assert.equal(result.code, "tool_unavailable");
    assert.match(result.message, /lark_auth_login/);
    assert.equal(result.tool, "lark_auth_login");
  }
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
    api.listProfiles(),
    api.spawnInstance({ name: "客服助手" }),
    api.sendInput("thread-1", "hi"),
    api.readConversation("thread-1"),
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
  const result = await api.sendInput("thread-1", "hi");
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
  // Before the file exists the API is a typed failure, not a crash.
  const before = await api.listInstances();
  assert.equal(before.ok, false);
  assert.equal(before.code, "not_configured");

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
  assert.equal(requests[0].url, "http://[::1]:10078/api/instances");
  assert.equal(delays.includes(180_000), false, `spawn must not arm 180s: ${delays}`);
  assert.ok(delays.includes(20_000), `expected default 20s timeout, saw ${delays}`);
  fs.rmSync(home, { recursive: true, force: true });
});
