import test from "node:test";
import assert from "node:assert/strict";

import {
  terminalBucketKey,
  terminalEventMatchesThread,
} from "./terminalPanelThreadBinding";

test("terminal state events only apply to the panel of their own thread", () => {
  assert.equal(
    terminalEventMatchesThread({ threadId: "thread-a" }, "thread-a"),
    true,
  );
  assert.equal(
    terminalEventMatchesThread({ threadId: "thread-b" }, "thread-a"),
    false,
  );
  assert.equal(
    terminalEventMatchesThread({ threadId: null }, "thread-a"),
    false,
  );
  assert.equal(terminalEventMatchesThread({ threadId: null }, null), true);
  assert.equal(terminalEventMatchesThread({}, null), true);
  assert.equal(terminalEventMatchesThread({}, "thread-a"), false);
});

test("no-thread terminals share the none bucket, never a thread bucket", () => {
  assert.equal(terminalBucketKey("thread-a"), "thread-a");
  assert.equal(terminalBucketKey(null), "none");
  assert.equal(terminalBucketKey(undefined), "none");
  assert.equal(terminalBucketKey(""), "none");
});
