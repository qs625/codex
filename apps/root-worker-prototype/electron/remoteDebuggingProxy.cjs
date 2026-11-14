"use strict";

const crypto = require("node:crypto");
const http = require("node:http");
const net = require("node:net");

const HOP_BY_HOP_HEADERS = new Set([
  "connection",
  "keep-alive",
  "proxy-authenticate",
  "proxy-authorization",
  "te",
  "trailer",
  "transfer-encoding",
  "upgrade",
]);
const WEBSOCKET_EXTENSION_HEADER = "sec-websocket-extensions";
const CREATE_TARGET_LIFECYCLE_TTL_MS = 7_500;
const CREATE_TARGET_LIFECYCLE_LIMITS = Object.freeze({
  maxPending: 8,
  maxCandidates: 32,
  maxFramesPerTarget: 8,
  maxObservations: 64,
  maxTombstones: 32,
});

function startRemoteDebuggingProxy({
  address,
  port,
  backendPort,
  createTarget,
  logger = console,
}) {
  const sockets = new Set();
  const server = http.createServer((request, response) => {
    proxyHttpRequest({
      request,
      response,
      address,
      port,
      backendPort,
      createTarget,
      logger,
    });
  });

  server.on("upgrade", (request, socket, head) => {
    proxyWebSocketUpgrade({
      request,
      socket,
      head,
      address,
      port,
      backendPort,
      createTarget,
      logger,
    });
  });
  server.on("connection", (socket) => {
    sockets.add(socket);
    socket.on("close", () => sockets.delete(socket));
  });

  server.on("error", (error) => {
    logger.error(
      "[prototype] remote debugging proxy failed",
      JSON.stringify({
        message: error instanceof Error ? error.message : String(error),
      }),
    );
  });

  server.listen(Number(port), address, () => {
    logger.error(
      "[prototype] remote debugging proxy enabled",
      JSON.stringify({
        cdpUrl: `http://${address}:${port}`,
        backendCdpUrl: `http://${address}:${backendPort}`,
      }),
    );
  });

  return {
    close: () => {
      for (const socket of sockets) {
        socket.destroy();
      }
      return new Promise((resolve, reject) => {
        server.close((error) => (error ? reject(error) : resolve()));
      });
    },
    server,
  };
}

function proxyHttpRequest({
  request,
  response,
  address,
  port,
  backendPort,
  createTarget,
  logger,
}) {
  if (isJsonNewRequest(request.url)) {
    void handleJsonNewRequest({
      request,
      response,
      address,
      port,
      createTarget,
      logger,
    });
    return;
  }

  const backendRequest = http.request(
    {
      host: address,
      port: Number(backendPort),
      method: request.method,
      path: request.url,
      headers: rewriteRequestHeaders(request.headers, address, backendPort),
    },
    (backendResponse) => {
      const chunks = [];
      backendResponse.on("data", (chunk) => chunks.push(chunk));
      backendResponse.on("end", () => {
        const body = Buffer.concat(chunks);
        const rewrittenBody = rewriteDevToolsHttpBody({
          body,
          headers: backendResponse.headers,
          address,
          port,
          backendPort,
        });
        const headers = rewriteResponseHeaders(
          backendResponse.headers,
          rewrittenBody.length,
        );
        response.writeHead(backendResponse.statusCode ?? 502, headers);
        response.end(rewrittenBody);
      });
    },
  );

  backendRequest.on("error", (error) => {
    logger.warn(
      "[prototype] remote debugging proxy HTTP request failed",
      JSON.stringify({
        path: request.url,
        message: error instanceof Error ? error.message : String(error),
      }),
    );
    if (!response.headersSent) {
      response.writeHead(502, { "content-type": "text/plain; charset=utf-8" });
    }
    response.end("Remote debugging backend unavailable");
  });

  request.pipe(backendRequest);
}

