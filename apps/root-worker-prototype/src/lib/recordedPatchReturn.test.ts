import assert from "node:assert/strict";
import test from "node:test";
import { canRetainRecordedPatchOrigin, restoreRecordedPatchOrigin } from "./recordedPatchReturn";
import type { WorkspaceObjectTab } from "./workspaceTabs";

test("App retains origin only between its recorded diff and existing source, including thread changes while diff stays active", () => {
  const origin = { tabId: "conversation", threadId: "thread", targetId: "record" };
  const source: WorkspaceObjectTab = { id: "conversation", kind: "conversation", title: "source", threadId: "thread" };
  const diff: WorkspaceObjectTab = { id: "diff", kind: "diff", title: "diff", gitDiffTargetId: "record" };
  assert.equal(canRetainRecordedPatchOrigin(origin, diff, "thread", [source, diff]), true);
  assert.equal(canRetainRecordedPatchOrigin(origin, source, "thread", [source, diff]), true);
  assert.equal(canRetainRecordedPatchOrigin(origin, diff, "other-thread", [source, diff]), false);
  assert.equal(canRetainRecordedPatchOrigin(origin, diff, "thread", [diff]), false);
  assert.equal(canRetainRecordedPatchOrigin(origin, { id: "file", kind: "file", title: "file" }, "thread", [source, diff]), false);
  assert.equal(canRetainRecordedPatchOrigin(origin, { ...diff, gitDiffTargetId: "other" }, "thread", [source, diff]), false);
  assert.equal(canRetainRecordedPatchOrigin(origin, null, "thread", [source, diff]), false);
});

function fixture() {
  class FocusDocument extends EventTarget {
    body = {};
    activeElement: unknown = this.body;
  }
  const doc = new FocusDocument();
  const frames = new Map<number, FrameRequestCallback>();
  let sequence = 0;
  let done = 0;
  let focused = "";
  let row: unknown = null;
  let selector = "";
  const trigger = { isConnected: true, focus: () => { focused = "trigger"; } };
  const replacement = { focus: () => { focused = "replacement"; } };
  const inside = new Set<unknown>([trigger]);
  const container = {
    ownerDocument: doc, scrollTop: 0, contains: (node: unknown) => inside.has(node),
    querySelector: (value: string) => { selector = value; return row; }, focus: () => { focused = "container"; },
  };
  const previousCss = globalThis.CSS;
  Object.defineProperty(globalThis, "CSS", { configurable: true, value: { escape: (value: string) => value } });
  const start = () => restoreRecordedPatchOrigin({
    container: container as unknown as HTMLElement, trigger: trigger as unknown as HTMLElement,
    itemId: "patch", path: "src/file.ts", index: 1, scrollTop: 123, onDone: () => { done++; },
    requestFrame: callback => { const id = ++sequence; frames.set(id, callback); return id; },
    cancelFrame: id => { frames.delete(id); },
  });
  const tick = () => {
    const next = [...frames.entries()];
    frames.clear();
    next.forEach(([, callback]) => callback(0));
  };
  const cleanup = () => { Object.defineProperty(globalThis, "CSS", { configurable: true, value: previousCss }); };
  return { doc, trigger, replacement, inside, container, start, tick, cleanup, setRow: (value: unknown) => { row = value; }, get focused() { return focused; }, get done() { return done; }, get selector() { return selector; } };
}

test("actual App return seam restores scroll and connected source row without scrolling focus", () => {
  const f = fixture();
  try {
    const stop = f.start();
    assert.equal(f.container.scrollTop, 123);
    f.tick();
    assert.equal(f.focused, "trigger");
    assert.equal(f.done, 1);
    stop();
  } finally { f.cleanup(); }
});

test("unmounted trigger resolves replacement virtual row; missing row safely falls back after bounded frames", () => {
  const f = fixture();
  try {
    f.trigger.isConnected = false;
    f.start(); f.tick();
    assert.equal(f.focused, "");
    assert.match(f.selector, /data-conversation-entry-ids="patch"/);
    assert.match(f.selector, /data-patch-file-index="1"/);
    assert.match(f.selector, /data-patch-file-path="src\/file.ts"/);
    f.setRow(f.replacement); f.tick();
    assert.equal(f.focused, "replacement");
    f.setRow(null); f.start(); f.tick(); f.tick(); f.tick();
    assert.equal(f.focused, "container");
  } finally { f.cleanup(); }
});

test("new pointer, keyboard or focus intent cancels return instead of stealing focus", () => {
  for (const type of ["pointerdown", "keydown", "focusin"]) {
    const f = fixture();
    try {
      f.start();
      f.doc.dispatchEvent(new Event(type));
      f.tick(); f.tick(); f.tick();
      assert.equal(f.focused, "", type);
      assert.equal(f.done, 1);
    } finally { f.cleanup(); }
  }
});

test("cleanup on source change cancels pending work; sibling composer outside scroll retains user focus", () => {
  const f = fixture();
  try {
    const stop = f.start();
    stop(); f.tick();
    assert.equal(f.focused, "");
    const composer = { closest: () => null };
    f.doc.activeElement = composer;
    assert.equal(f.container.contains(composer), false);
    f.start(); f.tick();
    assert.equal(f.focused, "");
    assert.equal(f.done, 1);
  } finally { f.cleanup(); }
});

test("normal workspace tab return is allowed while an unrelated focused control is preserved", () => {
  const f = fixture();
  try {
    const tab = { closest: () => tab };
    f.doc.activeElement = tab;
    f.start(); f.tick();
    assert.equal(f.focused, "trigger");
  } finally { f.cleanup(); }
});
