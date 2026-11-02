#!/usr/bin/env node

import { createRequire } from "node:module";
import { randomUUID } from "node:crypto";
import fsSync from "node:fs";
import { createInterface } from "node:readline";
import { dirname } from "node:path";
import { fileURLToPath } from "node:url";

const require = createRequire(import.meta.url);
const { createComputerUseManager } = require(resolveComputerUseManagerModule());
const {
  COMPUTER_USE_OVERLAY_SOCKET_ENV,
  createComputerUseOverlayBridgeClient,
} = require(resolveComputerUseOverlayBridgeModule());
const {
  createComputerUseActivationBridgeClient,
} = require(resolveComputerUseActivationBridgeModule());

const __filename = fileURLToPath(import.meta.url);
const __dirname = dirname(__filename);

const SERVER_INFO = {
  name: "morpheus-computer-use",
  version: "0.1.0",
};
const PROTOCOL_VERSION = "2025-06-18";
const DEFAULT_SESSION_ID = "default";
const SIDE_EFFECT_TOOLS = new Set(["computer.act"]);
const MAX_APP_BINDINGS = 16;
const BINDING_CLEANUP_TIMEOUT_MS = 1_000;
const NATIVE_HELPER_EXECUTABLE_FILE = "Root Worker Computer Use";
const LEGACY_NATIVE_HELPER_EXECUTABLE_FILE = "morpheus-computer-use-native";
const MCP_TRANSPORT_ENV = "MORPHEUS_COMPUTER_USE_MCP_TRANSPORT";
const TEXT_ACTION_TOOLS = new Map([["computer.find_text", "findText"]]);

const TOOL_DEFINITIONS = [
  {
    name: "computer.inventory",
    description:
      "List running applications and their Accessibility windows without creating a session.",
    inputSchema: objectSchema({
      app: stringSchema("Optional app name or bundle identifier filter."),
      bundle: stringSchema("Optional exact bundle identifier filter."),
      windowId: integerSchema("Optional exact window id filter.", 1, 2147483647),
      includeDiagnostics: booleanSchema(
        "Include the full internal result for explicit debugging. Defaults to false.",
      ),
    }),
  },
  {
    name: "computer.start_session",
    description:
      "Start a Computer Use session bound to an optional target app and return typed observation evidence.",
    inputSchema: objectSchema({
      app: stringSchema("Bundle identifier or app name to target."),
      windowId: integerSchema(
        "Optional explicit target window id. Explicit targets bypass default main-window ranking.",
        1,
        2147483647,
      ),
      includeScreenshotData: booleanSchema(
        "Include bounded screenshots as native MCP image content blocks. Defaults to false.",
      ),
      includePerception: booleanSchema(
        "Include bounded Accessibility/window perception facts. Defaults to true.",
      ),
      perceptionLimit: integerSchema(
        "Maximum returned perception elements, from 0 to 80.",
        0,
        80,
      ),
      axDetail: enumSchema(
        ["bounded", "full"],
        "Accessibility detail level. Defaults to bounded; full uses a fixed safety cap and reports truncation.",
      ),
      confirmRisk: enumSchema(
        ["high", "all"],
        "Risk confirmation level for high-risk actions in this session.",
      ),
      planOnly: booleanSchema(
        "Preflight side effects but block native input. Defaults to false.",
      ),
      bind: booleanSchema(
        "Bind the resolved exact application window and return a capability token plus observation reference. Defaults to false.",
      ),
      includeDiagnostics: booleanSchema(
        "Include the full internal session result for explicit debugging. Defaults to false.",
      ),
      sessionId: stringSchema(
        "Optional stable session id. Defaults to the server's default session.",
      ),
    }),
  },
  {
    name: "computer.bind_app",
    description:
      "Bind one exact application window and return an opaque App handle token for observe and single-action calls.",
    inputSchema: objectSchema(
      {
        app: stringSchema("Bundle identifier or app name to bind."),
        windowId: integerSchema(
          "Optional exact window id. Binding fails unless one exact non-minimized window resolves.",
          1,
          2147483647,
        ),
        includePerception: booleanSchema(
          "Include bounded Accessibility elements in the initial observation. Defaults to true.",
        ),
        perceptionLimit: integerSchema(
          "Maximum returned perception elements, from 0 to 80.",
          0,
          80,
        ),
        axDetail: enumSchema(
          ["bounded", "full"],
          "Accessibility detail level. Defaults to bounded.",
        ),
        confirmRisk: enumSchema(
          ["high", "all"],
          "Risk confirmation level applied to each single action on this binding.",
        ),
        planOnly: booleanSchema(
          "Preflight side effects but block native input. Defaults to false.",
        ),
        includeDiagnostics: booleanSchema(
          "Include the full internal result for explicit debugging. Defaults to false.",
        ),
      },
      ["app"],
    ),
  },
  {
    name: "computer.observe",
    description:
      "Observe the current Computer Use target and return screenshot, target, permission, and perception evidence.",
    inputSchema: objectSchema({
      sessionId: stringSchema("Session id returned by computer.start_session."),
      bindingToken: stringSchema(
        "Opaque binding token returned by computer.bind_app.",
      ),
      app: stringSchema(
        "Optional app target if the session must be created first.",
      ),
      windowId: integerSchema(
        "Optional explicit target window id. Explicit targets bypass default main-window ranking.",
        1,
        2147483647,
      ),
      includeScreenshotData: booleanSchema(
        "Include bounded screenshots as native MCP image content blocks. Defaults to false.",
      ),
      includePerception: booleanSchema(
        "Include bounded Accessibility/window perception facts. Defaults to true.",
      ),
      perceptionLimit: integerSchema(
        "Maximum returned perception elements, from 0 to 80.",
        0,
        80,
      ),
      axDetail: enumSchema(
        ["bounded", "full"],
        "Accessibility detail level. Defaults to bounded; full uses a fixed safety cap and reports truncation.",
      ),
      includeDiagnostics: booleanSchema(
        "Include the full internal session result for explicit debugging. Defaults to false.",
      ),
    }),
  },
  {
    name: "computer.find_text",
    description:
      "Find visible text in the current Computer Use observation. Blocks with typed policy evidence when Accessibility is not trusted.",
    inputSchema: objectSchema(
      {
        text: stringSchema("Visible text to find."),
        maxMatches: integerSchema(
          "Maximum matches to return, from 1 to 20.",
          1,
          20,
        ),
        sessionId: stringSchema(
          "Session id returned by computer.start_session.",
        ),
        includeScreenshotData: booleanSchema(
          "Include bounded screenshots as native MCP image content blocks. Defaults to false.",
        ),
        includeDiagnostics: booleanSchema(
          "Include the full internal session result for explicit debugging. Defaults to false.",
        ),
      },
      ["text"],
    ),
  },
  {
    name: "computer.act",
    description:
      "Run a typed Computer Use action through the shared safety policy, permission gate, and audit trail.",
    inputSchema: objectSchema(
      {
        action: {
          type: "object",
          description:
            "Computer Use action. A bound click from a fresh observation may acquire a temporary exact-window foreground lease, revalidate identity, geometry, and full visibility, prefer semantic AX, and narrowly use the existing coordinate fallback. Bound keyboard actions may use the same lease; unbound keyboard actions never activate another app. typeText sends one bounded Unicode event payload; key/pressKey support Enter, Escape, Tab, arrows, delete, space, and mapped keys; hotkey adds command/shift/option/control modifiers. Keyboard fallback still requires unchanged geometry, full-window WindowServer visibility, Accessibility and Screen Recording permissions, secure input disabled, and stable recipient proof before/after. The lease captures target post-action evidence before conditionally restoring the original exact window, and never moves the system cursor. pressText remains a semantic text-match press; setText and selectText remain target-bound Accessibility actions; supported confirmText uses AXConfirm. Paste and unsupported pointer actions fail closed with a typed unsupported result. A successful dispatch or one-second UI settle window never claims application or business-layer consumption.",
          additionalProperties: true,
        },
        sessionId: stringSchema(
          "Session id returned by computer.start_session.",
        ),
        bindingToken: stringSchema(
          "Opaque binding token returned by computer.bind_app.",
        ),
        observationId: stringSchema(
          "Observation id returned for this binding. Required for coordinate actions, keyboard actions, and elementIndex.",
        ),
        elementIndex: integerSchema(
          "AX property-selector index from the referenced observation. Supported for setText/selectText; it revalidates the indexed role, text properties, flags, and relative bounds, not persistent AX object identity.",
          0,
          79,
        ),
        includeScreenshotData: booleanSchema(
          "Include bounded screenshots as native MCP image content blocks. Defaults to false.",
        ),
        postActionVisual: enumSchema(
          ["auto", "always", "never"],
          "Exact target-window image after successful dispatch. auto captures only when post-action AX content is empty; always explicitly requests it; never disables it. Defaults to auto.",
        ),
        includeDiagnostics: booleanSchema(
          "Include the full internal session result for explicit debugging. Defaults to false.",
        ),
      },
      ["action"],
    ),
  },
  {
    name: "computer.stop",
    description:
      "Stop a Computer Use session and clean up temporary screenshot/overlay state.",
    inputSchema: objectSchema({
      sessionId: stringSchema("Session id returned by computer.start_session."),
      bindingToken: stringSchema(
        "Opaque binding token returned by computer.bind_app.",
      ),
      includeScreenshotData: booleanSchema(
        "Include bounded screenshots as native MCP image content blocks. Defaults to false.",
      ),
      includeDiagnostics: booleanSchema(
        "Include the full internal session result for explicit debugging. Defaults to false.",
      ),
    }),
  },
  {
    name: "computer.permissions_status",
    description:
      "Report the Computer Use MCP helper permission subject and optional read-only observation status.",
    inputSchema: objectSchema({
      app: stringSchema(
        "Optional app target to use for the diagnostic observation.",
      ),
      includeObservation: booleanSchema(
        "Run an explicit observation after the non-prompting permission preflight. Defaults to false.",
      ),
      includeScreenshotData: booleanSchema(
        "Include bounded screenshots as native MCP image content blocks in the diagnostic result. Defaults to false.",
      ),
      includePerception: booleanSchema(
        "Include bounded Accessibility/window perception facts. Defaults to true.",
      ),
      perceptionLimit: integerSchema(
        "Maximum returned perception elements, from 0 to 80.",
        0,
        80,
      ),
      includeDiagnostics: booleanSchema(
        "Include the full internal session result for explicit debugging. Defaults to false.",
      ),
    }),
  },
];

