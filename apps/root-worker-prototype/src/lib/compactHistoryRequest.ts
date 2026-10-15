export function advanceCompactHistoryRequestToken(
  requestTokens: ReadonlyMap<string, number>,
  requestKey: string,
) {
  return (requestTokens.get(requestKey) ?? 0) + 1;
}

export async function readCurrentCompactHistory<T>(
  read: () => Promise<T>,
  isCurrent: () => boolean,
): Promise<
  { status: "current"; value: T } | { status: "stale"; value?: undefined }
> {
  try {
    const value = await read();
    return isCurrent() ? { status: "current", value } : { status: "stale" };
  } catch (error) {
    if (!isCurrent()) {
      return { status: "stale" };
    }
    throw error;
  }
}

export function isCompactHistoryViewForConversation(
  viewThreadId: string | undefined,
  viewCompactId: string | undefined,
  conversationKey: string | null | undefined,
  compactId: string,
) {
  return viewThreadId === conversationKey && viewCompactId === compactId;
}
