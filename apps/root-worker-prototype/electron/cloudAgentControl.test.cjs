const assert = require("node:assert/strict");
const fs = require("node:fs");
const os = require("node:os");
const path = require("node:path");
const test = require("node:test");

const {
  ControlMcpClient,
  callControlTool,
  controlMcpUrl,
  controlConfigPath,
  createCloudAgentApi,
  extractSseJson,
  resolveControlConfig,
} = require("./cloudAgentControl.cjs");

function jsonResponse(body, { status = 200, headers = {} } = {}) {
  return new Response(JSON.stringify(body), {
    status,
    headers: { "content-type": "application/json", ...headers },
  });
}

test("control URL gets the /mcp suffix exactly once", () => {
  assert.equal(controlMcpUrl("https://host/path"), "https://host/path/mcp");
  assert.equal(controlMcpUrl("https://host/path/"), "https://host/path/mcp");
  assert.equal(controlMcpUrl("https://host/path/mcp"), "https://host/path/mcp");
  assert.equal(controlMcpUrl(""), "");
});

function tempHome() {
  return fs.mkdtempSync(path.join(os.tmpdir(), "morpheus-control-"));
}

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

test("SSE responses resolve by request id", () => {
  const body = [
    "event: message",
    'data: {"jsonrpc":"2.0","method":"progress"}',
    "",
    "event: message",
    'data: {"jsonrpc":"2.0","id":7,"result":{"ok":true}}',
    "",
  ].join("\n");
  assert.deepEqual(extractSseJson(body, 7), {
    jsonrpc: "2.0",
    id: 7,
    result: { ok: true },
  });
  assert.equal(extractSseJson(body, 8), null);
});

test("a missing tool is reported as tool_unavailable with the available names", async () => {
  const calls = [];
  const fetchImpl = async (_url, init) => {
    const body = JSON.parse(init.body);
    calls.push(body);
    if (body.method === "initialize") {
      return jsonResponse(
        { jsonrpc: "2.0", id: body.id, result: {} },
        { headers: { "mcp-session-id": "session-1" } },
      );
    }
    if (body.method === "notifications/initialized") {
      return new Response(null, { status: 202 });
    }
    if (body.method === "tools/list") {
      return jsonResponse({
        jsonrpc: "2.0",
        id: body.id,
        result: { tools: [{ name: "spawn_instance" }, { name: "send_input" }] },
      });
    }
    throw new Error(`unexpected ${body.method}`);
  };

  const result = await callControlTool(
    "list_instances",
    {},
    {
      config: { ok: true, url: "https://control/mcp", apiKey: "k" },
      fetchImpl,
    },
  );
  assert.equal(result.ok, false);
  assert.equal(result.code, "tool_unavailable");
  assert.deepEqual(result.available, ["spawn_instance", "send_input"]);
  assert.equal(calls[0].method, "initialize");
});

test("tool results and typed tool errors pass through", async () => {
  const fetchImpl = async (_url, init) => {
    const body = JSON.parse(init.body);
    if (body.method === "initialize") {
      return jsonResponse({ jsonrpc: "2.0", id: body.id, result: {} });
    }
    if (body.method === "notifications/initialized") {
      return new Response(null, { status: 202 });
    }
    if (body.method === "tools/list") {
      return jsonResponse({
        jsonrpc: "2.0",
        id: body.id,
        result: { tools: [{ name: "spawn_instance", inputSchema: { type: "object" } }] },
      });
    }
    if (body.method === "tools/call") {
      return jsonResponse({
        jsonrpc: "2.0",
        id: body.id,
        result: {
          content: [],
          isError: true,
          structuredContent: {
            code: "sandbox_not_configured",
            message: "missing MORPHEUS_SANDBOX_ID",
          },
        },
      });
    }
    throw new Error(`unexpected ${body.method}`);
  };

  const result = await callControlTool(
    "spawn_instance",
    { name: "x" },
    {
      config: { ok: true, url: "https://control/mcp", apiKey: "k" },
      fetchImpl,
    },
  );
  assert.equal(result.ok, false);
  assert.equal(result.code, "sandbox_not_configured");
  assert.match(result.message, /MORPHEUS_SANDBOX_ID/);
});

