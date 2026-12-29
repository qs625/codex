import assert from "node:assert/strict";
import ts from "typescript";
import {
  compactText,
  findNodes,
  jsxElements,
  jsxPropExpression,
  namedCalls,
  normalizeText,
  parseSourceFile,
  variableInitializer,
} from "../test/tsxSource";
import test from "node:test";

import {
  createPanelResizeLifecycle,
  createResizeFrameCoalescer,
} from "./usePanelResizeController";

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

test("unbind ends an active drag and a rebind starts from a clean lifecycle", () => {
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
  const app = parseSourceFile(new URL("../App.tsx", import.meta.url));
  const controller = parseSourceFile(new URL("./usePanelResizeController.ts", import.meta.url));

  // The App only consumes the controller: one hook call, layout widths wired
  // into the grid and the right panel, and no pointer handling of its own.
  assert.equal(namedCalls(app, "usePanelResizeController").length, 1);
  // The resize state feeds the browser surface and the right panel.
  const browserPanels = jsxElements(app, "BrowserPanel");
  assert.ok(
    browserPanels.some(
      (panel) => jsxPropExpression(panel, "resizing")?.getText() === "isRightPanelResizing",
    ),
    "browser surface consumes isRightPanelResizing",
  );
  const rightPanels = jsxElements(app, "RightPanel");
  assert.equal(rightPanels.length, 1);
  assert.equal(
    jsxPropExpression(rightPanels[0]!, "browserPanelResizing")?.getText(),
    "isRightPanelResizing",
  );
  assert.equal(
    namedCalls(app, "addEventListener").filter((call) => call.arguments[0]?.getText() === '"pointermove"').length,
    0,
    "App must not bind pointermove itself",
  );
  assert.equal(namedCalls(app, "setPointerCapture").length, 0, "App must not capture the pointer");
  const gridTemplates = findNodes(app, ts.isPropertyAssignment).filter(
    (property) => ts.isIdentifier(property.name) && property.name.text === "gridTemplateColumns",
  );
  const desktopGrid = gridTemplates.find((property) => property.initializer.getText().includes("sidebarWidth"));
  assert.ok(desktopGrid, "desktop grid template consumes sidebarWidth/rightPanelWidth");
  assert.ok(desktopGrid!.initializer.getText().includes("rightPanelWidth"));

  // The controller binds the lifecycle once per lifecycle object. Viewport
  // changes are handled by the clamp effect below; re-binding on resize would
  // run the bind cleanup (finishResize) and cancel an in-flight drag.
  const bindEffect = namedCalls(controller, "useEffect").find((call) =>
    call.arguments[0]?.getText().includes("lifecycle.bind(window"),
  );
  assert.ok(bindEffect, "controller binds the lifecycle in an effect");
  assert.equal(bindEffect!.arguments[1]?.getText().replace(/\s+/g, ""), "[lifecycle]");

  // Latest widths are mirrored into refs exactly once each.
  for (const name of ["viewportWidth", "sidebarWidth", "rightPanelWidth"]) {
    const assignments = findNodes(controller, ts.isBinaryExpression).filter(
      (binary) =>
        binary.operatorToken.kind === ts.SyntaxKind.EqualsToken &&
        binary.left.getText().replace(/\s+/g, "") === `${name}Ref.current`,
    );
    assert.equal(assignments.length, 1, `${name}Ref assignment count`);
    assert.equal(assignments[0]!.right.getText(), name);
  }
  const layoutEffect = namedCalls(controller, "useLayoutEffect")[0];
  assert.ok(layoutEffect, "refs sync in a layout effect");
  const layoutText = layoutEffect!.arguments[0]?.getText().replace(/\s+/g, "") ?? "";
  for (const name of ["viewportWidth", "sidebarWidth", "rightPanelWidth"]) {
    assert.ok(layoutText.includes(`${name}Ref.current=${name}`), `layout effect mirrors ${name}`);
  }
  assert.equal(
    layoutEffect!.arguments[1]?.getText().replace(/\s+/g, ""),
    "[viewportWidth,sidebarWidth,rightPanelWidth]",
  );

  // Native resize events are coalesced into one rAF, and the state update is
  // guarded by the current viewport ref so vertical-only resizes never re-render.
  const resizeListenerEffect = namedCalls(controller, "useEffect").find((call) =>
    call.arguments[0]?.getText().includes('addEventListener("resize"'),
  );
  assert.ok(resizeListenerEffect, "resize listener effect");
  const resizeEffectText = compactText(resizeListenerEffect!.arguments[0]!);
  assert.ok(
    resizeEffectText.includes("createResizeFrameCoalescer"),
    "resize handling must go through the rAF coalescer",
  );
  assert.ok(
    resizeEffectText.includes("nextWidth===lastAppliedWidth"),
    "same-width resizes must not call setViewportWidth",
  );

  // On viewport resize each width re-clamps against the viewport for its own side.
  const resizeEffect = namedCalls(controller, "useEffect").find((call) =>
    call.arguments[1]?.getText().replace(/\s+/g, "") === "[viewportWidth]",
  );
  assert.ok(resizeEffect, "viewport-change effect re-clamps widths");
  for (const [setter, side] of [["setSidebarWidth", "left"], ["setRightPanelWidth", "right"]] as const) {
    const setterCall: ts.CallExpression | undefined = namedCalls(resizeEffect!, setter)[0];
    assert.ok(setterCall, `${setter} re-clamped on viewport change`);
    const clamp: ts.CallExpression | undefined = namedCalls(setterCall, "clampPanelWidth")[0];
    assert.ok(clamp, `${setter} clamps through clampPanelWidth`);
    assert.deepEqual(
      clamp!.arguments.map((argument) => normalizeText(argument)),
      ["current", "viewportWidth", `"${side}"`],
    );
  }
  // Clamp updates are no-ops when the value is already within bounds: the
  // functional setState returns `current` unchanged.
  for (const [setter, side] of [["setSidebarWidth", "left"], ["setRightPanelWidth", "right"]] as const) {
    const setterCall: ts.CallExpression | undefined = namedCalls(resizeEffect!, setter)[0];
    const bodyText = compactText(setterCall!);
    assert.ok(
      bodyText.includes("next===current?current:next"),
      `${setter} must return the same value when the clamp is a no-op`,
    );
  }
});

test("resize coalescer schedules at most one frame and drops a cancelled frame", () => {
  const frames = new Map<number, () => void>();
  const cancelled: number[] = [];
  let nextFrameId = 1;
  let applied = 0;
  const coalescer = createResizeFrameCoalescer({
    requestFrame: (callback) => {
      const id = nextFrameId++;
      frames.set(id, callback);
      return id;
    },
    cancelFrame: (id) => {
      cancelled.push(id);
      frames.delete(id);
    },
    apply: () => {
      applied += 1;
    },
  });

  coalescer.schedule();
  coalescer.schedule();
  coalescer.schedule();
  assert.equal(frames.size, 1, "many resize events share one pending frame");
  assert.equal(applied, 0, "apply must wait for the frame");

  const [frameId, run] = frames.entries().next().value!;
  frames.delete(frameId);
  run();
  assert.equal(applied, 1);

  coalescer.schedule();
  const pending = frames.entries().next().value![0];
  coalescer.cancel();
  assert.deepEqual(cancelled, [pending]);
  assert.equal(frames.size, 0, "cancel drops the pending frame");
  assert.equal(applied, 1, "a cancelled frame never applies");
});
