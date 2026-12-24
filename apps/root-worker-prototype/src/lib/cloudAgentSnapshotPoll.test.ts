import test from "node:test";
import assert from "node:assert/strict";

import {
  CLOUD_AGENT_SNAPSHOT_POLL_INTERVAL_MS,
  shouldPollCloudAgentSnapshot,
  startCloudAgentSnapshotPoll,
} from "./cloudAgentSnapshotPoll";

function fakeInterval() {
  const handlers = new Map<number, () => void>();
  let nextId = 1;
  const cleared: number[] = [];
  return {
    handlers,
    cleared,
    setIntervalFn: (handler: () => void) => {
      const id = nextId++;
      handlers.set(id, handler);
      return id;
    },
    clearIntervalFn: (handle: unknown) => {
      const id = handle as number;
      cleared.push(id);
      handlers.delete(id);
    },
    tick() {
      for (const handler of [...handlers.values()]) handler();
    },
  };
}

async function flushPromises() {
  await Promise.resolve();
  await Promise.resolve();
  await Promise.resolve();
}

test("cloud snapshot polling is active only while the list can be seen", () => {
  assert.equal(
    shouldPollCloudAgentSnapshot({
      sidebarVisible: true,
      documentVisible: true,
      windowFocused: false,
    }),
    true,
  );
  assert.equal(
    shouldPollCloudAgentSnapshot({
      sidebarVisible: false,
      documentVisible: true,
      windowFocused: true,
    }),
    true,
  );
  assert.equal(
    shouldPollCloudAgentSnapshot({
      sidebarVisible: false,
      documentVisible: true,
      windowFocused: false,
    }),
    false,
  );
  // A hidden window never polls, even with the cloud sidebar selected.
  assert.equal(
    shouldPollCloudAgentSnapshot({
      sidebarVisible: true,
      documentVisible: false,
      windowFocused: true,
    }),
    false,
  );
});

test("snapshot poll refreshes on every interval tick and stops cleanly", async () => {
  const fake = fakeInterval();
  let refreshes = 0;
  const stop = startCloudAgentSnapshotPoll({
    refresh: () => {
      refreshes += 1;
    },
    intervalMs: CLOUD_AGENT_SNAPSHOT_POLL_INTERVAL_MS,
    setIntervalFn: fake.setIntervalFn,
    clearIntervalFn: fake.clearIntervalFn,
  });
  assert.equal(fake.handlers.size, 1);

  fake.tick();
  await flushPromises();
  assert.equal(refreshes, 1);

  fake.tick();
  await flushPromises();
  assert.equal(refreshes, 2);

  stop();
  assert.equal(fake.cleared.length, 1);
  assert.equal(fake.handlers.size, 0);
  fake.tick();
  await flushPromises();
  assert.equal(refreshes, 2);
});

test("snapshot poll skips a tick while the previous refresh is still in flight", async () => {
  const fake = fakeInterval();
  let refreshes = 0;
  let release: () => void = () => {};
  const stop = startCloudAgentSnapshotPoll({
    refresh: () => {
      refreshes += 1;
      return new Promise<void>((resolve) => {
        release = resolve;
      });
    },
    setIntervalFn: fake.setIntervalFn,
    clearIntervalFn: fake.clearIntervalFn,
  });

  fake.tick();
  await flushPromises();
  assert.equal(refreshes, 1);

  // The first refresh has not resolved yet: another tick must not stack.
  fake.tick();
  await flushPromises();
  assert.equal(refreshes, 1);

  release();
  await flushPromises();
  fake.tick();
  await flushPromises();
  assert.equal(refreshes, 2);

  release();
  await flushPromises();
  stop();
});

test("snapshot poll respects the caller's in-flight guard and swallows refresh failures", async () => {
  const fake = fakeInterval();
  let refreshes = 0;
  let canRefresh = false;
  const stop = startCloudAgentSnapshotPoll({
    refresh: () => {
      refreshes += 1;
      throw new Error("transient");
    },
    canRefresh: () => canRefresh,
    setIntervalFn: fake.setIntervalFn,
    clearIntervalFn: fake.clearIntervalFn,
  });

  fake.tick();
  await flushPromises();
  assert.equal(refreshes, 0);

  canRefresh = true;
  fake.tick();
  await flushPromises();
  assert.equal(refreshes, 1);

  // A rejected refresh must not wedge the loop for later ticks.
  fake.tick();
  await flushPromises();
  assert.equal(refreshes, 2);
  stop();
});
