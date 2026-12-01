import test from "node:test";
import assert from "node:assert/strict";

import {
  clearDismissedAuthFailureReason,
  dismissAuthFailureNotice,
  isAuthFailureNoticeVisible,
  readDismissedAuthFailureReason,
} from "./authFailureNotice";
import type { AuthFailure } from "../types";

function memoryStorage(): Pick<Storage, "getItem" | "setItem" | "removeItem"> {
  const values = new Map<string, string>();
  return {
    getItem: (key) => values.get(key) ?? null,
    setItem: (key, value) => {
      values.set(key, value);
    },
    removeItem: (key) => {
      values.delete(key);
    },
  };
}

const revoked: AuthFailure = { reason: "revoked", message: "revoked" };
const expired: AuthFailure = { reason: "expired", message: "expired" };

test("notice shows for an undismissed failure and hides once its reason is dismissed", () => {
  const storage = memoryStorage();
  let dismissed = readDismissedAuthFailureReason(storage);

  assert.equal(isAuthFailureNoticeVisible(revoked, dismissed), true);

  dismissed = dismissAuthFailureNotice(revoked, storage);
  assert.equal(readDismissedAuthFailureReason(storage), "revoked");
  assert.equal(isAuthFailureNoticeVisible(revoked, dismissed), false);
});

test("a different failure reason re-surfaces the notice", () => {
  const storage = memoryStorage();
  const dismissed = dismissAuthFailureNotice(revoked, storage);

  assert.equal(isAuthFailureNoticeVisible(expired, dismissed), true);
});

test("a successful re-login clears the dismissal so a later failure surfaces again", () => {
  const storage = memoryStorage();
  dismissAuthFailureNotice(revoked, storage);
  assert.equal(readDismissedAuthFailureReason(storage), "revoked");

  const cleared = clearDismissedAuthFailureReason(storage);
  assert.equal(cleared, null);
  assert.equal(readDismissedAuthFailureReason(storage), null);
  assert.equal(isAuthFailureNoticeVisible(revoked, cleared), true);
});

test("notice logic is safe without storage and with no failure", () => {
  assert.equal(readDismissedAuthFailureReason(null), null);
  assert.equal(dismissAuthFailureNotice(revoked, null), "revoked");
  assert.equal(clearDismissedAuthFailureReason(null), null);
  assert.equal(isAuthFailureNoticeVisible(null, null), false);
  assert.equal(isAuthFailureNoticeVisible(undefined, "revoked"), false);
});
