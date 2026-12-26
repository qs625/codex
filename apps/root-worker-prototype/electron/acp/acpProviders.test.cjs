const assert = require("node:assert/strict");
const test = require("node:test");

const {
  CLAUDE_DISALLOWED_TOOLS,
  CODEX_CONFIG,
  TRAEX_DISALLOWED_TOOLS,
  createAcpProviderCatalog,
  defaultProviders,
  publicDescriptor,
} = require("./acpProviders.cjs");

test("default providers expose Codex, Claude and a disabled Traex", () => {
  const providers = defaultProviders({ env: {}, platform: "darwin" });
  const byId = new Map(providers.map((provider) => [provider.id, provider]));
  assert.deepEqual([...byId.keys()], ["codex-acp", "claude-acp", "traex-acp"]);

  const codex = byId.get("codex-acp");
  assert.equal(codex.kind, "acp");
  assert.equal(codex.available, true);
  assert.equal(codex.adapter.command, "npx");
  assert.deepEqual(codex.adapter.args, ["-y", "@agentclientprotocol/codex-acp"]);
  assert.equal(codex.adapter.defaultMode, "workspace-write");
  assert.equal(codex.adapter.env.CODEX_CONFIG, CODEX_CONFIG);
  assert.deepEqual(JSON.parse(CODEX_CONFIG), {
    agents: { enabled: false },
    features: { multi_agent: false, multi_agent_v2: false },
  });

  const claude = byId.get("claude-acp");
  assert.equal(claude.adapter.defaultMode, "default");
  assert.deepEqual(claude.adapter.disallowedTools, CLAUDE_DISALLOWED_TOOLS);
  assert.deepEqual(
    claude.adapter.sessionMeta.claudeCode.options.disallowedTools,
    CLAUDE_DISALLOWED_TOOLS,
  );
  assert.ok(CLAUDE_DISALLOWED_TOOLS.includes("ListAgents"));
  assert.ok(CLAUDE_DISALLOWED_TOOLS.includes("SendMessage"));

  const traex = byId.get("traex-acp");
  assert.equal(traex.available, false);
  assert.match(traex.unavailableReason, /bypass_permissions/);
  assert.equal(traex.adapter.defaultMode, "plan");
  assert.deepEqual(traex.adapter.allowedModes, ["plan"]);
  assert.ok(traex.adapter.args.includes("--disable"));
  assert.ok(TRAEX_DISALLOWED_TOOLS.includes("CloseAgent"));
});

test("environment overrides configure adapter commands and Traex opt-in", () => {
  const providers = defaultProviders({
    env: {
      MORPHEUS_ACP_CODEX_COMMAND: "/opt/codex-acp",
      MORPHEUS_ACP_CLAUDE_COMMAND: "/opt/claude-acp",
      MORPHEUS_ACP_TRAEX_ENABLED: "1",
      ANTHROPIC_API_KEY: "test-key",
    },
    platform: "win32",
  });
  const byId = new Map(providers.map((provider) => [provider.id, provider]));
  assert.equal(byId.get("codex-acp").adapter.command, "/opt/codex-acp");
  assert.deepEqual(byId.get("codex-acp").adapter.args, []);
  assert.equal(byId.get("claude-acp").adapter.command, "/opt/claude-acp");
  assert.equal(byId.get("claude-acp").available, true);
  assert.equal(byId.get("traex-acp").available, true);
  assert.equal(byId.get("traex-acp").adapter.command, "traex.exe");
});

test("Claude availability reflects auth evidence", () => {
  const withoutHome = defaultProviders({ env: {}, platform: "darwin" });
  const claudeWithoutHome = withoutHome.find((p) => p.id === "claude-acp");
  assert.equal(claudeWithoutHome.available, false);
  assert.match(claudeWithoutHome.unavailableReason, /credentials/i);

  const withKey = defaultProviders({
    env: { ANTHROPIC_API_KEY: "k" },
    platform: "darwin",
  }).find((p) => p.id === "claude-acp");
  assert.equal(withKey.available, true);
  assert.equal(withKey.unavailableReason, null);
});

test("publicDescriptor omits adapter internals", () => {
  const provider = defaultProviders({ env: {} })[0];
  const descriptor = publicDescriptor(provider);
  assert.equal(descriptor.adapter, undefined);
  assert.equal(descriptor.id, "codex-acp");
  assert.equal(descriptor.kind, "acp");
  assert.equal(descriptor.capabilities.startThread, true);
  assert.equal(descriptor.capabilities.spawnChild, false);
});

test("catalog lists public descriptors and resolves providers by id", () => {
  const catalog = createAcpProviderCatalog({ env: {} });
  const listed = catalog.list();
  assert.equal(listed.length, 3);
  assert.equal(listed.every((entry) => entry.adapter === undefined), true);
  assert.equal(catalog.has("codex-acp"), true);
  assert.equal(catalog.has("native"), false);
  assert.equal(catalog.get("claude-acp").id, "claude-acp");
  assert.equal(catalog.get("missing"), null);
});