async function handleJsonNewRequest({
  request,
  response,
  address,
  port,
  createTarget,
  logger,
}) {
  if (request.method !== "PUT" && request.method !== "GET") {
    response.writeHead(405, {
      "content-type": "text/plain; charset=utf-8",
      allow: "GET, PUT",
    });
    response.end("Method not allowed");
    return;
  }

  const targetUrl = targetUrlFromJsonNewRequest(request.url);
  try {
    const target = await createTarget(targetUrl);
    const body = Buffer.from(
      JSON.stringify(
        buildJsonNewTargetInfo({
          address,
          port,
          targetId: target.targetId,
          url: target.url ?? targetUrl,
        }),
      ),
      "utf8",
    );
    response.writeHead(200, {
      "content-type": "application/json; charset=utf-8",
      "content-length": String(body.length),
    });
    response.end(body);
  } catch (error) {
    const message = error instanceof Error ? error.message : String(error);
    logger.warn(
      "[prototype] /json/new rejected",
      JSON.stringify({ message }),
    );
    response.writeHead(500, { "content-type": "text/plain; charset=utf-8" });
    response.end(message);
  }
}

function proxyWebSocketUpgrade({
  request,
  socket,
  head,
  address,
  port,
  backendPort,
  createTarget,
  logger,
}) {
  const backendSocket = net.connect(Number(backendPort), address);
  let handshake = Buffer.alloc(0);
  let handshakeComplete = false;
  const browserSocket = isBrowserWebSocketPath(request.url);
  const createTargetLifecycle = browserSocket
    ? createCreateTargetLifecycleCoordinator({
        clientSocket: socket,
        logger,
      })
    : null;
  const clientFrames = createFrameParser({
    onFrame: (frame) => {
      if (browserSocket && frame.opcode === 0x1) {
        void handleBrowserClientMessage({
          frame,
          clientSocket: socket,
          backendSocket,
          createTarget,
          createTargetLifecycle,
          logger,
        });
        return;
      }
      backendSocket.write(encodeWebSocketFrame(frame.payload, frame.opcode, true));
    },
  });
  const backendFrames = createFrameParser({
    onFrame: (frame) => {
      if (browserSocket && frame.opcode === 0x1) {
        createTargetLifecycle.handleBackendFrame(frame);
        return;
      }
      socket.write(encodeWebSocketFrame(frame.payload, frame.opcode, false));
    },
  });

  backendSocket.on("connect", () => {
    backendSocket.write(
      buildBackendUpgradeRequest(request, address, backendPort),
    );
    if (head?.length) {
      clientFrames.push(head);
    }
  });

  backendSocket.on("data", (chunk) => {
    if (!handshakeComplete) {
      handshake = Buffer.concat([handshake, chunk]);
      const headerEnd = handshake.indexOf("\r\n\r\n");
      if (headerEnd === -1) {
        return;
      }
      const header = rewriteWebSocketUpgradeResponse(
        handshake.subarray(0, headerEnd + 4),
      );
      const rest = handshake.subarray(headerEnd + 4);
      socket.write(header);
      handshakeComplete = true;
      if (rest.length) {
        backendFrames.push(rest);
      }
      return;
    }
    backendFrames.push(chunk);
  });

  socket.on("data", (chunk) => clientFrames.push(chunk));
  socket.on("close", () => {
    createTargetLifecycle?.dispose();
    backendSocket.destroy();
  });
  socket.on("error", () => {
    createTargetLifecycle?.dispose();
    backendSocket.destroy();
  });
  backendSocket.on("close", () => {
    createTargetLifecycle?.dispose();
    socket.destroy();
  });
  backendSocket.on("error", (error) => {
    createTargetLifecycle?.dispose();
    logger.warn(
      "[prototype] remote debugging proxy WebSocket backend failed",
      JSON.stringify({
        path: request.url,
        message: error instanceof Error ? error.message : String(error),
      }),
    );
    socket.destroy();
  });
}

