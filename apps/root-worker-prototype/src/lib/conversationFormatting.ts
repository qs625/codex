import { getTranslator } from "../i18n";
import "../i18n/catalogs/conversation";

/** Presentation only: callers retain the original status for control flow. */
export function formatToolStatusLabel(status: string | null | undefined): string {
  const labels = {
    running: "commandRunning", inprogress: "commandRunning", in_progress: "commandRunning",
    completed: "statusCompleted", success: "statusCompleted", succeeded: "statusCompleted",
    failed: "statusFailed", error: "statusFailed", errored: "statusFailed",
    pending: "statusPending", queued: "statusQueued", started: "statusStarted",
    cancelled: "statusCancelled", canceled: "statusCancelled", aborted: "statusAborted",
    timed_out: "statusTimedOut", unknown: "statusUnknown",
  } as const;
  const normalized = status?.trim().toLowerCase() ?? "";
  const key = Object.hasOwn(labels, normalized) ? labels[normalized as keyof typeof labels] : null;
  return key ? getTranslator("conversation")(key) : status ?? getTranslator("conversation")("statusUnknown");
}

export function formatResponseItemDetails(sections: Array<[string, unknown]>) {
  return sections
    .filter(
      ([, value]) => value !== null && value !== undefined && value !== "",
    )
    .map(([label, value]) => `${label}\n${safeJson(value)}`)
    .join("\n\n");
}

export function safeJson(value: unknown) {
  if (typeof value === "string") {
    return value;
  }

  try {
    return JSON.stringify(value, null, 2);
  } catch {
    return String(value);
  }
}

export function formatSecondsDuration(totalSeconds: number) {
  if (!Number.isFinite(totalSeconds) || totalSeconds <= 0) {
    return getTranslator("conversation")("durationSeconds", { value: 0 });
  }

  const totalMilliseconds = Math.round(totalSeconds * 1000);
  return formatMillisecondsDuration(totalMilliseconds);
}

export function formatMillisecondsDuration(totalMilliseconds: number) {
  const t = getTranslator("conversation");
  if (!Number.isFinite(totalMilliseconds) || totalMilliseconds <= 0) {
    return t("durationMs", { value: 0 });
  }

  if (totalMilliseconds < 1000) {
    return t("durationMs", { value: Math.round(totalMilliseconds) });
  }

  const roundedSeconds = Math.round(totalMilliseconds / 1000);
  if (roundedSeconds >= 60) {
    const minutes = Math.floor(roundedSeconds / 60);
    const remainingSeconds = roundedSeconds % 60;
    if (remainingSeconds === 0) {
      return t("durationMinutes", { value: minutes });
    }
    return t("durationMinutesSeconds", { minutes, seconds: remainingSeconds });
  }

  const seconds = totalMilliseconds / 1000;
  return t("durationSeconds", { value: formatDurationNumber(seconds) });
}

function formatDurationNumber(value: number) {
  if (Number.isInteger(value)) {
    return value.toString();
  }
  return value.toFixed(2).replace(/\.?0+$/u, "");
}

export function previewInlineText(value: unknown, maxChars: number) {
  const text = stringOrNull(value)?.replace(/\s+/g, " ") ?? null;
  if (!text) {
    return null;
  }
  const chars = Array.from(text);
  return chars.length > maxChars
    ? `${chars.slice(0, maxChars).join("").trimEnd()}…`
    : text;
}

export function stringOrNull(value: unknown) {
  return typeof value === "string" && value.trim().length > 0
    ? value.trim()
    : null;
}

export function numberOrNull(value: unknown) {
  return typeof value === "number" && Number.isFinite(value) ? value : null;
}

export function objectOrNull(value: unknown): Record<string, unknown> | null {
  return value && typeof value === "object" && !Array.isArray(value)
    ? (value as Record<string, unknown>)
    : null;
}

export function stringOrFallback(value: unknown, fallback: string) {
  return stringOrNull(value) ?? fallback;
}
