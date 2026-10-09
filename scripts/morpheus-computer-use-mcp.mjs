#!/usr/bin/env node

import { createRequire } from "node:module";
import fsSync from "node:fs";
import { createInterface } from "node:readline";
import { dirname } from "node:path";
import { fileURLToPath } from "node:url";

const require = createRequire(import.meta.url);
const {
  createComputerUseManager,
} = require(resolveComputerUseManagerModule());
const {
  COMPUTER_USE_OVERLAY_SOCKET_ENV,
  createComputerUseOverlayBridgeClient,
} = require(resolveComputerUseOverlayBridgeModule());

const __filename = fileURLToPath(import.meta.url);
const __dirname = dirname(__filename);

const SERVER_INFO = {
  name: "morpheus-computer-use",
  version: "0.1.0",
};
const PROTOCOL_VERSION = "2025-06-18";
const DEFAULT_SESSION_ID = "default";
const SIDE_EFFECT_TOOLS = new Set(["computer.act"]);
const NATIVE_HELPER_EXECUTABLE_FILE = "Root Worker Computer Use";
const LEGACY_NATIVE_HELPER_EXECUTABLE_FILE = "morpheus-computer-use-native";
const MCP_TRANSPORT_ENV = "MORPHEUS_COMPUTER_USE_MCP_TRANSPORT";
const TEXT_ACTION_TOOLS = new Map([
  ["computer.find_text", "findText"],
]);

