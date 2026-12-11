// Conversation projection for the cloud agent detail view.
//
// Kept in its own module so the list/wizard path (and the browser harness) does
// not pull in `lib/conversation`, which imports an Electron-only CJS module.

import { buildConversationState } from "./conversation";
import { foldConversationActivity } from "./conversationActivityFold";
import { filterConversationCellsForDisplay } from "./conversationPresentation";
import { normalizeThreadSnapshot } from "./thread";
import type { ConversationCell, Thread } from "../types";

export function projectCloudAgentConversation(
  payload: unknown,
): ConversationCell[] {
  const value = payload as { thread?: Thread } | Thread | null;
  const rawThread =
    value && typeof value === "object" && "thread" in value
      ? (value as { thread?: Thread }).thread
      : (value as Thread | null);
  if (!rawThread) {
    throw new Error("no thread payload");
  }
  const thread = normalizeThreadSnapshot(rawThread);
  const state = buildConversationState(thread);
  return foldConversationActivity(filterConversationCellsForDisplay(state.cells), {
    threadStreaming: thread.lifecycleStatus.type === "active",
  });
}
