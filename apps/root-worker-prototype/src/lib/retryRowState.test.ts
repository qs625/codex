import test from "node:test";
import assert from "node:assert/strict";

import type { RetryRowState } from "../components/RetryStatusCard";
import type {
  AppServerRetryAttemptNotification,
  ConversationCell,
} from "../types";
import {
  applyRetryAttempt,
  isRetryWaitCountdownActive,
  placeRetryRowAfterAnchor,
  retryTailCellId,
  type RetryRowAnchor,
} from "./retryRowState";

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

const anchor: RetryRowAnchor = { cellId: "cell-9", entryId: "entry-9" };

function toolCell(id: string, entryIds: string[]): ConversationCell {
  return {
    id,
    kind: "tool",
    entries: entryIds.map((entryId) => ({
      id: entryId,
      kind: "tool" as const,
      author: "root",
      role: "system" as const,
      text: entryId,
      timestamp: "17:16",
      attachments: [],
    })),
  };
}

test("first retry inserts a waiting row anchored to the passed cell/entry", () => {
  const next = applyRetryAttempt({}, attempt(), anchor);
  const row = next.t1!;
  assert.equal(row.phase, "waiting");
  assert.equal(row.attempt, 3);
  assert.deepEqual(row.anchor, anchor);
  // startedAt is derived from the first failure (next attempt minus the delay).
  assert.equal(row.startedAtMs, 1_000_000 - 5000);
  assert.equal(row.endedAtMs, null);
});

test("request scope is carried into the row; absent defaults to stream", () => {
  const requestRow = applyRetryAttempt({}, attempt({ scope: "request" }), anchor).t1!;
  assert.equal(requestRow.scope, "request");
  const defaultRow = applyRetryAttempt({}, attempt(), anchor).t1!;
  assert.equal(defaultRow.scope, "stream");
});

test("subsequent attempts of the same turn keep the original anchor and start", () => {
  const first = applyRetryAttempt({}, attempt(), anchor);
  const second = applyRetryAttempt(
    first,
    attempt({ attempt: 4, nextAttemptAtMs: 2_000_000, delayMs: 8000 }),
    { cellId: "cell-other", entryId: "entry-other" },
  );
  const row = second.t1!;
  assert.equal(row.attempt, 4);
  assert.deepEqual(row.anchor, anchor);
  assert.equal(row.startedAtMs, 1_000_000 - 5000);
});

test("a retry fact during stopping updates facts but keeps the stopping phase", () => {
  const current: Record<string, RetryRowState> = {
    t1: {
      phase: "stopping",
      attempt: 3,
      turnId: "turn-1",
      nextAttemptAtMs: 1_000_000,
      anchor,
      startedAtMs: 990_000,
    },
  };
  const next = applyRetryAttempt(
    current,
    attempt({ attempt: 4, nextAttemptAtMs: 1_100_000 }),
    { cellId: "cell-x", entryId: "entry-x" },
  );
  const row = next.t1!;
  assert.equal(row.phase, "stopping");
  assert.equal(row.attempt, 4);
  assert.equal(row.nextAttemptAtMs, 1_100_000);
  assert.deepEqual(row.anchor, anchor);
});

for (const phase of ["settled", "exhausted", "interrupted"] as const) {
  test(`a late retry fact does not revive a terminal ${phase} row`, () => {
    const current: Record<string, RetryRowState> = {
      t1: {
        phase,
        attempt: 3,
        turnId: "turn-1",
        anchor,
        startedAtMs: 990_000,
        endedAtMs: 1_050_000,
      },
    };
    const next = applyRetryAttempt(current, attempt(), {
      cellId: "cell-x",
      entryId: "entry-x",
    });
    assert.equal(next, current);
  });
}

test("placement keeps the row after the anchor entry when the cell absorbs later entries", () => {
  const cells = [
    toolCell("turn-1", ["tool-a"]),
    toolCell("turn-2", ["tool-b", "tool-c", "tool-d"]),
  ];
  const placement = placeRetryRowAfterAnchor(cells, {
    cellId: "turn-2",
    entryId: "tool-c",
  });

  // The anchor cell is split at tool-c so the row lands between tool-c and
  // tool-d, not after the whole (grown) cell.
  assert.equal(placement.extraRowIndex, 1);
  assert.deepEqual(
    placement.cells.map((cell) => [cell.id, cell.entries.map((entry) => entry.id)]),
    [
      ["turn-1", ["tool-a"]],
      ["turn-2", ["tool-b", "tool-c"]],
      [retryTailCellId("turn-2"), ["tool-d"]],
    ],
  );
});

