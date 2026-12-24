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

async function request(client, method, params) {
  if (method !== "initialize") {
    await client.ready();
  }
  return client.sendRequest(method, params);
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
  { removePendingOnWriteError = false } = {},
) {
  const id = client.nextRequestId++;
  return new Promise((resolve, reject) => {
    client.pending.set(id, { resolve, reject });
    try {
      client.write({ id, method, params });
    } catch (error) {
      if (removePendingOnWriteError) {
        client.pending.delete(id);
      }
      reject(error);
      return;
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

module.exports = {
  notify,
  rejectPendingRequests,
  rejectServerRequest,
  request,
  resetReadyPromise,
  respondToServerRequest,
  sendRequest,
};
