import test from "node:test";
import assert from "node:assert/strict";

import {
  isSafeRendererRecoverySearch,
  pickRendererRetryThread,
  rendererContextThreadId,
  rendererRetryThreadIdFromSearch,
} from "./rendererRecovery";

test("safe renderer recovery is explicit in the renderer URL", () => {
  assert.equal(
    isSafeRendererRecoverySearch("?rendererRecovery=safe&rendererGeneration=2"),
    true,
  );
  assert.equal(isSafeRendererRecoverySearch("?rendererGeneration=3"), false);
  assert.equal(
    isSafeRendererRecoverySearch("?rendererRecovery=current"),
    false,
  );
});

test("renderer retry thread override is explicit and bounded", () => {
  assert.equal(
    rendererRetryThreadIdFromSearch(
      "?rendererRetryThreadId=thread-large&rendererGeneration=3",
    ),
    "thread-large",
  );
  assert.equal(rendererRetryThreadIdFromSearch("?rendererRecovery=safe"), null);
  assert.equal(
    rendererRetryThreadIdFromSearch(
      `?rendererRetryThreadId=${"x".repeat(1_000)}`,
    )?.length,
    240,
  );
});

test("renderer retry chooses the crashed thread before other bootstrap focus", () => {
  const crashed = { id: "thread-crashed" };
  const restartFocused = { id: "thread-restart-focused" };

  assert.equal(
    pickRendererRetryThread(
      [restartFocused, crashed],
      "?rendererRetryThreadId=thread-crashed",
    ),
    crashed,
  );
});

test("renderer retry preserves crash context until bootstrap selects the thread", () => {
  const search = "?rendererRetryThreadId=thread-crashed&rendererGeneration=3";
  assert.equal(rendererContextThreadId(search, null), "thread-crashed");
  assert.equal(
    rendererContextThreadId(search, "thread-crashed"),
    "thread-crashed",
  );
  assert.equal(
    rendererContextThreadId(
      "?rendererRecovery=safe&rendererRetryThreadId=thread-crashed",
      null,
    ),
    null,
  );
});