async function handleBrowserClientMessage({
  frame,
  clientSocket,
  backendSocket,
  createTarget,
  createTargetLifecycle,
  logger,
}) {
  const text = frame.payload.toString("utf8");
  let message;
  try {
    message = JSON.parse(text);
  } catch {
    backendSocket.write(encodeWebSocketFrame(frame.payload, frame.opcode, true));
    return;
  }

  if (message?.method === "Target.setAutoAttach") {
    backendSocket.write(
      encodeWebSocketFrame(
        Buffer.from(JSON.stringify(normalizeTargetAutoAttachMessage(message)), "utf8"),
        frame.opcode,
        true,
      ),
    );
    return;
  }

  if (message?.method !== "Target.createTarget") {
    backendSocket.write(encodeWebSocketFrame(frame.payload, frame.opcode, true));
    return;
  }

  const token = createTargetLifecycle.registerCreate(message.id);
  if (!token) {
    return;
  }
  try {
    const target = await createTarget(message.params?.url);
    createTargetLifecycle.resolveCreate(token, target.targetId);
  } catch (error) {
    const messageText = error instanceof Error ? error.message : String(error);
    logger.warn(
      "[prototype] Target.createTarget rejected",
      JSON.stringify({ message: messageText }),
    );
    createTargetLifecycle.rejectCreate(token, messageText);
  }
}

function normalizeTargetAutoAttachMessage(message) {
  if (message?.method !== "Target.setAutoAttach") {
    return message;
  }
  return {
    ...message,
    params: {
      ...(message.params ?? {}),
      waitForDebuggerOnStart: false,
    },
  };
}

