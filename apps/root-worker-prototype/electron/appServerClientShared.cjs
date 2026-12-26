"use strict";

// Shared request/response plumbing for the local stdio `AppServerClient` and
// the remote WebSocket `RemoteAppServerClient`. Both are EventEmitters with
// `pending`, `nextRequestId`, `ready()`, `sendRequest()` and `write()` on
// `this`; only the transport and readiness-error policy differ.
//
// Differences that stay in the clients:
// - `write()` throws a plain Error locally and a typedConnectionError remotely.
// - `resetReadyPromise` suppresses unhandled rejections only on the remote
//   client (callers that never await `ready()`).
// - `sendRequest` removes the pending entry when `write()` throws on both
//   clients, so a failed write never leaves a dangling request in `pending`.

function resetReadyPromise(client, { suppressUnhandled = false } = {}) {
  client.readyPromise = new Promise((resolve, reject) => {
    client.readyResolve = resolve;
    client.readyReject = reject;
  });
  if (suppressUnhandled) {
    // Callers that never await `ready()` must not crash on a connection error.
    client.readyPromise.catch(() => {});
  }
}

function rejectPendingRequests(client, error) {
  for (const pending of client.pending.values()) {
    pending.reject(error);
  }
  client.pending.clear();
}

async function request(client, method, params, options) {
  if (method !== "initialize") {
    await client.ready();
  }
  return client.sendRequest(method, params, options);
}

async function notify(client, method, params) {
  if (method !== "initialized") {
    await client.ready();
  }
  client.write({ method, params });
}

async function respondToServerRequest(client, id, result) {
  await client.ready();
  client.write({ id, result });
}

async function rejectServerRequest(client, id, message, code = -32601) {
  await client.ready();
  client.write({ id, error: { code, message } });
}

function sendRequest(
  client,
  method,
  params,
  { removePendingOnWriteError = false, timeoutMs = null, timeoutMessage = null } = {},
) {
  const id = client.nextRequestId++;
  return new Promise((resolve, reject) => {
    let timer = null;
    const settle = (fn, value) => {
      if (timer) clearTimeout(timer);
      fn(value);
    };
    client.pending.set(id, {
      resolve: (value) => settle(resolve, value),
      reject: (error) => settle(reject, error),
    });
    try {
      client.write({ id, method, params });
    } catch (error) {
      if (removePendingOnWriteError) {
        client.pending.delete(id);
      }
      reject(error);
      return;
    }
    if (typeof timeoutMs === "number" && timeoutMs > 0) {
      // T69-54: an app-server RPC that never answers must not pin the caller
      // forever (the MCP server's single POST worker would stay wedged). Drop
      // the pending entry so a late response cannot resolve a settled request,
      // and surface a typed timeout error. Never retried here.
      timer = setTimeout(() => {
        if (!client.pending.has(id)) return;
        client.pending.delete(id);
        reject(rpcTimeoutError(method, timeoutMs, timeoutMessage));
      }, timeoutMs);
      timer.unref?.();
    }
    if (method === "thread/read" && client.onThreadReadSent) {
      try {
        client.onThreadReadSent();
      } catch {
        /* Diagnostics must not affect requests. */
      }
    }
  });
}

function rpcTimeoutError(method, timeoutMs, message) {
  const error = new Error(
    message ??
      `${method} timed out after ${Math.ceil(timeoutMs / 1000)}s; the request may still be processed. Check the result before retrying.`,
  );
  error.code = "timeout";
  error.timedOut = true;
  return error;
}

module.exports = {
  notify,
  rejectPendingRequests,
  rejectServerRequest,
  request,
  resetReadyPromise,
  respondToServerRequest,
  rpcTimeoutError,
  sendRequest,
};
