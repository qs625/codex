"use strict";

// Minimal ACP v1 adapter used by the Electron ACP tests. It speaks newline
// delimited JSON-RPC over stdio and implements enough of the protocol to drive
// session/new, session/prompt, permission, cancel, resume/load and close.

const fs = require("node:fs");
const readline = require("node:readline");

const args = process.argv.slice(2);
const stateFile = process.env.FAKE_ACP_STATE_FILE || "";
const resumeFails = process.env.FAKE_ACP_RESUME_FAIL === "1";
const failNewSession = process.env.FAKE_ACP_NEW_SESSION_FAIL === "1";
const failLoadSession = process.env.FAKE_ACP_LOAD_FAIL === "1";
const authStatusOnInitialize = process.env.FAKE_ACP_AUTH_STATUS || "";
const modeId = args.includes("--mode") ? args[args.indexOf("--mode") + 1] : "default";
const noConfigOptions = args.includes("--no-config-options");
// Mirrors claude-agent-acp: thought_level uses the id `effort` and the
// adapter pushes no `config_option_update` after set_config_option.
const claudeStyleConfig = args.includes("--claude-config");
const emitConfigUpdate = !args.includes("--no-config-update");

// Mirrors codex-acp / claude-agent-acp `session/new` configOptions: a model
// select and a thought_level select (different ids per adapter, matched by
// category).
const sessionConfigOptions = () => [
  {
    id: "model",
    name: "Model",
    description: "AI model to use",
    category: "model",
    type: "select",
    currentValue: "fake-model-a",
    options: [
      { value: "fake-model-a", name: "Fake Model A", description: "first" },
      { value: "fake-model-b", name: "Fake Model B", description: "second" },
    ],
  },
  {
    id: claudeStyleConfig ? "effort" : "reasoning_effort",
    name: "Reasoning effort",
    description: "Available effort levels",
    category: "thought_level",
    type: "select",
    currentValue: "low",
    options: [
      { value: "low", name: "Low", description: "" },
      { value: "high", name: "High", description: "" },
    ],
  },
  {
    id: "mode",
    name: "Mode",
    description: "Session permission mode",
    category: "mode",
    type: "select",
    currentValue: modeId,
    options: [
      { value: "default", name: "Default", description: "" },
      { value: "plan", name: "Plan", description: "" },
    ],
  },
];
let configOptions = null;
function currentConfigOptions() {
  if (noConfigOptions) return undefined;
  if (!configOptions) configOptions = sessionConfigOptions();
  return configOptions;
}

let nextSession = 0;
let pendingPermission = null;
let activePrompt = null;
let permissionSequence = 0;

function write(message) {
  process.stdout.write(`${JSON.stringify(message)}\n`);
}

function respond(id, result) {
  write({ jsonrpc: "2.0", id, result });
}

function respondError(id, code, message) {
  write({ jsonrpc: "2.0", id, error: { code, message } });
}

function notify(method, params) {
  write({ jsonrpc: "2.0", method, params });
}

function record(facts) {
  if (!stateFile) return;
  try {
    const existing = fs.existsSync(stateFile)
      ? JSON.parse(fs.readFileSync(stateFile, "utf8"))
      : {};
    fs.writeFileSync(stateFile, JSON.stringify({ ...existing, ...facts }, null, 2));
  } catch {
    // State recording is best-effort diagnostics for tests.
  }
}

function recordSetConfigOption(fact) {
  if (!stateFile) return;
  try {
    const existing = fs.existsSync(stateFile)
      ? JSON.parse(fs.readFileSync(stateFile, "utf8"))
      : {};
    const list = Array.isArray(existing.setConfigOptions)
      ? existing.setConfigOptions
      : [];
    list.push(fact);
    fs.writeFileSync(
      stateFile,
      JSON.stringify({ ...existing, setConfigOptions: list }, null, 2),
    );
  } catch {
    // State recording is best-effort diagnostics for tests.
  }
}

function sessionUpdate(sessionId, update) {
  notify("session/update", { sessionId, update });
}

function promptText(prompt) {
  return (Array.isArray(prompt) ? prompt : [])
    .filter((block) => block && block.type === "text")
    .map((block) => block.text)
    .join("\n");
}

