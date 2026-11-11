import type { VoiceCaptureStatus } from "../types";
import "../i18n/catalogs/composer";
import { getTranslator } from "../i18n";

export type ActiveVoiceSession = {
  threadId: string;
  status: VoiceCaptureStatus;
};

type PendingVoiceStop = {
  nextSession: ActiveVoiceSession;
  nextStatus: VoiceCaptureStatus;
  nextMessage: string | null;
};

export function isVoiceCaptureToggleDisabled({
  selectedThreadId,
  isSending,
  isStoppingTurn,
}: {
  selectedThreadId: string | null;
  isSending: boolean;
  isStoppingTurn: boolean;
}) {
  return !selectedThreadId || isSending || isStoppingTurn;
}

export function beginVoiceCaptureStop(
  threadId: string | null | undefined,
  silent: boolean,
): PendingVoiceStop | null {
  if (!threadId) {
    return null;
  }

  return {
    nextSession: {
      threadId,
      status: "stopping",
    },
    nextStatus: "stopping",
    nextMessage: silent ? null : getTranslator("composer")("voiceStopping"),
  };
}
