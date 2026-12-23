import type { NotificationEnvelope } from "../types";

/**
 * Whether the Host is actively recovering the app-server child after an
 * unexpected exit. This is distinct from a Runtime Capsule restart and from a
 * terminal disconnect, so the UI can say "recovering" instead of "offline".
 */
export function isAppServerRecovering(
  status: NotificationEnvelope["status"],
): boolean {
  return status?.restarting === true && status?.connected !== true;
}
