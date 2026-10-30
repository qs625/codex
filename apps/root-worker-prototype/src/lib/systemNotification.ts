import {
  getProjectThreadLabel,
  shouldNotifyProjectThreadCompleted,
} from "./thread";
import type { Thread } from "../types";

const PROJECT_THREAD_COMPLETED_TITLE = "Project thread completed";

export function maybeNotifyProjectThreadCompleted(
  thread: Thread | null,
  nextLifecycleStatus: Thread["lifecycleStatus"],
) {
  if (
    !thread ||
    !shouldNotifyProjectThreadCompleted(thread, nextLifecycleStatus)
  ) {
    return false;
  }

  notifyProjectThreadCompleted(thread);
  return true;
}

function notifyProjectThreadCompleted(thread: Thread) {
  try {
    const showSystemNotification = window.codexDesktop?.showSystemNotification;
    if (typeof showSystemNotification !== "function") {
      return;
    }
    void showSystemNotification(
      buildProjectThreadCompletedNotificationPayload(thread),
    ).catch(() => {
      // Desktop notifications are best-effort and must not break UI state.
    });
  } catch {
    // Some runtimes may not expose the Electron preload bridge.
  }
}

function buildProjectThreadCompletedNotificationPayload(thread: Thread) {
  return {
    title: PROJECT_THREAD_COMPLETED_TITLE,
    body: getProjectThreadLabel(thread),
  };
}
