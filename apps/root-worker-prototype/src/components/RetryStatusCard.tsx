import { useEffect, useState } from "react";

import type { AppServerRetryAttemptNotification } from "../types";

/// Visual phase of the inline retry row. `waiting`/`cancelFailed` still own a
/// live countdown; once that countdown elapses they collapse into the
/// `inflight` presentation. The rest are terminal-ish display states.
export type RetryRowPhase =
  | "waiting"
  | "stopping"
  | "interrupted"
  | "cancelFailed"
  | "settled"
  | "exhausted";

/// Where the retry row was inserted: the last conversation cell and the last
/// entry of that cell at retry time. The entry id matters because the cell can
/// keep absorbing later entries (consecutive tools of one turn merge into the
/// cell that already exists), so the cell alone cannot mark the insertion point.
///
/// `turnId` is the retrying turn, used only as an order-verified fallback when
/// the anchored entry/cell no longer exists in the projected cells (for example
/// after a history compaction). It lets the row land after the last cell of the
/// turn that was retrying instead of jumping to the very bottom of the thread.
///
/// `compactId` is the latest visible compaction cell id at retry time. When it
/// differs from the current one, a compaction happened *after* the retry: the
/// anchored entries were pruned from the projection, and the retry row belongs
/// right before the newest compact boundary rather than at the transcript tail.
/// `undefined` means unknown (the thread was not selected at retry time).
export type RetryRowAnchor = {
  cellId: string;
  entryId: string;
  turnId?: string | null;
  compactId?: string | null;
};

/// Session-only state for the inline retry row. `attempt`/`limit`/`source`
/// describe the retry fact; `nextAttemptAtMs` drives the countdown; the span
/// (`startedAtMs`→`endedAtMs`) is captured when the turn settles so the
/// recovered/exhausted row can show how long the retry took. `anchor` is the
/// last cell/entry at retry time — the row is inserted right after it so it
/// stays between the pre-retry item and any recovered content.
export type RetryRowState = {
  phase: RetryRowPhase;
  attempt: number;
  turnId?: string | null;
  limit?: number | null;
  source?: "backoff" | "retryAfter";
  /** `request` = transport retry before the stream started; `stream` = retry after it started. */
  scope?: "request" | "stream";
  nextAttemptAtMs?: number | null;
  startedAtMs?: number | null;
  endedAtMs?: number | null;
  /** Wall clock when the user pressed Stop, shown in the `stopping` phase. */
  stoppingAtMs?: number | null;
  /** Insertion point captured when the retry started (see `applyRetryAttempt`). */
  anchor?: RetryRowAnchor | null;
};

/// Fixed height of the single-line retry row (matches the 19px design line
/// height). Kept in sync with `.conversation-extra-row` in styles.css.
export const RETRY_ROW_HEIGHT = 19;

/// Format the remaining wait. Contract: `<=60s` seconds (`8s`), `>60s` `m:ss`
/// (`4:38`), `>=1h` `h:mm:ss` (`1:02:15`). Negative/zero collapses to `0s`.
export function formatRetryRemaining(remainingMs: number): string {
  const totalSeconds = Math.max(0, Math.ceil(remainingMs / 1000));
  if (totalSeconds < 60) {
    return `${totalSeconds}s`;
  }
  const hours = Math.floor(totalSeconds / 3600);
  const minutes = Math.floor((totalSeconds % 3600) / 60);
  const seconds = totalSeconds % 60;
  if (hours > 0) {
    return `${hours}:${String(minutes).padStart(2, "0")}:${String(seconds).padStart(2, "0")}`;
  }
  return `${minutes}:${String(seconds).padStart(2, "0")}`;
}

/// `3` when there is no positive limit, `3/5` otherwise. Never fabricates a
/// total when the limit is absent or `0`.
export function formatRetryCount(
  attempt: number,
  limit: number | null | undefined,
): string {
  if (limit == null || limit <= 0) {
    return `${attempt}`;
  }
  return `${attempt}/${limit}`;
}