export function createComputerUseMcpServer(options = {}) {
  const managerFactory = options.managerFactory ?? defaultManagerFactory;
  const activationClient =
    options.activationClient ?? createComputerUseActivationBridgeClient();
  const sessions = new Map();
  const sessionOperations = new Map();
  let bindingCommit = Promise.resolve();
  const inFlightBindings = new Set();
  const inFlightCleanups = new Set();
  let closing = false;
  const diagnosticsFactory =
    options.diagnosticsFactory ?? (() => defaultPermissionDiagnostics());

  async function callTool(name, args = {}) {
    if (closing) {
      throw new Error("Computer Use MCP server is closing");
    }
    if (name === "computer.inventory") {
      const manager = await managerFactory({});
      try {
        const inventory = await manager.inventory({
          app: args.app,
          bundle: args.bundle,
          windowId: args.windowId,
        });
        const permissions = await manager.permissionsStatus();
        return formatToolResult(
          {
            ok: true,
            tool: name,
            status: "completed",
            permissions,
            inventory,
          },
          args,
        );
      } finally {
        await manager.cleanup?.();
      }
    }

    if (name === "computer.permissions_status") {
      return formatToolResult(
        await permissionsStatus({ args, managerFactory, diagnosticsFactory }),
        args,
      );
    }

    if (name === "computer.start_session") {
      if (args.bind === true) {
        const id = sessionIdFromArgs(args);
        const operationToken = beginSessionOperation(id);
        const bindingTask = startBoundSession({
          args,
          id,
          operationToken,
          managerFactory,
          tool: name,
          sessions,
          includeSessionId: true,
          commitBinding: commitBoundSession,
          validateCommitted(session) {
            return (
              sessionOperations.get(id) === operationToken &&
              sessions.get(id) === session
            );
          },
          releaseCommitted(session) {
            if (sessions.get(id) !== session) {
              return false;
            }
            sessions.delete(id);
            return true;
          },
        });
        inFlightBindings.add(bindingTask);
        try {
          return formatToolResult(await bindingTask, args);
        } finally {
          inFlightBindings.delete(bindingTask);
          finishSessionOperation(id, operationToken);
        }
      }
      const id = sessionIdFromArgs(args);
      const operationToken = beginSessionOperation(id);
      try {
        await detachNamedSession(id, operationToken);
        const started = await startUnboundSession({
          args,
          id,
          managerFactory,
          commitSession: commitNamedSession,
          operationToken,
        });
        return formatToolResult(started, args);
      } finally {
        finishSessionOperation(id, operationToken);
      }
    }

    if (name === "computer.bind_app") {
      const bindingTask = startBoundSession({
        args,
        id: `app-${randomUUID()}`,
        managerFactory,
        tool: name,
        sessions,
        includeSessionId: false,
        commitBinding: commitBoundSession,
      });
      inFlightBindings.add(bindingTask);
      try {
        return formatToolResult(await bindingTask, args);
      } finally {
        inFlightBindings.delete(bindingTask);
      }
    }

    function beginSessionOperation(id) {
      const token = Symbol(id);
      sessionOperations.set(id, token);
      return token;
    }

    function finishSessionOperation(id, token) {
      if (sessionOperations.get(id) === token) {
        sessionOperations.delete(id);
      }
    }

    function assertCurrentSessionOperation(id, token) {
      if (token !== undefined && sessionOperations.get(id) !== token) {
        throw new Error(
          "Computer Use session binding was superseded or cancelled",
        );
      }
    }

    async function detachNamedSession(id, operationToken) {
      assertCurrentSessionOperation(id, operationToken);
      const existing = sessions.get(id);
      if (!existing) {
        return;
      }
      sessions.delete(id);
      try {
        await existing.manager.cleanup?.();
      } catch (error) {
        if (
          sessionOperations.get(id) === operationToken &&
          !sessions.has(id)
        ) {
          sessions.set(id, existing);
        }
        throw error;
      }
      assertCurrentSessionOperation(id, operationToken);
    }

    function commitNamedSession(session, operationToken, bound = false) {
      const commit = bindingCommit.then(async () => {
        if (closing) {
          throw new Error("Computer Use MCP server is closing");
        }
        assertCurrentSessionOperation(session.id, operationToken);
        const replaced = sessions.get(session.id);
        if (replaced && sessionIsLeased(replaced)) {
          throw new Error(
            "Computer Use session is busy with an active action",
          );
        }
        const evicted = bound
          ? selectBindingEviction(sessions, session.id)
          : null;
        if (closing) {
          throw new Error("Computer Use MCP server is closing");
        }
        assertCurrentSessionOperation(session.id, operationToken);
        if (evicted) {
          sessions.delete(evicted.id);
        }
        sessions.set(session.id, session);
        if (evicted) {
          trackCleanup(evicted.manager);
        }
        if (replaced && replaced !== session) {
          trackCleanup(replaced.manager);
        }
      });
      bindingCommit = commit.catch(() => {});
      return commit;
    }

    function commitBoundSession(session, operationToken) {
      return commitNamedSession(session, operationToken, true);
    }

    function trackCleanup(manager) {
      const cleanup = boundedBestEffortCleanup(manager);
      inFlightCleanups.add(cleanup);
      cleanup.finally(() => {
        inFlightCleanups.delete(cleanup);
      });
    }

    if (name === "computer.observe") {
      const session = args.bindingToken
        ? requireBinding(args.bindingToken, sessions)
        : await getOrCreateSession(args, managerFactory, sessions);
      session.manager.configureObservation({
        includeScreenshotData: args.includeScreenshotData === true,
        axDetail: args.axDetail,
      });
      const state = await session.manager.observe("mcp");
      const observationRef = session.bindingToken
        ? captureObservationReference(session, state)
        : null;
      return formatToolResult(
        {
          ok: true,
          tool: name,
          sessionId: session.id,
          status: "completed",
          permissions: permissionsFromState(state),
          binding: session.bindingToken
            ? compactBindingFact(session.bindingToken, session.bindingIdentity)
            : null,
          observationRef,
          state: sanitizeState(state, args),
        },
        args,
      );
    }

    if (TEXT_ACTION_TOOLS.has(name)) {
      const actionType = TEXT_ACTION_TOOLS.get(name);
      const action = {
        type: actionType,
        text: requireString(args.text, "text"),
        maxMatches: args.maxMatches,
      };
      return formatToolResult(
        await runActionTool({
          name,
          action,
          args,
          activationClient,
          managerFactory,
          sessions,
        }),
        args,
      );
    }

    if (SIDE_EFFECT_TOOLS.has(name)) {
      return formatToolResult(
        await runActionTool({
          name,
          action: requireObject(args.action, "action"),
          args,
          activationClient,
          managerFactory,
          sessions,
        }),
        args,
      );
    }

    if (name === "computer.stop") {
      const boundSession = args.bindingToken
        ? requireBinding(args.bindingToken, sessions)
        : null;
      const id = boundSession?.id ?? sessionIdFromArgs(args);
      const operationToken = beginSessionOperation(id);
      const session = boundSession ?? sessions.get(id);
      try {
        if (!session) {
          return formatToolResult(
            {
              ok: true,
              tool: name,
              sessionId: id,
              status: "skipped",
              state: null,
            },
            args,
          );
        }
        if (sessions.get(id) === session) {
          sessions.delete(id);
        }
        const state = await session.manager.stopSession();
        await session.manager.cleanup?.();
        return formatToolResult(
          {
            ok: true,
            tool: name,
            sessionId: id,
            status: "completed",
            permissions: permissionsFromState(state),
            state: sanitizeState(state, args),
          },
          args,
        );
      } finally {
        finishSessionOperation(id, operationToken);
      }
    }

    throw new Error(`Unsupported Computer Use MCP tool: ${name}`);
  }

  async function handleJsonRpc(message) {
    if (message.method === "initialize") {
      return {
        protocolVersion: PROTOCOL_VERSION,
        serverInfo: SERVER_INFO,
        capabilities: { tools: {} },
      };
    }
    if (message.method === "tools/list") {
      return { tools: TOOL_DEFINITIONS };
    }
    if (message.method === "tools/call") {
      const params = message.params ?? {};
      return await callTool(params.name, params.arguments ?? {});
    }
    if (message.method === "notifications/initialized") {
      return undefined;
    }
    throw jsonRpcError(-32601, `Unsupported method: ${message.method}`);
  }

  async function close() {
    closing = true;
    await Promise.allSettled([...inFlightBindings]);
    await bindingCommit;
    await Promise.allSettled([...inFlightCleanups]);
    for (const session of sessions.values()) {
      try {
        await session.manager.cleanup?.();
      } catch {
        // Continue invalidating all capability tokens during shutdown.
      }
    }
    sessions.clear();
    sessionOperations.clear();
  }

  return {
    callTool,
    close,
    handleJsonRpc,
    listTools: () => TOOL_DEFINITIONS,
  };
}

export async function runComputerUseMcpServer({
  input = process.stdin,
  output = process.stdout,
  server = createComputerUseMcpServer(),
  transportMode = resolveTransportMode(),
} = {}) {
  const writeMessage = isContentLengthTransportMode(transportMode)
    ? writeJsonRpcFrame
    : writeJson;
  try {
    for await (const item of readJsonRpcMessages(input, transportMode)) {
      if (item.error) {
        writeMessage(output, {
          jsonrpc: "2.0",
          id: null,
          error: serializeJsonRpcError(
            jsonRpcError(-32700, errorMessage(item.error)),
          ),
        });
        continue;
      }
      const message = item.message;
      if (!Object.hasOwn(message, "id")) {
        await server.handleJsonRpc(message);
        continue;
      }
      try {
        const result = await server.handleJsonRpc(message);
        writeMessage(output, { jsonrpc: "2.0", id: message.id, result });
      } catch (error) {
        const rpcError =
          error && typeof error === "object" && Number.isInteger(error.code)
            ? error
            : jsonRpcError(-32000, errorMessage(error));
        writeMessage(output, {
          jsonrpc: "2.0",
          id: message.id,
          error: serializeJsonRpcError(rpcError),
        });
      }
    }
  } finally {
    await server.close?.();
  }
}

function resolveTransportMode() {
  const configured = process.env[MCP_TRANSPORT_ENV];
  if (isContentLengthTransportMode(configured)) {
    return "content-length";
  }
  return "line-json";
}

function isContentLengthTransportMode(transportMode) {
  return transportMode === "content-length" || transportMode === "framed";
}

async function* readJsonRpcMessages(input, transportMode) {
  if (isContentLengthTransportMode(transportMode)) {
    yield* readFramedJsonRpcMessages(input);
    return;
  }
  yield* readLineJsonMessages(input);
}

async function* readLineJsonMessages(input) {
  const lines = createInterface({ input, crlfDelay: Infinity });
  for await (const line of lines) {
    if (!line.trim()) {
      continue;
    }
    try {
      yield { message: JSON.parse(line) };
    } catch (error) {
      yield { error };
    }
  }
}

async function* readFramedJsonRpcMessages(input) {
  let buffer = Buffer.alloc(0);
  for await (const chunk of input) {
    buffer = Buffer.concat([
      buffer,
      Buffer.isBuffer(chunk) ? chunk : Buffer.from(chunk),
    ]);
    while (true) {
      const headerEnd = buffer.indexOf("\r\n\r\n");
      if (headerEnd === -1) {
        break;
      }
      const header = buffer.subarray(0, headerEnd).toString("ascii");
      const lengthMatch = /^Content-Length:\s*(\d+)\s*$/im.exec(header);
      if (!lengthMatch) {
        yield { error: new Error("Missing Content-Length header") };
        buffer = Buffer.alloc(0);
        break;
      }
      const contentLength = Number(lengthMatch[1]);
      const bodyStart = headerEnd + 4;
      const bodyEnd = bodyStart + contentLength;
      if (buffer.length < bodyEnd) {
        break;
      }
      const body = buffer.subarray(bodyStart, bodyEnd).toString("utf8");
      buffer = buffer.subarray(bodyEnd);
      try {
        yield { message: JSON.parse(body) };
      } catch (error) {
        yield { error };
      }
    }
  }
}

async function permissionsStatus({ args, managerFactory, diagnosticsFactory }) {
  const diagnostics = diagnosticsFactory();
  const includeObservation = args.includeObservation === true;
  if (!includeObservation) {
    const session = await newSession(args, managerFactory);
    let permissions;
    try {
      permissions = await session.manager.permissionsStatus();
    } finally {
      await session.manager.cleanup?.();
    }
    return {
      ok: true,
      tool: "computer.permissions_status",
      status: "completed",
      permissions,
      diagnostics,
      limitations: permissionLimitations(diagnostics),
    };
  }

  const session = await newSession(args, managerFactory);
  try {
    const state = await session.manager.startSession({
      app: args.app ?? undefined,
      windowId: args.windowId,
      includeScreenshotData: args.includeScreenshotData === true,
    });
    return {
      ok: true,
      tool: "computer.permissions_status",
      sessionId: session.id,
      status: "completed",
      permissions: permissionsFromState(state),
      diagnostics,
      limitations: permissionLimitations(diagnostics),
      state: sanitizeState(state, args),
    };
  } catch (error) {
    return {
      ok: false,
      tool: "computer.permissions_status",
      status: "failed",
      permissions: {
        screenRecording: "unknown",
        accessibilityTrusted: "unknown",
      },
      diagnostics,
      limitations: permissionLimitations(diagnostics),
      error: errorMessage(error),
    };
  } finally {
    await session.manager.cleanup?.();
  }
}

