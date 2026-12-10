const assert = require("node:assert/strict");
const test = require("node:test");

const {
  ControlMcpClient,
  callControlTool,
  controlMcpUrl,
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

test("missing configuration is typed, never guessed", () => {
  const config = resolveControlConfig({});
  assert.equal(config.ok, false);
  assert.equal(config.code, "not_configured");
  assert.deepEqual(config.missing.sort(), [
    "MORPHEUS_CONTROL_API_KEY",
    "MORPHEUS_CONTROL_URL",
  ]);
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
    newBot: true,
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
    newBot: true,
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

test("spawnInstance refuses a new bot without credentials before spawning", async () => {
  const { calls, fetchImpl } = cloudApiFetch({
    spawnResult: { content: [], structuredContent: { threadId: "thread-x" } },
    bindResult: { content: [], structuredContent: { ok: true } },
  });
  const api = createCloudAgentApi({
    config: { ok: true, url: "https://control/mcp", apiKey: "k" },
    fetchImpl,
  });
  const result = await api.spawnInstance({
    newBot: true,
    appId: "cli_x",
    appSecret: "",
  });
  assert.equal(result.ok, false);
  assert.equal(result.code, "bind_missing_credentials");
  assert.deepEqual(calls, []);
});

test("spawnInstance refuses profile reuse before spawning anything", async () => {
  const { calls, fetchImpl } = cloudApiFetch({
    spawnResult: { content: [], structuredContent: { threadId: "thread-3" } },
    bindResult: { content: [], structuredContent: { ok: true } },
  });
  const api = createCloudAgentApi({
    config: { ok: true, url: "https://control/mcp", apiKey: "k" },
    fetchImpl,
  });
  const result = await api.spawnInstance({ newBot: false, profileName: "已有 bot" });
  assert.equal(result.ok, false);
  assert.equal(result.code, "bind_reuse_unavailable");
  assert.deepEqual(calls, []);
});

test("spawnInstance sends the initial instruction as the first user input", async () => {
  const { calls, fetchImpl } = cloudApiFetch({
    spawnResult: { content: [], structuredContent: { threadId: "thread-4" } },
    bindResult: { content: [], structuredContent: { ok: true } },
  });
  const api = createCloudAgentApi({
    config: { ok: true, url: "https://control/mcp", apiKey: "k" },
    fetchImpl,
  });
  const result = await api.spawnInstance({
    newBot: true,
    appId: "cli_x",
    appSecret: "secret",
    initialInstruction: "你好，请介绍你能做什么",
  });
  assert.equal(result.ok, true);
  assert.deepEqual(
    calls.map((call) => call.name),
    ["spawn_instance", "lark_bind_profile", "send_input"],
  );
  assert.deepEqual(calls[2].args, {
    threadId: "thread-4",
    input: [{ type: "text", text: "你好，请介绍你能做什么" }],
  });
});

test("spawnInstance leaves no input when the initial instruction is blank", async () => {
  const { calls, fetchImpl } = cloudApiFetch({
    spawnResult: { content: [], structuredContent: { threadId: "thread-5" } },
    bindResult: { content: [], structuredContent: { ok: true } },
  });
  const api = createCloudAgentApi({
    config: { ok: true, url: "https://control/mcp", apiKey: "k" },
    fetchImpl,
  });
  const result = await api.spawnInstance({
    newBot: true,
    appId: "cli_x",
    appSecret: "secret",
    initialInstruction: "   ",
  });
  assert.equal(result.ok, true);
  assert.deepEqual(
    calls.map((call) => call.name),
    ["spawn_instance", "lark_bind_profile"],
  );
});