function createCreateTargetLifecycleCoordinator({
  clientSocket,
  logger = console,
  ttlMs = CREATE_TARGET_LIFECYCLE_TTL_MS,
  limits = CREATE_TARGET_LIFECYCLE_LIMITS,
  setTimer = setTimeout,
  clearTimer = clearTimeout,
}) {
  const pendingById = new Map();
  const liveTokens = new Set();
  const associatedByTargetId = new Map();
  const candidates = new Map();
  const observations = new Map();
  const sessionTargets = new Map();
  const tombstones = new Map();
  let disposed = false;

  function writePayload(payload, opcode = 0x1) {
    if (disposed || clientSocket.destroyed) {
      return false;
    }
    clientSocket.write(encodeWebSocketFrame(payload, opcode, false));
    return true;
  }

  function writeResponse(id, result) {
    return writePayload(
      Buffer.from(JSON.stringify({ id, ...result }), "utf8"),
      0x1,
    );
  }

  function removeTokenProtection(token) {
    for (const [targetId, tombstone] of tombstones) {
      tombstone.protectedTokens.delete(token);
      if (tombstone.protectedTokens.size === 0) {
        tombstones.delete(targetId);
      }
    }
  }

  function hasUnknownTokens() {
    return [...liveTokens].some((token) => !token.targetId);
  }

  function releaseUnmatchedCandidatesIfNoUnknownTokens() {
    if (hasUnknownTokens()) {
      return;
    }
    for (const [targetId, candidate] of candidates) {
      if (associatedByTargetId.has(targetId)) {
        continue;
      }
      candidates.delete(targetId);
      for (const frame of candidate.frames) {
        const filtered = filterBrowserBackendMessage(frame.payload);
        if (filtered) {
          writePayload(filtered, frame.opcode);
        }
      }
    }
  }

  function settleToken(token) {
    if (!token || token.settled) {
      return false;
    }
    token.settled = true;
    if (token.timer !== null) {
      clearTimer(token.timer);
      token.timer = null;
    }
    if (pendingById.get(token.id) === token) {
      pendingById.delete(token.id);
    }
    liveTokens.delete(token);
    if (
      token.targetId &&
      associatedByTargetId.get(token.targetId) === token
    ) {
      associatedByTargetId.delete(token.targetId);
    }
    removeTokenProtection(token);
    releaseUnmatchedCandidatesIfNoUnknownTokens();
    return true;
  }

  function failToken(token, message) {
    if (!settleToken(token)) {
      return;
    }
    writeResponse(token.id, {
      error: {
        code: -32000,
        message,
      },
    });
  }

  function flushCandidate(targetId) {
    const candidate = candidates.get(targetId);
    if (!candidate) {
      return;
    }
    candidates.delete(targetId);
    for (const frame of candidate.frames) {
      writePayload(frame.payload, frame.opcode);
    }
  }

  function succeedToken(token) {
    const targetId = token.targetId;
    if (!targetId || token.settled) {
      return;
    }
    if (
      !candidateHasAttached(candidates.get(targetId)) &&
      !observations.get(targetId)?.attachedForwarded
    ) {
      return;
    }
    flushCandidate(targetId);
    if (!settleToken(token)) {
      return;
    }
    writeResponse(token.id, { result: { targetId } });
  }

  function timeoutToken(token) {
    if (token.settled) {
      return;
    }
    logger.warn(
      "[prototype] Target.createTarget lifecycle timed out",
      JSON.stringify({ id: token.id, targetId: token.targetId }),
    );
    if (!token.targetId) {
      failToken(token, "Target creation timed out");
      return;
    }
    candidates.delete(token.targetId);
    failToken(token, "Target attachment was not observed in time");
  }

  function registerCreate(id) {
    if (disposed) {
      return null;
    }
    if (pendingById.has(id)) {
      writeResponse(id, {
        error: { code: -32000, message: "Duplicate Target.createTarget id" },
      });
      return null;
    }
    if (liveTokens.size >= limits.maxPending) {
      writeResponse(id, {
        error: {
          code: -32000,
          message: "Too many pending Target.createTarget requests",
        },
      });
      return null;
    }
    const token = {
      id,
      targetId: null,
      settled: false,
      timer: null,
    };
    token.timer = setTimer(() => timeoutToken(token), ttlMs);
    token.timer?.unref?.();
    pendingById.set(id, token);
    liveTokens.add(token);
    return token;
  }

  function candidateHasAttached(candidate) {
    return candidate?.frames.some(
      (frame) => frame.message?.method === "Target.attachedToTarget",
    );
  }

  function resolveCreate(token, targetId) {
    if (!token || token.settled || disposed) {
      return;
    }
    if (typeof targetId !== "string" || targetId.length === 0) {
      failToken(token, "Target creation returned no targetId");
      return;
    }
    if (associatedByTargetId.has(targetId)) {
      failToken(token, `Target ${targetId} is already being created`);
      return;
    }
    token.targetId = targetId;
    associatedByTargetId.set(targetId, token);
    const tombstone = tombstones.get(targetId);
    if (tombstone?.protectedTokens.has(token)) {
      candidates.delete(targetId);
      failToken(token, `Target ${targetId} closed before attachment`);
      return;
    }
    const candidate = candidates.get(targetId);
    const observation = observations.get(targetId);
    if (candidateHasAttached(candidate)) {
      succeedToken(token);
      return;
    }
    if (observation?.attachedForwarded) {
      succeedToken(token);
    }
  }

  function rejectCreate(token, message) {
    failToken(token, message);
  }

  function failUnknownTokens(message) {
    for (const token of [...liveTokens]) {
      if (!token.targetId) {
        failToken(token, message);
      }
    }
  }

  function ensureObservation(targetId) {
    let observation = observations.get(targetId);
    if (observation) {
      observations.delete(targetId);
      observations.set(targetId, observation);
      return observation;
    }
    if (observations.size >= limits.maxObservations) {
      failUnknownTokens("Target lifecycle observation capacity exceeded");
      for (const existingTargetId of [...observations.keys()]) {
        if (
          !associatedByTargetId.has(existingTargetId)
        ) {
          observations.delete(existingTargetId);
        }
      }
    }
    if (observations.size >= limits.maxObservations) {
      return null;
    }
    observation = { attachedForwarded: false };
    observations.set(targetId, observation);
    return observation;
  }

  function ensureCandidate(targetId) {
    let candidate = candidates.get(targetId);
    if (candidate) {
      return candidate;
    }
    if (candidates.size >= limits.maxCandidates) {
      failUnknownTokens("Target lifecycle buffer capacity exceeded");
      for (const existingTargetId of [...candidates.keys()]) {
        if (!associatedByTargetId.has(existingTargetId)) {
          candidates.delete(existingTargetId);
        }
      }
    }
    if (candidates.size >= limits.maxCandidates) {
      return null;
    }
    if (!associatedByTargetId.has(targetId) && !hasUnknownTokens()) {
      return null;
    }
    candidate = { frames: [] };
    candidates.set(targetId, candidate);
    return candidate;
  }

  function appendCandidateFrame(candidate, frame, message) {
    if (message.method === "Target.targetInfoChanged") {
      candidate.frames = candidate.frames.filter(
        (entry) => entry.message?.method !== "Target.targetInfoChanged",
      );
    }
    if (candidate.frames.length >= limits.maxFramesPerTarget) {
      const removableIndex = candidate.frames.findIndex(
        (entry) => entry.message?.method !== "Target.attachedToTarget",
      );
      if (removableIndex === -1) {
        return;
      }
      candidate.frames.splice(removableIndex, 1);
    }
    candidate.frames.push({ ...frame, message });
  }

  function lifecycleTarget(message) {
    const method = message?.method;
    if (
      method === "Target.targetCreated" ||
      method === "Target.targetInfoChanged" ||
      method === "Target.attachedToTarget"
    ) {
      const targetInfo = message.params?.targetInfo;
      if (targetInfo?.type !== "page") {
        return null;
      }
      return {
        method,
        targetId: targetInfo.targetId,
        sessionId: message.params?.sessionId,
      };
    }
    if (method === "Target.targetDestroyed") {
      return {
        method,
        targetId: message.params?.targetId,
        sessionId: null,
        terminal: true,
      };
    }
    if (method === "Target.detachedFromTarget") {
      const sessionId = message.params?.sessionId;
      return {
        method,
        targetId: sessionTargets.get(sessionId),
        sessionId,
        terminal: true,
      };
    }
    return null;
  }

  function rememberTerminal(targetId) {
    let protectedTokens = new Set(
      [...liveTokens].filter((token) => !token.targetId),
    );
    if (protectedTokens.size === 0) {
      return;
    }
    if (
      !tombstones.has(targetId) &&
      tombstones.size >= limits.maxTombstones
    ) {
      failUnknownTokens("Target lifecycle tombstone capacity exceeded");
      for (const [existingTargetId, tombstone] of tombstones) {
        if (tombstone.protectedTokens.size === 0) {
          tombstones.delete(existingTargetId);
        }
      }
      protectedTokens = new Set(
        [...liveTokens].filter((token) => !token.targetId),
      );
    }
    if (
      protectedTokens.size > 0 &&
      tombstones.size < limits.maxTombstones
    ) {
      tombstones.set(targetId, { protectedTokens });
    }
  }

  function handleTerminal(frame, lifecycle) {
    const { targetId, sessionId } = lifecycle;
    if (sessionId) {
      sessionTargets.delete(sessionId);
    }
    if (targetId) {
      for (const [mappedSessionId, mappedTargetId] of sessionTargets) {
        if (mappedTargetId === targetId) {
          sessionTargets.delete(mappedSessionId);
        }
      }
      candidates.delete(targetId);
      observations.delete(targetId);
      const token = associatedByTargetId.get(targetId);
      if (token) {
        failToken(token, `Target ${targetId} closed before attachment`);
      } else {
        rememberTerminal(targetId);
      }
    }
    writePayload(frame.payload, frame.opcode);
  }

  function handleBackendFrame(frame) {
    if (disposed) {
      return;
    }
    let message;
    try {
      message = JSON.parse(frame.payload.toString("utf8"));
    } catch {
      writePayload(frame.payload, frame.opcode);
      return;
    }
    const lifecycle = lifecycleTarget(message);
    if (lifecycle?.terminal) {
      handleTerminal(frame, lifecycle);
      return;
    }
    if (!lifecycle?.targetId) {
      const filtered = filterParsedBrowserBackendMessage(frame.payload, message);
      if (filtered) {
        writePayload(filtered, frame.opcode);
      }
      return;
    }

    const { targetId, method, sessionId } = lifecycle;
    if (sessionId) {
      sessionTargets.set(sessionId, targetId);
    }
    const observation = ensureObservation(targetId);
    const associated = associatedByTargetId.get(targetId);
    const existingCandidate = candidates.get(targetId);
    const filtered = filterParsedBrowserBackendMessage(frame.payload, message);
    if (
      associated ||
      existingCandidate ||
      (!filtered && hasUnknownTokens())
    ) {
      const candidate = existingCandidate ?? ensureCandidate(targetId);
      if (candidate) {
        appendCandidateFrame(candidate, frame, message);
        if (associated && method === "Target.attachedToTarget") {
          succeedToken(associated);
        }
      } else if (filtered) {
        const forwarded = writePayload(filtered, frame.opcode);
        if (
          forwarded &&
          method === "Target.attachedToTarget" &&
          observation
        ) {
          observation.attachedForwarded = true;
          if (associated) {
            succeedToken(associated);
          }
        }
      }
      return;
    }
    if (filtered) {
      const forwarded = writePayload(filtered, frame.opcode);
      if (
        forwarded &&
        method === "Target.attachedToTarget" &&
        observation
      ) {
        observation.attachedForwarded = true;
      }
    }
  }

  function dispose() {
    if (disposed) {
      return;
    }
    disposed = true;
    for (const token of liveTokens) {
      if (token.timer !== null) {
        clearTimer(token.timer);
        token.timer = null;
      }
      token.settled = true;
    }
    pendingById.clear();
    liveTokens.clear();
    associatedByTargetId.clear();
    candidates.clear();
    observations.clear();
    sessionTargets.clear();
    tombstones.clear();
  }

  return {
    dispose,
    handleBackendFrame,
    registerCreate,
    rejectCreate,
    resolveCreate,
  };
}

