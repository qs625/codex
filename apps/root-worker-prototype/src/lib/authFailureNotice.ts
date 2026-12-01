import type { AuthFailure } from "../types";

// Session-scoped dismissal: the notice must not reappear for the same permanent
// failure once dismissed, but a different reason (or a fresh failure after a
// successful re-login) must surface again. This is intentionally not persisted
// beyond the session.
const DISMISSED_REASON_STORAGE_KEY = "auth-failure-dismissed-reason";

type StorageLike = Pick<Storage, "getItem" | "setItem" | "removeItem">;

export function readDismissedAuthFailureReason(
  storage: StorageLike | null,
): string | null {
  if (!storage) {
    return null;
  }
  try {
    const reason = storage.getItem(DISMISSED_REASON_STORAGE_KEY);
    return reason && reason.length > 0 ? reason : null;
  } catch {
    return null;
  }
}

export function dismissAuthFailureNotice(
  failure: AuthFailure,
  storage: StorageLike | null,
): string {
  if (storage) {
    try {
      storage.setItem(DISMISSED_REASON_STORAGE_KEY, failure.reason);
    } catch {
      // Dismissal is best-effort; the notice still hides for this render.
    }
  }
  return failure.reason;
}

export function clearDismissedAuthFailureReason(
  storage: StorageLike | null,
): null {
  if (storage) {
    try {
      storage.removeItem(DISMISSED_REASON_STORAGE_KEY);
    } catch {
      // Best-effort, see above.
    }
  }
  return null;
}

// A notice is shown whenever a permanent failure exists and its reason is not
// the one the user already dismissed. A changed reason re-surfaces it.
export function isAuthFailureNoticeVisible(
  failure: AuthFailure | null | undefined,
  dismissedReason: string | null,
): failure is AuthFailure {
  return Boolean(failure) && failure!.reason !== dismissedReason;
}
