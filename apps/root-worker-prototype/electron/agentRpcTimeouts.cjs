"use strict";

// T69-54: client-owned MCP tools await app-server RPCs (`thread/input`,
// `thread/list`, `thread/archive`, `thread/start`). An RPC that never answers
// would pin the thread's single MCP POST worker until the 600s client timeout,
// wedging every later tool call (including `request_runtime_restart`) on that
// thread. Each of these RPCs is bounded instead and reports a typed timeout.
// Callers must check the result before retrying: `thread/input` may already
// have been delivered, so it is never retried automatically here.
const AGENT_RPC_TIMEOUT_MS = 45_000;

function agentRpcTimeoutMessage(label, timeoutMs = AGENT_RPC_TIMEOUT_MS) {
  return `${label} timed out after ${Math.ceil(timeoutMs / 1000)}s; the request may still be processed. Check the result before retrying.`;
}

function agentRpcTimeoutOptions(label, timeoutMs = AGENT_RPC_TIMEOUT_MS) {
  return {
    timeoutMs,
    timeoutMessage: agentRpcTimeoutMessage(label, timeoutMs),
  };
}

module.exports = {
  AGENT_RPC_TIMEOUT_MS,
  agentRpcTimeoutMessage,
  agentRpcTimeoutOptions,
};