async function runActionTool({
  name,
  action,
  args,
  activationClient,
  managerFactory,
  sessions,
}) {
  if (Object.prototype.hasOwnProperty.call(action, "executionMode")) {
    throw jsonRpcError(
      -32602,
      "executionMode is no longer supported; actions are target-bound or return a typed capability result",
    );
  }
  const session = args.bindingToken
    ? requireBinding(args.bindingToken, sessions)
    : await getOrCreateSession(args, managerFactory, sessions);
  const prepared = session.bindingToken
    ? prepareBoundAction(session, {
        action,
        observationId: args.observationId,
        elementIndex: args.elementIndex,
      })
    : { action, guard: undefined };
  session.manager.configureObservation({
    includeScreenshotData: args.includeScreenshotData === true,
    axDetail: args.axDetail,
  });
  const traceCursor = managerTraceCursor(session.manager);
  let targetFact = null;
  let activation = null;
  let restoration = null;
  async function acquireForegroundLease(freshState) {
    if (
      !session.bindingToken ||
      !actionMayNeedForegroundLease(prepared.action)
    ) {
      return;
    }
    validateFreshLeaseState(session, freshState, prepared.guard);
    targetFact = activationTargetFactFromState(freshState);
    if (stateHasExactForegroundTarget(freshState)) {
      return;
    }
    try {
      activation = await activationClient.activate(targetFact);
    } catch (error) {
      activation = {
        ok: false,
        status: "unavailable",
        code: "activation-bridge-unavailable",
        error: errorMessage(error),
      };
    }
    if (
      activation?.code === "activation-bridge-timeout" &&
      typeof activation.leaseId === "string"
    ) {
      let reconciliation;
      try {
        const terminal = await activationClient.query(
          targetFact,
          activation.leaseId,
        );
        if (terminal?.ok === true) {
          const restorationAfterTimeout = await activationClient.restore(
            targetFact,
            activation.leaseId,
          );
          reconciliation = {
            terminal,
            restoration: restorationAfterTimeout,
          };
        } else {
          reconciliation = { terminal };
        }
      } catch (error) {
        reconciliation = {
          ok: false,
          status: "reconciliation-required",
          code: "activation-reconciliation-failed",
          error: errorMessage(error),
        };
      }
      const safelyReconciled =
        reconciliation?.terminal?.status === "rejected" ||
        reconciliation?.restoration?.ok === true;
      activation = {
        ...activation,
        status: safelyReconciled
          ? "reconciled-without-dispatch"
          : "reconciliation-required",
        reconciliation,
      };
    }
    if (activation?.ok !== true) {
      const reconciliationRequired =
        activation?.status === "reconciliation-required";
      const error = new Error(
        reconciliationRequired
          ? "Cooperative activation may have occurred, but safe restoration could not be reconciled; do not retry automatically."
          : "The exact target window could not acquire a cooperative foreground lease.",
      );
      error.computerUseActivation = activation;
      throw error;
    }
  }
  let state;
  try {
    state = await session.manager.act(prepared.action, {
      beforeDispatch: acquireForegroundLease,
      guard: prepared.guard,
      postActionVisual: normalizePostActionVisual(args.postActionVisual),
    });
  } finally {
    if (activation?.ok === true) {
      try {
        restoration = await activationClient.restore(
          targetFact,
          activation.leaseId,
        );
      } catch (error) {
        restoration = {
          ok: false,
          status: "failed",
          code: "activation-restore-client-failed",
          error: errorMessage(error),
        };
      }
    }
  }
  const traceItem = newTraceItemForAction(
    state,
    prepared.action,
    traceCursor,
  );
  const restorationUncertain =
    activation?.ok === true && restoration?.ok !== true;
  const actionReconciliationRequired =
    traceItem?.evidence?.reconciliationRequired === true ||
    traceItem?.evidence?.retrySafe === false ||
    (traceItem?.evidence?.focusDispatched === true &&
      traceItem?.evidence?.dispatched !== true);
  const reconciliationRequired =
    actionReconciliationRequired || restorationUncertain;
  const actionDispatched = traceItem?.evidence?.dispatched;
  const restorationCode =
    restoration?.code ?? "activation-restore-unconfirmed";
  const finalEvidence = reconciliationRequired
    ? {
        ...(traceItem?.evidence ?? {}),
        retrySafe: false,
        reconciliationRequired: true,
        ...(restorationUncertain
          ? {
              partialSideEffect: {
                ...(traceItem?.evidence?.partialSideEffect ?? {}),
                foregroundRestorationUnconfirmed: true,
                actionDispatched:
                  actionDispatched === true
                    ? true
                    : actionDispatched === false
                      ? false
                      : undefined,
                restorationCode,
              },
              foregroundRestoration: {
                status: restoration?.status ?? "failed",
                code: restorationCode,
              },
            }
          : {}),
      }
    : traceItem?.evidence ?? null;
  return {
    ok: !reconciliationRequired,
    tool: name,
    sessionId: session.id,
    action: redactAction(prepared.action),
    binding: session.bindingToken
      ? compactBindingFact(session.bindingToken, session.bindingIdentity)
      : null,
    status: reconciliationRequired
      ? "reconciliation-required"
      : traceItem?.status ?? "completed",
    policy: traceItem?.policy ?? null,
    evidence: finalEvidence,
    foregroundLease:
      activation || restoration
        ? { activation, restoration }
        : null,
    audit: traceItem?.audit ?? null,
    postActionVisual: traceItem?.postActionVisual ?? null,
    error: restorationUncertain
      ? actionDispatched === true
        ? "The action was dispatched, but restoration of the source foreground window is unconfirmed; do not retry automatically."
        : actionDispatched === false
          ? "The action was not dispatched, but cooperative foreground activation occurred and source restoration is unconfirmed; do not retry automatically."
          : "The action may have been dispatched and source foreground restoration is unconfirmed; do not retry automatically."
      : actionReconciliationRequired
        ? `${traceItem?.error ?? "The action completed only partially."} Do not retry automatically.`
        : traceItem?.error ?? null,
    permissions: permissionsFromState(state),
    state: sanitizeState(state, {
      ...args,
      preservePostActionVisualData:
        traceItem?.postActionVisual?.status === "captured",
    }),
  };
}

function normalizePostActionVisual(value) {
  if (value === undefined) {
    return "auto";
  }
  if (!["auto", "always", "never"].includes(value)) {
    throw jsonRpcError(
      -32602,
      "postActionVisual must be auto, always, or never",
    );
  }
  return value;
}

async function startBoundSession({
  args,
  id,
  operationToken,
  managerFactory,
  tool,
  includeSessionId,
  commitBinding,
  validateCommitted,
  releaseCommitted,
}) {
  const session = await newSession(args, managerFactory, id);
  let committed = false;
  try {
    const state = await session.manager.startSession({
      app: requireString(args.app, "app"),
      windowId: args.windowId,
      includeScreenshotData: args.includeScreenshotData === true,
    });
    const identity = exactBindingIdentity(state);
    const resolutionStatus =
      state?.resolution?.status ?? state?.observation?.resolution?.status;
    if (resolutionStatus !== "unique" || !identity) {
      throw new Error(
        resolutionStatus === "ambiguous"
          ? "App binding is ambiguous; provide an exact windowId"
          : "App binding requires one exact non-minimized application window",
      );
    }
    session.bindingToken = `cua-app-${randomUUID()}`;
    session.bindingIdentity = identity;
    session.createdAtMs = Date.now();
    session.touchedAtMs = session.createdAtMs;
    const observationRef = captureObservationReference(session, state);
    const result = {
      ok: true,
      tool,
      ...(includeSessionId ? { sessionId: session.id } : {}),
      status: "completed",
      binding: compactBindingFact(session.bindingToken, identity),
      observationRef,
      permissions: permissionsFromState(state),
      state: sanitizeState(state, args),
    };
    await commitBinding(session, operationToken);
    committed = true;
    if (
      validateCommitted &&
      !validateCommitted(session)
    ) {
      if (releaseCommitted?.(session) === true) {
        committed = false;
      }
      throw new Error(
        "Computer Use session binding was superseded or cancelled",
      );
    }
    return result;
  } catch (error) {
    if (!committed) {
      await session.manager.cleanup?.();
    }
    return {
      ok: false,
      tool,
      ...(includeSessionId ? { sessionId: session.id } : {}),
      status: "failed",
      error: errorMessage(error),
    };
  }
}

async function startUnboundSession({
  args,
  id,
  managerFactory,
  commitSession,
  operationToken,
}) {
  const session = await newSession(args, managerFactory, id);
  let committed = false;
  try {
    const state = await session.manager.startSession({
      app: args.app ?? undefined,
      windowId: args.windowId,
      includeScreenshotData: args.includeScreenshotData === true,
    });
    const result = {
      ok: true,
      tool: "computer.start_session",
      sessionId: session.id,
      status: "completed",
      permissions: permissionsFromState(state),
      state: sanitizeState(state, args),
    };
    await commitSession(session, operationToken, false);
    committed = true;
    return result;
  } catch (error) {
    if (!committed) {
      await session.manager.cleanup?.();
    }
    throw error;
  }
}

function redactAction(action) {
  if (!action || typeof action !== "object") {
    return action;
  }
  if (
    ["setText", "selectText", "type", "typeText", "paste"].includes(
      action.type,
    )
  ) {
    const { text, prefix, suffix, ...rest } = action;
    return {
      ...rest,
      textOmitted: true,
      characterCount: String(text ?? "").length,
      ...(action.type === "selectText"
        ? {
            prefixProvided: prefix !== undefined,
            suffixProvided: suffix !== undefined,
          }
        : {}),
    };
  }
  return { ...action };
}

function prepareBoundAction(session, step) {
  const action = { ...requireObject(step.action, "step.action") };
  const coordinateAction = [
    "move",
    "click",
    "doubleClick",
    "rightClick",
    "scroll",
    "drag",
  ].includes(action.type);
  const keyboardAction = [
    "type",
    "typeText",
    "key",
    "pressKey",
    "hotkey",
  ].includes(action.type);
  const hasElement = Number.isSafeInteger(step.elementIndex);
  if (
    (coordinateAction || keyboardAction || hasElement) &&
    typeof step.observationId !== "string"
  ) {
    throw new Error(
      "Coordinate, keyboard, and element-index actions require observationId",
    );
  }
  const observation = step.observationId
    ? requireObservationReference(session, step.observationId)
    : null;
  if (hasElement) {
    const element = observation.elements[step.elementIndex];
    if (!element) {
      throw new Error(`Unknown elementIndex ${step.elementIndex}`);
    }
    const query = elementReferenceText(element);
    if (!query) {
      throw new Error(
        `Element ${step.elementIndex} has no stable semantic text reference`,
      );
    }
    if (["setText", "selectText"].includes(action.type)) {
      action.query = query;
    } else {
      throw new Error(
        `elementIndex property selectors are unsupported for action type ${action.type ?? "unknown"}`,
      );
    }
  }
  if ((coordinateAction || keyboardAction) && !validGeometry(observation?.geometry)) {
    throw new Error(
      "Coordinate and keyboard actions require an observation with complete target window geometry",
    );
  }
  return {
    action,
    guard: {
      binding: session.bindingIdentity,
      ...(coordinateAction || keyboardAction
        ? { requireGeometry: true, geometry: observation.geometry }
        : {}),
      ...(hasElement
        ? {
            element: elementFingerprint(
              observation.elements[step.elementIndex],
              observation.geometry,
            ),
          }
        : {}),
    },
  };
}

function requireBinding(token, sessions) {
  const session = [...sessions.values()].find(
    (candidate) => candidate.bindingToken === token,
  );
  if (!session) {
    throw new Error(
      "Unknown or expired Computer Use binding token; bind the app again",
    );
  }
  session.touchedAtMs = Date.now();
  return session;
}

