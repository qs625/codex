import test from "node:test";
import assert from "node:assert/strict";

import {
  advanceCompactHistoryRequestToken,
  isCompactHistoryViewForConversation,
  readCurrentCompactHistory,
} from "./compactHistoryRequest";

test("compact history request tokens keep advancing across collapse and re-expand cycles", () => {
  const requestTokens = new Map<string, number>();
  const requestKey = "thread-1:compact-1";

  const firstExpand = advanceCompactHistoryRequestToken(
    requestTokens,
    requestKey,
  );
  requestTokens.set(requestKey, firstExpand);
  assert.equal(firstExpand, 1);

  const collapseInvalidation = advanceCompactHistoryRequestToken(
    requestTokens,
    requestKey,
  );
  requestTokens.set(requestKey, collapseInvalidation);
  assert.equal(collapseInvalidation, 2);

  const secondExpand = advanceCompactHistoryRequestToken(
    requestTokens,
    requestKey,
  );
  requestTokens.set(requestKey, secondExpand);
  assert.equal(secondExpand, 3);
});

test("compact history responses become stale immediately after thread switch", async () => {
  let resolveRead: (value: string) => void = () => {};
  let currentThreadId = "thread-a";
  const read = new Promise<string>((resolve) => {
    resolveRead = resolve;
  });
  const resultPromise = readCurrentCompactHistory(
    () => read,
    () => currentThreadId === "thread-a",
  );

  currentThreadId = "thread-b";
  resolveRead("thread-a-history");

  assert.deepEqual(await resultPromise, { status: "stale" });
});

test("compact history rejections become stale after collapse or a newer request", async () => {
  let rejectRead: (error: Error) => void = () => {};
  let requestToken = 1;
  const read = new Promise<never>((_resolve, reject) => {
    rejectRead = reject;
  });
  const resultPromise = readCurrentCompactHistory(
    () => read,
    () => requestToken === 1,
  );

  requestToken = 2;
  rejectRead(new Error("late failure"));

  assert.deepEqual(await resultPromise, { status: "stale" });
});

test("compact history view identity includes the owning thread", () => {
  assert.equal(
    isCompactHistoryViewForConversation(
      "thread-a",
      "shared-compact-id",
      "thread-b",
      "shared-compact-id",
    ),
    false,
  );
  assert.equal(
    isCompactHistoryViewForConversation(
      "thread-b",
      "shared-compact-id",
      "thread-b",
      "shared-compact-id",
    ),
    true,
  );
});
