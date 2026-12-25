"use strict";

// Chooses the app-server that owns a configuration workspace request.
//
// Every configuration layer of a thread lives with the app-server that hosts
// that thread: a cloud thread's project layer and its User layer (providers and
// model defaults, i.e. the sandbox's `$MORPHEUS_HOME/config.toml`) are served
// by its remote WebSocket, while a local thread's layers (and a request without
// a thread, which is the local settings entry) stay on the local stdio client.
// A cloud thread whose connection is closed fails loudly instead of falling
// back to the local app-server (which would read the wrong machine's config).

const REMOTE_NOT_CONNECTED_MESSAGE =
  "Cloud thread connection is not open; reconnect and retry.";
const REMOTE_UNSUPPORTED_MESSAGE =
  "The cloud sandbox app-server does not support workspace configuration.";
const MAX_RESOURCE_BYTES = 256 * 1024;

/// Pure routing decision for one workspace request.
/// The layer a request addresses never changes the owner: both the project and
/// the User layer of a thread belong to the app-server that hosts the thread.
/// - `local`: local stdio app-server (a local thread, or no thread at all).
/// - `remote`: the connected cloud app-server for this thread.
/// - `remote-disconnected`: a known cloud thread with no open connection.
function workspaceConfigRoute(_scope, threadId, threadTransport) {
  if (typeof threadId !== "string" || !threadId.trim()) {
    return "local";
  }
  if (threadTransport.isRemoteThread(threadId)) {
    return "remote";
  }
  if (
    typeof threadTransport.isKnownRemoteThread === "function" &&
    threadTransport.isKnownRemoteThread(threadId)
  ) {
    return "remote-disconnected";
  }
  return "local";
}

function unsupportedMethodError(error) {
  const message = String(error?.rpcMessage ?? error?.message ?? "");
  return (
    error?.rpcCode === -32601 ||
    /method not found|unknown method/i.test(message)
  );
}

/// Wraps a remote RPC failure into a message a user can act on.
function remoteWorkspaceError(error) {
  if (unsupportedMethodError(error)) {
    const wrapped = new Error(REMOTE_UNSUPPORTED_MESSAGE);
    wrapped.rpcCode = error?.rpcCode;
    wrapped.rpcMessage = error?.rpcMessage;
    wrapped.workspaceUnsupported = true;
    wrapped.workspaceRemote = true;
    return wrapped;
  }
  if (error instanceof Error) {
    // Tag remote failures so the IPC write handler can surface their message
    // without also exposing raw local app-server errors.
    error.workspaceRemote = true;
    return error;
  }
  const wrapped = new Error(
    "Cloud thread configuration could not be read. Check the connection and retry.",
  );
  wrapped.workspaceRemote = true;
  return wrapped;
}

function decodeRemoteResource(dataBase64, limit) {
  if (typeof dataBase64 !== "string") {
    throw new Error("Resource preview is unavailable. Retry the source read.");
  }
  // Reject before decoding: base64 expands 3 bytes into 4 characters.
  if (dataBase64.length > Math.ceil(limit / 3) * 4 + 4) {
    throw new Error("Resource preview is unavailable. Retry the source read.");
  }
  const bytes = Buffer.from(dataBase64, "base64");
  if (bytes.length > limit || bytes.includes(0)) {
    throw new Error("Resource preview is unavailable. Retry the source read.");
  }
  return new TextDecoder("utf-8", { fatal: true }).decode(bytes);
}

function createWorkspaceConfigTransport({
  localClient,
  threadTransport,
  readLocalFile,
  previewResource,
}) {
  if (!localClient) {
    throw new Error("createWorkspaceConfigTransport requires a localClient");
  }
  if (!threadTransport) {
    throw new Error("createWorkspaceConfigTransport requires a threadTransport");
  }

  function targetFor(scope, threadId) {
    const route = workspaceConfigRoute(scope, threadId, threadTransport);
    if (route === "remote") {
      return {
        kind: "remote",
        request: (method, params) =>
          threadTransport
            .request(threadId, method, params)
            .catch((error) => {
              throw remoteWorkspaceError(error);
            }),
      };
    }
    if (route === "remote-disconnected") {
      return {
        kind: "remote-disconnected",
        request: () => {
          const error = new Error(REMOTE_NOT_CONNECTED_MESSAGE);
          error.workspaceRemote = true;
          return Promise.reject(error);
        },
      };
    }
    return {
      kind: "local",
      request: (method, params) => localClient.request(method, params),
    };
  }

  function read(payload) {
    return targetFor(payload?.scope, payload?.threadId).request(
      "config/workspace/read",
      payload,
    );
  }

  function write(payload) {
    return targetFor(payload?.scope, payload?.context?.threadId).request(
      "config/workspace/write",
      payload,
    );
  }

  function readRemoteResource(threadId, path, limit) {
    return targetFor("thread", threadId)
      .request("fs/readFile", { path })
      .then((response) => decodeRemoteResource(response?.dataBase64, limit));
  }

  function readResource(payload) {
    const request = payload?.request;
    const target = targetFor(request?.scope, request?.threadId);
    if (target.kind === "remote") {
      return previewResource(payload, {
        discover: (discoverRequest) =>
          target.request("config/workspace/read", discoverRequest),
        read: (path, limit) => readRemoteResource(request.threadId, path, limit),
      });
    }
    if (target.kind === "remote-disconnected") {
      return target.request();
    }
    return previewResource(payload, {
      discover: (discoverRequest) =>
        localClient.request("config/workspace/read", discoverRequest),
      read: (path, limit) => readLocalFile(path, { resourceTextLimit: limit }),
    });
  }

  return { targetFor, read, write, readResource };
}

module.exports = {
  createWorkspaceConfigTransport,
  workspaceConfigRoute,
  decodeRemoteResource,
  remoteWorkspaceError,
  REMOTE_NOT_CONNECTED_MESSAGE,
  REMOTE_UNSUPPORTED_MESSAGE,
  MAX_RESOURCE_BYTES,
};