test("placement stays right after the cell when nothing new merged into it", () => {
  const cells = [
    toolCell("turn-1", ["tool-a"]),
    toolCell("turn-2", ["tool-b"]),
  ];
  const placement = placeRetryRowAfterAnchor(cells, {
    cellId: "turn-2",
    entryId: "tool-b",
  });
  assert.equal(placement.extraRowIndex, 1);
  assert.equal(placement.cells, cells);
});

test("placement never splits an activity-fold cell", () => {
  const fold: ConversationCell = {
    id: "activity-fold:t1",
    kind: "activityFold",
    entries: [
      ...toolCell("t1", ["tool-a"]).entries,
      ...toolCell("t2", ["tool-b"]).entries,
    ],
    activityFold: {
      cells: [toolCell("t1", ["tool-a"]), toolCell("t2", ["tool-b"])],
      inProgress: false,
    },
  };
  const cells = [fold];
  const placement = placeRetryRowAfterAnchor(cells, {
    cellId: "activity-fold:t1",
    entryId: "tool-a",
  });
  // The fold stays intact (no head/tail split) and the row lands after it.
  assert.equal(placement.extraRowIndex, 0);
  assert.equal(placement.cells, cells);
});

test("placement falls back to the anchor cell id, then to the tail", () => {
  const cells = [
    toolCell("turn-1", ["tool-a"]),
    toolCell("turn-2", ["tool-b"]),
  ];
  // Anchor entry was dropped (cell rebuilt), but the cell id is still present.
  assert.equal(
    placeRetryRowAfterAnchor(cells, { cellId: "turn-1", entryId: "gone" })
      .extraRowIndex,
    0,
  );
  // Neither entry nor cell present: end of transcript.
  assert.equal(
    placeRetryRowAfterAnchor(cells, { cellId: "gone", entryId: "gone" })
      .extraRowIndex,
    1,
  );
  // No anchor at all (e.g. retry started on an unselected thread): end.
  assert.equal(placeRetryRowAfterAnchor(cells, null).extraRowIndex, 1);
  assert.equal(placeRetryRowAfterAnchor([], null).extraRowIndex, null);
});

test("isRetryWaitCountdownActive is true only while a backoff countdown is live", () => {
  const now = 1_000_000;
  assert.equal(
    isRetryWaitCountdownActive(
      { phase: "waiting", attempt: 2, nextAttemptAtMs: now + 5_000 },
      now,
    ),
    true,
  );
  assert.equal(
    isRetryWaitCountdownActive(
      { phase: "cancelFailed", attempt: 2, nextAttemptAtMs: now + 5_000 },
      now,
    ),
    true,
  );
  // Countdown elapsed (attempt in flight / turn recovered): not a retry wait.
  assert.equal(
    isRetryWaitCountdownActive(
      { phase: "waiting", attempt: 2, nextAttemptAtMs: now },
      now,
    ),
    false,
  );
  assert.equal(
    isRetryWaitCountdownActive(
      { phase: "waiting", attempt: 2, nextAttemptAtMs: now - 1 },
      now,
    ),
    false,
  );
  assert.equal(
    isRetryWaitCountdownActive(
      { phase: "waiting", attempt: 2, nextAttemptAtMs: null },
      now,
    ),
    false,
  );
  // Terminal / stopping phases are never a wait.
  for (const phase of ["settled", "exhausted", "interrupted", "stopping"] as const) {
    assert.equal(
      isRetryWaitCountdownActive(
        { phase, attempt: 2, nextAttemptAtMs: now + 5_000 },
        now,
      ),
      false,
      phase,
    );
  }
  assert.equal(isRetryWaitCountdownActive(null, now), false);
  assert.equal(isRetryWaitCountdownActive(undefined, now), false);
});
