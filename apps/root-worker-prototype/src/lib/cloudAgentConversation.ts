// Conversation projection for cloud agent thread payloads.
//
// Kept in its own module so the list/wizard path (and the browser harness) does
// not pull in `lib/conversation`, which imports an Electron-only CJS module.

import { buildConversationState } from "./conversation";
import { foldConversationActivity } from "./conversationActivityFold";
import { filterConversationCellsForDisplay } from "./conversationPresentation";
import { extractThreadFromReadPayload } from "./cloudThreadConversation";
import { normalizeThreadSnapshot } from "./thread";
import type { ConversationCell } from "../types";

export function projectCloudAgentConversation(
  payload: unknown,
): ConversationCell[] {
  // The console's raw thread endpoint may return the thread at the top level,
  // wrapped as `{ thread }`, or bundled with `{ effectiveInitContext,
  // runtimeRestartHistory }`; unwrap all of those shapes.
  const rawThread = extractThreadFromReadPayload(payload);
  if (!rawThread) {
    throw new Error("no thread payload");
  }
  const thread = normalizeThreadSnapshot(rawThread);
  const state = buildConversationState(thread);
  return foldConversationActivity(filterConversationCellsForDisplay(state.cells), {
    threadStreaming: thread.lifecycleStatus.type === "active",
  });
}
