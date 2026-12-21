// Shared cloud sign-in request for the account card and the cloud thread
// status bar. Only the desktop bridge call and its error mapping live here;
// callers keep their own pending state, cancellation and auth-store updates.

import { configT } from "../i18n/catalogs/config";

export function cloudLoginErrorMessage(code: string | undefined): string {
  switch (code) {
    case "timeout":
      return configT("accountErrorTimeout");
    case "state_mismatch":
      return configT("accountErrorStateMismatch");
    case "open_failed":
      return configT("accountErrorOpenFailed");
    case "not_configured":
      return configT("accountErrorNotConfigured");
    case "write_failed":
      return configT("accountErrorWriteFailed");
    default:
      return configT("accountErrorGeneric");
  }
}

export type CloudLoginOutcome =
  | { ok: true; username: string | null }
  | { ok: false; message: string };

/// Opens the browser sign-in flow through the desktop bridge. Missing bridge,
/// typed failure codes and unexpected throws all resolve to a localized
/// message instead of a raw error.
export async function requestCloudLogin(): Promise<CloudLoginOutcome> {
  const bridge =
    typeof window === "undefined" ? undefined : window.codexDesktop;
  if (!bridge?.cloudLogin) {
    return { ok: false, message: cloudLoginErrorMessage("not_configured") };
  }
  try {
    const result = await bridge.cloudLogin();
    if (result?.ok) {
      return { ok: true, username: result.username?.trim() || null };
    }
    return { ok: false, message: cloudLoginErrorMessage(result?.code) };
  } catch {
    return { ok: false, message: cloudLoginErrorMessage(undefined) };
  }
}