/// Retry-card lead text, scoped to the layer that scheduled the retry.
///
/// `request` retries happen before the stream exists (connect / first-byte),
/// so they read as "连接重试" and never imply partial response progress.
/// `stream` (and absent, for old senders) keeps the existing "重试" wording.
export function retryLead(
  scope: RetryRowState["scope"] | undefined,
  streamLead: string,
): string {
  return scope === "request" ? streamLead.replace("重试", "连接重试") : streamLead;
}

function pad2(value: number): string {
  return String(value).padStart(2, "0");
}

/// 24-hour `HH:MM` local clock, matching the item timestamps in the transcript.
export function formatRetryClock(epochMs: number): string {
  const date = new Date(epochMs);
  return `${pad2(date.getHours())}:${pad2(date.getMinutes())}`;
}

/// Remaining wait derived from the absolute `nextAttemptAtMs` so it stays
/// accurate across re-renders and tab switches. Re-anchoring to the full delay
/// on remount is deliberately avoided — the absolute target is authoritative.
function useRemainingMs(nextAttemptAtMs: number | null | undefined, active: boolean): number {
  const [now, setNow] = useState(() => Date.now());
  useEffect(() => {
    if (!active || nextAttemptAtMs == null) {
      return;
    }
    setNow(Date.now());
    const id = window.setInterval(() => setNow(Date.now()), 1000);
    return () => window.clearInterval(id);
  }, [active, nextAttemptAtMs]);
  if (nextAttemptAtMs == null) {
    return 0;
  }
  return Math.max(0, nextAttemptAtMs - now);
}

export type RetryRowModel = {
  /// Static prefix that is allowed to ellipsize first on narrow panels.
  prefix: string | null;
  /// Prefix of the dynamic portion, e.g. `重试 ` or `正在重试 · 第 `.
  lead: string;
  /// The emphasized number (`3` / `3/5`), colored per phase.
  count: string | null;
  /// Trailing text after the count, e.g. ` 次` or ` · `.
  tail: string | null;
  /// Countdown text (aria-hidden), e.g. `1:52 后`. Null when no countdown.
  countdown: string | null;
  /// Right-aligned clock/span text (aria-hidden).
  time: string | null;
  /// Tone used to color the count.
  tone: "backoff" | "retryAfter" | "cancelFailed" | "terminal" | "neutral";
  /// Static, non-ticking accessible text for the polite live region.
  accessible: string;
};

