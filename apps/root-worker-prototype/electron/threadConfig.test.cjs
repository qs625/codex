const test = require("node:test");
const assert = require("node:assert/strict");

const {
  buildChatCompatCwd,
  buildCreateThreadStartParams,
  buildSelfCommandThreadStartParams,
  buildThreadListParams,
  withRealtimeConversationFeature,
} = require("./threadConfig.cjs");

test("withRealtimeConversationFeature enables realtime conversation by default", () => {
  assert.deepEqual(withRealtimeConversationFeature(), {
    config: {
      features: {
        goals: true,
        realtime_conversation: true,
        unified_exec: true,
      },
      realtime: {
        version: "v2",
        type: "transcription",
        transport: "webrtc",
      },
    },
  });
});

test("withRealtimeConversationFeature preserves existing config entries", () => {
  assert.deepEqual(
    withRealtimeConversationFeature({
      cwd: "/workspace/root",
      config: {
        model: "gpt-5",
        features: {
          plugins: true,
        },
        realtime: {
          voice: "cedar",
        },
      },
    }),
    {
      cwd: "/workspace/root",
      config: {
        model: "gpt-5",
        features: {
          goals: true,
          plugins: true,
          realtime_conversation: true,
          unified_exec: true,
        },
        realtime: {
          voice: "cedar",
          version: "v2",
          type: "transcription",
          transport: "webrtc",
        },
      },
    },
  );
});

test("withRealtimeConversationFeature replaces non-object features values", () => {
  assert.deepEqual(
    withRealtimeConversationFeature({
      config: {
        features: "invalid",
      },
    }),
    {
      config: {
        features: {
          goals: true,
          realtime_conversation: true,
          unified_exec: true,
        },
        realtime: {
          version: "v2",
          type: "transcription",
          transport: "webrtc",
        },
      },
    },
  );
});

test("withRealtimeConversationFeature replaces non-object realtime values", () => {
  assert.deepEqual(
    withRealtimeConversationFeature({
      config: {
        realtime: "invalid",
      },
    }),
    {
      config: {
        features: {
          goals: true,
          realtime_conversation: true,
          unified_exec: true,
        },
        realtime: {
          version: "v2",
          type: "transcription",
          transport: "webrtc",
        },
      },
    },
  );
});

test("buildChatCompatCwd uses a stable recognizable basename", () => {
  assert.equal(
    buildChatCompatCwd("/tmp/root-worker"),
    "/tmp/root-worker/.my-codex-root-worker-chat-cwd",
  );
});

test("buildCreateThreadStartParams creates read-only chat thread params", () => {
  const params = buildCreateThreadStartParams(
    {
      threadMode: "chat",
      cwd: "/work/project",
      name: "Ignored by thread/start",
      taskName: "Ask about tools",
      threadProvider: "native",
      model: "gpt-5",
      serviceTier: null,
    },
    { chatCompatCwd: "/tmp/root-worker/.my-codex-root-worker-chat-cwd" },
  );

  assert.equal(params.cwd, "/tmp/root-worker/.my-codex-root-worker-chat-cwd");
  assert.equal(params.permissions, ":read-only");
  assert.equal(params.threadMode, "chat");
  assert.equal(params.sandbox, undefined);
  assert.equal(params.approvalPolicy, "never");
  assert.equal(params.taskName, "Ask about tools");
  assert.equal(params.threadProvider, "native");
  assert.equal(params.model, "gpt-5");
  assert.equal(params.serviceTier, null);
  assert.equal(params.config.features.realtime_conversation, true);
  assert.equal(params.config.features.unified_exec, true);
});

test("buildCreateThreadStartParams preserves project thread sandbox behavior", () => {
  const params = buildCreateThreadStartParams({
    threadMode: "project",
    cwd: " /work/project ",
    agentPath: "/owner_dev",
  });

  assert.equal(params.cwd, "/work/project");
  assert.equal(params.sandbox, "danger-full-access");
  assert.equal(params.threadMode, "project");
  assert.equal(params.permissions, undefined);
  assert.equal(params.approvalPolicy, "never");
  assert.equal(params.agentPath, "/owner_dev");
  assert.equal(params.taskName, undefined);
  assert.equal(params.config.features.unified_exec, true);
});

test("buildCreateThreadStartParams declares only the artifact dynamic tool for native threads", () => {
  const params = buildCreateThreadStartParams({
    threadMode: "project",
    cwd: "/work/project",
  });
  // Project tasks now ship through the morpheus_browser MCP server, not a
  // dynamic tool, so only publish_artifact remains here.
  assert.deepEqual(
    params.dynamicTools.map((tool) => tool.name),
    ["publish_artifact"],
  );

  const explicitNative = buildCreateThreadStartParams({
    threadMode: "project",
    cwd: "/work/project",
    threadProvider: "native",
  });
  assert.equal(explicitNative.dynamicTools.length, 1);
});

// app-server rejects a non-empty `dynamicTools` list for external CLI root
// threads, so sending one there would make thread/start fail outright.
test("buildCreateThreadStartParams omits dynamic tools for external providers", () => {
  for (const threadProvider of ["claude_cli", "opencode", "codex_cli"]) {
    const params = buildCreateThreadStartParams({
      threadMode: "project",
      cwd: "/work/project",
      threadProvider,
    });
    assert.equal(params.threadProvider, threadProvider);
    assert.equal(
      params.dynamicTools,
      undefined,
      `${threadProvider} must not receive dynamicTools`,
    );
  }
});

test("buildSelfCommandThreadStartParams always targets self workspace", () => {
  const params = buildSelfCommandThreadStartParams({
    id: "/self",
    path: "/self",
    workspace: " /work/morpheus ",
    hidden: true,
    system: true,
  });

  assert.equal(params.cwd, "/work/morpheus");
  assert.equal(params.taskName, undefined);
  assert.equal(params.systemThread, "selfProject");
  assert.equal(params.threadMode, "project");
  assert.equal(params.sandbox, "danger-full-access");
  assert.equal(params.permissions, undefined);
  assert.equal(params.threadProvider, undefined);
});

test("buildSelfCommandThreadStartParams rejects missing self workspace", () => {
  assert.throws(
    () => buildSelfCommandThreadStartParams({ workspace: " " }),
    /self command requires a source workspace path/,
  );
});

test("buildThreadListParams requests all providers for root-worker navigation", () => {
  assert.deepEqual(buildThreadListParams(), {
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
  });
});

test("buildThreadListParams carries pagination cursor for root-worker navigation", () => {
  assert.deepEqual(buildThreadListParams("cursor-2"), {
    cursor: "cursor-2",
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
  });
});