function requireObservationReference(session, observationId) {
  if (
    !session.observationRef ||
    session.observationRef.observationId !== observationId
  ) {
    throw new Error(
      "Unknown or stale Computer Use observationId; observe the binding again",
    );
  }
  return session.observationRef;
}

function captureObservationReference(session, state) {
  const identity = exactBindingIdentity(state);
  if (!sameBindingIdentity(identity, session.bindingIdentity)) {
    session.observationRef = null;
    throw new Error(
      "Computer Use binding is stale because the exact application/window identity changed",
    );
  }
  const observation = state?.observation;
  const elements = Array.isArray(
    observation?.perception?.accessibilityElements,
  )
    ? observation.perception.accessibilityElements
    : [];
  const ref = {
    observationId: `cua-observation-${randomUUID()}`,
    generation: observation?.sequence ?? 0,
    geometry: windowGeometry(identity.window),
    elements: elements.slice(0, 80),
  };
  session.observationRef = ref;
  return publicObservationReference(ref);
}

function publicObservationReference(ref) {
  return {
    observationId: ref.observationId,
    generation: ref.generation,
    geometry: ref.geometry,
    elementReferenceKind: "ax-property-selector-v1",
    elements: ref.elements.map((element, index) => ({
      index,
      ...compactControl(element),
    })),
  };
}

function exactBindingIdentity(state) {
  const targetApp =
    state?.observation?.targetApp ?? state?.targetApp ?? null;
  const window = targetApp?.window ?? state?.target?.window ?? null;
  const windowId = Number(window?.windowId ?? window?.id);
  if (
    !targetApp ||
    !Number.isSafeInteger(targetApp.processIdentifier) ||
    targetApp.processIdentifier <= 0 ||
    typeof targetApp.bundleIdentifier !== "string" ||
    targetApp.bundleIdentifier.length === 0 ||
    window?.minimized === true ||
    !Number.isSafeInteger(windowId) ||
    windowId <= 0
  ) {
    return null;
  }
  return {
    processIdentifier: targetApp.processIdentifier,
    bundleIdentifier: targetApp.bundleIdentifier,
    name: typeof targetApp.name === "string" ? targetApp.name : null,
    windowId,
    window,
  };
}

function actionMayNeedForegroundLease(action) {
  return [
    "click",
    "type",
    "typeText",
    "key",
    "pressKey",
    "hotkey",
  ].includes(action?.type);
}

function activationTargetFactFromState(state) {
  const identity = exactBindingIdentity(state);
  const geometry = windowGeometry(identity?.window);
  if (!identity || !validGeometry(geometry)) {
    throw new Error(
      "Cooperative activation requires a fresh exact target window fact",
    );
  }
  return {
    processIdentifier: identity.processIdentifier,
    bundleIdentifier: identity.bundleIdentifier,
    windowId: identity.windowId,
    geometry,
  };
}

function stateHasExactForegroundTarget(state) {
  const proof =
    state?.observation?.recipientProof ?? state?.recipientProof ?? null;
  return proof?.verified === true;
}

function validateFreshLeaseState(session, state, guard) {
  const identity = exactBindingIdentity(state);
  const geometry = windowGeometry(identity?.window);
  if (
    !sameBindingIdentity(identity, session.bindingIdentity) ||
    !validGeometry(geometry) ||
    !validGeometry(guard?.geometry) ||
    !sameGeometry(geometry, guard.geometry)
  ) {
    throw new Error(
      "The exact target identity or geometry changed before cooperative activation",
    );
  }
}

function sameGeometry(left, right) {
  return ["x", "y", "width", "height"].every(
    (key) => left[key] === right[key],
  );
}

function sameBindingIdentity(left, right) {
  return (
    left &&
    right &&
    left.windowId === right.windowId &&
    left.processIdentifier === right.processIdentifier &&
    left.bundleIdentifier === right.bundleIdentifier
  );
}

function compactBindingFact(token, identity) {
  return {
    token,
    application: pruneEmpty({
      processIdentifier: identity?.processIdentifier,
      identifier: identity?.bundleIdentifier,
      name: identity?.name,
    }),
    window: pruneEmpty({
      id: identity?.windowId,
      geometry: windowGeometry(identity?.window),
    }),
  };
}

function windowGeometry(window) {
  const x = Number(window?.position?.x ?? window?.bounds?.x);
  const y = Number(window?.position?.y ?? window?.bounds?.y);
  const width = Number(window?.size?.width ?? window?.bounds?.width);
  const height = Number(window?.size?.height ?? window?.bounds?.height);
  return [x, y, width, height].every(Number.isFinite)
    ? { x, y, width, height }
    : null;
}

function validGeometry(geometry) {
  return (
    geometry &&
    Number.isFinite(geometry.x) &&
    Number.isFinite(geometry.y) &&
    Number.isFinite(geometry.width) &&
    Number.isFinite(geometry.height) &&
    geometry.width > 0 &&
    geometry.height > 0
  );
}

function elementFingerprint(element, geometry) {
  if (!validGeometry(geometry) || !validGeometry(element?.bounds)) {
    throw new Error(
      "Element reference requires complete element and window geometry",
    );
  }
  return {
    role: normalizedBoundedText(element.role, 64),
    subrole: normalizedBoundedText(element.subrole, 64),
    title: normalizedElementText(element.title),
    value: normalizedElementText(element.value),
    description: normalizedElementText(element.description),
    writable: element.writable === true,
    pressable: element.pressable === true,
    relativeBounds: {
      x: roundedCoordinate(element.bounds.x - geometry.x),
      y: roundedCoordinate(element.bounds.y - geometry.y),
      width: element.bounds.width,
      height: element.bounds.height,
    },
  };
}

function normalizedElementText(value) {
  if (typeof value !== "string") {
    return null;
  }
  return (
    value
      .normalize("NFKC")
      .replace(/\s/gu, " ")
      .replace(/[\p{Cc}\p{Cf}]/gu, "")
      .replace(/ +/gu, " ")
      .trim() || null
  );
}

function normalizedBoundedText(value, maxLength) {
  if (typeof value !== "string") {
    return null;
  }
  const normalized = value.replace(/\s+/g, " ").trim();
  if (!normalized) {
    return null;
  }
  return normalized.length > maxLength
    ? `${normalized.slice(0, maxLength - 1)}…`
    : normalized;
}

function roundedCoordinate(value) {
  return Math.round(value * 100) / 100;
}

function elementReferenceText(element) {
  for (const value of [
    element?.title,
    element?.label,
    element?.description,
    element?.value,
  ]) {
    if (typeof value === "string" && value.trim().length > 0) {
      return value.trim();
    }
  }
  return null;
}

function selectBindingEviction(sessions, replacingId) {
  const bound = [...sessions.values()]
    .filter(
      (session) =>
        session.bindingToken &&
        session.id !== replacingId,
    )
    .sort((left, right) => left.touchedAtMs - right.touchedAtMs);
  if (bound.length < MAX_APP_BINDINGS) {
    return null;
  }
  const oldest = bound.find((session) => !sessionIsLeased(session));
  if (!oldest) {
    throw new Error(
      "Computer Use binding capacity is busy with active sessions",
    );
  }
  return oldest;
}

function sessionIsLeased(session) {
  try {
    return session.manager.state?.().pendingAction != null;
  } catch {
    return true;
  }
}

async function boundedBestEffortCleanup(manager) {
  if (typeof manager?.cleanup !== "function") {
    return;
  }
  let timeout;
  try {
    await Promise.race([
      Promise.resolve().then(() => manager.cleanup()),
      new Promise((resolve) => {
        timeout = setTimeout(resolve, BINDING_CLEANUP_TIMEOUT_MS);
        timeout.unref?.();
      }),
    ]);
  } catch {
    // Token invalidation is authoritative. Native cleanup is best effort and
    // must not prevent a replacement binding from committing.
  } finally {
    clearTimeout(timeout);
  }
}

async function getOrCreateSession(args, managerFactory, sessions) {
  const id = sessionIdFromArgs(args);
  const existing = sessions.get(id);
  if (existing) {
    return existing;
  }
  const session = await newSession(args, managerFactory, id);
  await session.manager.startSession({
    app: args.app ?? undefined,
    windowId: args.windowId,
    includeScreenshotData: args.includeScreenshotData === true,
  });
  sessions.set(id, session);
  return session;
}

async function newSession(args, managerFactory, id = sessionIdFromArgs(args)) {
  const manager = await managerFactory({
    includePerception: args.includePerception !== false,
    perceptionLimit: args.perceptionLimit,
    axDetail: args.axDetail,
    includeScreenshotData: args.includeScreenshotData === true,
    confirmRisk: args.confirmRisk,
    planOnly: args.planOnly,
  });
  return { id, manager };
}

async function defaultManagerFactory(options = {}) {
  return createComputerUseManager({
    ...(process.env.MORPHEUS_COMPUTER_USE_NATIVE_SCRIPT
      ? { scriptPath: process.env.MORPHEUS_COMPUTER_USE_NATIVE_SCRIPT }
      : {}),
    overlayController: process.env[COMPUTER_USE_OVERLAY_SOCKET_ENV]
      ? createComputerUseOverlayBridgeClient()
      : null,
    includePerception: options.includePerception,
    perceptionLimit: options.perceptionLimit,
    axDetail: options.axDetail,
    includeScreenshotData: options.includeScreenshotData === true,
    safety: {
      operationBoundary: "computer-use-mcp-session",
      confirmRisk: options.confirmRisk,
      planOnly: options.planOnly === true,
    },
  });
}

function formatToolResult(result, args = {}) {
  const fullResult = JSON.parse(JSON.stringify(result));
  const images = extractImageContent(fullResult);
  const structuredContent = compactComputerUseResult(fullResult);
  if (args.includeDiagnostics === true) {
    structuredContent.debug = { fullResult };
  }
  const summary = pruneEmpty({
    ok: structuredContent.ok === true,
    tool: structuredContent.tool,
    status: structuredContent.status,
    sessionId: structuredContent.sessionId,
    policyKind: structuredContent.policy?.kind,
    error: structuredContent.error,
  });
  return {
    content: [
      {
        type: "text",
        text: JSON.stringify(summary),
      },
      ...images,
    ],
    structuredContent,
    isError:
      structuredContent.ok === false && structuredContent.status !== "blocked",
  };
}

function compactComputerUseResult(result) {
  const state = result?.state ?? null;
  const observation = state?.observation ?? null;
  const tool = result?.tool ?? "";
  const compact = {
    protocol: "computer-use-facts-v1",
    ok: result?.ok === true,
    tool: tool || "computer.unknown",
    status: result?.status ?? "unknown",
  };
  assignIfPresent(compact, "sessionId", result?.sessionId);
  assignIfPresent(compact, "binding", result?.binding);
  assignIfPresent(compact, "observationRef", result?.observationRef);
  assignIfPresent(
    compact,
    "sequence",
    observation?.sequence ?? state?.sequence,
  );
  assignIfPresent(compact, "error", result?.error);
  const policyKind = result?.policy?.kind;
  if (tool === "computer.inventory") {
    compact.inventory = result?.inventory;
  }
  if (
    tool === "computer.inventory" ||
    tool === "computer.permissions_status" ||
    tool === "computer.bind_app" ||
    tool === "computer.start_session" ||
    tool === "computer.observe" ||
    policyKind === "needs-permission"
  ) {
    compact.permissions = compactPermissions(result?.permissions);
  }
  if (
    result?.status === "blocked" ||
    (result?.policy && result.policy.allowed !== true)
  ) {
    compact.policy = compactPolicy(result.policy);
  }
  const target = compactTarget(state, observation);
  if (target) {
    compact.target = target;
  }
  if (tool === "computer.observe" && state) {
    compact.observation = compactObservation(state, observation);
  }
  if (tool === "computer.start_session" && result?.binding) {
    compact.observation = compactObservation(state, observation);
  }
  if (tool === "computer.find_text") {
    compact.result = compactFindTextResult(result?.evidence, result?.status);
  }
  if (tool === "computer.act") {
    compact.action = { type: result?.action?.type ?? "unknown" };
    compact.result = compactActionResult(result);
    compact.execution = compactExecution(result);
  }
  if (
    (tool === "computer.start_session" || tool === "computer.stop") &&
    state?.overlay
  ) {
    compact.overlay = compactOverlay(state.overlay);
  }
  if (
    tool === "computer.start_session" &&
    observation?.screenshot?.imageContentIncluded === true
  ) {
    compact.image = compactScreenshot(observation.screenshot);
  }
  if (tool === "computer.start_session" && state?.resolution) {
    compact.resolution = state.resolution;
  }
  if (tool === "computer.permissions_status") {
    const helper = compactHelperIdentity(result?.diagnostics);
    if (helper) {
      compact.helper = helper;
    }
  }
  const limitations = [
    ...(tool !== "computer.act" && result?.evidence?.limitation
      ? [result.evidence.limitation]
      : []),
    ...(Array.isArray(result?.limitations) ? result.limitations : []),
    ...(tool === "computer.observe" && Array.isArray(observation?.limitations)
      ? observation.limitations
      : []),
  ];
  if (limitations.length > 0) {
    compact.limitations = limitations.slice(0, 3).map(compactLimitation);
  }
  return enforceCompactBudget(pruneEmpty(compact));
}