async function handlePrompt(id, params) {
  const sessionId = params.sessionId;
  const text = promptText(params.prompt);
  const prompt = { id, sessionId, text, cancelled: false };
  activePrompt = prompt;

  try {
    if (text.includes("permission-mcp")) {
      // Mirrors codex-acp 2.18.0: the tool_call update announces title and
      // rawInput, then session/request_permission carries only the id/kind.
      sessionUpdate(sessionId, {
        sessionUpdate: "tool_call",
        toolCallId: "exec-perm-mcp",
        kind: "execute",
        title: "morpheus_browser: manage_project_tasks",
        status: "in_progress",
        rawInput: {
          server: "morpheus_browser",
          tool: "manage_project_tasks",
          arguments: { action: "list" },
        },
        _meta: { is_mcp_tool_call: true },
      });
      const acpId = `perm-${++permissionSequence}`;
      const options = [
        { optionId: "allow-once", name: "Allow once", kind: "allow_once" },
        { optionId: "reject-once", name: "Reject", kind: "reject_once" },
      ];
      const outcome = await new Promise((resolve) => {
        pendingPermission = { resolve };
        write({
          jsonrpc: "2.0",
          id: acpId,
          method: "session/request_permission",
          params: {
            sessionId,
            toolCall: {
              toolCallId: "exec-perm-mcp",
              kind: "execute",
              status: "pending",
            },
            _meta: { is_mcp_tool_approval: true },
            options,
          },
        });
      });
      pendingPermission = null;
      const optionId =
        outcome?.outcome?.outcome === "selected"
          ? outcome.outcome.optionId
          : "cancelled";
      sessionUpdate(sessionId, {
        sessionUpdate: "agent_message_chunk",
        messageId: "msg-permission-mcp",
        content: { type: "text", text: `permission-mcp:${optionId}` },
      });
      respond(id, { stopReason: "end_turn" });
      return;
    }

    if (text.includes("permission")) {
      const acpId = `perm-${++permissionSequence}`;
      const options = [
        { optionId: "allow-once", name: "Allow once", kind: "allow_once" },
        { optionId: "allow-always", name: "Always allow", kind: "allow_always" },
        { optionId: "reject-once", name: "Reject", kind: "reject_once" },
      ];
      const outcome = await new Promise((resolve) => {
        pendingPermission = { resolve };
        write({
          jsonrpc: "2.0",
          id: acpId,
          method: "session/request_permission",
          params: {
            sessionId,
            toolCall: {
              toolCallId: "tool-perm-1",
              kind: "execute",
              title: "Run a command",
              rawInput: { command: "echo hi" },
            },
            options,
          },
        });
      });
      pendingPermission = null;
      const optionId =
        outcome?.outcome?.outcome === "selected"
          ? outcome.outcome.optionId
          : "cancelled";
      sessionUpdate(sessionId, {
        sessionUpdate: "agent_message_chunk",
        messageId: "msg-permission",
        content: { type: "text", text: `permission:${optionId}` },
      });
      respond(id, { stopReason: "end_turn" });
      return;
    }

    if (text.includes("tool")) {
      sessionUpdate(sessionId, {
        sessionUpdate: "tool_call",
        toolCallId: "tool-1",
        kind: "execute",
        title: "morpheus_browser: echo",
        status: "in_progress",
        rawInput: { server: "morpheus_browser", tool: "echo", arguments: {} },
        _meta: { is_mcp_tool_call: true },
      });
      sessionUpdate(sessionId, {
        sessionUpdate: "tool_call_update",
        toolCallId: "tool-1",
        status: "completed",
        rawOutput: { ok: true },
        content: [{ type: "content", content: { type: "text", text: "done" } }],
      });
      sessionUpdate(sessionId, {
        sessionUpdate: "agent_message_chunk",
        messageId: "msg-tool",
        content: { type: "text", text: "tool result" },
      });
      respond(id, { stopReason: "end_turn" });
      return;
    }

    if (text.includes("plan")) {
      sessionUpdate(sessionId, {
        sessionUpdate: "plan",
        entries: [
          { content: "First step", status: "completed" },
          { content: "Second step", status: "in_progress" },
        ],
      });
      sessionUpdate(sessionId, {
        sessionUpdate: "agent_message_chunk",
        messageId: "msg-plan",
        content: { type: "text", text: "plan ready" },
      });
      respond(id, { stopReason: "end_turn" });
      return;
    }

    if (text.includes("thought")) {
      sessionUpdate(sessionId, {
        sessionUpdate: "agent_thought_chunk",
        messageId: "thought-1",
        content: { type: "text", text: "thinking..." },
      });
      sessionUpdate(sessionId, {
        sessionUpdate: "agent_message_chunk",
        messageId: "msg-thought",
        content: { type: "text", text: "thought done" },
      });
      respond(id, { stopReason: "end_turn" });
      return;
    }

    if (text.includes("usage")) {
      sessionUpdate(sessionId, {
        sessionUpdate: "usage_update",
        used: 100,
        size: 2000,
        _meta: { _claude: { model: "fake-model" } },
      });
      sessionUpdate(sessionId, {
        sessionUpdate: "agent_message_chunk",
        messageId: "msg-usage",
        content: { type: "text", text: "usage reported" },
      });
      respond(id, { stopReason: "end_turn" });
      return;
    }

    if (text.includes("slow")) {
      await new Promise((resolve) => {
        prompt.resolveCancel = resolve;
      });
      if (prompt.cancelled) {
        respond(id, { stopReason: "cancelled" });
        return;
      }
      respond(id, { stopReason: "end_turn" });
      return;
    }

    if (text.includes("fail")) {
      respondError(id, -32603, "fake prompt failure");
      return;
    }

    if (text.includes("crash")) {
      process.stderr.write("fake adapter crashing mid-prompt\n");
      process.exit(5);
    }

    sessionUpdate(sessionId, {
      sessionUpdate: "agent_message_chunk",
      messageId: "msg-echo",
      content: { type: "text", text: `echo:${text}` },
    });
    sessionUpdate(sessionId, {
      sessionUpdate: "session_info_update",
      title: "Fake title",
    });
    respond(id, { stopReason: "end_turn" });
  } finally {
    if (activePrompt === prompt) activePrompt = null;
  }
}

