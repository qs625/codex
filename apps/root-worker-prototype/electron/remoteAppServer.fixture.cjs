// Minimal RFC 6455 server for remote app-server transport tests.
//
// The client side is the runtime's real built-in WebSocket; only the server is
// faked here (Node has no built-in WebSocket server and the repo has no `ws`
// dependency). It performs the handshake, parses masked client frames, and
// exposes per-connection `sendJson` / `close`.

const crypto = require("node:crypto");
const http = require("node:http");
const {
  __test: {
    encodeWebSocketFrame,
    parseWebSocketFrame,
  },
} = require("./remoteDebuggingProxy.cjs");

const WS_GUID = "258EAFA5-E914-47DA-95CA-C5AB0DC85B11";

function acceptKey(key) {
  return crypto.createHash("sha1").update(`${key}${WS_GUID}`).digest("base64");
}

function closePayload(code, reason = "") {
  const body = Buffer.from(reason);
  const payload = Buffer.alloc(2 + body.length);
  payload.writeUInt16BE(code, 0);
  body.copy(payload, 2);
  return payload;
}

/// Starts a fake WebSocket server on 127.0.0.1.
/// `onConnection(connection)` receives `{ request, sendJson, close }`.
/// `onReject(request, socket)` may answer the upgrade manually (e.g. 401).
function startFakeWebSocketServer({ onConnection, onReject } = {}) {
  const connections = [];
  const sockets = new Set();
  const server = http.createServer((request, response) => {
    response.writeHead(404);
    response.end();
  });
  server.on("upgrade", (request, socket) => {
    sockets.add(socket);
    socket.on("close", () => sockets.delete(socket));
    if (onReject) {
      const handled = onReject(request, socket);
      if (handled) {
        return;
      }
    }
    const accept = acceptKey(request.headers["sec-websocket-key"] ?? "");
    socket.write(
      "HTTP/1.1 101 Switching Protocols\r\n" +
        "Upgrade: websocket\r\n" +
        "Connection: Upgrade\r\n" +
        `Sec-WebSocket-Accept: ${accept}\r\n\r\n`,
    );
    const listeners = new Set();
    const messages = [];
    const connection = {
      request,
      messages,
      closed: false,
      onMessage(listener) {
        listeners.add(listener);
        return () => listeners.delete(listener);
      },
      sendJson(value) {
        if (connection.closed) {
          return;
        }
        socket.write(encodeWebSocketFrame(JSON.stringify(value), 0x1, false));
      },
      close(code = 1000, reason = "") {
        if (connection.closed) {
          return;
        }
        connection.closed = true;
        try {
          socket.write(encodeWebSocketFrame(closePayload(code, reason), 0x8, false));
        } catch {
          // Already gone.
        }
        socket.end();
      },
    };
    connections.push(connection);
    let buffer = Buffer.alloc(0);
    socket.on("data", (chunk) => {
      buffer = Buffer.concat([buffer, chunk]);
      while (buffer.length >= 2) {
        const parsed = parseWebSocketFrame(buffer);
        if (!parsed) {
          return;
        }
        buffer = buffer.subarray(parsed.frameLength);
        const { opcode, payload } = parsed.frame;
        if (opcode === 0x1) {
          const text = payload.toString("utf8");
          let message;
          try {
            message = JSON.parse(text);
          } catch {
            continue;
          }
          messages.push(message);
          for (const listener of listeners) {
            listener(message);
          }
        } else if (opcode === 0x8) {
          connection.closed = true;
          try {
            socket.write(encodeWebSocketFrame(closePayload(1000), 0x8, false));
          } catch {
            // Already gone.
          }
          socket.end();
        } else if (opcode === 0x9) {
          socket.write(encodeWebSocketFrame(payload, 0xa, false));
        }
      }
    });
    socket.on("error", () => {});
    onConnection?.(connection);
  });
  return {
    server,
    connections,
    listen() {
      return new Promise((resolve, reject) => {
        server.once("error", reject);
        server.listen(0, "127.0.0.1", () => {
          resolve(server.address().port);
        });
      });
    },
    close() {
      for (const connection of connections) {
        connection.closed = true;
      }
      for (const socket of sockets) {
        try {
          socket.destroy();
        } catch {
          // Already gone.
        }
      }
      sockets.clear();
      return new Promise((resolve) => {
        server.close(() => resolve());
        // Connections opened before `upgrade` listeners attached may not be in
        // `sockets`; Node 18+ can force them closed.
        server.closeAllConnections?.();
      });
    },
  };
}

/// Answers a WebSocket upgrade with a plain HTTP error status.
function rejectUpgrade(socket, status, statusText = "Unauthorized") {
  socket.write(
    `HTTP/1.1 ${status} ${statusText}\r\nContent-Length: 0\r\nConnection: close\r\n\r\n`,
  );
  socket.destroy();
  return true;
}

module.exports = {
  rejectUpgrade,
  startFakeWebSocketServer,
};