function assignIfPresent(target, key, value) {
  if (
    value === undefined ||
    value === null ||
    value === "" ||
    (Array.isArray(value) && value.length === 0)
  ) {
    return;
  }
  target[key] = value;
}

function pruneEmpty(value) {
  if (Array.isArray(value)) {
    return value
      .map(pruneEmpty)
      .filter(
        (item) =>
          item !== undefined &&
          item !== null &&
          item !== "" &&
          (!Array.isArray(item) || item.length > 0) &&
          (!item ||
            typeof item !== "object" ||
            Array.isArray(item) ||
            Object.keys(item).length > 0),
      );
  }
  if (!value || typeof value !== "object") {
    return value;
  }
  const entries = [];
  for (const [key, item] of Object.entries(value)) {
    if (item === undefined || item === null || item === "") {
      continue;
    }
    const pruned = pruneEmpty(item);
    if (
      (Array.isArray(pruned) && pruned.length === 0) ||
      (pruned &&
        typeof pruned === "object" &&
        !Array.isArray(pruned) &&
        Object.keys(pruned).length === 0)
    ) {
      continue;
    }
    entries.push([key, pruned]);
  }
  return Object.fromEntries(entries);
}

function compactTarget(state, observation) {
  const targetApp = observation?.targetApp ?? state?.targetApp ?? null;
  const targetWindow = state?.target?.window ?? targetApp?.window ?? null;
  const target = {};
  const application =
    compactApplication(targetApp) ??
    (state?.target?.app ? { identifier: state.target.app } : null);
  assignIfPresent(target, "application", application);
  assignIfPresent(target, "window", compactWindow(targetWindow));
  assignIfPresent(
    target,
    "visibility",
    observation?.targetVisibility ?? state?.targetVisibility,
  );
  return Object.keys(target).length > 0 ? target : null;
}

function compactFindTextResult(evidence, status) {
  const matches = Array.isArray(evidence?.matches)
    ? evidence.matches
    : Array.isArray(evidence?.candidates)
      ? evidence.candidates
      : [];
  const result = {
    ok: evidence?.ok ?? status === "completed",
    method: evidence?.method ?? "accessibility-text-match",
    matchStatus: evidence?.matchStatus ?? "unknown",
    matchCount: matches.length,
  };
  if (matches.length > 0) {
    result.matches = matches.slice(0, 8).map(compactControl);
  }
  return pruneEmpty(result);
}

function compactActionResult(result) {
  const evidence = result?.evidence ?? {};
  const compact = {
    ok: evidence.ok ?? result?.status === "completed",
  };
  for (const key of [
    "method",
    "dispatchMode",
    "dispatchState",
    "matchStatus",
    "characterCount",
    "valueType",
    "selectionType",
    "range",
    "waitMs",
    "dispatched",
    "dispatchState",
    "retrySafe",
    "reconciliationRequired",
  ]) {
    assignIfPresent(compact, key, evidence[key]);
  }
  if (evidence.partialSideEffect) {
    compact.partialSideEffect = pruneEmpty(evidence.partialSideEffect);
  }
  if (evidence.matchedElement) {
    compact.control = compactControl(evidence.matchedElement);
  }
  if (evidence.limitation) {
    compact.limitation = compactLimitation(evidence.limitation);
  }
  if (evidence.visualProof) {
    compact.visualProof = compactVisualProof(evidence.visualProof);
  }
  if (evidence.executionEvidence) {
    compact.executionEvidence = pruneEmpty({
      strength: evidence.executionEvidence.strength,
      consumptionAcknowledged:
        evidence.executionEvidence.consumptionAcknowledged === true,
      verifiedBy: Array.isArray(evidence.executionEvidence.verifiedBy)
        ? evidence.executionEvidence.verifiedBy.slice(0, 8)
        : undefined,
    });
  }
  const recipient = compactRecipientEvidence(evidence);
  if (recipient) {
    compact.recipient = recipient;
  }
  if (result?.postActionVisual) {
    compact.postActionVisual = compactPostActionVisual(
      result.postActionVisual,
    );
  }
  return pruneEmpty(compact);
}

function compactRecipientEvidence(evidence) {
  const compactProof = (proof) =>
    proof && typeof proof === "object"
      ? pruneEmpty({
          verified: proof.verified === true,
          processIdentifier: proof.targetPid,
          applicationIdentifier: proof.targetBundleIdentifier,
          windowId: proof.targetWindowId,
          verifiedBy: Array.isArray(proof.verifiedBy)
            ? proof.verifiedBy.slice(0, 8)
            : undefined,
          visibility: proof.visibility
            ? {
                verified: proof.visibility.verified === true,
                source: proof.visibility.source,
                topmostCoveringPid: proof.visibility.topmostCoveringPid,
                topmostCoveringWindowId:
                  proof.visibility.topmostCoveringWindowId,
                verifiedBy: Array.isArray(proof.visibility.verifiedBy)
                  ? proof.visibility.verifiedBy.slice(0, 8)
                  : undefined,
              }
            : undefined,
        })
      : undefined;
  const recipient = pruneEmpty({
    initial: compactProof(evidence?.recipientInitial),
    before: compactProof(evidence?.recipientBefore),
    after: compactProof(evidence?.recipientAfter),
  });
  return Object.keys(recipient).length > 0 ? recipient : null;
}

function compactPostActionVisual(visual) {
  return pruneEmpty({
    capturePhase: visual?.capturePhase,
    mode: visual?.mode,
    status: visual?.status,
    executed: visual?.executed,
    dispatch: visual?.dispatch,
    observationSequence: visual?.observationSequence,
    stability: visual?.stability,
    settled: visual?.settled,
    source: visual?.source,
    target: visual?.target,
    omission: visual?.omission,
  });
}

function compactVisualProof(proof) {
  return pruneEmpty({
    logicalMovement: proof?.logicalMovement,
    overlayPublication: proof?.overlayPublication,
    nativeDispatch: proof?.nativeDispatch,
  });
}

function compactExecution(result) {
  const evidence = result?.evidence ?? {};
  const method = evidence.method ?? "";
  const usesNativeDispatch =
    evidence.dispatchAttempted === true || method.startsWith("accessibility-");
  return pruneEmpty({
    executed:
      result?.status === "completed" &&
      (usesNativeDispatch
        ? evidence.dispatched === true
        : evidence.ok === true),
    dispatch:
      evidence.dispatchMode ??
      (usesNativeDispatch ? "unsupported" : "none"),
  });
}

function compactOverlay(overlay) {
  return pruneEmpty({
    visible: overlay?.visible === true,
    state: overlay?.state,
    reason: overlay?.visible === true ? undefined : overlay?.reason,
  });
}

function compactHelperIdentity(diagnostics) {
  const subject = diagnostics?.permissionSubject;
  if (!subject) {
    return null;
  }
  return pruneEmpty({
    identifier: subject.bundleIdentifier ?? subject.signingIdentifier,
    stable: subject.stablePermissionSubject,
  });
}

function compactPermissions(permissions) {
  return {
    accessibilityTrusted: permissions?.accessibilityTrusted ?? "unknown",
    screenRecording: permissions?.screenRecording ?? "unknown",
  };
}

function compactPolicy(policy) {
  return pruneEmpty({
    kind: policy?.kind ?? "unknown",
    allowed: policy?.allowed === true,
    reason: policy?.reason,
    riskLevel:
      policy?.requiresConfirmation === true ? policy?.riskLevel : undefined,
    requiresConfirmation:
      policy?.requiresConfirmation === true ? true : undefined,
    confirmationSatisfied:
      policy?.confirmationSatisfied === true ? true : undefined,
  });
}

function compactObservation(state, observation) {
  const targetApp = observation?.targetApp ?? state?.targetApp ?? null;
  const foregroundApp = compactApplication(
    observation?.frontmostApp ?? state?.frontmostApp,
  );
  const perception = observation?.perception ?? null;
  const controls = Array.isArray(perception?.accessibilityElements)
    ? perception.accessibilityElements
    : [];
  const compact = {
    recipient: compactRecipientProof(observation?.recipientProof),
  };
  if (!sameApplication(foregroundApp, compactApplication(targetApp))) {
    compact.foregroundApplication = foregroundApp;
  }
  if (controls.length > 0) {
    compact.controls = controls.slice(0, 8).map(compactControl);
    compact.controlCount = controls.length;
    if (controls.length > compact.controls.length) {
      compact.controlsTruncated = true;
    }
  }
  if (observation?.screenshot) {
    compact.screenshot = compactScreenshot(observation.screenshot);
  }
  return pruneEmpty(compact);
}

function sameApplication(left, right) {
  if (!left || !right) {
    return left === right;
  }
  if (left.identifier && right.identifier) {
    return left.identifier === right.identifier;
  }
  return left.name === right.name;
}

function compactApplication(app) {
  if (!app || typeof app !== "object") {
    return null;
  }
  const result = {};
  if (typeof app.name === "string" && app.name.length > 0) {
    result.name = app.name;
  }
  const identifier =
    typeof app.identifier === "string"
      ? app.identifier
      : typeof app.bundleIdentifier === "string"
        ? app.bundleIdentifier
        : null;
  if (identifier) {
    result.identifier = identifier;
  }
  return Object.keys(result).length > 0 ? result : null;
}

function compactWindow(window) {
  if (!window || typeof window !== "object") {
    return null;
  }
  const result = {
    category: compactWindowCategory(window),
  };
  const id = Number(window.id ?? window.windowId);
  if (Number.isSafeInteger(id)) {
    result.id = id;
  }
  return result;
}

function compactWindowCategory(window) {
  if (
    ["standard", "dialog", "transient", "unknown"].includes(window?.category)
  ) {
    return window.category;
  }
  const width = Number(window?.size?.width ?? window?.bounds?.width ?? 0);
  const height = Number(window?.size?.height ?? window?.bounds?.height ?? 0);
  const hasDimensions = width > 0 && height > 0;
  if (
    hasDimensions &&
    (width < 120 ||
      height < 80 ||
      (Number.isFinite(width) &&
        Number.isFinite(height) &&
        width * height < 20_000))
  ) {
    return "transient";
  }
  if (window?.subrole === "AXStandardWindow") {
    return "standard";
  }
  if (window?.subrole === "AXDialog" || window?.subrole === "AXSystemDialog") {
    return "dialog";
  }
  return "unknown";
}

function compactRecipientProof(proof) {
  if (!proof || typeof proof !== "object") {
    return null;
  }
  return {
    verified: proof.verified === true,
    source: typeof proof.source === "string" ? proof.source : "unavailable",
  };
}

