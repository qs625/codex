import type { ConfigReadResponse, ForcedLoginMethod } from "../types";

export function resolveForcedLoginMethod(
  response: ConfigReadResponse,
): ForcedLoginMethod | null {
  const value = response.config.forced_login_method;
  return value === "chatgpt" || value === "api" ? value : null;
}
