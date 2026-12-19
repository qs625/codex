import test from "node:test";
import assert from "node:assert/strict";

import type { RetryRowState } from "../components/RetryStatusCard";
import type {
  AppServerRetryAttemptNotification,
  ConversationCell,
} from "../types";
import {
  applyRetryAttempt,
  clearRetryRowForThread,
  isRetryWaitCountdownActive,
  latestCompactCellId,
  placeRetryRowAfterAnchor,
  retryTailCellId,
  shouldAcceptRetryAttemptForActiveTurn,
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

function turnToolCell(
  id: string,
  turnId: string,
  entryIds: string[],
): ConversationCell {
  const cell = toolCell(id, entryIds);
  return {
    ...cell,
    entries: cell.entries.map((entry) => ({ ...entry, turnId })),
  };
}

function messageCell(
  id: string,
  turnId: string,
  role: "user" | "agent",
  text: string,
): ConversationCell {
  return {
    id,
    kind: "message",
    entries: [
      {
        id,
        turnId,
        kind: "message",
        author: role === "user" ? "You" : "Agent",
        role,
        text,
        timestamp: "17:16",
        attachments: [],
      },
    ],
  };
}

function activityFold(cells: ConversationCell[]): ConversationCell {
  return {
    id: `activity-fold:${cells[0]!.id}`,
    kind: "activityFold",
    entries: cells.flatMap((cell) => cell.entries),
    activityFold: { cells, inProgress: false },
  };
}

function compactCell(id: string): ConversationCell {
  return {
    id,
    kind: "compact",
    entries: [
      {
        id,
        kind: "compact",
        author: "root",
        role: "system",
        text: "Context compacted",
        timestamp: "13:57",
        attachments: [],
      },
    ],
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

test("placement cuts an activity-fold at the anchor entry into two consistent folds", () => {
  // The anchor landed on tool-a while the fold kept growing (tool-b arrived
  // later in the same turn). Keeping the whole fold before the row would drag
  // the row below content that arrived after the retry.
  const fold = activityFold([
    toolCell("t1", ["tool-a"]),
    toolCell("t2", ["tool-b"]),
  ]);
  const placement = placeRetryRowAfterAnchor([fold], {
    cellId: fold.id,
    entryId: "tool-a",
  });
  assert.equal(placement.extraRowIndex, 0);
  assert.deepEqual(
    placement.cells.map((cell) => [
      cell.id,
      cell.kind,
      cell.entries.map((entry) => entry.id),
      cell.activityFold?.cells.map((child) => [
        child.id,
        child.entries.map((entry) => entry.id),
      ]),
    ]),
    [
      [
        "activity-fold:t1",
        "activityFold",
        ["tool-a"],
        [["t1", ["tool-a"]]],
      ],
      [
        "activity-fold:t2",
        "activityFold",
        ["tool-b"],
        [["t2", ["tool-b"]]],
      ],
    ],
  );
  // The head keeps the original fold id so its expanded state survives; the
  // two folds' counts sum to the original and no entry is duplicated.
  assert.equal(placement.cells[0]!.id, fold.id);
  assert.equal(
    placement.cells[0]!.entries.length + placement.cells[1]!.entries.length,
    fold.entries.length,
  );
});

test("placement splits a single growing tool cell inside an activity-fold", () => {
  // Consecutive tools of one turn merge into one child cell; the anchor is in
  // the middle of that cell after later tools arrived.
  const child = toolCell("t1", ["tool-a", "tool-b", "tool-c"]);
  const fold = activityFold([child]);
  const placement = placeRetryRowAfterAnchor([fold], {
    cellId: fold.id,
    entryId: "tool-b",
  });
  assert.equal(placement.extraRowIndex, 0);
  const [head, tail] = placement.cells;
  assert.deepEqual(
    head!.entries.map((entry) => entry.id),
    ["tool-a", "tool-b"],
  );
  assert.deepEqual(
    tail!.entries.map((entry) => entry.id),
    ["tool-c"],
  );
  assert.deepEqual(
    tail!.activityFold!.cells.map((cell) => [
      cell.id,
      cell.entries.map((entry) => entry.id),
    ]),
    [[retryTailCellId("t1"), ["tool-c"]]],
  );
});

test("placement keeps an activity-fold intact when the anchor is its last entry", () => {
  const fold = activityFold([
    toolCell("t1", ["tool-a"]),
    toolCell("t2", ["tool-b"]),
  ]);
  const cells = [fold];
  const placement = placeRetryRowAfterAnchor(cells, {
    cellId: fold.id,
    entryId: "tool-b",
  });
  assert.equal(placement.extraRowIndex, 0);
  assert.equal(placement.cells, cells);
});

test("placement lands before the newest compact boundary when compaction pruned the anchor", () => {
  // The retry happened at 13:55 (before the 13:57 compaction), the anchor
  // pointed at a tool entry that compaction later pruned from the projection.
  const cells = [
    compactCell("compact-old"),
    toolCell("old-tool", ["tool-a"]),
    compactCell("compact-new"),
    messageCell("summary", "turn-2", "agent", "compact summary"),
    messageCell("user-1", "turn-3", "user", "什么进度了"),
    messageCell("reply-1", "turn-3", "agent", "ok"),
  ];
  const placement = placeRetryRowAfterAnchor(cells, {
    cellId: "activity-fold:old-tool",
    entryId: "pruned-tool",
    turnId: "turn-1",
    compactId: "compact-old",
  });
  // Right before the new compact boundary — the oldest surviving content that
  // arrived after the retry.
  assert.equal(placement.extraRowIndex, 1);
  assert.equal(cells[placement.extraRowIndex + 1]!.id, "compact-new");
});

test("placement falls back to the retrying turn's last surviving cell when the anchor is gone", () => {
  const cells = [
    messageCell("user-1", "turn-1", "user", "hi"),
    turnToolCell("turn-1-tool", "turn-1", ["tool-a"]),
    messageCell("user-2", "turn-2", "user", "next"),
    messageCell("reply-2", "turn-2", "agent", "later reply"),
  ];
  // Anchor entry and cell both pruned, but the retrying turn still has cells.
  const placement = placeRetryRowAfterAnchor(cells, {
    cellId: "gone",
    entryId: "gone",
    turnId: "turn-1",
    compactId: null,
  });
  assert.equal(placement.extraRowIndex, 1);
});

test("placement puts a stale anchor behind the retrying turn's user input", () => {
  // The retry notification arrived in the same batch as the send, so the
  // anchor still pointed at the previous turn's last cell.
  const cells = [
    messageCell("prev-reply", "turn-1", "agent", "previous turn"),
    messageCell("user-2", "turn-2", "user", "new message"),
    toolCell("turn-2-tool", ["tool-a"]),
  ];
  const placement = placeRetryRowAfterAnchor(cells, {
    cellId: "prev-reply",
    entryId: "prev-reply",
    turnId: "turn-2",
    compactId: null,
  });
  assert.equal(placement.extraRowIndex, 1);
  assert.equal(cells[placement.extraRowIndex]!.id, "user-2");
});

test("placement with no captured anchor lands after the retrying turn's user input", () => {
  // Retry started while the thread was not selected (no anchor captured at
  // all); once the turn's input is projected the row belongs right after it,
  // before the turn's response.
  const cells = [
    messageCell("prev-reply", "turn-1", "agent", "previous turn"),
    messageCell("user-2", "turn-2", "user", "new message"),
    messageCell("reply-2", "turn-2", "agent", "response"),
  ];
  const placement = placeRetryRowAfterAnchor(cells, {
    cellId: "",
    entryId: "",
    turnId: "turn-2",
  });
  assert.equal(placement.extraRowIndex, 1);
  assert.equal(cells[placement.extraRowIndex]!.id, "user-2");
});

test("latestCompactCellId finds the newest compact cell or null", () => {
  assert.equal(latestCompactCellId([]), null);
  assert.equal(
    latestCompactCellId([
      compactCell("compact-1"),
      toolCell("tool", ["a"]),
      compactCell("compact-2"),
      messageCell("m", "turn-1", "agent", "hi"),
    ]),
    "compact-2",
  );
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

test("clearRetryRowForThread removes only the compacted thread's card", () => {
  const first = applyRetryAttempt({}, attempt({ threadId: "t1" }), anchor);
  const both = applyRetryAttempt(
    first,
    attempt({ threadId: "t2", turnId: "turn-2" }),
    anchor,
  );
  const cleared = clearRetryRowForThread(both, "t1");
  assert.equal("t1" in cleared, false);
  assert.equal(cleared.t2?.turnId, "turn-2");
  assert.equal(both.t1?.turnId, "turn-1");
  assert.equal(clearRetryRowForThread(cleared, "missing"), cleared);
});

test("a late retry attempt only extends a live card when the thread has no active turn", () => {
  const base = {
    notificationTurnId: "turn-1",
  };
  // The active turn is authoritative: its own retry is accepted, an older
  // turn's retry is stale.
  assert.equal(
    shouldAcceptRetryAttemptForActiveTurn({
      ...base,
      activeTurnId: "turn-1",
    }),
    true,
  );
  assert.equal(
    shouldAcceptRetryAttemptForActiveTurn({
      ...base,
      activeTurnId: "turn-2",
    }),
    false,
  );
  // Between turns (or during compaction), only a same-turn non-terminal card
  // may continue; a fresh turn must not resurrect its row.
  assert.equal(
    shouldAcceptRetryAttemptForActiveTurn({
      ...base,
      activeTurnId: null,
      existingTurnId: "turn-1",
      existingPhase: "waiting",
    }),
    true,
  );
  assert.equal(
    shouldAcceptRetryAttemptForActiveTurn({
      ...base,
      activeTurnId: null,
      existingTurnId: "turn-1",
      existingPhase: "stopping",
    }),
    true,
  );
  for (const phase of ["settled", "exhausted", "interrupted"] as const) {
    assert.equal(
      shouldAcceptRetryAttemptForActiveTurn({
        ...base,
        activeTurnId: null,
        existingTurnId: "turn-1",
        existingPhase: phase,
      }),
      false,
      phase,
    );
  }
  assert.equal(
    shouldAcceptRetryAttemptForActiveTurn({
      ...base,
      activeTurnId: null,
      existingTurnId: "turn-old",
      existingPhase: "waiting",
    }),
    false,
  );
  assert.equal(
    shouldAcceptRetryAttemptForActiveTurn({
      ...base,
      activeTurnId: null,
    }),
    false,
  );
});
