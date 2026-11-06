import assert from "node:assert/strict";
import test from "node:test";
import {
  WORKSPACE_OBJECT_DRAG_TYPE,
  hasWorkspaceObjectDragData,
  readWorkspaceObjectDragData,
  writeWorkspaceObjectDragData,
  type WorkspaceObjectDragPayload,
} from "./workspaceObjectDrag";

test("workspace drag detects modern, legacy and arraylike browser types", () => {
  assert.equal(hasWorkspaceObjectDragData({ types: [WORKSPACE_OBJECT_DRAG_TYPE] }), true);
  assert.equal(hasWorkspaceObjectDragData({ types: ["text/plain"] }), false);
  const calls: string[] = [];
  const legacy = {
    length: 1,
    0: WORKSPACE_OBJECT_DRAG_TYPE,
    item: () => WORKSPACE_OBJECT_DRAG_TYPE,
    contains: (type: string) => { calls.push(type); return true; },
  };
  assert.equal(hasWorkspaceObjectDragData({ types: legacy }), true);
  assert.deepEqual(calls, [WORKSPACE_OBJECT_DRAG_TYPE]);
  assert.equal(hasWorkspaceObjectDragData({
    types: { 0: WORKSPACE_OBJECT_DRAG_TYPE, length: 1 },
  }), true);
  assert.equal(hasWorkspaceObjectDragData({ types: { length: 0 } }), false);
  const both = Object.assign([WORKSPACE_OBJECT_DRAG_TYPE], {
    contains: () => { throw new Error("includes must take precedence"); },
  });
  assert.equal(hasWorkspaceObjectDragData({ types: both }), true);
});

test("raw workspace drag kinds retain exact identity-free shapes", () => {
  for (const kind of ["file", "browser", "terminal"]) {
    assert.deepEqual(readWorkspaceObjectDragData({ getData: () => kind }), { kind });
  }
});

test("JSON workspace drag keeps concrete identities and active fallback", () => {
  const read = (value: unknown) => readWorkspaceObjectDragData({
    getData: () => JSON.stringify(value),
  });
  assert.deepEqual(read({ kind: "file", ignored: true }), { kind: "file" });
  for (const id of [undefined, "", 7]) {
    assert.deepEqual(read({ kind: "browser", browserTabId: id }), {
      kind: "browser", browserTabId: "active", title: null, url: null,
    });
    assert.deepEqual(read({ kind: "terminal", terminalTabId: id }), {
      kind: "terminal", terminalTabId: "active", sessionId: null,
      threadId: null, title: null, cwd: null, commandItemId: null,
      command: null, status: null,
    });
  }
  assert.deepEqual(read({
    kind: "browser", browserTabId: "browser-2", title: "Docs", url: "https://example.test",
  }), {
    kind: "browser", browserTabId: "browser-2", title: "Docs", url: "https://example.test",
  });
  for (const raw of ["", "{", "null", "[]", "7", '"browser"', '{"kind":"unknown"}']) {
    assert.equal(readWorkspaceObjectDragData({ getData: () => raw }), null);
  }
});

test("workspace drag writers preserve kind-only JSON and concrete roundtrips", () => {
  let raw = "";
  const transfer: Pick<DataTransfer, "effectAllowed" | "setData" | "getData"> = {
    effectAllowed: "none",
    setData: (type, value) => { assert.equal(type, WORKSPACE_OBJECT_DRAG_TYPE); raw = value; },
    getData: () => raw,
  };
  const kinds: WorkspaceObjectDragPayload["kind"][] = ["file", "browser", "terminal"];
  for (const kind of kinds) {
    writeWorkspaceObjectDragData(transfer, kind);
    assert.deepEqual(JSON.parse(raw), { kind });
    assert.equal(transfer.effectAllowed, "move");
  }
  const payloads: WorkspaceObjectDragPayload[] = [
    { kind: "file" },
    { kind: "browser", browserTabId: "browser-2", title: "Docs", url: "https://example.test" },
    { kind: "terminal", terminalTabId: "terminal-2", sessionId: "session-2",
      threadId: "thread-2", title: "Shell", cwd: "/repo", commandItemId: "command-2",
      command: "pwd", status: "running" },
  ];
  for (const payload of payloads) {
    writeWorkspaceObjectDragData(transfer, payload);
    assert.deepEqual(readWorkspaceObjectDragData(transfer), payload);
  }
});
