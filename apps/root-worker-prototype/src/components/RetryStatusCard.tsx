import { useEffect, useRef, useState } from "react";

import type { AppServerRetryAttemptNotification } from "../types";

/// Client-side lifecycle layered on top of the backend retry fact.
/// `waiting` is driven by the typed `retry/attempt` projection; the other
/// phases reflect the user's Stop request against the in-flight retry.
export type RetryCardPhase =
  | "waiting"
  | "stopping"
  | "interrupted"
  | "cancelFailed";

export type RetryCardState = {
  attempt: AppServerRetryAttemptNotification;
  phase: RetryCardPhase;
};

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

/// Attempt subtitle from the typed fact. Never asserts "unlimited forever":
/// absent/zero limit is `no retry limit`; a positive limit shows `retry n of N`,
/// with `· last attempt` on the final retry.
export function formatRetryAttemptLine(
  attempt: number,
  limit: number | null | undefined,
): string {
  if (limit == null || limit <= 0) {
    return "no retry limit";
  }
  const line = `retry ${attempt} of ${limit}`;
  return attempt >= limit ? `${line} · last attempt` : line;
}

/// Compact duration for the backoff span (`30s`, `10min`, `2h`).
function formatSpanDuration(ms: number): string {
  const totalSeconds = Math.max(0, Math.round(ms / 1000));
  if (totalSeconds < 60) {
    return `${totalSeconds}s`;
  }
  const totalMinutes = Math.round(totalSeconds / 60);
  if (totalMinutes < 60) {
    return `${totalMinutes}min`;
  }
  return `${Math.round(totalMinutes / 60)}h`;
}

/// Human phrasing of the provider-requested wait (`5 min`, `1 hour`).
function formatRetryAfterAsk(retryAfterMs: number): string {
  const totalSeconds = Math.max(0, Math.round(retryAfterMs / 1000));
  if (totalSeconds < 60) {
    return `${totalSeconds}s`;
  }
  const totalMinutes = Math.round(totalSeconds / 60);
  if (totalMinutes < 60) {
    return `${totalMinutes} min`;
  }
  const hours = Math.round(totalMinutes / 60);
  return `${hours} hour${hours === 1 ? "" : "s"}`;
}

/// Derive the remaining wait from the backend `nextAttemptAtMs` against the
/// local clock, so it stays accurate across re-renders and tab switches.
///
/// `delayMs` provides a clock-skew-tolerant floor: if the client clock is ahead
/// of the backend clock, `nextAttemptAtMs - now` could be <= 0 the instant the
/// card mounts (hiding it immediately). Anchoring to `delayMs - elapsed` since
/// mount keeps the card visible for the real planned wait in that case.
function useRemainingMs(
  nextAttemptAtMs: number,
  delayMs: number,
  active: boolean,
): number {
  const [now, setNow] = useState(() => Date.now());
  const mountedAtRef = useRef(Date.now());
  useEffect(() => {
    if (!active) {
      return;
    }
    mountedAtRef.current = Date.now();
    setNow(Date.now());
    const id = window.setInterval(() => setNow(Date.now()), 1000);
    return () => window.clearInterval(id);
  }, [active, nextAttemptAtMs]);
  const wallClock = nextAttemptAtMs - now;
  const sinceMount = delayMs - (now - mountedAtRef.current);
  return Math.max(0, Math.max(wallClock, sinceMount));
}

/// Retry status card. Purely a status projection: it never owns a stop control
/// (Stop stays in the composer). It renders between the transcript and the
/// composer, keyed to the active turn.
export function RetryStatusCard({ state }: { state: RetryCardState }) {
  const { attempt, phase } = state;
  const isRetryAfter = attempt.source === "retryAfter";
  // The countdown keeps running while the backend is still waiting, including
  // after a failed Stop (the retry continues). It stops once we are Stopping or
  // have reached the Interrupted terminal state.
  const countdownActive = phase === "waiting" || phase === "cancelFailed";
  const remainingMs = useRemainingMs(
    attempt.nextAttemptAtMs,
    attempt.delayMs,
    countdownActive,
  );
  const waitOver = remainingMs <= 0;

  // While waiting, once the planned wait elapses the next attempt is in flight
  // and the card no longer has anything to count down. Hide it so a successful
  // attempt leaves no stale card (story 9); a further failure re-emits
  // `retry/attempt` and the card reappears. Non-waiting phases persist.
  if (phase === "waiting" && waitOver) {
    return null;
  }

  const toneClass =
    phase === "interrupted"
      ? "is-stopped"
      : phase === "cancelFailed"
        ? "is-cancel-failed"
        : isRetryAfter
          ? "is-retry-after"
          : "is-backoff";

  // The dot carries the *activity* color independently of the card tone:
  // gray once we are no longer actively waiting (Stopping / Interrupted),
  // otherwise the wait source color (orange backoff / teal Retry-After). A
  // failed Stop keeps the orange dot on a red card because the retry continues.
  const dotMuted = phase === "stopping" || phase === "interrupted";
  const dotClass = dotMuted
    ? "is-muted"
    : isRetryAfter
      ? "is-retry-after"
      : "is-backoff";

  const title =
    phase === "interrupted"
      ? "Interrupted"
      : phase === "cancelFailed"
        ? "Couldn't stop the turn"
        : phase === "stopping"
          ? "Stopping…"
          : isRetryAfter
            ? "Waiting for the provider"
            : `Retrying · attempt ${attempt.attempt}`;

  const subtitle =
    phase === "interrupted"
      ? `Cancelled during retry attempt ${attempt.attempt}. Draft preserved.`
      : phase === "cancelFailed"
        ? `Retry attempt ${attempt.attempt} continues. Stop is available again.`
        : phase === "stopping"
          ? `Cancelling retry attempt ${attempt.attempt}.`
          : isRetryAfter
            ? `Server asked to wait ${formatRetryAfterAsk(attempt.retryAfterMs ?? attempt.delayMs)} · Retry-After takes priority over the 10min cap`
            : `Backoff ${formatSpanDuration(attempt.baseDelayMs)} → ${formatSpanDuration(attempt.maxDelayMs)} · ${formatRetryAttemptLine(attempt.attempt, attempt.limit)}`;

  return (
    <div
      className={`retry-status-card ${toneClass}`}
      role="status"
      aria-live="polite"
      aria-atomic="true"
      data-phase={phase}
      data-source={attempt.source}
    >
      <div className="retry-status-card__head">
        <span className="retry-status-card__lead">
          <span
            className={`retry-status-card__dot ${dotClass}`}
            aria-hidden="true"
          />
          <span className="retry-status-card__title">{title}</span>
        </span>
        {countdownActive && !waitOver ? (
          <span className="retry-status-card__countdown" aria-hidden="true">
            {`Next attempt in ${formatRetryRemaining(remainingMs)}`}
          </span>
        ) : null}
      </div>
      <div className="retry-status-card__subtitle">{subtitle}</div>
    </div>
  );
}