test("an unauthorized response is typed instead of throwing", async () => {
  const result = await callControlTool(
    "list_instances",
    {},
    {
      config: { ok: true, url: "https://control/mcp", apiKey: "wrong" },
      fetchImpl: async () => new Response("", { status: 401 }),
    },
  );
  assert.equal(result.ok, false);
  assert.equal(result.code, "unauthorized");
});

test("an expired MCP session re-initializes and retries the request once", async () => {
  const calls = [];
  let session = null;
  let expiredOnce = false;
  const fetchImpl = async (_url, init) => {
    const body = JSON.parse(init.body);
    calls.push({ method: body.method, session: init.headers["Mcp-Session-Id"] ?? null });
    if (body.method === "initialize") {
      session = `session-${calls.length}`;
      return jsonResponse(
        { jsonrpc: "2.0", id: body.id, result: {} },
        { headers: { "mcp-session-id": session } },
      );
    }
    if (body.method === "notifications/initialized") {
      return new Response(null, { status: 202 });
    }
    // The first tools/list still carries the pod-lost session id.
    if (body.method === "tools/list" && !expiredOnce && init.headers["Mcp-Session-Id"]) {
      expiredOnce = true;
      return new Response("Unauthorized: Session not found", { status: 401 });
    }
    if (body.method === "tools/list") {
      return jsonResponse({
        jsonrpc: "2.0",
        id: body.id,
        result: { tools: [{ name: "list_instances", inputSchema: { type: "object" } }] },
      });
    }
    if (body.method === "tools/call") {
      return jsonResponse({
        jsonrpc: "2.0",
        id: body.id,
        result: { content: [], structuredContent: { instances: [] } },
      });
    }
    throw new Error(`unexpected ${body.method}`);
  };

  const result = await callControlTool(
    "list_instances",
    {},
    {
      config: { ok: true, url: "https://control/mcp", apiKey: "k" },
      fetchImpl,
    },
  );
  assert.equal(result.ok, true);
  assert.deepEqual(result.structured, { instances: [] });

  const methods = calls.map((call) => call.method);
  assert.deepEqual(
    methods.filter((method) => method !== "notifications/initialized"),
    ["initialize", "tools/list", "initialize", "tools/list", "tools/call"],
  );
  // The retried tools/list must not reuse the dead session id.
  const listed = calls.filter((call) => call.method === "tools/list");
  assert.equal(listed.length, 2);
  assert.notEqual(listed[0].session, listed[1].session);
  assert.equal(listed[1].session, session);
});

test("a 401 with a non-session body stays unauthorized and is not retried", async () => {
  const calls = [];
  const fetchImpl = async (_url, init) => {
    const body = JSON.parse(init.body);
    calls.push(body.method);
    if (body.method === "initialize") {
      return jsonResponse(
        { jsonrpc: "2.0", id: body.id, result: {} },
        { headers: { "mcp-session-id": "session-1" } },
      );
    }
    if (body.method === "notifications/initialized") {
      return new Response(null, { status: 202 });
    }
    return new Response("Unauthorized", { status: 401 });
  };

  const result = await callControlTool(
    "list_instances",
    {},
    {
      config: { ok: true, url: "https://control/mcp", apiKey: "wrong" },
      fetchImpl,
    },
  );
  assert.equal(result.ok, false);
  assert.equal(result.code, "unauthorized");
  assert.deepEqual(
    calls.filter((method) => method !== "notifications/initialized"),
    ["initialize", "tools/list"],
  );
});

