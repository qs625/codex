import "../i18n/catalogs/conversation";
import { getTranslator } from "../i18n";
import type { PendingUserInputRequest, UserInputQuestion } from "../types";

export const USER_INPUT_NOTE_PREFIX = "user_note: ";

type RawQuestion = {
  id?: unknown;
  header?: unknown;
  question?: unknown;
  options?: unknown;
  isOther?: unknown;
  isSecret?: unknown;
};

type RawOption = { label?: unknown; description?: unknown };

function text(value: unknown): string {
  return typeof value === "string" ? value.trim() : "";
}

/**
 * Project one wire request into the renderer's typed prompt. Unknown or
 * malformed questions are dropped rather than guessed at; the main process
 * validates the same shape before sending, so this is defense in depth.
 */
export function normalizeUserInputRequest(payload: unknown): PendingUserInputRequest | null {
  if (!payload || typeof payload !== "object" || Array.isArray(payload)) {
    return null;
  }
  const record = payload as Record<string, unknown>;
  const requestId = text(record.requestId);
  const threadId = text(record.threadId);
  if (!requestId || !threadId || !Array.isArray(record.questions)) {
    return null;
  }
  const questions: UserInputQuestion[] = [];
  for (const raw of record.questions as RawQuestion[]) {
    if (!raw || typeof raw !== "object") continue;
    const id = text(raw.id);
    const header = text(raw.header);
    const question = text(raw.question);
    if (!id || !header || !question) continue;
    const rawOptions = Array.isArray(raw.options) ? (raw.options as RawOption[]) : [];
    const options = rawOptions
      .map((option) => ({
        label: text(option?.label),
        description: text(option?.description),
      }))
      .filter((option) => option.label.length > 0);
    questions.push({
      id,
      header,
      question,
      options,
      isOther: raw.isOther === true,
      isSecret: raw.isSecret === true,
    });
  }
  if (questions.length === 0) return null;
  return {
    requestId,
    threadId,
    questions,
    status: "pending",
    error: null,
  };
}

export type UserInputDraft = {
  selectedIndex: number | null;
  notes: string;
};

export function emptyDraft(): UserInputDraft {
  return { selectedIndex: null, notes: "" };
}

/**
 * Build the protocol answer payload for every question in the request.
 *
 * Mirrors the previous client semantics: an option question contributes the
 * selected label (or the synthetic "None of the above" choice when `isOther`
 * is set), and free-form text is appended as `user_note: <text>`. A free-form
 * question (no options) contributes only the note. Unanswered questions yield
 * an empty answer list rather than a guess.
 */
export function buildUserInputAnswers(
  request: PendingUserInputRequest,
  drafts: Record<string, UserInputDraft>,
  otherOptionLabel: string = getTranslator("conversation")("userInputOtherOption"),
): Record<string, { answers: string[] }> {
  const answers: Record<string, { answers: string[] }> = {};
  for (const question of request.questions) {
    const draft = drafts[question.id] ?? emptyDraft();
    const options = question.options ?? [];
    const labels = options.map((option) => option.label);
    if (question.isOther && options.length > 0) {
      labels.push(otherOptionLabel);
    }
    const list: string[] = [];
    if (options.length > 0 && draft.selectedIndex !== null) {
      const label = labels[draft.selectedIndex];
      if (label) list.push(label);
    }
    const notes = draft.notes.trim();
    if (notes) {
      list.push(`${USER_INPUT_NOTE_PREFIX}${notes}`);
    }
    answers[question.id] = { answers: list };
  }
  return answers;
}
