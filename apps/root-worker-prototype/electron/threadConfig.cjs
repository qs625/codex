const path = require("node:path");

const CHAT_COMPAT_CWD_BASENAME = ".my-codex-root-worker-chat-cwd";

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

  return withRealtimeConversationFeature({
    ...(cwd ? { cwd } : {}),
    threadProvider: payloadObject.threadProvider || undefined,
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

function buildSubscribeThreadResumeParams(threadId) {
  return withRealtimeConversationFeature({ threadId, excludeTurns: true });
}

function readObject(value) {
  return value && typeof value === "object" && !Array.isArray(value) ? value : {};
}

module.exports = {
  CHAT_COMPAT_CWD_BASENAME,
  buildChatCompatCwd,
  buildCreateThreadStartParams,
  buildSelfCommandThreadStartParams,
  buildThreadListParams,
  buildSubscribeThreadResumeParams,
  withRealtimeConversationFeature,
};