function compactScreenshot(screenshot) {
  const compact = {
    mimeType: screenshot?.mimeType ?? "image/png",
    byteSize: screenshot?.byteSize ?? null,
    dataOmitted: screenshot?.dataUrlOmitted === true,
    imageContentIncluded: screenshot?.imageContentIncluded === true,
  };
  if (screenshot?.imageContentSource) {
    compact.source = screenshot.imageContentSource;
  }
  if (screenshot?.imageContentOmitted) {
    compact.omission = screenshot.imageContentOmitted;
  }
  return compact;
}

function compactControl(control) {
  const category = (() => {
    switch (control?.role) {
      case "AXButton":
        return "button";
      case "AXComboBox":
      case "AXSearchField":
      case "AXTextArea":
      case "AXTextField":
        return "text-input";
      case "AXStaticText":
        return "text";
      default:
        return "unknown";
    }
  })();
  return pruneEmpty({
    category,
    label: control?.title ?? control?.description ?? control?.value ?? null,
    point: control?.point ?? control?.center ?? null,
    writable: control?.writable === true ? true : undefined,
    pressable: control?.pressable === true ? true : undefined,
  });
}

function compactLimitation(limitation) {
  return {
    code:
      typeof limitation?.code === "string"
        ? limitation.code
        : "computer-use-limitation",
    message:
      typeof limitation?.message === "string"
        ? limitation.message
        : "Computer Use evidence is incomplete.",
  };
}

const DEFAULT_COMPACT_RESULT_BUDGET_BYTES = 1_200;
const DEFAULT_COMPACT_STRING_LIMIT = 160;

export function enforceCompactBudget(
  value,
  budgetBytes = DEFAULT_COMPACT_RESULT_BUDGET_BYTES,
) {
  if (value?.binding || value?.observationRef) {
    return enforceAppInterfaceBudget(value, budgetBytes);
  }
  let bounded = boundCompactStrings(value, DEFAULT_COMPACT_STRING_LIMIT);
  if (compactByteLength(bounded) <= budgetBytes) {
    return bounded;
  }
  while (
    compactByteLength(bounded) > budgetBytes &&
    trimLargestArray(bounded)
  ) {
    // Prefer retaining at least one item from every evidence array.
  }
  if (compactByteLength(bounded) <= budgetBytes) {
    return bounded;
  }
  bounded = boundCompactStrings(bounded, 100);
  for (const key of ["observation", "overlay", "helper", "limitations"]) {
    if (compactByteLength(bounded) <= budgetBytes) {
      break;
    }
    delete bounded[key];
  }
  if (compactByteLength(bounded) <= budgetBytes) {
    return pruneEmpty(bounded);
  }
  const fallback = pruneEmpty({
    protocol: bounded.protocol ?? "computer-use-facts-v1",
    ok: bounded.ok === true,
    tool: bounded.tool ?? "computer.unknown",
    status: bounded.status ?? "unknown",
    sessionId: bounded.sessionId,
    sequence: bounded.sequence,
    action: bounded.action?.type ? { type: bounded.action.type } : undefined,
    permissions: bounded.permissions,
    target: bounded.target,
    policy: bounded.policy ? compactPolicy(bounded.policy) : undefined,
    result: compactFallbackResult(bounded.result),
    execution: bounded.execution,
    error: bounded.error,
  });
  const boundedFallback = boundCompactStrings(pruneEmpty(fallback), 80);
  if (compactByteLength(boundedFallback) <= budgetBytes) {
    return boundedFallback;
  }
  if (boundedFallback.result) {
    delete boundedFallback.result.matches;
    delete boundedFallback.result.control;
  }
  if (compactByteLength(boundedFallback) <= budgetBytes) {
    return pruneEmpty(boundedFallback);
  }
  return fitEssentialFactsToBudget(boundedFallback, budgetBytes);
}

function enforceAppInterfaceBudget(value, budgetBytes) {
  const elements = Array.isArray(value?.observationRef?.elements)
    ? value.observationRef.elements
    : [];
  const exactObservationReference = (count) =>
    value?.observationRef
      ? pruneEmpty({
          observationId: value.observationRef.observationId,
          generation: value.observationRef.generation,
          geometry: value.observationRef.geometry,
          elementReferenceKind:
            value.observationRef.elementReferenceKind,
          elements: count > 0 ? elements.slice(0, count) : undefined,
          elementsTruncated:
            count < elements.length ? true : undefined,
        })
      : undefined;
  for (let count = elements.length; count >= 0; count -= 1) {
    const candidate = pruneEmpty({
      protocol: value.protocol ?? "computer-use-facts-v1",
      ok: value.ok === true,
      tool: value.tool,
      status: value.status,
      sessionId: value.sessionId,
      binding: value.binding,
      observationRef: exactObservationReference(count),
      action: value.action,
      policy: value.policy,
      result: compactFallbackResult(value.result),
      execution: value.execution,
      error: value.error,
    });
    const bounded = boundCompactStrings(
      candidate,
      count === elements.length ? 160 : 80,
    );
    bounded.binding = value.binding;
    bounded.observationRef = exactObservationReference(count);
    if (compactByteLength(bounded) <= budgetBytes) {
      return bounded;
    }
  }
  const essential = essentialCompactFacts(value);
  for (const causeStringBudget of [80, 48, 32, 24, 16, 12, 8, 4]) {
    const safetyEvidence = minimalSafetyEvidence(essential.result);
    const evidenceOptions =
      essential.execution?.executed === false && safetyEvidence
        ? [safetyEvidence, undefined]
        : [safetyEvidence];
    for (const evidence of evidenceOptions) {
      const safetyCandidate = pruneEmpty({
        protocol: "computer-use-facts-v1",
        ok: value?.ok === true,
        tool: value?.tool ?? "computer.unknown",
        status: value?.status ?? "unknown",
        sessionId: essential.sessionId,
        binding: value.binding,
        observationRef: exactObservationReference(0),
        action: essential.action,
        policy: essential.policy
          ? boundCompactUtf8Strings(essential.policy, causeStringBudget)
          : undefined,
        result: minimalPartialSafetyResult(
          essential.result,
          causeStringBudget,
        ),
        safetyEvidence: evidence,
        execution: essential.execution
          ? { executed: essential.execution.executed }
          : undefined,
      });
      if (compactByteLength(safetyCandidate) <= budgetBytes) {
        return safetyCandidate;
      }
    }
  }
  const partialSafety = minimalPartialSafetyResult(essential.result, 4);
  if (partialSafety) {
    return {
      protocol: "computer-use-facts-v1",
      ok: false,
      tool: value?.tool ?? "computer.unknown",
      status: value?.status ?? "reconciliation-required",
      action: essential.action,
      result: partialSafety,
    };
  }
  return {
    protocol: "computer-use-facts-v1",
    ok: false,
    tool: value?.tool ?? "computer.unknown",
    status: "failed",
    ...(value?.sessionId ? { sessionId: value.sessionId } : {}),
    error: {
      code: "app-interface-identity-exceeds-compact-budget",
      message:
        "The exact app binding identity could not fit in the Computer Use result budget.",
    },
  };
}

function compactFallbackResult(result) {
  if (!result || typeof result !== "object") {
    return result;
  }
  return pruneEmpty({
    ok: result.ok,
    method: result.method,
    matchStatus: result.matchStatus,
    matchCount: result.matchCount,
    dispatched: result.dispatched,
    dispatchState: result.dispatchState,
    retrySafe: result.retrySafe,
    reconciliationRequired: result.reconciliationRequired,
    partialSideEffect: result.partialSideEffect,
    limitation: result.limitation,
    executionEvidence: result.executionEvidence,
    recipient: result.recipient,
    visualProof: result.visualProof
      ? compactVisualProof(result.visualProof)
      : undefined,
    postActionVisual: compactFallbackPostActionVisual(
      result.postActionVisual,
    ),
    matches: Array.isArray(result.matches)
      ? result.matches.slice(0, 1)
      : undefined,
  });
}

function compactFallbackPostActionVisual(visual) {
  if (!visual || typeof visual !== "object") {
    return undefined;
  }
  return pruneEmpty({
    capturePhase: visual.capturePhase,
    mode: visual.mode,
    status: visual.status,
    executed: visual.executed,
    dispatch: visual.dispatch,
    observationSequence: visual.observationSequence,
    stability: visual.stability,
    settled: visual.settled,
    source: visual.source,
    target: visual.target
      ? {
          application: visual.target.application,
          window: visual.target.window
            ? {
                id: visual.target.window.id,
                bounds: visual.target.window.bounds,
                geometryGeneration:
                  visual.target.window.geometryGeneration,
              }
            : undefined,
        }
      : undefined,
    omission: visual.omission
      ? {
          code: visual.omission.code,
          message: visual.omission.message,
        }
      : undefined,
  });
}

function essentialCompactFacts(value) {
  const application = value?.target?.application;
  const window = value?.target?.window;
  const limitation = value?.result?.limitation;
  return pruneEmpty({
    protocol: value?.protocol ?? "computer-use-facts-v1",
    ok: value?.ok === true,
    tool: value?.tool ?? "computer.unknown",
    status: value?.status ?? "unknown",
    sessionId: value?.sessionId,
    sequence: value?.sequence,
    action: value?.action?.type ? { type: value.action.type } : undefined,
    binding: value?.binding
      ? {
          application: value.binding.application
            ? {
                processIdentifier:
                  value.binding.application.processIdentifier,
                identifier: value.binding.application.identifier,
              }
            : undefined,
          window: value.binding.window
            ? { id: value.binding.window.id }
            : undefined,
        }
      : undefined,
    permissions: value?.permissions
      ? {
          accessibilityTrusted: value.permissions.accessibilityTrusted,
          screenRecording: value.permissions.screenRecording,
        }
      : undefined,
    target: value?.target
      ? {
          application: application
            ? application.identifier
              ? { identifier: application.identifier }
              : { name: application.name }
            : undefined,
          window: window
            ? {
                id: window.id,
                category: window.category,
              }
            : undefined,
          visibility: value.target.visibility,
        }
      : undefined,
    policy: value?.policy
      ? {
          kind: value.policy.kind,
          allowed: value.policy.allowed,
          reason: value.policy.reason,
          riskLevel: value.policy.riskLevel,
          requiresConfirmation: value.policy.requiresConfirmation,
          confirmationSatisfied: value.policy.confirmationSatisfied,
        }
      : undefined,
    result: value?.result
      ? {
          ok: value.result.ok,
          dispatched: value.result.dispatched,
          dispatchState: value.result.dispatchState,
          retrySafe: value.result.retrySafe,
          reconciliationRequired: value.result.reconciliationRequired,
          partialSideEffect: value.result.partialSideEffect,
          limitation: limitation
            ? { code: limitation.code, message: limitation.message }
            : undefined,
          executionEvidence: value.result.executionEvidence
            ? {
                strength: value.result.executionEvidence.strength,
                consumptionAcknowledged:
                  value.result.executionEvidence.consumptionAcknowledged ===
                  true,
                verifiedBy: Array.isArray(
                  value.result.executionEvidence.verifiedBy,
                )
                  ? value.result.executionEvidence.verifiedBy.slice(0, 4)
                  : undefined,
              }
            : undefined,
          recipient: essentialRecipientEvidence(value.result.recipient),
          postActionVisual: compactFallbackPostActionVisual(
            value.result.postActionVisual,
          ),
        }
      : undefined,
    execution: value?.execution
      ? {
          executed: value.execution.executed,
          dispatch: value.execution.dispatch,
        }
      : undefined,
    error: value?.error,
  });
}

