/**
 * Per-thread "Stop request in flight" bookkeeping. Stop is tracked by thread
 * id (not a single global flag) so that stopping a turn on thread A never
 * disables the Stop button on thread B, and a `turn/completed` notification
 * for A clears A even while B is selected.
 *
 * Each helper returns the same Set when nothing changes so callers can pass it
 * straight to a React state updater and skip a re-render.
 */
export function addStoppingThreadId(
  current: Set<string>,
  threadId: string,
): Set<string> {
  if (current.has(threadId)) {
    return current;
  }
  const next = new Set(current);
  next.add(threadId);
  return next;
}

export function removeStoppingThreadId(
  current: Set<string>,
  threadId: string,
): Set<string> {
  if (!current.has(threadId)) {
    return current;
  }
  const next = new Set(current);
  next.delete(threadId);
  return next;
}

export function removeStoppingThreadIds(
  current: Set<string>,
  threadIds: Iterable<string>,
): Set<string> {
  let next: Set<string> | null = null;
  for (const threadId of threadIds) {
    if (!current.has(threadId)) {
      continue;
    }
    next ??= new Set(current);
    next.delete(threadId);
  }
  return next ?? current;
}