function rewriteDevToolsHttpBody({ body, headers, address, port, backendPort }) {
  const contentType = String(headers["content-type"] ?? "");
  if (!contentType.includes("application/json")) {
    return body;
  }

  let parsed;
  try {
    parsed = JSON.parse(body.toString("utf8"));
  } catch {
    return body;
  }

  const rewritten = rewriteDevToolsWebSocketUrls(parsed, {
    address,
    port,
    backendPort,
  });
  return Buffer.from(JSON.stringify(rewritten), "utf8");
}

function rewriteDevToolsWebSocketUrls(value, { address, port, backendPort }) {
  if (Array.isArray(value)) {
    return value
      .filter((item) => !isEmptyPageTargetInfo(item))
      .map((item) =>
        rewriteDevToolsWebSocketUrls(item, { address, port, backendPort }),
      );
  }
  if (!value || typeof value !== "object") {
    return value;
  }

  const result = { ...value };
  if (typeof result.webSocketDebuggerUrl === "string") {
    result.webSocketDebuggerUrl = result.webSocketDebuggerUrl.replace(
      `ws://${address}:${backendPort}/`,
      `ws://${address}:${port}/`,
    );
  }
  for (const [key, nested] of Object.entries(result)) {
    if (key !== "webSocketDebuggerUrl") {
      result[key] = rewriteDevToolsWebSocketUrls(nested, {
        address,
        port,
        backendPort,
      });
    }
  }
  return result;
}

