"use strict";

const path = require("node:path");
const {
  adapterNotFoundMessage,
  createAcpExecutableResolver,
} = require("./acpExecutable.cjs");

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

function defaultProviders({
  env = process.env,
  platform = process.platform,
  resolver = createAcpExecutableResolver({ env, platform }),
} = {}) {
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

  function resolveNpxAdapter() {
    const resolved = resolver.resolveNpx();
    if (!resolved) return null;
    return {
      command: resolved.command,
      argsPrefix: resolved.argsPrefix,
      resolvedDirs: resolved.dirs,
      resolvedSource: resolved.source,
    };
  }

  function resolveBinaryAdapter(commandName) {
    const resolved = resolver.resolve(commandName);
    if (!resolved) return null;
    return {
      command: resolved.path,
      argsPrefix: [],
      resolvedDirs: [resolved.dir],
      resolvedSource: resolved.source,
    };
  }

  function overrideAdapter(commandName) {
    const isPath = commandName.includes("/") || commandName.includes("\\");
    const dirs = isPath
      ? [path.dirname(commandName)]
      : (() => {
          const resolved = resolver.resolve(commandName);
          return resolved ? [resolved.dir] : [];
        })();
    return {
      command: commandName,
      argsPrefix: [],
      resolvedDirs: dirs,
      resolvedSource: "override",
    };
  }

  const codexAdapter = codexOverride
    ? overrideAdapter(codexOverride)
    : resolveNpxAdapter();
  const codexUnavailableReason = codexAdapter
    ? null
    : adapterNotFoundMessage({
        binaryName: "npx",
        overrideEnvVar: "MORPHEUS_ACP_CODEX_COMMAND",
      });

  const claudeAdapter = claudeOverride
    ? overrideAdapter(claudeOverride)
    : resolveNpxAdapter();
  const claudeAuthUnavailableReason = claudeAuthReady || env.MORPHEUS_ACP_CLAUDE_ASSUME_AUTH === "1"
    ? null
    : "Claude Code credentials were not found. Sign in to Claude Code or set ANTHROPIC_API_KEY before creating a Claude ACP thread.";
  const claudeAdapterUnavailableReason = claudeAdapter
    ? null
    : adapterNotFoundMessage({
        binaryName: "npx",
        overrideEnvVar: "MORPHEUS_ACP_CLAUDE_COMMAND",
      });
  const claudeUnavailableReason =
    claudeAuthUnavailableReason && claudeAdapterUnavailableReason
      ? `${claudeAuthUnavailableReason} ${claudeAdapterUnavailableReason}`
      : claudeAuthUnavailableReason || claudeAdapterUnavailableReason;

  const traexCommandName =
    traexOverride ||
    (platform === "win32" ? "traex.exe" : "traex");
  const traexAdapter = traexOverride
    ? overrideAdapter(traexOverride)
    : resolveBinaryAdapter(traexCommandName);
  const traexDisabledReason = traexEnabled
    ? null
    : "Traex ACP is disabled by default because its adapter starts in bypass_permissions and does not request approval for in-workspace writes. Enable MORPHEUS_ACP_TRAEX_ENABLED=1 to opt in; only plan mode is exposed.";
  const traexMissingReason = traexAdapter
    ? null
    : adapterNotFoundMessage({
        binaryName: traexCommandName,
        overrideEnvVar: "MORPHEUS_ACP_TRAEX_COMMAND",
      });
  const traexUnavailableReason =
    traexDisabledReason && traexMissingReason
      ? `${traexDisabledReason} ${traexMissingReason}`
      : traexDisabledReason || traexMissingReason;

  return [
    {
      id: "codex-acp",
      displayName: "Codex",
      kind: "acp",
      description: "Run Codex through the Agent Client Protocol.",
      available: Boolean(codexAdapter),
      unavailableCode: codexAdapter ? null : "acp_adapter_not_found",
      unavailableReason: codexUnavailableReason,
      modelSelection: { mode: "providerDefault", modelProviders: [] },
      capabilities: capabilities(),
      adapter: {
        command: codexAdapter?.command ?? "npx",
        args: [
          ...(codexAdapter?.argsPrefix ?? []),
          ...(codexOverride ? [] : ["-y", "@agentclientprotocol/codex-acp"]),
        ],
        resolvedDirs: codexAdapter?.resolvedDirs ?? [],
        resolvedSource: codexAdapter?.resolvedSource ?? null,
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
      available: Boolean(claudeAdapter) && Boolean(claudeAuthReady || env.MORPHEUS_ACP_CLAUDE_ASSUME_AUTH === "1"),
      unavailableCode: claudeAuthReady || env.MORPHEUS_ACP_CLAUDE_ASSUME_AUTH === "1"
        ? (claudeAdapter ? null : "acp_adapter_not_found")
        : "acp_provider_unavailable",
      unavailableReason: claudeUnavailableReason,
      modelSelection: { mode: "providerDefault", modelProviders: [] },
      capabilities: capabilities(),
      adapter: {
        command: claudeAdapter?.command ?? "npx",
        args: [
          ...(claudeAdapter?.argsPrefix ?? []),
          ...(claudeOverride
            ? []
            : ["-y", "@agentclientprotocol/claude-agent-acp"]),
        ],
        resolvedDirs: claudeAdapter?.resolvedDirs ?? [],
        resolvedSource: claudeAdapter?.resolvedSource ?? null,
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
      available: Boolean(traexAdapter) && traexEnabled,
      unavailableCode: traexEnabled
        ? (traexAdapter ? null : "acp_adapter_not_found")
        : "acp_provider_unavailable",
      unavailableReason: traexUnavailableReason,
      modelSelection: { mode: "providerDefault", modelProviders: [] },
      capabilities: capabilities({ restoreSnapshot: false }),
      adapter: {
        command: traexAdapter?.command ?? traexCommandName,
        args: [
          ...(traexAdapter?.argsPrefix ?? []),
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
        resolvedDirs: traexAdapter?.resolvedDirs ?? [],
        resolvedSource: traexAdapter?.resolvedSource ?? null,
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

function createAcpProviderCatalog({
  env = process.env,
  platform = process.platform,
  resolver,
} = {}) {
  const providers = defaultProviders({ env, platform, resolver });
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
