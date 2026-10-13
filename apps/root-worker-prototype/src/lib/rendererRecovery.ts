export function isSafeRendererRecoverySearch(search: string) {
  return new URLSearchParams(search).get("rendererRecovery") === "safe";
}

export function rendererRetryThreadIdFromSearch(search: string) {
  const threadId = new URLSearchParams(search).get("rendererRetryThreadId");
  return threadId?.slice(0, 240) || null;
}

export function pickRendererRetryThread<T extends { id: string }>(
  threads: T[],
  search: string,
) {
  const threadId = rendererRetryThreadIdFromSearch(search);
  return threadId
    ? (threads.find((thread) => thread.id === threadId) ?? null)
    : null;
}

export function rendererContextThreadId(
  search: string,
  selectedThreadId: string | null,
) {
  if (isSafeRendererRecoverySearch(search)) {
    return null;
  }
  return selectedThreadId ?? rendererRetryThreadIdFromSearch(search);
}
