export function toErrorMessage(error: unknown) {
  if (error instanceof Error) {
    return unwrapIpcErrorMessage(error.message);
  }
  return String(error);
}

/// Electron wraps main-process rejections as
/// `Error invoking remote method 'codex:createThread': Error: <message>`.
/// The renderer shows the message to the user, so strip only that transport
/// envelope and keep the underlying typed diagnostic (e.g. agent path conflict).
function unwrapIpcErrorMessage(message: string) {
  return message
    .replace(/^Error invoking remote method '[^']*':\s*/i, "")
    .replace(/^Error:\s*/i, "")
    .trim();
}

// Renderer-local identity: diagnostics remain stable while presentation can reproject.
// This object never crosses IPC or enters durable Thread state.
export class UiError extends Error {
  constructor(message: string, readonly displayMessage: () => string) {
    super(message);
    this.name = "UiError";
  }
}

export function displayUiError(error: unknown) {
  return error instanceof UiError ? error.displayMessage() : toErrorMessage(error);
}

/// Exhaustiveness guard for discriminated unions: reaching it means a new
/// variant was added without handling it. `label` keeps the diagnostic
/// specific to the caller (e.g. "structured context variant").
export function assertNever(value: never, label = "value"): never {
  throw new Error(`Unhandled ${label}: ${JSON.stringify(value)}`);
}

export function isThreadNotFoundError(message: string) {
  return /thread\s+[0-9a-f-]+\s+not found/i.test(message);
}

// Renderer-local browser storage access: absent window (SSR/tests) and blocked
// localStorage getters (privacy mode / sandbox) both resolve to null.
export function readBrowserLocalStorage(): Storage | null {
  if (typeof window === "undefined") {
    return null;
  }
  try {
    return window.localStorage;
  } catch {
    return null;
  }
}

export function stringOrNull(value: unknown): string | null {
  return typeof value === "string" && value.trim().length > 0
    ? value.trim()
    : null;
}

export function isRecord(value: unknown): value is Record<string, unknown> {
  return typeof value === "object" && value !== null && !Array.isArray(value);
}

export function numberOrNull(value: unknown) {
  return typeof value === "number" && Number.isFinite(value) ? value : null;
}

export function objectOrNull(value: unknown): Record<string, unknown> | null {
  return value && typeof value === "object" && !Array.isArray(value)
    ? (value as Record<string, unknown>)
    : null;
}

export function text(value: unknown): string {
  return typeof value === "string" ? value.trim() : "";
}

export function normalizeStatusToken(status: string): string {
  return status.trim().toLowerCase().replace(/[_-]/g, "");
}

export function formatCompactTokenCount(value: number): string {
  if (value >= 1_000_000) {
    return `${Math.round((value / 1_000_000) * 10) / 10}M`;
  }
  if (value >= 1_000) {
    return `${Math.round(value / 100) / 10}K`;
  }
  return String(value);
}

/// Compact token count for display hints: missing/non-positive values render
/// as "0" instead of "undefined" so catalog rows without a default stay legible.
export function formatTokenCount(value: number | null | undefined): string {
  if (!value || value <= 0) {
    return "0";
  }
  return formatCompactTokenCount(value);
}

/** Byte size label shared by preview metadata and Init Context section tabs. */
export function formatByteSize(bytes: number) {
  if (!Number.isFinite(bytes) || bytes <= 0) {
    return "0 B";
  }
  const units = ["B", "KB", "MB", "GB"];
  let value = bytes;
  let unitIndex = 0;
  while (value >= 1024 && unitIndex < units.length - 1) {
    value /= 1024;
    unitIndex += 1;
  }
  return `${value < 10 && unitIndex > 0 ? value.toFixed(1) : Math.round(value)} ${units[unitIndex]}`;
}
