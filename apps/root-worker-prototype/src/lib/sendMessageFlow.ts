import type { ComposerDraft } from "./composerDraft";
import { buildSendMessagePayload } from "./sendMessagePayload";
import { readComposerFiles } from "./composerFiles";
import type { Thread, Turn } from "../types";

export type SendMessagePayload = ReturnType<typeof buildSendMessagePayload>;

type ThreadMessageSubmissionAttempt = {
  draft: ComposerDraft;
};

type ThreadMessageSubmissionGate = {
  acceptedDrafts: WeakSet<ComposerDraft>;
  pendingAttempt: ThreadMessageSubmissionAttempt | null;
};

export function createThreadMessageSubmissionGate(): ThreadMessageSubmissionGate {
  return {
    acceptedDrafts: new WeakSet(),
    pendingAttempt: null,
  };
}

export function beginThreadMessageSubmission(
  submissionGate: ThreadMessageSubmissionGate,
  draft: ComposerDraft,
) {
  if (
    submissionGate.pendingAttempt ||
    submissionGate.acceptedDrafts.has(draft)
  ) {
    return null;
  }

  const attempt = { draft };
  submissionGate.pendingAttempt = attempt;
  return attempt;
}

export async function submitThreadMessage({
  attempt,
  thread,
  threadId,
  submissionGate,
  sendMessage,
  applyTurn,
  consumeDraft,
  queueForNextTurn,
  expectedTurnId,
}: {
  attempt: ThreadMessageSubmissionAttempt;
  thread: Thread | null;
  threadId: string;
  submissionGate: ThreadMessageSubmissionGate;
  sendMessage: (payload: SendMessagePayload) => Promise<{ turn?: Turn | null }>;
  applyTurn: (threadId: string, turn: Turn) => void;
  consumeDraft: (threadId: string, draft: ComposerDraft) => void;
  queueForNextTurn?: boolean;
  expectedTurnId?: string | null;
}) {
  if (submissionGate.pendingAttempt !== attempt) {
    throw new Error("Thread message submission attempt is not active.");
  }

  const { draft } = attempt;
  let accepted = false;
  try {
    const files = draft.files?.length ? await readComposerFiles(draft.files) : undefined;
    const response = await sendMessage(
      buildSendMessagePayload({
        draft,
        thread,
        threadId,
        files,
        queueForNextTurn,
        expectedTurnId,
      }),
    );
    submissionGate.acceptedDrafts.add(draft);
    accepted = true;
    submissionGate.pendingAttempt = null;
    if (response.turn) {
      applyTurn(threadId, response.turn);
    }
    consumeDraft(threadId, draft);
    return true;
  } catch (error) {
    if (!accepted && submissionGate.pendingAttempt === attempt) {
      submissionGate.pendingAttempt = null;
    }
    throw error;
  }
}