test("a session that never recovers is a typed error with a bounded retry", async () => {
  let calls = 0;
  const fetchImpl = async (_url, init) => {
    const body = JSON.parse(init.body);
    calls += 1;
    if (body.method === "initialize") {
      return jsonResponse(
        { jsonrpc: "2.0", id: body.id, result: {} },
        { headers: { "mcp-session-id": "dead-session" } },
      );
    }
    if (body.method === "notifications/initialized") {
      return new Response(null, { status: 202 });
    }
    return new Response("Unauthorized: Session not found", { status: 401 });
  };

  const result = await callControlTool(
    "list_instances",
    {},
    {
      config: { ok: true, url: "https://control/mcp", apiKey: "k" },
      fetchImpl,
    },
  );
  assert.equal(result.ok, false);
  assert.equal(result.code, "session_expired");
  assert.match(result.message, /session/i);
  // initialize+notifications+tools/list(401), then the same three once more;
  // no third attempt.
  assert.equal(calls, 6);
});

test("client reuses the MCP session id from initialize", async () => {
  const seen = [];
  const client = new ControlMcpClient({
    url: "https://control/mcp",
    apiKey: "k",
    fetchImpl: async (_url, init) => {
      seen.push(init.headers);
      const body = JSON.parse(init.body);
      if (body.method === "initialize") {
        return jsonResponse(
          { jsonrpc: "2.0", id: body.id, result: {} },
          { headers: { "mcp-session-id": "abc" } },
        );
      }
      if (body.method === "notifications/initialized") {
        return new Response(null, { status: 202 });
      }
      return jsonResponse({
        jsonrpc: "2.0",
        id: body.id,
        result: { tools: [] },
      });
    },
  });
  await client.listTools();
  assert.equal(seen.at(-1)["Mcp-Session-Id"], "abc");
  assert.equal(seen.at(-1).Authorization, "Bearer k");
});

test("only schema-declared arguments are forwarded (control tools reject extra fields)", async () => {
  let forwarded = null;
  const fetchImpl = async (_url, init) => {
    const body = JSON.parse(init.body);
    if (body.method === "initialize") {
      return jsonResponse({ jsonrpc: "2.0", id: body.id, result: {} });
    }
    if (body.method === "notifications/initialized") {
      return new Response(null, { status: 202 });
    }
    if (body.method === "tools/list") {
      return jsonResponse({
        jsonrpc: "2.0",
        id: body.id,
        result: {
          tools: [
            {
              name: "spawn_instance",
              inputSchema: {
                type: "object",
                properties: { cwd: { type: "string" } },
                additionalProperties: false,
              },
            },
          ],
        },
      });
    }
    forwarded = body.params.arguments;
    return jsonResponse({
      jsonrpc: "2.0",
      id: body.id,
      result: { content: [], structuredContent: { threadId: "t" } },
    });
  };
  const result = await callControlTool(
    "spawn_instance",
    { cwd: "/w", name: "客服助手", appSecret: "secret" },
    {
      config: { ok: true, url: "https://control/mcp", apiKey: "k" },
      fetchImpl,
    },
  );
  assert.equal(result.ok, true);
  assert.deepEqual(forwarded, { cwd: "/w" });
});

function cloudApiFetch({ spawnResult, bindResult }) {
  const calls = [];
  const fetchImpl = async (_url, init) => {
    const body = JSON.parse(init.body);
    if (body.method === "initialize") {
      return jsonResponse({ jsonrpc: "2.0", id: body.id, result: {} });
    }
    if (body.method === "notifications/initialized") {
      return new Response(null, { status: 202 });
    }
    if (body.method === "tools/list") {
      return jsonResponse({
        jsonrpc: "2.0",
        id: body.id,
        result: {
          tools: [
            {
              name: "spawn_instance",
              inputSchema: {
                type: "object",
                properties: { cwd: { type: "string" } },
                additionalProperties: false,
              },
            },
            {
              name: "lark_bind_profile",
              inputSchema: {
                type: "object",
                properties: {
                  threadId: { type: "string" },
                  appId: { type: "string" },
                  appSecret: { type: "string" },
                  name: { type: "string" },
                },
                additionalProperties: false,
              },
            },
            {
              name: "send_input",
              inputSchema: {
                type: "object",
                properties: { threadId: { type: "string" }, input: {} },
                additionalProperties: false,
              },
            },
          ],
        },
      });
    }
    if (body.method === "tools/call") {
      calls.push({ name: body.params.name, args: body.params.arguments });
      const outcome =
        body.params.name === "spawn_instance"
          ? spawnResult
          : body.params.name === "send_input"
            ? { content: [], structuredContent: { ok: true } }
            : bindResult;
      return jsonResponse({ jsonrpc: "2.0", id: body.id, result: outcome });
    }
    throw new Error(`unexpected ${body.method}`);
  };
  return { calls, fetchImpl };
}

