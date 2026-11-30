import test from "node:test";
import assert from "node:assert/strict";
import React from "react";
import { renderToStaticMarkup } from "react-dom/server";

import {
  formatRetryAttemptLine,
  formatRetryRemaining,
  RetryStatusCard,
  type RetryCardPhase,
} from "./RetryStatusCard";
import type { AppServerRetryAttemptNotification } from "../types";

(globalThis as typeof globalThis & { React: typeof React }).React = React;

function makeAttempt(
  overrides: Partial<AppServerRetryAttemptNotification> = {},
): AppServerRetryAttemptNotification {
  return {
    threadId: "thread-1",
    turnId: "turn-1",
    attempt: 3,
    delayMs: 8_000,
    nextAttemptAtMs: Date.now() + 8_000,
    source: "backoff",
    baseDelayMs: 30_000,
    maxDelayMs: 600_000,
    retryAfterMs: null,
    limit: null,
    ...overrides,
  };
}

function render(attempt: AppServerRetryAttemptNotification, phase: RetryCardPhase) {
  return renderToStaticMarkup(
    <RetryStatusCard state={{ attempt, phase }} />,
  );
}

test("formatRetryRemaining uses seconds under a minute", () => {
  assert.equal(formatRetryRemaining(8_000), "8s");
  assert.equal(formatRetryRemaining(59_000), "59s");
  assert.equal(formatRetryRemaining(0), "0s");
  assert.equal(formatRetryRemaining(-500), "0s");
});

test("formatRetryRemaining uses m:ss above a minute", () => {
  assert.equal(formatRetryRemaining(60_000), "1:00");
  assert.equal(formatRetryRemaining(278_000), "4:38");
  assert.equal(formatRetryRemaining(492_000), "8:12");
  assert.equal(formatRetryRemaining(3_072_000), "51:12");
});

test("formatRetryRemaining uses h:mm:ss at an hour or more", () => {
  assert.equal(formatRetryRemaining(3_735_000), "1:02:15");
});

test("formatRetryAttemptLine covers the three limit states", () => {
  assert.equal(formatRetryAttemptLine(3, null), "no retry limit");
  assert.equal(formatRetryAttemptLine(3, undefined), "no retry limit");
  assert.equal(formatRetryAttemptLine(3, 0), "no retry limit");
  assert.equal(formatRetryAttemptLine(3, 5), "retry 3 of 5");
  assert.equal(formatRetryAttemptLine(5, 5), "retry 5 of 5 · last attempt");
});

test("waiting backoff card shows title, countdown, and backoff subtitle", () => {
  const html = render(makeAttempt(), "waiting");
  assert.match(html, /retry-status-card is-backoff/);
  assert.match(html, /Retrying · attempt 3/);
  assert.match(html, /Next attempt in \d+s/);
  assert.match(html, /Backoff 30s → 10min · no retry limit/);
  assert.match(html, /role="status"/);
  assert.match(html, /aria-live="polite"/);
  assert.match(html, /aria-atomic="true"/);
  // Countdown is visual only and must not be announced per second.
  assert.match(html, /retry-status-card__countdown" aria-hidden="true"/);
  // No stop control inside the card.
  assert.doesNotMatch(html, /<button/);
});

test("waiting card reflects a configured retry limit", () => {
  const html = render(makeAttempt({ attempt: 3, limit: 5 }), "waiting");
  assert.match(html, /retry 3 of 5/);
  assert.doesNotMatch(html, /last attempt/);
});

test("last attempt is announced without promising more retries", () => {
  const html = render(makeAttempt({ attempt: 5, limit: 5 }), "waiting");
  assert.match(html, /retry 5 of 5 · last attempt/);
});

test("retry-after card is teal and describes the server request", () => {
  const html = render(
    makeAttempt({
      source: "retryAfter",
      retryAfterMs: 300_000,
      delayMs: 300_000,
    }),
    "waiting",
  );
  assert.match(html, /retry-status-card is-retry-after/);
  assert.match(html, /Waiting for the provider/);
  assert.match(html, /retry-status-card__dot is-retry-after/);
  assert.match(
    html,
    /Server asked to wait 5 min · Retry-After takes priority over the 10min cap/,
  );
});

test("hour-scale retry-after uses hour wording", () => {
  const html = render(
    makeAttempt({
      source: "retryAfter",
      retryAfterMs: 3_600_000,
      delayMs: 3_600_000,
    }),
    "waiting",
  );
  assert.match(html, /Server asked to wait 1 hour/);
});

test("stopping card is not muted, uses a gray dot, and hides the countdown", () => {
  const html = render(makeAttempt(), "stopping");
  // Card keeps the backoff tone while the dot goes gray.
  assert.match(html, /retry-status-card is-backoff/);
  assert.match(html, /retry-status-card__dot is-muted/);
  assert.match(html, /Stopping…/);
  assert.match(html, /Cancelling retry attempt 3\./);
  assert.doesNotMatch(html, /Next attempt in/);
});

test("interrupted card is neutral, gray, and preserves the draft note", () => {
  const html = render(makeAttempt(), "interrupted");
  assert.match(html, /retry-status-card is-stopped/);
  assert.match(html, /retry-status-card__dot is-muted/);
  assert.match(html, /Interrupted/);
  assert.match(html, /Cancelled during retry attempt 3\. Draft preserved\./);
  assert.doesNotMatch(html, /Next attempt in/);
});

test("cancel-failed card is red, keeps the wait dot, and keeps counting", () => {
  const html = render(makeAttempt(), "cancelFailed");
  assert.match(html, /retry-status-card is-cancel-failed/);
  // The retry is still running, so the dot stays the wait-source color.
  assert.match(html, /retry-status-card__dot is-backoff/);
  // Static markup escapes the apostrophe (`Couldn&#x27;t`).
  assert.match(html, /Couldn(?:&#x27;|')t stop the turn/);
  assert.match(html, /Retry attempt 3 continues\. Stop is available again\./);
  assert.match(html, /Next attempt in/);
  // Still no in-card stop button; the composer Stop remains the only entry.
  assert.doesNotMatch(html, /<button/);
});

test("waiting card disappears once the planned wait elapses", () => {
  const html = render(
    makeAttempt({ nextAttemptAtMs: Date.now() - 1_000 }),
    "waiting",
  );
  assert.equal(html, "");
});