function essentialRecipientEvidence(recipient) {
  if (!recipient || typeof recipient !== "object") {
    return undefined;
  }
  const stageFact = (proof) =>
    proof && typeof proof === "object"
      ? pruneEmpty({
          verified: proof.verified === true,
          processIdentifier: proof.processIdentifier,
          applicationIdentifier: proof.applicationIdentifier,
          windowId: proof.windowId,
          verifiedBy: Array.isArray(proof.verifiedBy)
            ? proof.verifiedBy.slice(0, 4)
            : undefined,
          visibility:
            proof.visibility && typeof proof.visibility === "object"
              ? {
                  verified: proof.visibility.verified === true,
                  source: proof.visibility.source,
                  topmostCoveringPid:
                    proof.visibility.topmostCoveringPid,
                  topmostCoveringWindowId:
                    proof.visibility.topmostCoveringWindowId,
                  verifiedBy: Array.isArray(proof.visibility.verifiedBy)
                    ? proof.visibility.verifiedBy.slice(0, 4)
                    : undefined,
                }
              : undefined,
        })
      : undefined;
  const fact = pruneEmpty({
    initial: stageFact(recipient.initial),
    before: stageFact(recipient.before),
    after: stageFact(recipient.after),
  });
  return Object.keys(fact).length > 0 ? fact : undefined;
}

function minimalPartialSafetyResult(result, stringBudgetBytes = 12) {
  if (!result || typeof result !== "object") {
    return undefined;
  }
  const partial = pruneEmpty({
    dispatchState: result.dispatchState,
    retrySafe: result.retrySafe,
    reconciliationRequired: result.reconciliationRequired,
    partialSideEffect: result.partialSideEffect,
    limitation: result.limitation,
  });
  return Object.keys(partial).length > 0
    ? boundCompactUtf8Strings(partial, stringBudgetBytes)
    : undefined;
}

const COMPACT_VERIFICATION_BITS = new Map([
  ["workspace-frontmost-application", 1],
  ["system-focused-application", 2],
  ["system-focused-exact-window", 4],
  ["window-server-onscreen-order", 8],
  ["topmost-point-coverage", 16],
  ["post-dispatch-recipient-stability", 32],
]);

function compactVerificationMask(values) {
  return Array.isArray(values)
    ? values.reduce(
        (mask, value) => mask | (COMPACT_VERIFICATION_BITS.get(value) ?? 0),
        0,
      )
    : 0;
}

function minimalSafetyEvidence(result) {
  if (!result || typeof result !== "object") {
    return undefined;
  }
  const recipient = result.recipient;
  const recipientSummary = {};
  for (const [stage, key] of [
    ["initial", "initial"],
    ["before", "before"],
    ["after", "after"],
  ]) {
    const proof = recipient?.[stage];
    if (!proof || typeof proof !== "object") {
      continue;
    }
    const visibility = proof.visibility;
    recipientSummary[key] = pruneEmpty({
      verified: proof.verified === true,
      pid: proof.processIdentifier,
      windowId: proof.windowId,
      proofMask: compactVerificationMask(proof.verifiedBy),
      visibility:
        visibility && typeof visibility === "object"
          ? {
              verified: visibility.verified === true,
              source:
                visibility.source === "window-server-z-order"
                  ? "ws-z"
                  : undefined,
              pid: visibility.topmostCoveringPid,
              windowId: visibility.topmostCoveringWindowId,
              proofMask: compactVerificationMask(visibility.verifiedBy),
            }
          : undefined,
    });
  }
  const execution = result.executionEvidence;
  const summary = pruneEmpty({
    recipient:
      Object.keys(recipientSummary).length > 0
        ? recipientSummary
        : undefined,
    execution:
      execution && typeof execution === "object"
        ? {
            stable: execution.strength === "recipient-stable",
            consumptionAcknowledged:
              execution.consumptionAcknowledged === true,
            proofMask: compactVerificationMask(execution.verifiedBy),
          }
        : undefined,
  });
  return Object.keys(summary).length > 0 ? summary : undefined;
}

function fitEssentialFactsToBudget(value, budgetBytes) {
  const essential = essentialCompactFacts(value);
  for (const stringBudgetBytes of [48, 32, 24, 16, 12, 8, 4]) {
    const candidate = boundCompactUtf8Strings(essential, stringBudgetBytes);
    if (compactByteLength(candidate) <= budgetBytes) {
      return candidate;
    }
  }
  const minimal = JSON.parse(JSON.stringify(essential));
  delete minimal.sessionId;
  delete minimal.sequence;
  if (minimal.target) {
    delete minimal.target.visibility;
    if (minimal.target.window) {
      delete minimal.target.window.category;
    }
  }
  if (minimal.policy) {
    delete minimal.policy.allowed;
  }
  if (minimal.result) {
    delete minimal.result.ok;
    delete minimal.result.dispatched;
  }
  if (minimal.execution) {
    delete minimal.execution.dispatch;
  }
  const boundedMinimal = boundCompactUtf8Strings(pruneEmpty(minimal), 4);
  if (compactByteLength(boundedMinimal) <= budgetBytes) {
    return boundedMinimal;
  }
  const safetyMinimal = pruneEmpty({
    protocol: "computer-use-facts-v1",
    ok: value?.ok === true,
    tool: value?.tool ?? "computer.unknown",
    status: value?.status ?? "unknown",
    action: value?.action?.type ? { type: value.action.type } : undefined,
    binding: essential.binding,
    policy: essential.policy,
    result: minimalPartialSafetyResult(essential.result, 12),
    safetyEvidence: minimalSafetyEvidence(essential.result),
    execution: essential.execution
      ? { executed: essential.execution.executed }
      : undefined,
  });
  const boundedSafetyMinimal = boundCompactUtf8Strings(safetyMinimal, 12);
  if (compactByteLength(boundedSafetyMinimal) <= budgetBytes) {
    return boundedSafetyMinimal;
  }
  throw new RangeError(
    `Computer Use essential facts exceed the ${budgetBytes}-byte budget`,
  );
}

function boundCompactUtf8Strings(value, maxBytes) {
  if (typeof value === "string") {
    return truncateUtf8(value, maxBytes);
  }
  if (Array.isArray(value)) {
    return value.map((item) => boundCompactUtf8Strings(item, maxBytes));
  }
  if (!value || typeof value !== "object") {
    return value;
  }
  return Object.fromEntries(
    Object.entries(value).map(([key, item]) => [
      key,
      boundCompactUtf8Strings(item, maxBytes),
    ]),
  );
}

function truncateUtf8(value, maxBytes) {
  if (Buffer.byteLength(value, "utf8") <= maxBytes) {
    return value;
  }
  const suffix = "…";
  const suffixBytes = Buffer.byteLength(suffix, "utf8");
  if (maxBytes <= suffixBytes) {
    return "";
  }
  let result = "";
  let usedBytes = 0;
  const contentBudget = maxBytes - suffixBytes;
  for (const character of value) {
    const characterBytes = Buffer.byteLength(character, "utf8");
    if (usedBytes + characterBytes > contentBudget) {
      break;
    }
    result += character;
    usedBytes += characterBytes;
  }
  return `${result}${suffix}`;
}

function boundCompactStrings(value, limit) {
  if (typeof value === "string") {
    if (value.length <= limit) {
      return value;
    }
    return `${value.slice(0, Math.max(0, limit - 1))}…`;
  }
  if (Array.isArray(value)) {
    return value.map((item) => boundCompactStrings(item, limit));
  }
  if (!value || typeof value !== "object") {
    return value;
  }
  return Object.fromEntries(
    Object.entries(value).map(([key, item]) => [
      key,
      boundCompactStrings(item, limit),
    ]),
  );
}

function compactByteLength(value) {
  return Buffer.byteLength(JSON.stringify(value), "utf8");
}

function trimLargestArray(value) {
  let largest = null;
  const visit = (candidate) => {
    if (Array.isArray(candidate)) {
      if (
        candidate.length > 1 &&
        (!largest || candidate.length > largest.length)
      ) {
        largest = candidate;
      }
      for (const item of candidate) {
        visit(item);
      }
      return;
    }
    if (!candidate || typeof candidate !== "object") {
      return;
    }
    for (const item of Object.values(candidate)) {
      visit(item);
    }
  };
  visit(value);
  if (!largest) {
    return false;
  }
  largest.pop();
  return true;
}

function extractImageContent(result) {
  const images = [];
  takeImageContent(result?.state?.observation?.screenshot, "desktop", images);
  takeImageContent(
    result?.state?.observation?.perception?.windowCrop?.screenshot,
    "target-window",
    images,
  );
  return images.slice(0, 2);
}

function takeImageContent(screenshot, source, images) {
  if (!screenshot || typeof screenshot.dataUrl !== "string") {
    return;
  }
  const match = /^data:([^;,]+);base64,(.+)$/s.exec(screenshot.dataUrl);
  if (!match) {
    return;
  }
  delete screenshot.dataUrl;
  screenshot.dataUrlOmitted = true;
  screenshot.imageContentIncluded = true;
  screenshot.imageContentSource = source;
  images.push({
    type: "image",
    data: match[2],
    mimeType: screenshot.mimeType ?? match[1] ?? "image/png",
    _meta: {
      "computerUse/source": source,
      ...(screenshot.capturePhase
        ? { "computerUse/capturePhase": screenshot.capturePhase }
        : {}),
      "codex/imageDetail": source === "target-window" ? "high" : "auto",
    },
  });
}

function permissionsFromState(state) {
  const observation = state?.observation ?? null;
  return {
    screenRecording:
      observation?.screenRecordingGranted === true
        ? "granted"
        : observation?.screenRecordingGranted === false
          ? "denied"
          : observation?.screenshot
            ? "granted"
            : "unknown",
    accessibilityTrusted:
      typeof observation?.accessibilityTrusted === "boolean"
        ? observation.accessibilityTrusted
        : "unknown",
    targetVisibility:
      state?.targetVisibility ?? observation?.targetVisibility ?? "unknown",
  };
}

