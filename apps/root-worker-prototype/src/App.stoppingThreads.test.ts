import test from "node:test";
import assert from "node:assert/strict";

import { readSource, sourceSlice } from "./test/sourceAssertions";

const appSource = readSource(new URL("./App.tsx", import.meta.url));

test("stop-in-flight state is per thread, not a single global flag", () => {
  assert.doesNotMatch(appSource, /\bisStoppingTurn\b\s*[,}]/);
  assert.match(appSource, /const \[stoppingThreadIds, setStoppingThreadIds\] = useState<Set<string>>/);

  const interrupt = sourceSlice(
    appSource,
    "  async function interruptCurrentTurn() {",
    "  function openFilePicker() {",
  );
  assert.match(interrupt, /stoppingThreadIds\.has\(selectedThreadId\)/);
  assert.match(interrupt, /addStoppingThreadId\(current, stoppingThreadId\)/);
  assert.match(interrupt, /removeStoppingThreadId\(current, stoppingThreadId\)/);
});

test("turn/completed clears the stopping flag for its own thread even when another thread is selected", () => {
  const notification = sourceSlice(
    appSource,
    '          if (method === "turn/completed") {',
    "          updateInitializedThreadLocally(notification.threadId,",
  );
  assert.match(notification, /removeStoppingThreadId\(current, completedThreadId\)/);
  assert.doesNotMatch(notification, /selectedThreadId/);
});

test("the Stop button only reflects the currently selected thread's stopping state", () => {
  assert.match(
    appSource,
    /isStoppingTurn=\{\s*selectedThreadId != null &&\s*stoppingThreadIds\.has\(selectedThreadId\)\s*\}/,
  );
});

test("removing threads forgets their stopping state", () => {
  const remove = sourceSlice(
    appSource,
    "  function removeThreadLocally(",
    "  function updateThreadLifecycleStatusLocally(",
  );
  assert.match(remove, /removeStoppingThreadIds\(current, threadIdSet\)/);
});