function filterBrowserBackendMessage(payload) {
  let message;
  try {
    message = JSON.parse(payload.toString("utf8"));
  } catch {
    return payload;
  }

  return filterParsedBrowserBackendMessage(payload, message);
}

function filterParsedBrowserBackendMessage(payload, message) {
  if (isTargetInfoEventForEmptyPage(message)) {
    return null;
  }

  if (Array.isArray(message?.result?.targetInfos)) {
    return Buffer.from(
      JSON.stringify({
        ...message,
        result: {
          ...message.result,
          targetInfos: message.result.targetInfos.filter(
            (targetInfo) => !isEmptyPageTargetInfo(targetInfo),
          ),
        },
      }),
      "utf8",
    );
  }

  return payload;
}

function isTargetInfoEventForEmptyPage(message) {
  return (
    (message?.method === "Target.attachedToTarget" ||
      message?.method === "Target.targetCreated" ||
      message?.method === "Target.targetInfoChanged") &&
    isEmptyPageTargetInfo(message.params?.targetInfo)
  );
}

function isEmptyPageTargetInfo(targetInfo) {
  return (
    targetInfo?.type === "page" &&
    stringIsEmpty(targetInfo.title) &&
    stringIsEmpty(targetInfo.url)
  );
}

function stringIsEmpty(value) {
  return typeof value !== "string" || value.length === 0;
}

