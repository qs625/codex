import test from "node:test";
import assert from "node:assert/strict";
import {
  SAVED_NOTICE_DURATION_MS,
  createTransientNoticeTimer,
  type TimerHandle,
} from "./transientNotice";

function fakeTimers() {
  let nextId = 1;
  const pending = new Map<number, { callback: () => void; ms: number }>();
  return {
    pending,
    schedule: (callback: () => void, ms: number) => {
      const id = nextId++;
      pending.set(id, { callback, ms });
      return id as unknown as TimerHandle;
    },
    cancel: (handle: TimerHandle) => {
      pending.delete(handle as unknown as number);
    },
    fireAll: () => {
      for (const [id, entry] of [...pending]) {
        pending.delete(id);
        entry.callback();
      }
    },
  };
}

test("saved notice timer hides the notice after its short duration", () => {
  const timers = fakeTimers();
  let expired = 0;
  const notice = createTransientNoticeTimer({
    onExpire: () => expired++,
    schedule: timers.schedule,
    cancel: timers.cancel,
  });

  notice.show();
  assert.equal(expired, 0);
  assert.equal(timers.pending.size, 1);
  assert.equal([...timers.pending.values()][0]!.ms, SAVED_NOTICE_DURATION_MS);

  timers.fireAll();
  assert.equal(expired, 1);
  assert.equal(timers.pending.size, 0);
});

test("re-showing resets the countdown and clears the previous timer", () => {
  const timers = fakeTimers();
  let expired = 0;
  const notice = createTransientNoticeTimer({
    onExpire: () => expired++,
    schedule: timers.schedule,
    cancel: timers.cancel,
  });

  notice.show();
  notice.show();
  assert.equal(timers.pending.size, 1, "only the latest timer stays armed");
  timers.fireAll();
  assert.equal(expired, 1);
});

test("clearing or disposing cancels the pending countdown", () => {
  const timers = fakeTimers();
  let expired = 0;
  const notice = createTransientNoticeTimer({
    onExpire: () => expired++,
    schedule: timers.schedule,
    cancel: timers.cancel,
  });

  notice.show();
  notice.clear();
  assert.equal(timers.pending.size, 0);
  timers.fireAll();
  assert.equal(expired, 0);

  notice.show();
  notice.dispose();
  assert.equal(timers.pending.size, 0);
  timers.fireAll();
  assert.equal(expired, 0);
});

test("the default duration is short enough to disappear on its own", () => {
  assert.ok(SAVED_NOTICE_DURATION_MS >= 2000 && SAVED_NOTICE_DURATION_MS <= 5000);
});