const TOOL_DEFINITIONS = [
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
      confirmRisk: enumSchema(
        ["high", "all"],
        "Risk confirmation level for high-risk actions in this session.",
      ),
      planOnly: booleanSchema(
        "Preflight side effects but block native input. Defaults to false.",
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
    name: "computer.observe",
    description:
      "Observe the current Computer Use target and return screenshot, target, permission, and perception evidence.",
    inputSchema: objectSchema({
      sessionId: stringSchema("Session id returned by computer.start_session."),
      app: stringSchema("Optional app target if the session must be created first."),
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
        maxMatches: integerSchema("Maximum matches to return, from 1 to 20.", 1, 20),
        sessionId: stringSchema("Session id returned by computer.start_session."),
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
            "Computer Use action, for example move/click/type/key/hotkey/drag/wait/clickText/pressText/setText. setText and pressText default to visualization:\"targetBound\": they show proxy cursor/action proof in Morpheus while honestly reporting nativeExecution:\"backgroundAX\" for target-bound Accessibility set-value/press, including background targets without moving the macOS system cursor.",
          additionalProperties: true,
        },
        sessionId: stringSchema("Session id returned by computer.start_session."),
        includeScreenshotData: booleanSchema(
          "Include bounded screenshots as native MCP image content blocks. Defaults to false.",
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
      app: stringSchema("Optional app target to use for the diagnostic observation."),
      includeObservation: booleanSchema(
        "Run a read-only observe to report Screen Recording and Accessibility evidence. Defaults to true.",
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
  const sessions = new Map();
  const diagnosticsFactory =
    options.diagnosticsFactory ?? (() => defaultPermissionDiagnostics());

  async function callTool(name, args = {}) {
    if (name === "computer.permissions_status") {
      return formatToolResult(
        await permissionsStatus({ args, managerFactory, diagnosticsFactory }),
        args,
      );
    }

    if (name === "computer.start_session") {
      const session = await createOrReplaceSession(args, managerFactory, sessions);
      const state = await session.manager.startSession({
        app: args.app ?? undefined,
        windowId: args.windowId,
      });
      return formatToolResult({
        ok: true,
        tool: name,
        sessionId: session.id,
        status: "completed",
        permissions: permissionsFromState(state),
        state: sanitizeState(state, args),
      }, args);
    }

    if (name === "computer.observe") {
      const session = await getOrCreateSession(args, managerFactory, sessions);
      const state = await session.manager.observe("mcp");
      return formatToolResult({
        ok: true,
        tool: name,
        sessionId: session.id,
        status: "completed",
        permissions: permissionsFromState(state),
        state: sanitizeState(state, args),
      }, args);
    }

    if (TEXT_ACTION_TOOLS.has(name)) {
      const actionType = TEXT_ACTION_TOOLS.get(name);
      const action = {
        type: actionType,
        text: requireString(args.text, "text"),
        maxMatches: args.maxMatches,
      };
      return formatToolResult(
        await runActionTool({ name, action, args, managerFactory, sessions }),
        args,
      );
    }

    if (SIDE_EFFECT_TOOLS.has(name)) {
      return formatToolResult(
        await runActionTool({
          name,
          action: requireObject(args.action, "action"),
          args,
          managerFactory,
          sessions,
        }),
        args,
      );
    }

    if (name === "computer.stop") {
      const id = sessionIdFromArgs(args);
      const session = sessions.get(id);
      if (!session) {
        return formatToolResult({
          ok: true,
          tool: name,
          sessionId: id,
          status: "skipped",
          state: null,
        }, args);
      }
      const state = await session.manager.stopSession();
      await session.manager.cleanup?.();
      sessions.delete(id);
      return formatToolResult({
        ok: true,
        tool: name,
        sessionId: id,
        status: "completed",
        permissions: permissionsFromState(state),
        state: sanitizeState(state, args),
      }, args);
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
    for (const session of sessions.values()) {
      await session.manager.cleanup?.();
    }
    sessions.clear();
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
  const writeMessage =
    isContentLengthTransportMode(transportMode) ? writeJsonRpcFrame : writeJson;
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
  const includeObservation = args.includeObservation !== false;
  if (!includeObservation) {
    return {
      ok: true,
      tool: "computer.permissions_status",
      status: "completed",
      permissions: {
        screenRecording: "unknown",
        accessibilityTrusted: "unknown",
      },
      diagnostics,
      limitations: permissionLimitations(diagnostics),
    };
  }

  const session = await newSession(args, managerFactory);
  try {
    const state = await session.manager.startSession({
      app: args.app ?? undefined,
      windowId: args.windowId,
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

async function runActionTool({ name, action, args, managerFactory, sessions }) {
  const session = await getOrCreateSession(args, managerFactory, sessions);
  const traceCursor = managerTraceCursor(session.manager);
  const state = await session.manager.act(action);
  const traceItem = newTraceItemForAction(state, action, traceCursor);
  return {
    ok: true,
    tool: name,
    sessionId: session.id,
    action,
    status: traceItem?.status ?? "completed",
    policy: traceItem?.policy ?? null,
    evidence: traceItem?.evidence ?? null,
    activation: traceItem?.activation ?? null,
    audit: traceItem?.audit ?? null,
    error: traceItem?.error ?? null,
    permissions: permissionsFromState(state),
    state: sanitizeState(state, args),
  };
}

async function createOrReplaceSession(args, managerFactory, sessions) {
  const id = sessionIdFromArgs(args);
  const existing = sessions.get(id);
  if (existing) {
    await existing.manager.cleanup?.();
    sessions.delete(id);
  }
  const session = await newSession(args, managerFactory, id);
  sessions.set(id, session);
  return session;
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
  });
  sessions.set(id, session);
  return session;
}

async function newSession(args, managerFactory, id = sessionIdFromArgs(args)) {
  const manager = await managerFactory({
    includePerception: args.includePerception !== false,
    perceptionLimit: args.perceptionLimit,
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
  const summary = {
    ok: structuredContent.ok === true,
    tool: structuredContent.tool,
    status: structuredContent.status,
    sessionId: structuredContent.sessionId ?? null,
    policyKind: structuredContent.policy?.kind ?? null,
    error: structuredContent.error ?? null,
  };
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
  const compact = {
    protocol: "computer-use-facts-v1",
    ok: result?.ok === true,
    tool: result?.tool ?? null,
    status: result?.status ?? null,
    sessionId: result?.sessionId ?? null,
    error: result?.error ?? null,
    permissions: compactPermissions(result?.permissions),
  };
  if (result?.action && typeof result.action === "object") {
    compact.action = compactAction(result.action);
  }
  if (result?.policy && typeof result.policy === "object") {
    compact.policy = compactPolicy(result.policy);
  }
  if (state) {
    compact.observation = compactObservation(state, observation);
  }
  if (result?.evidence || result?.audit || result?.activation) {
    compact.outcome = compactOutcome(result);
  }
  const limitations = Array.isArray(result?.limitations)
    ? result.limitations
    : Array.isArray(observation?.limitations)
      ? observation.limitations
      : [];
  if (limitations.length > 0) {
    compact.limitations = limitations.slice(0, 12).map(compactLimitation);
  }
  if (result?.tool === "computer.permissions_status") {
    compact.diagnostics = result.diagnostics ?? null;
  }
  return compact;
}

function compactPermissions(permissions) {
  return {
    accessibilityTrusted: permissions?.accessibilityTrusted ?? "unknown",
    screenRecording: permissions?.screenRecording ?? "unknown",
  };
}

function compactPolicy(policy) {
  return {
    kind: policy?.kind ?? "unknown",
    allowed: policy?.allowed === true,
    reason: policy?.reason ?? null,
    riskLevel: policy?.riskLevel ?? "unknown",
    requiresConfirmation: policy?.requiresConfirmation === true,
    confirmationSatisfied: policy?.confirmationSatisfied === true,
  };
}

function compactAction(action) {
  if (action?.type === "setText") {
    const { text, ...rest } = action;
    return {
      ...rest,
      textOmitted: true,
      characterCount: String(text ?? "").length,
    };
  }
  return JSON.parse(JSON.stringify(action ?? null));
}

function compactObservation(state, observation) {
  const targetApp = observation?.targetApp ?? state?.targetApp ?? null;
  const targetWindow = state?.target?.window ?? targetApp?.window ?? null;
  const target = {
    application:
      compactApplication(targetApp) ??
      (state?.target?.app ? { identifier: state.target.app } : null),
    window: compactWindow(targetWindow),
  };
  const compact = {
    sequence: observation?.sequence ?? null,
    visibility:
      observation?.targetVisibility ?? state?.targetVisibility ?? "unknown",
    target,
    foregroundApplication: compactApplication(
      observation?.frontmostApp ?? state?.frontmostApp,
    ),
    recipientProof: compactRecipientProof(observation?.recipientProof),
    limitations: Array.isArray(observation?.limitations)
      ? observation.limitations.slice(0, 12).map(compactLimitation)
      : [],
  };
  if (observation?.screenshot) {
    compact.screenshot = compactScreenshot(observation.screenshot);
  }
  return compact;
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
  const bounds =
    compactRect(window.bounds) ??
    compactRect(
      window.position && window.size
        ? {
            x: window.position.x,
            y: window.position.y,
            width: window.size.width,
            height: window.size.height,
          }
        : null,
    );
  if (bounds) {
    result.bounds = bounds;
  }
  return result;
}

function compactWindowCategory(window) {
  if (["standard", "dialog", "transient", "unknown"].includes(window?.category)) {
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

function compactRect(rect) {
  if (!rect || typeof rect !== "object") {
    return null;
  }
  const x = Number(rect.x);
  const y = Number(rect.y);
  const width = Number(rect.width);
  const height = Number(rect.height);
  if (![x, y, width, height].every(Number.isFinite)) {
    return null;
  }
  return { x, y, width, height };
}

function compactRecipientProof(proof) {
  if (!proof || typeof proof !== "object") {
    return null;
  }
  return {
    kind: "keyboard-recipient",
    verified: proof.verified === true,
    source: typeof proof.source === "string" ? proof.source : "unavailable",
    application: compactApplication(proof.application),
    window: compactWindow(proof.window),
    verifiedBy: Array.isArray(proof.verifiedBy)
      ? proof.verifiedBy.filter((value) => typeof value === "string").slice(0, 8)
      : [],
    limitations: Array.isArray(proof.limitations)
      ? proof.limitations.slice(0, 8).map(compactLimitation)
      : [],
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

function compactOutcome(result) {
  const evidence = result?.evidence ?? null;
  const audit = result?.audit ?? null;
  const inputRecipient = evidence?.inputRecipient ?? null;
  const outcome = {
    status: result?.status ?? "unknown",
    ok: evidence?.ok ?? result?.status === "completed",
    method: evidence?.method ?? null,
    matchStatus: evidence?.matchStatus ?? null,
    characterCount: evidence?.characterCount ?? null,
    waitMs: evidence?.waitMs ?? null,
    observations: {
      before: audit?.before?.observationSequence ?? null,
      dispatch:
        inputRecipient?.observationSequence ??
        audit?.dispatch?.observationSequence ??
        null,
      after: audit?.after?.observationSequence ?? null,
    },
  };
  if (evidence?.point) {
    outcome.point = evidence.point;
  }
  if (inputRecipient) {
    outcome.recipient = {
      kind: "keyboard-recipient",
      matchesTarget: inputRecipient.matchesTarget === true,
      observationSequence: inputRecipient.observationSequence ?? null,
      proof: compactRecipientProof(inputRecipient.proof),
      after: {
        observationSequence: inputRecipient.after?.observationSequence ?? null,
        proof: compactRecipientProof(inputRecipient.after?.proof),
      },
    };
  }
  const activation = result?.activation ?? evidence?.activation ?? null;
  if (activation) {
    outcome.activation = compactActivation(activation);
  }
  const matches = Array.isArray(evidence?.matches)
    ? evidence.matches
    : Array.isArray(evidence?.candidates)
      ? evidence.candidates
      : null;
  if (matches) {
    outcome.matches = matches.slice(0, 20).map(compactControl);
  }
  if (evidence?.matchedElement) {
    outcome.control = compactControl(evidence.matchedElement);
  }
  return outcome;
}

function compactActivation(activation) {
  const result = activation?.result ?? activation;
  return {
    attempted: activation?.attempted === true || result?.activated !== undefined,
    activated: result?.activated === true,
    reason: result?.reason ?? null,
    waitedMs: result?.waitedMs ?? null,
    reobserved: {
      observationSequence:
        activation?.reobserved?.observationSequence ?? null,
      visibility: activation?.reobserved?.targetVisibility ?? "unknown",
      recipientProof: compactRecipientProof(
        activation?.reobserved?.recipientProof,
      ),
    },
  };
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
  return {
    category,
    label: control?.title ?? control?.description ?? control?.value ?? null,
    bounds: compactRect(control?.bounds),
    point: control?.point ?? control?.center ?? null,
    writable: control?.writable === true,
    pressable: control?.pressable === true,
  };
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

function extractImageContent(result) {
  const images = [];
  takeImageContent(
    result?.state?.observation?.screenshot,
    "desktop",
    images,
  );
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
      "codex/imageDetail": source === "target-window" ? "high" : "auto",
    },
  });
}

function permissionsFromState(state) {
  const observation = state?.observation ?? null;
  return {
    screenRecording: observation?.screenshot ? "granted" : "unknown",
    accessibilityTrusted:
      typeof observation?.accessibilityTrusted === "boolean"
        ? observation.accessibilityTrusted
        : "unknown",
    targetVisibility: state?.targetVisibility ?? observation?.targetVisibility ?? "unknown",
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
  const packagedHelperBundle = Boolean(helperBundleIdentifier && helperBundlePath);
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
      isBundleMainExecutablePath(helperBundlePath, resolvedNativeHelperExecutable),
  );
  const stablePermissionSubject = Boolean(
      packagedNativeHelperExecutable &&
      usesStableHelperApp &&
      nativeHelperIsBundleExecutable &&
      nativeInvocationMode === "launchservices-service-socket",
  );
  return {
    contract: "helper-as-mcp-server",
    helperMode: process.env.MORPHEUS_COMPUTER_USE_HELPER_MODE ?? "repo-local-mcp-server",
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
        helperBundleIdentifier ?? process.env.MORPHEUS_RUNTIME_BUNDLE_ID ?? null,
      bundlePath: helperBundlePath ?? process.env.MORPHEUS_RUNTIME_BUNDLE_PATH ?? null,
      executablePath: packagedNativeHelperExecutable
        ? resolvedNativeHelperExecutable
        : helperExecutable ?? process.execPath,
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
    const match = /<key>CFBundleExecutable<\/key>\s*<string>([^<]+)<\/string>/.exec(
      plist,
    );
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
  if (subject.packagedHelperBundle && subject.stablePermissionSubject !== true) {
    limitations.push({
      code: "native-permission-subject-not-contained",
      message:
        subject.packagedNativeHelperExecutable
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
  stripScreenshotData(copy.observation?.perception?.windowCrop?.screenshot, args);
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
  if (args.includeScreenshotData !== true && Object.hasOwn(screenshot, "dataUrl")) {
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
          Number.isFinite(item?.sequence) && item.sequence > traceCursor.lastSequence,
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
