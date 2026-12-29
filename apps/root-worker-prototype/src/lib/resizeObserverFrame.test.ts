import assert from "node:assert/strict";
import test from "node:test";

import {
  createResizeFrameScheduler,
  readResizeSize,
  sameResizeSize,
} from "./resizeObserverFrame";

test("ResizeObserver scheduling coalesces callbacks into one animation frame", () => {
  let pendingFrame: FrameRequestCallback | null = null;
  let requestCount = 0;
  let resizeCount = 0;
  const size = { width: 100, height: 40 };

  const scheduler = createResizeFrameScheduler({
    readSize: () => size,
    onResize: () => {
      resizeCount += 1;
    },
    requestFrame: (callback) => {
      requestCount += 1;
      pendingFrame = callback;
      return requestCount;
    },
    cancelFrame: () => {},
  });

  scheduler.schedule();
  scheduler.schedule();
  scheduler.schedule();

  assert.equal(requestCount, 1, "only one frame is requested per burst");
  const callback = pendingFrame as FrameRequestCallback | null;
  assert.ok(callback);
  callback(0);
  assert.equal(resizeCount, 1);
});

test("ResizeObserver scheduling skips unchanged dimensions", () => {
  let pendingFrame: FrameRequestCallback | null = null;
  let resizeCount = 0;
  let size = { width: 100, height: 40 };

  const scheduler = createResizeFrameScheduler({
    readSize: () => size,
    onResize: () => {
      resizeCount += 1;
    },
    initialSize: { width: 100, height: 40 },
    requestFrame: (callback) => {
      pendingFrame = callback;
      return 1;
    },
    cancelFrame: () => {},
  });

  scheduler.schedule();
  assert.ok(pendingFrame);
  const firstCallback = pendingFrame as unknown as FrameRequestCallback;
  firstCallback(0);
  assert.equal(resizeCount, 0);

  size = { width: 101, height: 40 };
  scheduler.schedule();
  assert.ok(pendingFrame);
  const nextCallback = pendingFrame as unknown as FrameRequestCallback;
  nextCallback(0);
  assert.equal(resizeCount, 1);
});

test("ResizeObserver scheduling cancels a pending animation frame", () => {
  let cancelledFrame = 0;
  let resizeCount = 0;
  const scheduler = createResizeFrameScheduler({
    readSize: () => ({ width: 120, height: 40 }),
    onResize: () => {
      resizeCount += 1;
    },
    requestFrame: () => 17,
    cancelFrame: (frameId) => {
      cancelledFrame = frameId;
    },
  });

  scheduler.schedule();
  scheduler.cancel();
  scheduler.cancel();

  assert.equal(cancelledFrame, 17);
  assert.equal(resizeCount, 0);
});

test("readResizeSize reads the observed element's client dimensions", () => {
  assert.deepEqual(readResizeSize({ clientWidth: 640, clientHeight: 320 }), {
    width: 640,
    height: 320,
  });
});

test("sameResizeSize compares both dimensions and handles missing values", () => {
  assert.equal(sameResizeSize({ width: 10, height: 20 }, { width: 10, height: 20 }), true);
  assert.equal(sameResizeSize({ width: 10, height: 20 }, { width: 11, height: 20 }), false);
  assert.equal(sameResizeSize(null, { width: 10, height: 20 }), false);
  assert.equal(sameResizeSize(undefined, undefined), false);
});
