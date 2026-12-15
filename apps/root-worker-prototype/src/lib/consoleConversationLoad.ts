// Pure load-state derivation for the console conversation bundle.
//
// Kept out of `consoleEntry.tsx` (which imports CSS) so it can be unit-tested
// under node without a bundler. It owns the one rule the host must be able to
// rely on: a failed `loadThread` always yields a non-empty error message.

import { projectCloudAgentConversation } from "./cloudAgentConversation";
import type { ConversationCell } from "../types";

/**
 * Canonical response from `ConsoleConversationApi.loadThread`.
 *
 * The control plane's `GET /api/instances/:thread_id/turns?raw=1` returns this
 * envelope: `data` is the app-server `thread/read` thread object (full
 * turns/items), fed verbatim to `projectCloudAgentConversation`.
 */
export type ConsoleThreadLoadResult =
  | { ok: true; data: unknown }
  | { ok: false; error: { code: string; message: string } };

export type ConsoleConversationLoadState =
  | { status: "ready"; cells: ConversationCell[] }
  | { status: "empty" }
  | { status: "error"; message: string };

/** Shown whenever a failure carries no usable message, so the view never blanks. */
export const CONSOLE_LOAD_ERROR_FALLBACK = "Unable to load this conversation.";

/**
 * Turns a `loadThread` response into a render state.
 *
 * Accepts the canonical `{ ok, data | error }` envelope. A bare thread payload
 * (no `ok` field) is also tolerated so a host that forgets the envelope still
 * renders instead of failing; the envelope stays the documented contract.
 * Every failure path returns a non-empty `message`.
 */
export function loadStateFromThreadResult(
  result: unknown,
): ConsoleConversationLoadState {
  if (result !== null && typeof result === "object" && "ok" in result) {
    const envelope = result as {
      ok?: unknown;
      data?: unknown;
      error?: { code?: unknown; message?: unknown };
    };
    if (envelope.ok === false) {
      const code =
        typeof envelope.error?.code === "string" ? envelope.error.code.trim() : "";
      const message =
        typeof envelope.error?.message === "string"
          ? envelope.error.message.trim()
          : "";
      return {
        status: "error",
        message:
          message ||
          (code
            ? `${CONSOLE_LOAD_ERROR_FALLBACK} (${code})`
            : CONSOLE_LOAD_ERROR_FALLBACK),
      };
    }
    if (envelope.ok === true) {
      return projectPayload(envelope.data);
    }
  }
  return projectPayload(result);
}

function projectPayload(payload: unknown): ConsoleConversationLoadState {
  try {
    const cells = projectCloudAgentConversation(payload);
    return cells.length > 0 ? { status: "ready", cells } : { status: "empty" };
  } catch (error) {
    const message =
      error instanceof Error ? error.message.trim() : String(error).trim();
    return { status: "error", message: message || CONSOLE_LOAD_ERROR_FALLBACK };
  }
}
