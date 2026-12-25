const path = require("node:path");

const CHAT_COMPAT_CWD_BASENAME = ".my-codex-root-worker-chat-cwd";

function withDefaultThreadFeatures(params = {}) {
  return {
    ...params,
    config: {
      ...(params.config ?? {}),
      // Intentionally forced on, not defaulted: Morpheus always requires
      // goals and unified_exec, so an explicit `false` is overridden.
      features: {
        ...readObject(params.config?.features),
        goals: true,
        unified_exec: true,
      },
    },
  };
}

function buildChatCompatCwd(basePath) {
  if (typeof basePath !== "string" || !basePath.trim()) {
    throw new Error("chat compat cwd needs a stable base path");
  }
  return path.join(basePath, CHAT_COMPAT_CWD_BASENAME);
}

function buildCreateThreadStartParams(payload = {}, options = {}) {
  const payloadObject = readObject(payload);
  const rawCwd =
    typeof payloadObject.cwd === "string" && payloadObject.cwd.trim()
      ? payloadObject.cwd.trim()
      : undefined;
  const isChatThread = payloadObject.threadMode === "chat";
  const chatCompatCwd =
    typeof options.chatCompatCwd === "string" && options.chatCompatCwd.trim()
      ? options.chatCompatCwd.trim()
      : undefined;
  const cwd = isChatThread ? chatCompatCwd : rawCwd;

  if (isChatThread && !cwd) {
    throw new Error("chat thread needs a compat cwd");
  }

  const threadProvider = payloadObject.threadProvider || undefined;

  return withDefaultThreadFeatures({
    ...(cwd ? { cwd } : {}),
    threadProvider,
    threadMode: isChatThread ? "chat" : "project",
    // Agent identity is client-owned: `thread/start` never carries
    // `agentPath`/`taskName`. The desktop client derives and stores the root
    // path itself (see `agentIdentity.cjs` + `InterAgentStore`). Role comes
    // from the thread's `role.md` (or legacy durable metadata), never a start param.
    model: payloadObject.model || undefined,
    modelProvider: payloadObject.modelProvider || undefined,
    reasoningEffort: payloadObject.reasoningEffort || undefined,
    serviceTier:
      Object.prototype.hasOwnProperty.call(payloadObject, "serviceTier")
        ? payloadObject.serviceTier
        : undefined,
    approvalPolicy: "never",
    // Chat threads get the same permissions/sandbox profile as project
    // threads: no read-only `permissions` restriction, full sandbox access.
    sandbox: "danger-full-access",
    threadSource: "user",
    // Client-owned tools (artifacts, reply, project tasks, schedules) ship
    // through the in-process `morpheus_browser` MCP server, whose `tools/list`
    // is refreshed on app-server restart so schema changes reach existing
    // threads. Nothing is declared per-thread here.
  });
}

function buildSelfCommandThreadStartParams(project) {
  const workspace =
    typeof project?.workspace === "string" && project.workspace.trim()
      ? project.workspace.trim()
      : "";
  if (!workspace) {
    throw new Error("self command requires a source workspace path");
  }
  return {
    ...buildCreateThreadStartParams({
      cwd: workspace,
      threadMode: "project",
      name: "/self",
    }),
    systemThread: "selfProject",
  };
}

function buildThreadListParams(cursor = null) {
  return {
    ...(cursor ? { cursor } : {}),
    limit: 200,
    modelProviders: [],
    useStateDbOnly: true,
    sourceKinds: [
      "appServer",
      "cli",
      "vscode",
      "exec",
      "subAgent",
      "subAgentCompact",
      "subAgentThreadSpawn",
      "subAgentOther",
      "unknown",
    ],
  };
}

function readObject(value) {
  return value && typeof value === "object" && !Array.isArray(value) ? value : {};
}

module.exports = {
  buildChatCompatCwd,
  buildCreateThreadStartParams,
  buildSelfCommandThreadStartParams,
  buildThreadListParams,
  withDefaultThreadFeatures,
};
