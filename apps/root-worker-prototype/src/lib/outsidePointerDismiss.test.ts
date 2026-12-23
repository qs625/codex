import assert from "node:assert/strict";
import test from "node:test";

import { shouldDismissOnOutsidePointer } from "./outsidePointerDismiss";

test("outside pointer dismissal requires a left click outside the panel and no blocker", () => {
  const base = {
    button: 0,
    targetIsNode: true,
    panelContainsTarget: false,
    blocked: false,
  };
  assert.equal(shouldDismissOnOutsidePointer(base), true);
  assert.equal(
    shouldDismissOnOutsidePointer({ ...base, panelContainsTarget: true }),
    false,
  );
  assert.equal(shouldDismissOnOutsidePointer({ ...base, button: 1 }), false);
  assert.equal(shouldDismissOnOutsidePointer({ ...base, targetIsNode: false }), false);
  assert.equal(shouldDismissOnOutsidePointer({ ...base, blocked: true }), false);
});
