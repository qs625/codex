export function removeRequestsByThread<T extends { threadId: string }>(
  current: Record<string, T>,
  threadIds: Iterable<string>,
): Record<string, T> {
  const threadIdSet = new Set(threadIds);
  const next = Object.fromEntries(
    Object.entries(current).filter(
      ([, request]) => !threadIdSet.has(request.threadId),
    ),
  ) as Record<string, T>;
  return Object.keys(next).length === Object.keys(current).length
    ? current
    : next;
}
