"use strict";

// Shared JSON-RPC message dispatch for the local app-server client (stdio)
// and the remote app-server client (WebSocket). Both transports expose the
// same event surface (`request` / `notification`) and resolve pending requests
// identically; only the error message prefix differs.

const CONFIG_WRITE_ERROR_CODES = new Set([
  "configLayerReadonly",
  "configVersionConflict",
  "configValidationError",
  "configPathNotFound",
  "configSchemaUnknownKey",
  "userLayerNotFound",
]);

function rpcError(errorPayload, errorPrefix) {
  const error = new Error(
    `${errorPrefix} request failed (${errorPayload.code ?? "unknown"}): ${errorPayload.message ?? "unknown error"}`,
  );
  error.rpcCode = errorPayload.code;
  error.rpcMessage = errorPayload.message;
  const configCode = errorPayload.data?.config_write_error_code;
  if (CONFIG_WRITE_ERROR_CODES.has(configCode)) {
    error.configWriteErrorCode = configCode;
  }
  return error;
}

/// Dispatches one parsed JSON-RPC message for `client` (an EventEmitter with a
/// `pending` Map). `errorPrefix` is `"app-server"` or `"remote app-server"`.
function handleRpcMessage(client, message, errorPrefix) {
  if (!message || typeof message !== "object") {
    return;
  }

  if (
    (typeof message.id === "number" || typeof message.id === "string") &&
    typeof message.method === "string"
  ) {
    client.emit("request", {
      id: message.id,
      method: message.method,
      params: message.params,
    });
    return;
  }

  if (
    typeof message.id === "number" &&
    Object.prototype.hasOwnProperty.call(message, "result")
  ) {
    const pending = client.pending.get(message.id);
    if (!pending) {
      return;
    }
    client.pending.delete(message.id);
    pending.resolve(message.result);
    return;
  }

  if (
    typeof message.id === "number" &&
    Object.prototype.hasOwnProperty.call(message, "error")
  ) {
    const pending = client.pending.get(message.id);
    if (!pending) {
      return;
    }
    client.pending.delete(message.id);
    pending.reject(rpcError(message.error ?? {}, errorPrefix));
    return;
  }

  if (typeof message.method === "string") {
    client.emit("notification", {
      method: message.method,
      params: message.params,
    });
  }
}

module.exports = {
  CONFIG_WRITE_ERROR_CODES,
  handleRpcMessage,
  rpcError,
};