test("spawnInstance creates the instance then binds the new bot", async () => {
  const { calls, fetchImpl } = cloudApiFetch({
    spawnResult: { content: [], structuredContent: { threadId: "thread-1" } },
    bindResult: { content: [], structuredContent: { ok: true } },
  });
  const api = createCloudAgentApi({
    config: { ok: true, url: "https://control/mcp", apiKey: "k" },
    fetchImpl,
  });
  const result = await api.spawnInstance({
    appId: "cli_x",
    appSecret: "secret",
    profileName: "客服助手",
  });
  assert.equal(result.ok, true);
  assert.deepEqual(
    calls.map((call) => call.name),
    ["spawn_instance", "lark_bind_profile"],
  );
  assert.deepEqual(calls[1].args, {
    threadId: "thread-1",
    appId: "cli_x",
    appSecret: "secret",
    name: "客服助手",
  });
});

test("spawnInstance creates an unbound instance when bot binding is skipped", async () => {
  const { calls, fetchImpl } = cloudApiFetch({
    spawnResult: { content: [], structuredContent: { threadId: "thread-unbound" } },
    bindResult: { content: [], structuredContent: { ok: true } },
  });
  const api = createCloudAgentApi({
    config: { ok: true, url: "https://control/mcp", apiKey: "k" },
    fetchImpl,
  });
  const result = await api.spawnInstance({
    name: "客服助手",
    description: "售前咨询",
  });
  assert.equal(result.ok, true);
  assert.equal(result.structured.threadId, "thread-unbound");
  assert.deepEqual(
    calls.map((call) => call.name),
    ["spawn_instance"],
  );
});

test("spawnInstance uses the bot setup web endpoint when a ready botSetupId is given", async () => {
  const requests = [];
  const fetchImpl = async (url, init) => {
    requests.push({ url, init });
    return jsonResponse({
      ok: true,
      threadId: "thread-setup",
    });
  };
  const api = createCloudAgentApi({
    config: { ok: true, url: "https://control.example/morpheus/mcp", apiKey: "k" },
    getSession: () => "session-cookie",
    fetchImpl,
  });
  const result = await api.spawnInstance({
    name: "客服助手",
    description: "售前咨询",
    botSetupId: "setup-1",
  });
  assert.equal(result.ok, true);
  assert.equal(result.structured.threadId, "thread-setup");
  assert.equal("warnings" in result.structured, false);
  assert.equal(requests.length, 1);
  assert.equal(requests[0].url, "https://control.example/morpheus/api/instances");
  assert.equal(requests[0].init.method, "POST");
  assert.equal(requests[0].init.headers.Cookie, "morpheus_session=session-cookie");
  assert.deepEqual(JSON.parse(requests[0].init.body), {
    name: "客服助手",
    description: "售前咨询",
    botSetupId: "setup-1",
    newBot: true,
  });
});

