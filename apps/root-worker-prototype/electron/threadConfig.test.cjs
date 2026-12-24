const test = require("node:test");
const assert = require("node:assert/strict");

const {
  buildChatCompatCwd,
  buildCreateThreadStartParams,
  buildSelfCommandThreadStartParams,
  buildThreadListParams,
  withDefaultThreadFeatures,
} = require("./threadConfig.cjs");

test("withDefaultThreadFeatures enables default features", () => {
  assert.deepEqual(withDefaultThreadFeatures(), {
    config: {
      features: {
        goals: true,
        unified_exec: true,
      },
    },
  });
});

test("withDefaultThreadFeatures preserves existing config entries", () => {
  assert.deepEqual(
    withDefaultThreadFeatures({
      cwd: "/workspace/root",
      config: {
        model: "gpt-5",
        features: {
          hooks: true,
        },
      },
    }),
    {
      cwd: "/workspace/root",
      config: {
        model: "gpt-5",
        features: {
          goals: true,
          hooks: true,
          unified_exec: true,
        },
      },
    },
  );
});

test("withDefaultThreadFeatures replaces non-object features values", () => {
  assert.deepEqual(
    withDefaultThreadFeatures({
      config: {
        features: "invalid",
      },
    }),
    {
      config: {
        features: {
          goals: true,
          unified_exec: true,
        },
      },
    },
  );
});

test("withDefaultThreadFeatures forces goals and unified_exec on over explicit false", () => {
  assert.deepEqual(
    withDefaultThreadFeatures({
      config: {
        features: {
          goals: false,
          unified_exec: false,
          hooks: false,
        },
      },
    }),
    {
      config: {
        features: {
          goals: true,
          hooks: false,
          unified_exec: true,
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

test("buildCreateThreadStartParams never forwards agentType", () => {
  const params = buildCreateThreadStartParams({
    cwd: "/work/repo",
    threadMode: "project",
    agentType: "feature-owner",
    model: "gpt-5",
  });
  assert.equal(params.agentType, undefined);
  assert.equal("agentType" in params, false);
  assert.equal(params.model, "gpt-5");
});

test("buildCreateThreadStartParams gives chat threads the same full-access profile as project threads", () => {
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
  // Chat threads are no longer restricted by a read-only permissions profile.
  assert.equal(params.permissions, undefined);
  assert.equal(params.threadMode, "chat");
  assert.equal(params.sandbox, "danger-full-access");
  assert.equal(params.approvalPolicy, "never");
  // Agent identity is client-owned: thread/start must not carry it.
  assert.equal(params.taskName, undefined);
  assert.equal(params.agentPath, undefined);
  assert.equal(params.threadProvider, "native");
  assert.equal(params.model, "gpt-5");
  assert.equal(params.serviceTier, null);
  assert.equal(params.config.features.unified_exec, true);
});

test("buildCreateThreadStartParams preserves project thread sandbox behavior", () => {
  const params = buildCreateThreadStartParams({
    threadMode: "project",
    cwd: " /work/project ",
    agentPath: "/owner_dev",
    taskName: "owner_dev",
  });

  assert.equal(params.cwd, "/work/project");
  assert.equal(params.sandbox, "danger-full-access");
  assert.equal(params.threadMode, "project");
  assert.equal(params.permissions, undefined);
  assert.equal(params.approvalPolicy, "never");
  assert.equal(params.agentPath, undefined);
  assert.equal(params.taskName, undefined);
  assert.equal(params.config.features.unified_exec, true);
});

test("buildCreateThreadStartParams declares no dynamic tools for any provider", () => {
  const params = buildCreateThreadStartParams({
    threadMode: "project",
    cwd: "/work/project",
  });
  // Client-owned tools ship through the morpheus_browser MCP server, so no
  // per-thread dynamic tool declaration remains.
  assert.equal(params.dynamicTools, undefined);

  const explicitNative = buildCreateThreadStartParams({
    threadMode: "project",
    cwd: "/work/project",
    threadProvider: "native",
  });
  assert.equal(explicitNative.dynamicTools, undefined);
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
      "subAgentCompact",
      "subAgentThreadSpawn",
      "subAgentOther",
      "unknown",
    ],
  });
});