function rewriteRequestHeaders(headers, address, backendPort) {
  const next = {};
  for (const [name, value] of Object.entries(headers)) {
    if (name.toLowerCase() === "host") {
      next.host = `${address}:${backendPort}`;
      continue;
    }
    if (!HOP_BY_HOP_HEADERS.has(name.toLowerCase())) {
      next[name] = value;
    }
  }
  return next;
}

function rewriteResponseHeaders(headers, contentLength) {
  const next = {};
  for (const [name, value] of Object.entries(headers)) {
    const normalized = name.toLowerCase();
    if (HOP_BY_HOP_HEADERS.has(normalized) || normalized === "content-length") {
      continue;
    }
    next[name] = value;
  }
  next["content-length"] = String(contentLength);
  return next;
}

function buildBackendUpgradeRequest(request, address, backendPort) {
  const lines = [
    `${request.method} ${request.url} HTTP/${request.httpVersion}`,
    `Host: ${address}:${backendPort}`,
  ];
  for (const [name, value] of Object.entries(request.headers)) {
    if (name.toLowerCase() === "host") {
      continue;
    }
    if (name.toLowerCase() === WEBSOCKET_EXTENSION_HEADER) {
      continue;
    }
    if (Array.isArray(value)) {
      for (const item of value) {
        lines.push(`${name}: ${item}`);
      }
    } else if (value != null) {
      lines.push(`${name}: ${value}`);
    }
  }
  return `${lines.join("\r\n")}\r\n\r\n`;
}

function rewriteWebSocketUpgradeResponse(header) {
  const lines = header.toString("latin1").split("\r\n");
  const filtered = lines.filter((line) => {
    const separator = line.indexOf(":");
    if (separator === -1) {
      return true;
    }
    return (
      line.slice(0, separator).trim().toLowerCase() !==
      WEBSOCKET_EXTENSION_HEADER
    );
  });
  return Buffer.from(filtered.join("\r\n"), "latin1");
}

function createFrameParser({ onFrame }) {
  let buffer = Buffer.alloc(0);
  return {
    push(chunk) {
      buffer = Buffer.concat([buffer, chunk]);
      while (buffer.length >= 2) {
        const parsed = parseWebSocketFrame(buffer);
        if (!parsed) {
          return;
        }
        buffer = buffer.subarray(parsed.frameLength);
        onFrame(parsed.frame);
      }
    },
  };
}