function defaultPermissionDiagnostics() {
  const helperBundlePath =
    process.env.MORPHEUS_COMPUTER_USE_HELPER_BUNDLE_PATH ?? null;
  const helperExecutable =
    process.env.MORPHEUS_COMPUTER_USE_HELPER_EXECUTABLE ?? null;
  const configuredNativeHelperExecutable =
    process.env.MORPHEUS_COMPUTER_USE_NATIVE_HELPER_EXECUTABLE ?? null;
  const helperBundleIdentifier =
    process.env.MORPHEUS_COMPUTER_USE_HELPER_BUNDLE_ID ?? null;
  const stableHelperAppPath =
    process.env.MORPHEUS_COMPUTER_USE_STABLE_HELPER_APP_PATH ??
    "/Applications/Root Worker Computer Use.app";
  const nativeInvocationMode =
    process.env.MORPHEUS_COMPUTER_USE_NATIVE_INVOCATION_MODE ?? "direct-exec";
  const serviceSocketPath =
    process.env.MORPHEUS_COMPUTER_USE_SERVICE_SOCKET_PATH ?? null;
  const packagedHelperBundle = Boolean(
    helperBundleIdentifier && helperBundlePath,
  );
  const usesStableHelperApp =
    packagedHelperBundle && pathsEqual(helperBundlePath, stableHelperAppPath);
  const resolvedNativeHelperExecutable = resolveNativeHelperExecutable({
    helperBundlePath,
    nativeHelperExecutable: configuredNativeHelperExecutable,
  });
  const packagedNativeHelperExecutable = Boolean(
    packagedHelperBundle && resolvedNativeHelperExecutable,
  );
  const nativeHelperIsBundleExecutable = Boolean(
    packagedNativeHelperExecutable &&
      helperBundlePath &&
      isBundleMainExecutablePath(
        helperBundlePath,
        resolvedNativeHelperExecutable,
      ),
  );
  const stablePermissionSubject = Boolean(
    packagedNativeHelperExecutable &&
      usesStableHelperApp &&
      nativeHelperIsBundleExecutable &&
      nativeInvocationMode === "launchservices-service-socket",
  );
  return {
    contract: "helper-as-mcp-server",
    helperMode:
      process.env.MORPHEUS_COMPUTER_USE_HELPER_MODE ?? "repo-local-mcp-server",
    mcpServer: {
      entrypoint: __filename,
      cwd: process.cwd(),
      pid: process.pid,
      ppid: process.ppid,
      execPath: process.execPath,
      argv1: process.argv[1] ?? null,
      platform: process.platform,
      overlaySocketPath: process.env[COMPUTER_USE_OVERLAY_SOCKET_ENV] ?? null,
    },
    permissionSubject: {
      bundleIdentifier:
        helperBundleIdentifier ??
        process.env.MORPHEUS_RUNTIME_BUNDLE_ID ??
        null,
      bundlePath:
        helperBundlePath ?? process.env.MORPHEUS_RUNTIME_BUNDLE_PATH ?? null,
      executablePath: packagedNativeHelperExecutable
        ? resolvedNativeHelperExecutable
        : (helperExecutable ?? process.execPath),
      helperExecutablePath: helperExecutable ?? null,
      nativeHelperExecutablePath:
        resolvedNativeHelperExecutable ?? configuredNativeHelperExecutable,
      serviceSocketPath,
      stableHelperAppPath,
      effectiveHelperAppPath: helperBundlePath,
      usesStableHelperApp,
      packagedHelperBundle,
      packagedNativeHelperExecutable,
      nativeHelperIsBundleExecutable,
      nativeInvocationMode,
      stablePermissionSubject,
      nativeControlSubject: packagedNativeHelperExecutable
        ? stablePermissionSubject
          ? "stable-launchservices-service-socket"
          : usesStableHelperApp && nativeHelperIsBundleExecutable
            ? nativeInvocationMode === "launchservices-app-host"
              ? "stable-launchservices-app-host-file-ipc"
              : "stable-direct-exec-native-helper-executable"
            : usesStableHelperApp
              ? "stable-nested-native-helper-executable"
              : "release-local-packaged-native-helper-executable"
        : packagedHelperBundle
          ? "delegated-swift-script-and-screencapture"
          : "repo-local-node-process",
      note: packagedNativeHelperExecutable
        ? stablePermissionSubject
          ? "Authorize the stable Computer Use helper shown by macOS for Screen Recording and Accessibility. Native desktop control and screenshots are executed by a LaunchServices-launched stable helper app service over a local Unix socket."
          : usesStableHelperApp && nativeHelperIsBundleExecutable
            ? nativeInvocationMode === "launchservices-app-host"
              ? "The stable Computer Use helper app bundle executable is configured, but native desktop control is still invoked through per-call LaunchServices file IPC instead of the stable service socket."
              : "The stable Computer Use helper app bundle executable is configured, but native desktop control is still invoked by direct exec instead of a LaunchServices app service, so macOS Accessibility authorization for the visible app may not apply."
            : usesStableHelperApp
              ? "The stable Computer Use helper app is used, but native desktop control is executed by a nested helper executable instead of the app bundle executable, so macOS Accessibility authorization for the visible app may not apply."
              : "This packaged Computer Use helper is release-local, so macOS authorization may not remain stable across Runtime Capsule releases. Native desktop control and screenshots are executed by the packaged native helper executable inside this helper app bundle."
        : "Authorize the process macOS presents for Screen Recording and Accessibility. The packaged helper bundle is the intended MCP server identity, but native desktop calls are delegated in this mode, so the stable TCC permission subject is not proven.",
    },
  };
}

function pathsEqual(left, right) {
  if (!left || !right) {
    return false;
  }
  return pathWithoutTrailingSlash(left) === pathWithoutTrailingSlash(right);
}

function pathWithoutTrailingSlash(value) {
  return String(value).replace(/\/+$/, "");
}

function resolveNativeHelperExecutable({
  helperBundlePath,
  nativeHelperExecutable,
}) {
  if (nativeHelperExecutable && isExecutableFile(nativeHelperExecutable)) {
    return nativeHelperExecutable;
  }
  if (!helperBundlePath) {
    return null;
  }
  for (const candidate of nativeHelperExecutableCandidates(helperBundlePath)) {
    if (isExecutableFile(candidate)) {
      return candidate;
    }
  }
  return null;
}

function nativeHelperExecutableCandidates(helperBundlePath) {
  const bundleExecutable = readBundleExecutable(helperBundlePath);
  return [
    bundleExecutable
      ? `${helperBundlePath}/Contents/MacOS/${bundleExecutable}`
      : null,
    `${helperBundlePath}/Contents/MacOS/${NATIVE_HELPER_EXECUTABLE_FILE}`,
    `${helperBundlePath}/Contents/MacOS/${LEGACY_NATIVE_HELPER_EXECUTABLE_FILE}`,
  ].filter(Boolean);
}

function readBundleExecutable(helperBundlePath) {
  try {
    const plist = fsSync.readFileSync(
      `${helperBundlePath}/Contents/Info.plist`,
      "utf8",
    );
    const match =
      /<key>CFBundleExecutable<\/key>\s*<string>([^<]+)<\/string>/.exec(plist);
    return match?.[1] ?? null;
  } catch {
    return null;
  }
}

function isBundleMainExecutablePath(helperBundlePath, executablePath) {
  const bundleExecutable = readBundleExecutable(helperBundlePath);
  return Boolean(
    bundleExecutable &&
      executablePath &&
      pathsEqual(
        executablePath,
        `${helperBundlePath}/Contents/MacOS/${bundleExecutable}`,
      ),
  );
}

function isExecutableFile(targetPath) {
  try {
    const stat = fsSync.statSync(targetPath);
    if (!stat.isFile()) {
      return false;
    }
    fsSync.accessSync(targetPath, fsSync.constants.X_OK);
    return true;
  } catch {
    return false;
  }
}

function permissionLimitations(diagnostics) {
  const subject = diagnostics.permissionSubject ?? {};
  const limitations = [
    {
      code: "launcher-not-permission-subject",
      message:
        "The outer Launcher supervises Runtime Capsule selection and is not the Computer Use permission subject.",
    },
  ];
  if (!subject.bundleIdentifier && !subject.bundlePath) {
    limitations.push({
      code: "repo-local-helper-not-bundled",
      message:
        "This process is running as a repo-local MCP server without a packaged Computer Use helper bundle.",
    });
  }
  if (
    subject.packagedHelperBundle &&
    subject.stablePermissionSubject !== true
  ) {
    limitations.push({
      code: "native-permission-subject-not-contained",
      message: subject.packagedNativeHelperExecutable
        ? subject.usesStableHelperApp
          ? subject.nativeHelperIsBundleExecutable
            ? subject.nativeInvocationMode === "launchservices-app-host"
              ? "The stable helper app bundle executable is configured, but native desktop control uses per-call LaunchServices file IPC instead of the stable service socket."
              : "The stable helper app bundle executable is configured, but native desktop control is invoked by direct exec instead of a LaunchServices app service, so macOS may not apply Accessibility authorization for the visible app."
            : "The stable helper app bundle is used, but native desktop control is not executed by the app bundle executable, so macOS may not apply Accessibility authorization for the visible app."
          : "The helper app bundle is release-local instead of the configured stable Computer Use helper app path; macOS may require authorization again after a Runtime Capsule release changes."
        : "The packaged helper bundle starts the MCP server, but this mode has no packaged native helper executable, so native desktop control may still delegate to Swift and screencapture and macOS may require authorization for that delegated process.",
    });
  }
  return limitations;
}

function sanitizeState(state, args = {}) {
  const copy = JSON.parse(JSON.stringify(state ?? null));
  if (!copy) {
    return copy;
  }
  stripScreenshotData(copy.observation?.screenshot, args);
  stripScreenshotData(
    copy.observation?.perception?.windowCrop?.screenshot,
    args,
  );
  for (const item of copy.trace ?? []) {
    stripScreenshotData(item.screenshot, args);
  }
  return copy;
}

function stripScreenshotData(screenshot, args = {}) {
  if (!screenshot) {
    return;
  }
  if (Object.hasOwn(screenshot, "path")) {
    delete screenshot.path;
    screenshot.pathOmitted =
      "Temporary screenshot file remains helper-owned and is omitted from MCP output.";
  }
  if (
    args.includeScreenshotData !== true &&
    !(
      args.preservePostActionVisualData === true &&
      screenshot.capturePhase === "post-action"
    ) &&
    Object.hasOwn(screenshot, "dataUrl")
  ) {
    delete screenshot.dataUrl;
    screenshot.dataUrlOmitted = true;
  }
}

function managerTraceCursor(manager) {
  try {
    const trace = manager.state?.()?.trace;
    if (!Array.isArray(trace)) {
      return { length: 0, lastSequence: null };
    }
    const lastSequence = trace.at(-1)?.sequence;
    return {
      length: trace.length,
      lastSequence: Number.isFinite(lastSequence) ? lastSequence : null,
    };
  } catch {
    return { length: 0, lastSequence: null };
  }
}

function newTraceItemForAction(state, action, traceCursor) {
  const trace = Array.isArray(state?.trace) ? state.trace : [];
  const newTrace = Number.isFinite(traceCursor?.lastSequence)
    ? trace.filter(
        (item) =>
          Number.isFinite(item?.sequence) &&
          item.sequence > traceCursor.lastSequence,
      )
    : trace.slice(traceCursor?.length ?? 0);
  const traceItem =
    newTrace.findLast?.((item) => item?.action?.type === action.type) ?? null;
  return traceItem?.action?.type === action.type ? traceItem : null;
}

function sessionIdFromArgs(args = {}) {
  return typeof args.sessionId === "string" && args.sessionId.length > 0
    ? args.sessionId
    : DEFAULT_SESSION_ID;
}

function requireObject(value, name) {
  if (!value || typeof value !== "object" || Array.isArray(value)) {
    throw new Error(`${name} must be an object`);
  }
  return value;
}

function requireString(value, name) {
  if (typeof value !== "string" || value.trim().length === 0) {
    throw new Error(`${name} must be a non-empty string`);
  }
  return value;
}

function objectSchema(properties, required = []) {
  return {
    type: "object",
    properties,
    required,
    additionalProperties: false,
  };
}

function stringSchema(description) {
  return { type: "string", description };
}

function booleanSchema(description) {
  return { type: "boolean", description };
}

function integerSchema(description, minimum, maximum) {
  return { type: "integer", description, minimum, maximum };
}

function enumSchema(values, description) {
  return { type: "string", enum: values, description };
}

function writeJson(output, value) {
  output.write(`${JSON.stringify(value)}\n`);
}

function writeJsonRpcFrame(output, value) {
  const body = JSON.stringify(value);
  output.write(
    `Content-Length: ${Buffer.byteLength(body, "utf8")}\r\n\r\n${body}`,
  );
}

function jsonRpcError(code, message) {
  const error = new Error(message);
  error.code = code;
  return error;
}

function serializeJsonRpcError(error) {
  return {
    code: Number.isInteger(error.code) ? error.code : -32000,
    message: errorMessage(error),
  };
}

function errorMessage(error) {
  return error instanceof Error ? error.message : String(error);
}

function resolveComputerUseManagerModule() {
  return (
    process.env.MORPHEUS_COMPUTER_USE_MANAGER_MODULE ??
    "../apps/root-worker-prototype/electron/computerUse.cjs"
  );
}

function resolveComputerUseOverlayBridgeModule() {
  return (
    process.env.MORPHEUS_COMPUTER_USE_OVERLAY_BRIDGE_MODULE ??
    "../apps/root-worker-prototype/electron/computerUseOverlayBridge.cjs"
  );
}

function resolveComputerUseActivationBridgeModule() {
  return (
    process.env.MORPHEUS_COMPUTER_USE_ACTIVATION_BRIDGE_MODULE ??
    "../apps/root-worker-prototype/electron/computerUseActivationBridge.cjs"
  );
}

function isMainEntrypoint(argv1, moduleUrl) {
  if (!argv1) {
    return false;
  }
  const modulePath = fileURLToPath(moduleUrl);
  if (argv1 === modulePath) {
    return true;
  }
  try {
    return fsSync.realpathSync(argv1) === fsSync.realpathSync(modulePath);
  } catch {
    return false;
  }
}

if (isMainEntrypoint(process.argv[1], import.meta.url)) {
  await runComputerUseMcpServer();
}
