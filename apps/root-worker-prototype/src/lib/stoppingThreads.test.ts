import test from "node:test";
import assert from "node:assert/strict";

import {
  addStoppingThreadId,
  removeStoppingThreadId,
  removeStoppingThreadIds,
} from "./stoppingThreads";

test("stopping thread ids are tracked per thread and never disable another thread", () => {
  const initial = new Set<string>();
  const afterA = addStoppingThreadId(initial, "thread-a");
  assert.equal(afterA.has("thread-a"), true);
  assert.equal(afterA.has("thread-b"), false);
  assert.equal(initial.size, 0, "must not mutate the previous set");

  const afterB = addStoppingThreadId(afterA, "thread-b");
  assert.deepEqual([...afterB].sort(), ["thread-a", "thread-b"]);

  // Adding the same thread twice returns the same reference (no re-render).
  assert.equal(addStoppingThreadId(afterB, "thread-a"), afterB);

  const afterACompletes = removeStoppingThreadId(afterB, "thread-a");
  assert.deepEqual([...afterACompletes], ["thread-b"]);
  assert.equal(removeStoppingThreadId(afterACompletes, "thread-a"), afterACompletes);

  const afterBoth = removeStoppingThreadIds(afterB, ["thread-a", "thread-b"]);
  assert.equal(afterBoth.size, 0);
  assert.equal(removeStoppingThreadIds(afterB, ["thread-c"]), afterB);
});
