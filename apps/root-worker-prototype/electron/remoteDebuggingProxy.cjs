"use strict";

const { errorMessage } = require("./errorMessage.cjs");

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
const DEFAULT_BACKEND_TIMEOUT_MS = 15_000;
const DEFAULT_HANDSHAKE_TIMEOUT_MS = 5_000;
const MAX_HANDSHAKE_BYTES = 64 * 1024;
const MAX_WEBSOCKET_PAYLOAD_BYTES = 64 * 1024 * 1024;
const WEBSOCKET_CLOSE_PROTOCOL_ERROR = 1002;
const WEBSOCKET_CLOSE_MESSAGE_TOO_BIG = 1009;

function startRemoteDebuggingProxy({
  address,
  port,
  backendPort,
  createTarget,
  logger = console,
  backendTimeoutMs = DEFAULT_BACKEND_TIMEOUT_MS,
  handshakeTimeoutMs = DEFAULT_HANDSHAKE_TIMEOUT_MS,
}) {
  const sockets = new Set();
  let closePromise = null;
  let listenError = null;
  let readySettled = false;
  let resolveReady;
  const ready = new Promise((resolve) => {
    resolveReady = resolve;
  });
  function settleReady(result) {
    if (readySettled) {
      return;
    }
    readySettled = true;
    resolveReady(result);
  }
  const server = http.createServer((request, response) => {
    proxyHttpRequest({
      request,
      response,
      address,
      port,
      backendPort,
      createTarget,
      logger,
      backendTimeoutMs,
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
      handshakeTimeoutMs,
    });
  });
  server.on("connection", (socket) => {
    sockets.add(socket);
    socket.on("close", () => sockets.delete(socket));
  });

  server.on("error", (error) => {
    listenError = error;
    settleReady({ ok: false, error: errorMessage(error) });
    logger.error(
      "[prototype] remote debugging proxy failed",
      JSON.stringify({
        message: errorMessage(error),
      }),
    );
  });

  server.listen(Number(port), address, () => {
    settleReady({
      ok: true,
      cdpUrl: `http://${address}:${port}`,
      backendCdpUrl: `http://${address}:${backendPort}`,
    });
    const logInfo =
      typeof logger.info === "function"
        ? logger.info.bind(logger)
        : typeof logger.log === "function"
          ? logger.log.bind(logger)
          : null;
    logInfo?.(
      "[prototype] remote debugging proxy enabled",
      JSON.stringify({
        cdpUrl: `http://${address}:${port}`,
        backendCdpUrl: `http://${address}:${backendPort}`,
      }),
    );
  });

  return {
    close: () => {
      if (closePromise) {
        return closePromise;
      }
      for (const socket of sockets) {
        socket.destroy();
      }
      closePromise = new Promise((resolve, reject) => {
        if (!server.listening) {
          resolve();
          return;
        }
        server.close((error) => (error ? reject(error) : resolve()));
      });
      return closePromise;
    },
    get error() {
      return listenError;
    },
    ready,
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
  backendTimeoutMs = DEFAULT_BACKEND_TIMEOUT_MS,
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

  let backendResponseStarted = false;
  let clientGone = false;
  const backendRequest = http.request(
    {
      host: address,
      port: Number(backendPort),
      method: request.method,
      path: request.url,
      headers: rewriteRequestHeaders(request.headers, address, backendPort),
      timeout: backendTimeoutMs,
    },
    (backendResponse) => {
      backendResponseStarted = true;
      const chunks = [];
      backendResponse.on("data", (chunk) => chunks.push(chunk));
      const failBackendResponse = () => {
        if (!response.headersSent) {
          response.writeHead(502, {
            "content-type": "text/plain; charset=utf-8",
          });
          response.end("Remote debugging backend unavailable");
        } else if (!response.writableEnded) {
          response.destroy();
        }
      };
      backendResponse.on("error", failBackendResponse);
      backendResponse.on("aborted", failBackendResponse);
      backendResponse.on("end", () => {
        if (clientGone || response.destroyed || response.writableEnded) {
          return;
        }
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
        message: errorMessage(error),
      }),
    );
    if (backendResponseStarted) {
      if (!response.writableEnded) {
        response.destroy();
      }
      return;
    }
    if (!response.headersSent && !response.destroyed) {
      response.writeHead(502, { "content-type": "text/plain; charset=utf-8" });
      response.end("Remote debugging backend unavailable");
      return;
    }
    if (!response.writableEnded) {
      response.end();
    }
  });
  backendRequest.on("timeout", () => {
    backendRequest.destroy(new Error("Remote debugging backend timed out"));
  });
  request.on("aborted", () => {
    clientGone = true;
    backendRequest.destroy();
  });
  response.on("close", () => {
    if (!response.writableEnded) {
      clientGone = true;
      backendRequest.destroy();
    }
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
  let clientGone = false;
  const markClientGone = () => {
    clientGone = true;
  };
  request.once("aborted", markClientGone);
  response.once("close", () => {
    if (!response.writableEnded) {
      markClientGone();
    }
  });
  try {
    const target = await createTarget(targetUrl);
    if (clientGone || response.destroyed || response.writableEnded) {
      logger.warn(
        "[prototype] /json/new client disconnected before target response",
        JSON.stringify({ targetId: target?.targetId ?? null }),
      );
      return;
    }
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
    const message = errorMessage(error);
    logger.warn(
      "[prototype] /json/new rejected",
      JSON.stringify({ message }),
    );
    if (clientGone || response.destroyed || response.writableEnded) {
      return;
    }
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
  handshakeTimeoutMs = DEFAULT_HANDSHAKE_TIMEOUT_MS,
}) {
  const backendSocket = net.connect(Number(backendPort), address);
  let handshake = Buffer.alloc(0);
  let handshakeComplete = false;
  let closed = false;
  let handshakeTimer = null;
  const browserSocket = isBrowserWebSocketPath(request.url);
  const createTargetLifecycle = browserSocket
    ? createCreateTargetLifecycleCoordinator({
        clientSocket: socket,
        logger,
      })
    : null;
  function shutdown(code = WEBSOCKET_CLOSE_PROTOCOL_ERROR, reason = "") {
    if (closed) {
      return;
    }
    closed = true;
    if (handshakeTimer) {
      clearTimeout(handshakeTimer);
      handshakeTimer = null;
    }
    createTargetLifecycle?.dispose();
    if (!socket.destroyed) {
      try {
        socket.write(
          encodeWebSocketFrame(
            Buffer.from(reason, "utf8"),
            0x8,
            false,
            true,
            code,
          ),
        );
      } catch {
        // The client socket may already be gone; destroy below is enough.
      }
    }
    socket.destroy();
    backendSocket.destroy();
  }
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
      backendSocket.write(
        encodeWebSocketFrame(frame.payload, frame.opcode, true, frame.fin),
      );
    },
    onError: (error) => {
      logger.warn(
        "[prototype] remote debugging proxy rejected WebSocket frame",
        JSON.stringify({
          path: request.url,
          message: errorMessage(error),
        }),
      );
      shutdown(
        error?.closeCode ?? WEBSOCKET_CLOSE_PROTOCOL_ERROR,
        errorMessage(error),
      );
    },
  });
  const backendFrames = createFrameParser({
    onFrame: (frame) => {
      if (browserSocket && frame.opcode === 0x1) {
        createTargetLifecycle.handleBackendFrame(frame);
        return;
      }
      socket.write(
        encodeWebSocketFrame(frame.payload, frame.opcode, false, frame.fin),
      );
    },
    onError: (error) => {
      logger.warn(
        "[prototype] remote debugging proxy rejected backend WebSocket frame",
        JSON.stringify({
          path: request.url,
          message: errorMessage(error),
        }),
      );
      shutdown(
        error?.closeCode ?? WEBSOCKET_CLOSE_PROTOCOL_ERROR,
        errorMessage(error),
      );
    },
  });

  handshakeTimer = setTimeout(() => {
    handshakeTimer = null;
    if (handshakeComplete || closed) {
      return;
    }
    logger.warn(
      "[prototype] remote debugging proxy WebSocket handshake timed out",
      JSON.stringify({ path: request.url }),
    );
    shutdown(WEBSOCKET_CLOSE_PROTOCOL_ERROR, "Backend handshake timed out");
  }, handshakeTimeoutMs);
  handshakeTimer.unref?.();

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
      if (handshake.length > MAX_HANDSHAKE_BYTES) {
        logger.warn(
          "[prototype] remote debugging proxy WebSocket handshake too large",
          JSON.stringify({ path: request.url, bytes: handshake.length }),
        );
        shutdown(WEBSOCKET_CLOSE_PROTOCOL_ERROR, "Backend handshake too large");
        return;
      }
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
      if (handshakeTimer) {
        clearTimeout(handshakeTimer);
        handshakeTimer = null;
      }
      if (rest.length) {
        backendFrames.push(rest);
      }
      return;
    }
    backendFrames.push(chunk);
  });

  socket.on("data", (chunk) => clientFrames.push(chunk));
  socket.on("close", () => {
    closed = true;
    if (handshakeTimer) {
      clearTimeout(handshakeTimer);
      handshakeTimer = null;
    }
    createTargetLifecycle?.dispose();
    backendSocket.destroy();
  });
  socket.on("error", () => {
    closed = true;
    if (handshakeTimer) {
      clearTimeout(handshakeTimer);
      handshakeTimer = null;
    }
    createTargetLifecycle?.dispose();
    backendSocket.destroy();
  });
  backendSocket.on("close", () => {
    closed = true;
    if (handshakeTimer) {
      clearTimeout(handshakeTimer);
      handshakeTimer = null;
    }
    createTargetLifecycle?.dispose();
    socket.destroy();
  });
  backendSocket.on("error", (error) => {
    closed = true;
    if (handshakeTimer) {
      clearTimeout(handshakeTimer);
      handshakeTimer = null;
    }
    createTargetLifecycle?.dispose();
    logger.warn(
      "[prototype] remote debugging proxy WebSocket backend failed",
      JSON.stringify({
        path: request.url,
        message: errorMessage(error),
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
    backendSocket.write(
      encodeWebSocketFrame(frame.payload, frame.opcode, true, frame.fin),
    );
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
    backendSocket.write(
      encodeWebSocketFrame(frame.payload, frame.opcode, true, frame.fin),
    );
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
    const messageText = errorMessage(error);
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
    if (candidateHasAttached(candidate) || observation?.attachedForwarded) {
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
    result.webSocketDebuggerUrl = rewriteDevToolsWebSocketUrl(
      result.webSocketDebuggerUrl,
      { address, port, backendPort },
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

function rewriteDevToolsWebSocketUrl(url, { address, port, backendPort }) {
  let parsed;
  try {
    parsed = new URL(url);
  } catch {
    return url;
  }
  if (parsed.protocol !== "ws:" && parsed.protocol !== "wss:") {
    return url;
  }
  const host = parsed.hostname.toLowerCase();
  const backendHosts = new Set([
    String(address).toLowerCase(),
    "localhost",
    "127.0.0.1",
    "[::1]",
  ]);
  if (
    !backendHosts.has(host) ||
    parsed.port !== String(backendPort)
  ) {
    return url;
  }
  parsed.hostname = String(address);
  parsed.port = String(port);
  return parsed.toString();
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

function createFrameParser({ onFrame, onError }) {
  let buffer = Buffer.alloc(0);
  return {
    push(chunk) {
      buffer = Buffer.concat([buffer, chunk]);
      while (buffer.length >= 2) {
        let parsed;
        try {
          parsed = parseWebSocketFrame(buffer);
        } catch (error) {
          buffer = Buffer.alloc(0);
          onError?.(error);
          return;
        }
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
    if (high !== 0 || low > MAX_WEBSOCKET_PAYLOAD_BYTES) {
      const error = new Error("WebSocket frame is too large");
      error.closeCode = WEBSOCKET_CLOSE_MESSAGE_TOO_BIG;
      throw error;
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

function encodeWebSocketFrame(payload, opcode, masked, fin = true, closeCode) {
  const payloadBuffer = Buffer.isBuffer(payload) ? payload : Buffer.from(payload);
  const body =
    opcode === 0x8 && closeCode !== undefined
      ? Buffer.concat([
          Buffer.from([(closeCode >> 8) & 0xff, closeCode & 0xff]),
          payloadBuffer,
        ])
      : payloadBuffer;
  const length = body.length;
  const headerLength = length < 126 ? 2 : length <= 0xffff ? 4 : 10;
  const maskLength = masked ? 4 : 0;
  const frame = Buffer.alloc(headerLength + maskLength + length);
  frame[0] = (fin ? 0x80 : 0x00) | opcode;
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
    for (let index = 0; index < body.length; index += 1) {
      frame[offset + index] = body[index] ^ mask[index % 4];
    }
  } else {
    body.copy(frame, offset);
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
  if (/^url=/.test(rawTarget)) {
    let value;
    try {
      value = new URLSearchParams(rawTarget).get("url");
    } catch {
      value = rawTarget.slice(4);
    }
    if (!value) {
      return "about:blank";
    }
    return value;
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
  startRemoteDebuggingProxy,
};

module.exports.__test = {
  buildJsonNewTargetInfo,
  createCreateTargetLifecycleCoordinator,
  encodeWebSocketFrame,
  filterBrowserBackendMessage,
  normalizeTargetAutoAttachMessage,
  parseWebSocketFrame,
  rewriteDevToolsWebSocketUrls,
  targetUrlFromJsonNewRequest,
};
