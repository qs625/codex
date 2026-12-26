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

function stubResolver({ npx = null, binaries = {} } = {}) {
  return {
    resolve(name) {
      return binaries[name] ?? null;
    },
    resolveNpx() {
      return npx;
    },
  };
}

const NPX_RESOLVED = {
  kind: "npx",
  command: "/opt/homebrew/bin/npx",
  argsPrefix: [],
  dirs: ["/opt/homebrew/bin"],
  nodePath: "/opt/homebrew/bin/node",
  source: "candidate",
};

test("default providers expose Codex, Claude and a disabled Traex", () => {
  const providers = defaultProviders({
    env: {},
    platform: "darwin",
    resolver: stubResolver({ npx: NPX_RESOLVED }),
  });
  const byId = new Map(providers.map((provider) => [provider.id, provider]));
  assert.deepEqual([...byId.keys()], ["codex-acp", "claude-acp", "traex-acp"]);

  const codex = byId.get("codex-acp");
  assert.equal(codex.kind, "acp");
  assert.equal(codex.available, true);
  assert.equal(codex.adapter.command, "/opt/homebrew/bin/npx");
  assert.deepEqual(codex.adapter.resolvedDirs, ["/opt/homebrew/bin"]);
  assert.equal(codex.adapter.resolvedSource, "candidate");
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
    resolver: stubResolver({
      binaries: {
        "traex.exe": {
          path: "/opt/traex/traex.exe",
          dir: "/opt/traex",
          source: "candidate",
        },
      },
    }),
  });
  const byId = new Map(providers.map((provider) => [provider.id, provider]));
  assert.equal(byId.get("codex-acp").adapter.command, "/opt/codex-acp");
  assert.deepEqual(byId.get("codex-acp").adapter.args, []);
  assert.equal(byId.get("claude-acp").adapter.command, "/opt/claude-acp");
  assert.equal(byId.get("claude-acp").available, true);
  assert.equal(byId.get("traex-acp").available, true);
  assert.equal(byId.get("traex-acp").adapter.command, "/opt/traex/traex.exe");
  assert.deepEqual(byId.get("traex-acp").adapter.resolvedDirs, ["/opt/traex"]);
});

test("Claude availability reflects auth evidence", () => {
  const withoutHome = defaultProviders({
    env: {},
    platform: "darwin",
    resolver: stubResolver({ npx: NPX_RESOLVED }),
  });
  const claudeWithoutHome = withoutHome.find((p) => p.id === "claude-acp");
  assert.equal(claudeWithoutHome.available, false);
  assert.match(claudeWithoutHome.unavailableReason, /credentials/i);
  assert.equal(claudeWithoutHome.unavailableCode, "acp_provider_unavailable");

  const withKey = defaultProviders({
    env: { ANTHROPIC_API_KEY: "k" },
    platform: "darwin",
    resolver: stubResolver({ npx: NPX_RESOLVED }),
  }).find((p) => p.id === "claude-acp");
  assert.equal(withKey.available, true);
  assert.equal(withKey.unavailableReason, null);
});

test("missing adapters mark providers unavailable with an actionable reason", () => {
  const providers = defaultProviders({
    env: { ANTHROPIC_API_KEY: "k", MORPHEUS_ACP_TRAEX_ENABLED: "1" },
    platform: "darwin",
    resolver: stubResolver(),
  });
  const byId = new Map(providers.map((provider) => [provider.id, provider]));
  for (const id of ["codex-acp", "claude-acp", "traex-acp"]) {
    const provider = byId.get(id);
    assert.equal(provider.available, false, `${id} must be unavailable`);
    assert.equal(provider.unavailableCode, "acp_adapter_not_found");
    assert.match(provider.unavailableReason, /MORPHEUS_ACP_/);
  }
  assert.equal(
    publicDescriptor(byId.get("codex-acp")).unavailableReason,
    byId.get("codex-acp").unavailableReason,
  );
});

test("node + npx-cli fallback prepends the npx-cli path to adapter args", () => {
  const providers = defaultProviders({
    env: {},
    platform: "darwin",
    resolver: stubResolver({
      npx: {
        kind: "node-npx-cli",
        command: "/opt/node/bin/node",
        argsPrefix: ["/opt/node/lib/node_modules/npm/bin/npx-cli.js"],
        dirs: ["/opt/node/bin"],
        nodePath: "/opt/node/bin/node",
        source: "candidate+npx-cli",
      },
    }),
  });
  const codex = providers.find((p) => p.id === "codex-acp");
  assert.equal(codex.adapter.command, "/opt/node/bin/node");
  assert.deepEqual(codex.adapter.args, [
    "/opt/node/lib/node_modules/npm/bin/npx-cli.js",
    "-y",
    "@agentclientprotocol/codex-acp",
  ]);
  assert.deepEqual(codex.adapter.resolvedDirs, ["/opt/node/bin"]);
});

test("publicDescriptor omits adapter internals", () => {
  const provider = defaultProviders({
    env: {},
    resolver: stubResolver({ npx: NPX_RESOLVED }),
  })[0];
  const descriptor = publicDescriptor(provider);
  assert.equal(descriptor.adapter, undefined);
  assert.equal(descriptor.unavailableCode, undefined);
  assert.equal(descriptor.id, "codex-acp");
  assert.equal(descriptor.kind, "acp");
  assert.equal(descriptor.capabilities.startThread, true);
  assert.equal(descriptor.capabilities.spawnChild, false);
});

test("catalog lists public descriptors and resolves providers by id", () => {
  const catalog = createAcpProviderCatalog({
    env: {},
    resolver: stubResolver({ npx: NPX_RESOLVED }),
  });
  const listed = catalog.list();
  assert.equal(listed.length, 3);
  assert.equal(listed.every((entry) => entry.adapter === undefined), true);
  assert.equal(catalog.has("codex-acp"), true);
  assert.equal(catalog.has("native"), false);
  assert.equal(catalog.get("claude-acp").id, "claude-acp");
  assert.equal(catalog.get("missing"), null);
});
