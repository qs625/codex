const path = require("node:path");
const { buildArtifactDynamicTool } = require("./artifactTool.cjs");

const CHAT_COMPAT_CWD_BASENAME = ".my-codex-root-worker-chat-cwd";
// Only the native provider accepts dynamic tools; app-server rejects a
// non-empty `dynamicTools` list for external CLI root threads.
const NATIVE_THREAD_PROVIDER_ID = "native";

function withRealtimeConversationFeature(params = {}) {
  return {
    ...params,
    config: {
      ...(params.config ?? {}),
      features: {
        ...readObject(params.config?.features),
        goals: true,
        realtime_conversation: true,
        unified_exec: true,
      },
      realtime: {
        ...readObject(params.config?.realtime),
        version: "v2",
        type: "transcription",
        transport: "webrtc",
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
  const supportsDynamicTools =
    threadProvider === undefined || threadProvider === NATIVE_THREAD_PROVIDER_ID;

  return withRealtimeConversationFeature({
    ...(cwd ? { cwd } : {}),
    threadProvider,
    threadMode: isChatThread ? "chat" : "project",
    agentPath: payloadObject.agentPath || undefined,
    taskName: payloadObject.taskName || undefined,
    agentType: payloadObject.agentType || undefined,
    model: payloadObject.model || undefined,
    modelProvider: payloadObject.modelProvider || undefined,
    reasoningEffort: payloadObject.reasoningEffort || undefined,
    serviceTier:
      Object.prototype.hasOwnProperty.call(payloadObject, "serviceTier")
        ? payloadObject.serviceTier
        : undefined,
    approvalPolicy: "never",
    ...(isChatThread
      ? { permissions: ":read-only" }
      : { sandbox: "danger-full-access" }),
    threadSource: "user",
    // Artifacts are a client-owned feature, so the tool is declared here
    // instead of being a server-side builtin. Project tasks are NOT declared
    // here: they ship through the `morpheus_browser` MCP server, whose
    // `tools/list` is refreshed on app-server restart so schema changes reach
    // existing threads. External CLI root threads must omit dynamic tools:
    // app-server rejects them on that path.
    ...(supportsDynamicTools
      ? {
          dynamicTools: [buildArtifactDynamicTool()],
        }
      : {}),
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
      "subAgentReview",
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
  withRealtimeConversationFeature,
};
