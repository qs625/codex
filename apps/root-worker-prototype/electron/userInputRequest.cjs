"use strict";

// Main-process owner of one in-flight client `request_user_input` call.
//
// The MCP server (`browserMcpTools.cjs` -> `userInputTool.cjs`) calls
// `request(...)` and awaits the user's answers from the renderer. Nothing is
// persisted and nothing is derived from app-server state: a request lives only
// until the renderer answers, the user cancels, the MCP call is aborted, or no
// renderer window remains. Every pending request is keyed by a unique
// `requestId` so concurrent requests never cross answers.

const { randomUUID } = require("node:crypto");

function userInputError(code, message) {
  return Object.assign(new Error(message), { code });
}

function createUserInputBroker({ sendRequest, sendResolved }) {
  // requestId -> { threadId, resolve, reject, signal, onAbort }
  const pending = new Map();

  function cleanup(entry) {
    if (entry.signal && entry.onAbort) {
      entry.signal.removeEventListener("abort", entry.onAbort);
    }
  }

  function settle(requestId, entry, outcome) {
    pending.delete(requestId);
    cleanup(entry);
    try {
      sendResolved?.({ requestId, reason: outcome.reason ?? null });
    } catch {
      // A dead renderer must not block the MCP result.
    }
    if (outcome.error) entry.reject(outcome.error);
    else entry.resolve(outcome.answers);
  }

  return {
    request({ threadId, questions, signal } = {}) {
      return new Promise((resolve, reject) => {
        if (signal?.aborted) {
          reject(userInputError("cancelled", "The user input request was cancelled."));
          return;
        }
        const requestId = randomUUID();
        const entry = { threadId, resolve, reject, signal, onAbort: null };
        if (signal) {
          entry.onAbort = () => {
            const current = pending.get(requestId);
            if (current !== entry) return;
            settle(requestId, entry, {
              reason: "cancelled",
              error: userInputError("cancelled", "The user input request was cancelled."),
            });
          };
          signal.addEventListener("abort", entry.onAbort, { once: true });
        }
        pending.set(requestId, entry);
        try {
          sendRequest({ requestId, threadId, questions });
        } catch (error) {
          settle(requestId, entry, {
            reason: "window_unavailable",
            error: userInputError(
              "window_unavailable",
              error instanceof Error ? error.message : "No renderer window is available.",
            ),
          });
        }
      });
    },

    // A renderer answered. Only the first response for a pending request wins.
    respond(requestId, answers) {
      const entry = pending.get(requestId);
      if (!entry) return { ok: false, code: "unknown_request" };
      settle(requestId, entry, { answers });
      return { ok: true };
    },

    cancel(requestId, reason = "cancelled") {
      const entry = pending.get(requestId);
      if (!entry) return { ok: false, code: "unknown_request" };
      settle(requestId, entry, {
        reason,
        error: userInputError(reason, "The user input request was cancelled."),
      });
      return { ok: true };
    },

    cancelAll(reason) {
      for (const [requestId, entry] of [...pending.entries()]) {
        settle(requestId, entry, {
          reason,
          error: userInputError(reason, "The user input request was cancelled."),
        });
      }
    },

    pendingCount() {
      return pending.size;
    },
  };
}

module.exports = { createUserInputBroker, userInputError };
