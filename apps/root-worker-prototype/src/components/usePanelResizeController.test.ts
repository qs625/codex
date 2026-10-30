import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import test from "node:test";

import { createPanelResizeLifecycle } from "./usePanelResizeController";

class FakeEventTarget {
  readonly listeners = new Map<string, Set<(event: any) => void>>();

  addEventListener(type: string, listener: (event: any) => void) {
    const listeners = this.listeners.get(type) ?? new Set();
    listeners.add(listener);
    this.listeners.set(type, listeners);
  }

  removeEventListener(type: string, listener: (event: any) => void) {
    this.listeners.get(type)?.delete(listener);
  }

  dispatch(type: string, event: any = {}) {
    for (const listener of this.listeners.get(type) ?? []) {
      listener(event);
    }
  }
}

function createHarness() {
  let viewportWidth = 1_000;
  const widths = { left: 200, right: 300 };
  const resizing: boolean[] = [];
  const bodyClasses = new Set<string>();
  const events = new FakeEventTarget();
  const lifecycle = createPanelResizeLifecycle({
    getPanelWidth: (panel) => widths[panel],
    getViewportWidth: () => viewportWidth,
    setPanelWidth: (panel, width) => {
      widths[panel] = width;
    },
    setRightPanelResizing: (value) => resizing.push(value),
  });
  const body = {
    classList: {
      add: (name: string) => bodyClasses.add(name),
      remove: (name: string) => bodyClasses.delete(name),
    },
  };
  const captured = new Set<number>();
  const released: number[] = [];
  const pointerTarget = {
    hasPointerCapture: (pointerId: number) => captured.has(pointerId),
    releasePointerCapture: (pointerId: number) => {
      captured.delete(pointerId);
      released.push(pointerId);
    },
    setPointerCapture: (pointerId: number) => captured.add(pointerId),
  };

  return {
    bind: () => lifecycle.bind(events, body),
    bodyClasses,
    captured,
    events,
    lifecycle,
    pointerTarget,
    released,
    resizing,
    setViewportWidth: (width: number) => {
      viewportWidth = width;
    },
    widths,
  };
}

test("pointer moves preserve left and right delta directions and clamp policy", () => {
  const harness = createHarness();
  harness.bind();

  harness.lifecycle.beginResize("left", 100, harness.pointerTarget, 1);
  harness.events.dispatch("pointermove", { clientX: 150 });
  assert.equal(harness.widths.left, 250);
  assert.equal(harness.resizing.at(-1), false);

  harness.events.dispatch("pointerup");
  harness.lifecycle.beginResize("right", 500, harness.pointerTarget, 2);
  harness.events.dispatch("pointermove", { clientX: 450 });
  assert.equal(harness.widths.right, 350);
  assert.equal(harness.resizing.at(-1), true);

  harness.events.dispatch("pointermove", { clientX: -1_000 });
  assert.equal(harness.widths.right, 500);
});

for (const eventType of ["pointerup", "pointercancel", "blur"] as const) {
  test(`${eventType} finishes resize, releases capture, and clears body state`, () => {
    const harness = createHarness();
    harness.bind();

    harness.lifecycle.beginResize("right", 500, harness.pointerTarget, 7);
    assert.equal(harness.captured.has(7), true);
    assert.equal(harness.bodyClasses.has("is-resizing-panels"), true);

    harness.events.dispatch(eventType);

    assert.deepEqual(harness.released, [7]);
    assert.equal(harness.bodyClasses.has("is-resizing-panels"), false);
    assert.equal(harness.resizing.at(-1), false);
  });
}

test("unbind mirrors unmount cleanup and removes every global listener", () => {
  const harness = createHarness();
  const unbind = harness.bind();
  harness.lifecycle.beginResize("right", 500, harness.pointerTarget, 9);

  unbind();

  assert.deepEqual(harness.released, [9]);
  assert.equal(harness.bodyClasses.has("is-resizing-panels"), false);
  for (const type of ["pointermove", "pointerup", "pointercancel", "blur"]) {
    assert.equal(harness.events.listeners.get(type)?.size ?? 0, 0);
  }
});

test("viewport generation cleanup ends active drag before rebinding", () => {
  const harness = createHarness();
  const unbindFirstGeneration = harness.bind();
  harness.lifecycle.beginResize("right", 500, harness.pointerTarget, 11);

  harness.setViewportWidth(600);
  unbindFirstGeneration();
  const unbindSecondGeneration = harness.bind();

  assert.deepEqual(harness.released, [11]);
  assert.equal(harness.bodyClasses.has("is-resizing-panels"), false);
  assert.equal(harness.resizing.at(-1), false);

  harness.lifecycle.beginResize("right", 500, harness.pointerTarget, 12);
  harness.events.dispatch("pointermove", { clientX: -500 });
  assert.equal(harness.widths.right, 300);
  unbindSecondGeneration();
});

test("App delegates resize lifecycle while retaining layout consumption", () => {
  const appSource = readFileSync(
    new URL("../App.tsx", import.meta.url),
    "utf8",
  );
  const controllerSource = readFileSync(
    new URL("./usePanelResizeController.ts", import.meta.url),
    "utf8",
  );

  assert.match(
    appSource,
    /usePanelResizeController\(\)[\s\S]*gridTemplateColumns:[\s\S]*sidebarWidth[\s\S]*rightPanelWidth/,
  );
  assert.match(appSource, /resizing=\{isRightPanelResizing\}/);
  assert.doesNotMatch(appSource, /addEventListener\("pointermove"/);
  assert.doesNotMatch(appSource, /setPointerCapture\(/);
  assert.match(
    controllerSource,
    /useEffect\([\s\S]*lifecycle\.bind\(window[\s\S]*\[lifecycle, viewportWidth\]/,
  );
  for (const assignment of [
    "viewportWidthRef.current = viewportWidth",
    "sidebarWidthRef.current = sidebarWidth",
    "rightPanelWidthRef.current = rightPanelWidth",
  ]) {
    assert.equal(controllerSource.split(`${assignment};`).length - 1, 1);
  }
  assert.match(
    controllerSource,
    /useLayoutEffect\(\(\) => \{[\s\S]*viewportWidthRef\.current = viewportWidth;[\s\S]*sidebarWidthRef\.current = sidebarWidth;[\s\S]*rightPanelWidthRef\.current = rightPanelWidth;[\s\S]*\}, \[viewportWidth, sidebarWidth, rightPanelWidth\]\);/,
  );
  assert.match(
    controllerSource,
    /setSidebarWidth\(\(current\)[\s\S]*clampPanelWidth\(current, viewportWidth, "left"\)[\s\S]*setRightPanelWidth\(\(current\)[\s\S]*clampPanelWidth\(current, viewportWidth, "right"\)/,
  );
});