function parseWebSocketFrame(buffer) {
  const first = buffer[0];
  const second = buffer[1];
  const opcode = first & 0x0f;
  const masked = (second & 0x80) !== 0;
  let length = second & 0x7f;
  let offset = 2;

  if (length === 126) {
    if (buffer.length < offset + 2) {
      return null;
    }
    length = buffer.readUInt16BE(offset);
    offset += 2;
  } else if (length === 127) {
    if (buffer.length < offset + 8) {
      return null;
    }
    const high = buffer.readUInt32BE(offset);
    const low = buffer.readUInt32BE(offset + 4);
    offset += 8;
    if (high !== 0 || low > Number.MAX_SAFE_INTEGER) {
      throw new Error("WebSocket frame is too large");
    }
    length = low;
  }

  const maskOffset = offset;
  if (masked) {
    offset += 4;
  }
  const frameLength = offset + length;
  if (buffer.length < frameLength) {
    return null;
  }

  let payload = buffer.subarray(offset, frameLength);
  if (masked) {
    const mask = buffer.subarray(maskOffset, maskOffset + 4);
    payload = Buffer.from(payload);
    for (let index = 0; index < payload.length; index += 1) {
      payload[index] ^= mask[index % 4];
    }
  }

  return {
    frame: {
      fin: (first & 0x80) !== 0,
      opcode,
      payload,
    },
    frameLength,
  };
}

function encodeWebSocketFrame(payload, opcode, masked) {
  const payloadBuffer = Buffer.isBuffer(payload) ? payload : Buffer.from(payload);
  const length = payloadBuffer.length;
  const headerLength = length < 126 ? 2 : length <= 0xffff ? 4 : 10;
  const maskLength = masked ? 4 : 0;
  const frame = Buffer.alloc(headerLength + maskLength + length);
  frame[0] = 0x80 | opcode;
  let offset = 2;
  if (length < 126) {
    frame[1] = masked ? 0x80 | length : length;
  } else if (length <= 0xffff) {
    frame[1] = masked ? 0x80 | 126 : 126;
    frame.writeUInt16BE(length, offset);
    offset += 2;
  } else {
    frame[1] = masked ? 0x80 | 127 : 127;
    frame.writeUInt32BE(0, offset);
    frame.writeUInt32BE(length, offset + 4);
    offset += 8;
  }

  if (masked) {
    const mask = crypto.randomBytes(4);
    mask.copy(frame, offset);
    offset += 4;
    for (let index = 0; index < payloadBuffer.length; index += 1) {
      frame[offset + index] = payloadBuffer[index] ^ mask[index % 4];
    }
  } else {
    payloadBuffer.copy(frame, offset);
  }
  return frame;
}

function isBrowserWebSocketPath(path) {
  return typeof path === "string" && path.startsWith("/devtools/browser/");
}

function isJsonNewRequest(path) {
  return (
    typeof path === "string" &&
    (path === "/json/new" || path.startsWith("/json/new?"))
  );
}

function targetUrlFromJsonNewRequest(path) {
  if (typeof path !== "string") {
    return "about:blank";
  }
  const separator = path.indexOf("?");
  if (separator === -1) {
    return "about:blank";
  }
  const rawTarget = path.slice(separator + 1);
  if (!rawTarget) {
    return "about:blank";
  }
  try {
    return decodeURIComponent(rawTarget);
  } catch {
    return rawTarget;
  }
}

function buildJsonNewTargetInfo({ address, port, targetId, url }) {
  const targetUrl = url || "about:blank";
  return {
    description: "",
    devtoolsFrontendUrl:
      `/devtools/inspector.html?ws=${address}:${port}/devtools/page/${targetId}`,
    id: targetId,
    title: "",
    type: "page",
    url: targetUrl,
    webSocketDebuggerUrl: `ws://${address}:${port}/devtools/page/${targetId}`,
  };
}

module.exports = {
  buildJsonNewTargetInfo,
  createCreateTargetLifecycleCoordinator,
  encodeWebSocketFrame,
  filterBrowserBackendMessage,
  normalizeTargetAutoAttachMessage,
  parseWebSocketFrame,
  rewriteDevToolsWebSocketUrls,
  startRemoteDebuggingProxy,
  targetUrlFromJsonNewRequest,
};
