import test from "node:test";
import assert from "node:assert/strict";

import { isAppServerRecovering } from "./appServerRecovery";

test("app-server recovery is distinct from a disconnected backend", () => {
  // Host supervision is actively recovering the child.
  assert.equal(isAppServerRecovering({ connected: false, restarting: true }), true);
  // A plain disconnect (or a successful recovery) must not show "recovering".
  assert.equal(isAppServerRecovering({ connected: false }), false);
  assert.equal(isAppServerRecovering({ connected: false, restarting: false }), false);
  assert.equal(isAppServerRecovering({ connected: true, restarting: true }), false);
  assert.equal(isAppServerRecovering(undefined), false);
});
