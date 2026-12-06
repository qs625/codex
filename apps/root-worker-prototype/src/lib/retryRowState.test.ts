import test from "node:test";
import assert from "node:assert/strict";

import type { RetryRowState } from "../components/RetryStatusCard";
import type { AppServerRetryAttemptNotification } from "../types";
import { applyRetryAttempt } from "./retryRowState";

function attempt(
  overrides: Partial<AppServerRetryAttemptNotification> = {},
): AppServerRetryAttemptNotification {
  return {
    threadId: "t1",
    turnId: "turn-1",
    attempt: 3,
    delayMs: 5000,
    nextAttemptAtMs: 1_000_000,
    source: "backoff",
    baseDelayMs: 1000,
    maxDelayMs: 60_000,
    ...overrides,
  };
}

test("first retry inserts a waiting row anchored to the passed cell", () => {
  const next = applyRetryAttempt({}, attempt(), "cell-9");
  const row = next.t1!;
  assert.equal(row.phase, "waiting");
  assert.equal(row.attempt, 3);
  assert.equal(row.anchorCellId, "cell-9");
  // startedAt is derived from the first failure (next attempt minus the delay).
  assert.equal(row.startedAtMs, 1_000_000 - 5000);
  assert.equal(row.endedAtMs, null);
});

test("request scope is carried into the row; absent defaults to stream", () => {
  const requestRow = applyRetryAttempt({}, attempt({ scope: "request" }), "cell-9").t1!;
  assert.equal(requestRow.scope, "request");
  const defaultRow = applyRetryAttempt({}, attempt(), "cell-9").t1!;
  assert.equal(defaultRow.scope, "stream");
});

test("subsequent attempts of the same turn keep the original anchor and start", () => {
  const first = applyRetryAttempt({}, attempt(), "cell-9");
  const second = applyRetryAttempt(
    first,
    attempt({ attempt: 4, nextAttemptAtMs: 2_000_000, delayMs: 8000 }),
    "cell-other",
  );
  const row = second.t1!;
  assert.equal(row.attempt, 4);
  assert.equal(row.anchorCellId, "cell-9");
  assert.equal(row.startedAtMs, 1_000_000 - 5000);
});

test("a retry fact during stopping updates facts but keeps the stopping phase", () => {
  const current: Record<string, RetryRowState> = {
    t1: {
      phase: "stopping",
      attempt: 3,
      turnId: "turn-1",
      nextAttemptAtMs: 1_000_000,
      anchorCellId: "cell-9",
      startedAtMs: 990_000,
    },
  };
  const next = applyRetryAttempt(
    current,
    attempt({ attempt: 4, nextAttemptAtMs: 1_100_000 }),
    "cell-x",
  );
  const row = next.t1!;
  assert.equal(row.phase, "stopping");
  assert.equal(row.attempt, 4);
  assert.equal(row.nextAttemptAtMs, 1_100_000);
  assert.equal(row.anchorCellId, "cell-9");
});

for (const phase of ["settled", "exhausted", "interrupted"] as const) {
  test(`a late retry fact does not revive a terminal ${phase} row`, () => {
    const current: Record<string, RetryRowState> = {
      t1: {
        phase,
        attempt: 3,
        turnId: "turn-1",
        anchorCellId: "cell-9",
        startedAtMs: 990_000,
        endedAtMs: 1_050_000,
      },
    };
    const next = applyRetryAttempt(current, attempt(), "cell-x");
    assert.equal(next, current);
  });
}
