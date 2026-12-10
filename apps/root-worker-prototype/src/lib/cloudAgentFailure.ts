// Typed control-service failures mapped to localized copy keys.
//
// Kept free of React/DOM imports so both the console and catalog tests can use
// it without pulling the component (and its CSS) into a node test.

export type CloudAgentFailureCopyKey =
  | "errorNotConfigured"
  | "errorInvalidConfig"
  | "errorUnauthorized"
  | "errorSessionExpired";

const FAILURE_COPY: Record<string, CloudAgentFailureCopyKey> = {
  not_configured: "errorNotConfigured",
  invalid_config: "errorInvalidConfig",
  unauthorized: "errorUnauthorized",
  session_expired: "errorSessionExpired",
};

/// Returns the catalog key for a known code, or null so the caller falls back
/// to the backend message (new codes are never hidden).
export function cloudAgentFailureCopyKey(
  code: string | undefined,
): CloudAgentFailureCopyKey | null {
  if (!code) {
    return null;
  }
  return FAILURE_COPY[code] ?? null;
}