test("spawnInstance returns a partial success when the web bind stage fails", async () => {
  const api = createCloudAgentApi({
    config: { ok: true, url: "https://control.example/morpheus/mcp", apiKey: "k" },
    getSession: () => "session-cookie",
    fetchImpl: async () =>
      jsonResponse({
        ok: false,
        code: "bot_setup_unknown",
        message: "setup expired",
        threadId: "thread-partial",
        stage: "bind",
      }),
  });
  const result = await api.spawnInstance({
    name: "客服助手",
    botSetupId: "setup-1",
  });
  assert.equal(result.ok, false);
  assert.equal(result.code, "bot_setup_unknown");
  assert.equal(result.threadId, "thread-partial");
  assert.equal(result.stage, "bind");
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
  const api = createCloudAgentApi({
    config: { ok: true, url: "https://control.example/morpheus/mcp", apiKey: "k" },
    getSession: () => "session-cookie",
    fetchImpl,
  });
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
    config: { ok: true, url: "https://control/morpheus/mcp", apiKey: "k" },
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

test("spawnInstance surfaces a bind failure as instance-created-but-unbound", async () => {
  const { fetchImpl } = cloudApiFetch({
    spawnResult: { content: [], structuredContent: { threadId: "thread-2" } },
    bindResult: {
      content: [],
      isError: true,
      structuredContent: { code: "invalid_app_secret", message: "bad secret" },
    },
  });
  const api = createCloudAgentApi({
    config: { ok: true, url: "https://control/mcp", apiKey: "k" },
    fetchImpl,
  });
  const result = await api.spawnInstance({
    appId: "cli_x",
    appSecret: "secret",
  });
  assert.equal(result.ok, false);
  assert.equal(result.code, "invalid_app_secret");
  assert.match(result.message, /thread-2/);
  // A partial failure must carry the created thread so the UI cannot spawn a
  // duplicate instance on retry.
  assert.equal(result.threadId, "thread-2");
  assert.equal(result.stage, "bind");
});

test("spawnInstance ignores a legacy initialInstruction and never sends input", async () => {
  const { calls, fetchImpl } = cloudApiFetch({
    spawnResult: { content: [], structuredContent: { threadId: "thread-4" } },
    bindResult: { content: [], structuredContent: { ok: true } },
  });
  const api = createCloudAgentApi({
    config: { ok: true, url: "https://control/mcp", apiKey: "k" },
    fetchImpl,
  });
  const result = await api.spawnInstance({
    appId: "cli_x",
    appSecret: "secret",
    initialInstruction: "你好，请介绍你能做什么",
  });
  assert.equal(result.ok, true);
  assert.deepEqual(
    calls.map((call) => call.name),
    ["spawn_instance", "lark_bind_profile"],
  );
  assert.equal(calls.some((call) => call.name === "send_input"), false);
});

test("a config file added after startup still gives spawn its long timeout", async () => {
  const home = tempHome();
  const calls = [];
  const fetchImpl = async (_url, init) => {
    const body = JSON.parse(init.body);
    if (body.method === "initialize") {
      return jsonResponse({ jsonrpc: "2.0", id: body.id, result: {} });
    }
    if (body.method === "notifications/initialized") {
      return new Response(null, { status: 202 });
    }
    if (body.method === "tools/list") {
      return jsonResponse({
        jsonrpc: "2.0",
        id: body.id,
        result: {
          tools: [
            {
              name: "spawn_instance",
              inputSchema: {
                type: "object",
                properties: { cwd: { type: "string" } },
                additionalProperties: false,
              },
            },
            {
              name: "lark_bind_profile",
              inputSchema: {
                type: "object",
                properties: {
                  threadId: { type: "string" },
                  appId: { type: "string" },
                  appSecret: { type: "string" },
                  name: { type: "string" },
                },
                additionalProperties: false,
              },
            },
          ],
        },
      });
    }
    if (body.method === "tools/call") {
      calls.push(body.params.name);
      const structured =
        body.params.name === "spawn_instance"
          ? { threadId: "thread-late" }
          : { ok: true };
      return jsonResponse({
        jsonrpc: "2.0",
        id: body.id,
        result: { content: [], structuredContent: structured },
      });
    }
    throw new Error(`unexpected ${body.method}`);
  };

  const api = createCloudAgentApi({
    env: { MORPHEUS_HOME: home },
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

  // Record the request timeout the client arms; spawn must use 180s even
  // though the config only appeared after startup.
  const delays = [];
  const realSetTimeout = global.setTimeout;
  global.setTimeout = (fn, delay, ...rest) => {
    delays.push(delay);
    return realSetTimeout(fn, delay, ...rest);
  };
  let spawned;
  try {
    spawned = await api.spawnInstance({
      appId: "cli_x",
      appSecret: "secret",
    });
  } finally {
    global.setTimeout = realSetTimeout;
  }

  assert.equal(spawned.ok, true);
  assert.deepEqual(calls, ["spawn_instance", "lark_bind_profile"]);
  assert.ok(delays.includes(180_000), `expected 180s timeout, saw ${delays}`);
  fs.rmSync(home, { recursive: true, force: true });
});

test("concurrent expired sessions share one reconnect and both succeed", async () => {
  let initializes = 0;
  let currentSession = null;
  let deadSession = null;
  let expired = false;
  const expiredListings = [];
  const fetchImpl = async (_url, init) => {
    const body = JSON.parse(init.body);
    const header = init.headers["Mcp-Session-Id"] ?? null;
    if (body.method === "initialize") {
      initializes += 1;
      currentSession = `session-${initializes}`;
      return jsonResponse(
        { jsonrpc: "2.0", id: body.id, result: {} },
        { headers: { "mcp-session-id": currentSession } },
      );
    }
    if (body.method === "notifications/initialized") {
      return new Response(null, { status: 202 });
    }
    if (body.method === "tools/list") {
      // The two racers both still carry the session that the pod dropped.
      if (!expired && header && header === deadSession) {
        expiredListings.push(header);
        // Let both requests reach the dead session before recovering.
        await new Promise((resolve) => setTimeout(resolve, 5));
        if (expiredListings.length === 2) {
          expired = true;
        }
        return new Response("Unauthorized: Session not found", { status: 401 });
      }
      assert.equal(header, currentSession);
      return jsonResponse({
        jsonrpc: "2.0",
        id: body.id,
        result: { tools: [{ name: "list_instances", inputSchema: { type: "object" } }] },
      });
    }
    if (body.method === "tools/call") {
      return jsonResponse({
        jsonrpc: "2.0",
        id: body.id,
        result: { content: [], structuredContent: { instances: [] } },
      });
    }
    throw new Error(`unexpected ${body.method}`);
  };

  const client = new ControlMcpClient({
    url: "https://control/mcp",
    apiKey: "k",
    fetchImpl,
  });
  // Establish a real session first, then simulate the pod restarting.
  await client.listTools();
  deadSession = currentSession;
  client.tools = null;

  const [a, b] = await Promise.all([
    client.callTool("list_instances", {}),
    client.callTool("list_instances", {}),
  ]);
  assert.equal(a.ok, true);
  assert.equal(b.ok, true);
  // Initial connect + exactly one shared reconnect, never one per racer.
  assert.equal(initializes, 2);
  assert.deepEqual(expiredListings, [deadSession, deadSession]);
  assert.notEqual(deadSession, currentSession);
});

test("a JSON 401 body naming the session still triggers reconnect", async () => {
  let session = null;
  let expiredOnce = false;
  const fetchImpl = async (_url, init) => {
    const body = JSON.parse(init.body);
    if (body.method === "initialize") {
      session = "s1";
      return jsonResponse(
        { jsonrpc: "2.0", id: body.id, result: {} },
        { headers: { "mcp-session-id": session } },
      );
    }
    if (body.method === "notifications/initialized") {
      return new Response(null, { status: 202 });
    }
    if (!expiredOnce && init.headers["Mcp-Session-Id"]) {
      expiredOnce = true;
      return new Response(
        JSON.stringify({ message: "Session not found" }),
        { status: 401, headers: { "content-type": "application/json" } },
      );
    }
    return jsonResponse({
      jsonrpc: "2.0",
      id: body.id,
      result: { tools: [{ name: "list_instances", inputSchema: { type: "object" } }] },
    });
  };
  const client = new ControlMcpClient({
    url: "https://control/mcp",
    apiKey: "k",
    fetchImpl,
  });
  const tools = await client.listTools();
  assert.deepEqual(tools.map((tool) => tool.name), ["list_instances"]);
});