function handle(message) {
  if (!message || typeof message !== "object") return;
  const { id, method, params = {} } = message;
  if (method === undefined && id !== undefined) {
    if (pendingPermission) {
      pendingPermission.resolve(message.result);
    }
    return;
  }
  switch (method) {
    case "initialize":
      respond(id, {
        protocolVersion: 1,
        agentInfo: { name: "fake-acp-adapter", version: "0.0.1" },
        agentCapabilities: {
          loadSession: true,
          sessionCapabilities: { resume: {}, close: {} },
          mcpCapabilities: { http: true },
        },
        authMethods: [],
      });
      if (authStatusOnInitialize === "unauthenticated") {
        notify("auth/status_update", { state: "unauthenticated" });
        notify("_auth/status_update", {
          authStatus: { kind: "none", label: "Not logged in" },
        });
      }
      if (authStatusOnInitialize === "authenticated") {
        notify("auth/status_update", {
          state: "authenticated",
          accounts: [{ label: "Claude subscription", active: true }],
        });
        notify("_auth/status_update", {
          authStatus: { kind: "account", label: "Claude subscription" },
        });
      }
      return;
    case "session/new": {
      if (failNewSession) {
        respondError(id, -32603, "fake session/new failure");
        return;
      }
      const sessionId = `fake-session-${++nextSession}`;
      record({
        sessionNew: {
          cwd: params.cwd,
          mcpServers: params.mcpServers,
          _meta: params._meta,
        },
      });
      const options = currentConfigOptions();
      respond(id, {
        sessionId,
        modes: {
          currentModeId: modeId,
          availableModes: [
            { id: "default", name: "Default" },
            { id: "plan", name: "Plan" },
            { id: "workspace-write", name: "Workspace write" },
          ],
        },
        ...(options ? { configOptions: options } : {}),
      });
      return;
    }
    case "session/resume": {
      record({ resumeParams: { sessionId: params.sessionId, cwd: params.cwd } });
      if (resumeFails) {
        respondError(id, -32601, "session/resume not supported");
        return;
      }
      const options = currentConfigOptions();
      respond(id, {
        modes: { currentModeId: modeId },
        ...(options ? { configOptions: options } : {}),
      });
      return;
    }
    case "session/load": {
      record({ loadParams: { sessionId: params.sessionId, cwd: params.cwd } });
      if (failLoadSession) {
        respondError(id, -32603, "fake session/load failure");
        return;
      }
      sessionUpdate(params.sessionId, {
        sessionUpdate: "user_message_chunk",
        messageId: "replay-user-1",
        content: { type: "text", text: "earlier question" },
      });
      sessionUpdate(params.sessionId, {
        sessionUpdate: "agent_message_chunk",
        messageId: "replay-agent-1",
        content: { type: "text", text: "earlier answer" },
      });
      const options = currentConfigOptions();
      respond(id, {
        modes: { currentModeId: modeId },
        ...(options ? { configOptions: options } : {}),
      });
      return;
    }
    case "session/set_config_option": {
      recordSetConfigOption({ sessionId: params.sessionId, configId: params.configId, value: params.value });
      const options = currentConfigOptions() || [];
      const option = options.find((entry) => entry.id === params.configId);
      if (!option || !option.options.some((entry) => entry.value === params.value)) {
        respondError(id, -32602, `invalid config option ${params.configId}=${params.value}`);
        return;
      }
      option.currentValue = params.value;
      configOptions = options;
      respond(id, { configOptions: options });
      if (emitConfigUpdate) {
        sessionUpdate(params.sessionId, {
          sessionUpdate: "config_option_update",
          configOptions: options,
        });
      }
      return;
    }
    case "session/set_mode":
      record({ setMode: params.modeId });
      respond(id, {});
      return;
    case "session/set_title":
      record({ setTitle: params.title });
      respond(id, {});
      return;
    case "session/close":
      respond(id, {});
      return;
    case "session/prompt":
      void handlePrompt(id, params);
      return;
    case "session/cancel": {
      const prompt = activePrompt;
      if (prompt) {
        prompt.cancelled = true;
        prompt.resolveCancel?.();
      }
      return;
    }
    default:
      if (id !== undefined) {
        respondError(id, -32601, `unknown method ${method}`);
      }
  }
}

const rl = readline.createInterface({ input: process.stdin, crlfDelay: Infinity });
rl.on("line", (line) => {
  if (!line.trim()) return;
  let message;
  try {
    message = JSON.parse(line);
  } catch {
    return;
  }
  handle(message);
});
rl.on("close", () => {
  process.exit(0);
});

if (process.env.FAKE_ACP_EXIT_ON_START === "1") {
  process.stderr.write("fake adapter exiting on start\n");
  process.exit(3);
}