export function buildRetryRowModel(
  state: RetryRowState,
  remainingMs: number,
): RetryRowModel {
  const { phase, attempt, limit } = state;
  const source = state.source ?? "backoff";
  const count = formatRetryCount(attempt, limit);
  const remaining = formatRetryRemaining(remainingMs);

  if (phase === "stopping") {
    return {
      prefix: null,
      lead: retryLead(state.scope, "正在停止 · 第 "),
      count: `${attempt}`,
      tail: " 次重试",
      countdown: null,
      time:
        state.stoppingAtMs != null
          ? formatRetryClock(state.stoppingAtMs)
          : null,
      tone: "neutral",
      accessible: retryLead(state.scope, `正在停止，第 ${attempt} 次重试`),
    };
  }

  if (phase === "interrupted") {
    return {
      prefix: null,
      lead: retryLead(state.scope, "已中断 · 第 "),
      count: `${attempt}`,
      tail: " 次重试时停止",
      countdown: null,
      time: state.endedAtMs != null ? formatRetryClock(state.endedAtMs) : null,
      tone: "neutral",
      accessible: retryLead(state.scope, `已中断，第 ${attempt} 次重试时停止`),
    };
  }

  if (phase === "settled" || phase === "exhausted") {
    const recovered = phase === "settled";
    const span =
      state.startedAtMs != null && state.endedAtMs != null
        ? `${formatRetryClock(state.startedAtMs)} → ${formatRetryClock(state.endedAtMs)}`
        : null;
    return {
      prefix: null,
      lead: retryLead(state.scope, "重试 "),
      count: `${attempt}`,
      tail: recovered ? " 次后恢复" : " 次后失败",
      countdown: null,
      time: span,
      tone: "terminal",
      accessible: retryLead(
        state.scope,
        recovered ? `重试 ${attempt} 次后恢复` : `重试 ${attempt} 次后失败`,
      ),
    };
  }

  if (phase === "cancelFailed") {
    return {
      prefix: "停止失败 ·",
      lead: retryLead(state.scope, "重试 "),
      count,
      tail: " · ",
      countdown: `${remaining} 后`,
      time: state.nextAttemptAtMs != null ? formatRetryClock(state.nextAttemptAtMs) : null,
      tone: "cancelFailed",
      accessible: retryLead(
        state.scope,
        `停止失败，重试 ${attempt}${limit && limit > 0 ? `，上限 ${limit} 次` : ""}`,
      ),
    };
  }

  // phase === "waiting": either the local backoff or the server-requested wait.
  const retryAfter = source === "retryAfter";
  if (remainingMs <= 0) {
    // Countdown elapsed, attempt in flight: keep the attempt's clock (the same
    // `nextAttemptAt` the countdown was pointing at) but drop the countdown.
    return {
      prefix: null,
      lead: retryLead(state.scope, "正在重试 · 第 "),
      count: `${attempt}`,
      tail: " 次",
      countdown: null,
      time:
        state.nextAttemptAtMs != null
          ? formatRetryClock(state.nextAttemptAtMs)
          : null,
      tone: retryAfter ? "retryAfter" : "backoff",
      accessible: retryLead(state.scope, `正在重试，第 ${attempt} 次`),
    };
  }
  return {
    prefix: retryAfter ? "等待服务端 ·" : null,
    lead: retryLead(state.scope, "重试 "),
    count,
    tail: " · ",
    countdown: `${remaining} 后`,
    time: state.nextAttemptAtMs != null ? formatRetryClock(state.nextAttemptAtMs) : null,
    tone: retryAfter ? "retryAfter" : "backoff",
    accessible: retryLead(
      state.scope,
      retryAfter
        ? `等待服务端，第 ${attempt} 次${limit && limit > 0 ? `，上限 ${limit} 次` : ""}`
        : `重试中，第 ${attempt} 次${limit && limit > 0 ? `，上限 ${limit} 次` : ""}`,
    ),
  };
}

/// Inline single-line retry status. Rendered inside the conversation flow via
/// the virtual list's extra-row slot — never in the composer area. Purely a
/// status projection: it never owns a stop control (Stop stays in the composer).
export function RetryStatusCard({ state }: { state: RetryRowState }) {
  const countdownActive = state.phase === "waiting" || state.phase === "cancelFailed";
  const remainingMs = useRemainingMs(state.nextAttemptAtMs, countdownActive);
  const model = buildRetryRowModel(state, remainingMs);

  return (
    <div
      className="retry-inline"
      data-phase={state.phase}
      data-source={state.source ?? "backoff"}
      data-scope={state.scope ?? "stream"}
    >
      <span className="retry-inline__main" aria-hidden="true">
        {model.prefix ? (
          <span className="retry-inline__prefix">{model.prefix}</span>
        ) : null}
        <span className="retry-inline__dynamic">
          <span className="retry-inline__lead">{model.lead}</span>
          {model.count != null ? (
            <span className={`retry-inline__count is-${model.tone}`}>{model.count}</span>
          ) : null}
          {model.tail ? <span className="retry-inline__tail">{model.tail}</span> : null}
          {model.countdown ? (
            <span className="retry-inline__countdown">{model.countdown}</span>
          ) : null}
        </span>
      </span>
      {model.time ? (
        <span className="retry-inline__time" aria-hidden="true">
          {model.time}
        </span>
      ) : null}
      <span className="sr-only" role="status" aria-live="polite">
        {model.accessible}
      </span>
    </div>
  );
}
