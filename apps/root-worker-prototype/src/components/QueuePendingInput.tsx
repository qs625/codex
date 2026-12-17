import { useEffect, useMemo, useRef, useState } from "react";

import "../i18n/catalogs/composer";
import { useI18n } from "../i18n/react";
import type { ThreadPendingInput } from "../types";

/// Maximum visible rows before collapsing into the "N more waiting" line.
const VISIBLE_ROWS = 3;
/// Below this age the row shows `now`/`12s` and refreshes every second.
const MINUTE_MS = 60_000;
/// Fixed height of the inline queue block, derived from the single-line metrics
/// in styles.css so the virtual list can reserve the right space before the row
/// mounts. Keep these in sync with the queue-pending rules.
const QUEUE_BLOCK_VERTICAL_CHROME_PX = 40;
const QUEUE_ROW_STEP_PX = 21;
const QUEUE_MORE_HEIGHT_PX = 23;

/// Order queued rows by enqueue time, preserving backend order for ties.
export function orderQueuedInputItems(
  items: ThreadPendingInput["items"],
): ThreadPendingInput["items"] {
  return items
    .map((item, index) => ({ item, index }))
    .sort((left, right) => {
      const leftMs = Number.isFinite(left.item.queuedAtMs)
        ? left.item.queuedAtMs
        : Number.POSITIVE_INFINITY;
      const rightMs = Number.isFinite(right.item.queuedAtMs)
        ? right.item.queuedAtMs
        : Number.POSITIVE_INFINITY;
      return leftMs === rightMs ? left.index - right.index : leftMs - rightMs;
    })
    .map(({ item }) => item);
}

/// Estimated height of the queue block for the virtual list's extra-row slot.
export function estimateQueuePendingInputHeight(
  pending: ThreadPendingInput | null | undefined,
): number {
  const items = pending?.items ?? [];
  const count = pending?.count ?? 0;
  if (count === 0 || items.length === 0) {
    return 0;
  }
  const visibleCount = Math.min(items.length, VISIBLE_ROWS);
  const remaining = count - visibleCount;
  return (
    QUEUE_BLOCK_VERTICAL_CHROME_PX +
    visibleCount * QUEUE_ROW_STEP_PX +
    (remaining > 0 ? QUEUE_MORE_HEIGHT_PX : 0)
  );
}

/// Relative queue age: `now` under 10s, `Ns` under a minute, then `Nm`.
/// Purely presentational; the queued timestamp itself is backend-owned.
export function formatQueuedAge(ageMs: number, nowLabel = "now"): string {
  const totalSeconds = Math.max(0, Math.floor(ageMs / 1000));
  if (totalSeconds < 10) {
    return nowLabel;
  }
  if (totalSeconds < 60) {
    return `${totalSeconds}s`;
  }
  return `${Math.floor(totalSeconds / 60)}m`;
}

/// Ticks once per second while any row is still in the sub-minute band, then
/// once per minute. Never polls the backend; it only re-renders relative time.
function useQueueClock(items: ThreadPendingInput["items"]): number {
  const [now, setNow] = useState(() => Date.now());
  const subMinute = items.some((item) => now - item.queuedAtMs < MINUTE_MS);
  useEffect(() => {
    if (items.length === 0) {
      return;
    }
    const intervalMs = subMinute ? 1_000 : 60_000;
    const id = window.setInterval(() => setNow(Date.now()), intervalMs);
    return () => window.clearInterval(id);
  }, [items.length, subMinute]);
  return now;
}

/// Read-only projection of user input still waiting for the next turn.
///
/// Rendered inside the conversation flow through the virtual list's extra-row
/// slot. It never owns a control: no cancel, edit, reorder, or send-now action,
/// and no focusable node, so the keyboard Tab order is unchanged.
export function QueuePendingInput({
  pending,
}: {
  pending: ThreadPendingInput | null | undefined;
}) {
  const { t } = useI18n("composer");
  const items = useMemo(
    () => orderQueuedInputItems(pending?.items ?? []),
    [pending?.items],
  );
  const count = pending?.count ?? 0;
  const now = useQueueClock(items);

  // Announce only when the count changes. Relative-time ticks must stay silent.
  const [announcedCount, setAnnouncedCount] = useState(count);
  const countRef = useRef(count);
  countRef.current = count;
  useEffect(() => {
    setAnnouncedCount(countRef.current);
  }, [count]);

  if (count === 0 || items.length === 0) {
    return null;
  }

  const visible = items.slice(0, VISIBLE_ROWS);
  const remaining = count - visible.length;

  return (
    <section className="queue-pending" aria-labelledby="queue-pending-title">
      <div className="queue-pending__header">
        <span id="queue-pending-title" className="queue-pending__title">
          {t("queuedInputTitle")}
          <span className="queue-pending__count">{count}</span>
        </span>
        <span className="queue-pending__order">{t("queuedInputOrder")}</span>
      </div>
      <ol className="queue-pending__list" role="list">
        {visible.map((item, index) => (
          <li key={item.id} className="queue-pending__item" role="listitem">
            <span className="queue-pending__ordinal">{index + 1}</span>
            <span className="queue-pending__preview">{item.preview}</span>
            <span className="queue-pending__age" aria-hidden="true">
              {formatQueuedAge(now - item.queuedAtMs, t("queuedInputNow"))}
            </span>
          </li>
        ))}
      </ol>
      {remaining > 0 ? (
        <div className="queue-pending__more">
          {t("queuedInputMore", { count: remaining })}
        </div>
      ) : null}
      <span className="sr-only" role="status" aria-live="polite" aria-atomic="true">
        {t("queuedInputStatus", { count: announcedCount })}
      </span>
    </section>
  );
}
