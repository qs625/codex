"use strict";

const CLAUDE_DISALLOWED_TOOLS = [
  "Agent",
  "Task",
  "SendMessage",
  "TaskStop",
  "TeamCreate",
  "TeamDelete",
  "TaskCreate",
  "TaskUpdate",
  "TaskList",
  "TaskGet",
  "EnterWorktree",
  "ExitWorktree",
  "ListAgents",
];

const CODEX_CONFIG = JSON.stringify({
  agents: { enabled: false },
  features: {
    multi_agent: false,
    multi_agent_v2: false,
  },
});

const TRAEX_DISALLOWED_TOOLS = [
  "Agent",
  "ListAgents",
  "CloseAgent",
  "SendMessage",
  "TaskStop",
  "TaskCreate",
  "TaskGet",
  "TaskList",
  "TaskUpdate",
];

function capabilities(overrides = {}) {
  return {
    startThread: true,
    sendInput: true,
    closeThread: true,
    listChildren: false,
    restoreThread: true,
    restoreSnapshot: false,
    eventStream: true,
    spawnChild: false,
    compact: false,
    workflow: false,
    pollEvent: false,
    commandSession: false,
    permissions: true,
    dynamicTools: false,
    ...overrides,
  };
}

function defaultProviders({ env = process.env, platform = process.platform } = {}) {
  const codexOverride = env.MORPHEUS_ACP_CODEX_COMMAND;
  const claudeOverride = env.MORPHEUS_ACP_CLAUDE_COMMAND;
  const traexOverride = env.MORPHEUS_ACP_TRAEX_COMMAND;
  const traexEnabled = env.MORPHEUS_ACP_TRAEX_ENABLED === "1";
  const claudeAuthReady =
    Boolean(env.ANTHROPIC_API_KEY) ||
    Boolean(env.CLAUDE_CODE_OAUTH_TOKEN) ||
    Boolean(env.CLAUDE_CODE_CREDENTIALS_PATH) ||
    Boolean(env.CLAUDE_CODE_CREDENTIALS_FILE) ||
    Boolean(env.HOME);

  return [
    {
      id: "codex-acp",
      displayName: "Codex",
      kind: "acp",
      description: "Run Codex through the Agent Client Protocol.",
      available: true,
      unavailableReason: null,
      modelSelection: { mode: "providerDefault", modelProviders: [] },
      capabilities: capabilities(),
      adapter: {
        command: codexOverride || "npx",
        args: codexOverride ? [] : ["-y", "@agentclientprotocol/codex-acp"],
        env: {
          NO_BROWSER: "1",
          CODEX_CONFIG,
        },
        defaultMode: "workspace-write",
        disallowedTools: [],
        sessionMeta: null,
      },
    },
    {
      id: "claude-acp",
      displayName: "Claude",
      kind: "acp",
      description: "Run Claude Code through the Agent Client Protocol.",
      available: claudeAuthReady || env.MORPHEUS_ACP_CLAUDE_ASSUME_AUTH === "1",
      unavailableReason:
        claudeAuthReady || env.MORPHEUS_ACP_CLAUDE_ASSUME_AUTH === "1"
          ? null
          : "Claude Code credentials were not found. Sign in to Claude Code or set ANTHROPIC_API_KEY before creating a Claude ACP thread.",
      modelSelection: { mode: "providerDefault", modelProviders: [] },
      capabilities: capabilities(),
      adapter: {
        command: claudeOverride || "npx",
        args: claudeOverride
          ? []
          : ["-y", "@agentclientprotocol/claude-agent-acp"],
        env: {
          NO_BROWSER: "1",
        },
        defaultMode: "default",
        disallowedTools: CLAUDE_DISALLOWED_TOOLS,
        sessionMeta: {
          claudeCode: {
            options: {
              disallowedTools: CLAUDE_DISALLOWED_TOOLS,
            },
          },
        },
      },
    },
    {
      id: "traex-acp",
      displayName: "Traex",
      kind: "acp",
      description: "Run Traex through the Agent Client Protocol (plan mode only).",
      available: traexEnabled,
      unavailableReason: traexEnabled
        ? null
        : "Traex ACP is disabled by default because its adapter starts in bypass_permissions and does not request approval for in-workspace writes. Enable MORPHEUS_ACP_TRAEX_ENABLED=1 to opt in; only plan mode is exposed.",
      modelSelection: { mode: "providerDefault", modelProviders: [] },
      capabilities: capabilities({ restoreSnapshot: false }),
      adapter: {
        command:
          traexOverride ||
          (platform === "win32" ? "traex.exe" : "traex"),
        args: [
          "acp",
          "serve",
          ...TRAEX_DISALLOWED_TOOLS.flatMap((tool) => [
            "--disallowed-tool",
            tool,
          ]),
          "--disable",
          "multi_agent",
          "--disable",
          "multi_agent_v2",
        ],
        env: {
          NO_BROWSER: "1",
        },
        defaultMode: "plan",
        allowedModes: ["plan"],
        disallowedTools: TRAEX_DISALLOWED_TOOLS,
        sessionMeta: null,
      },
    },
  ];
}

function publicDescriptor(provider) {
  return {
    id: provider.id,
    displayName: provider.displayName,
    kind: provider.kind,
    description: provider.description,
    available: provider.available,
    unavailableReason: provider.unavailableReason ?? null,
    modelSelection: provider.modelSelection,
    capabilities: provider.capabilities,
  };
}

function createAcpProviderCatalog({ env = process.env, platform = process.platform } = {}) {
  const providers = defaultProviders({ env, platform });
  const byId = new Map(providers.map((provider) => [provider.id, provider]));

  return {
    list() {
      return providers.map(publicDescriptor);
    },
    get(providerId) {
      return byId.get(providerId) ?? null;
    },
    has(providerId) {
      return byId.has(providerId);
    },
  };
}

module.exports = {
  CLAUDE_DISALLOWED_TOOLS,
  CODEX_CONFIG,
  TRAEX_DISALLOWED_TOOLS,
  capabilities,
  createAcpProviderCatalog,
  defaultProviders,
  publicDescriptor,
};
