import test from "node:test";
import assert from "node:assert/strict";

import {
  applyStoredWorkspaceTabOrder,
  closeWorkspaceTabById,
  mergeWorkspaceTabOrder,
  readStoredWorkspaceTabOrder,
  reorderWorkspaceTabs,
  replaceWorkspaceTabIfChanged,
  resolveActiveWorkspaceTabId,
  sanitizeWorkspaceTabs,
  storeWorkspaceTabOrder,
  syncConversationWorkspaceTabs,
  upsertWorkspaceTab,
  type WorkspaceObjectTab,
} from "./workspaceTabs";

function makeStorage(initialValue: string | null = null) {
  let value = initialValue;
  return {
    getItem: () => value,
    setItem: (_key: string, nextValue: string) => {
      value = nextValue;
    },
    read: () => value,
  };
}

test("Config remains a singleton object tab through conversation sync and sanitization", () => {
  const config: WorkspaceObjectTab = { id: "config", kind: "config", title: "Config" };
  const tabs = upsertWorkspaceTab(upsertWorkspaceTab([], config), config);
  assert.deepEqual(tabs, [config]);
  assert.deepEqual(syncConversationWorkspaceTabs(tabs, new Map()), [config]);
  assert.deepEqual(sanitizeWorkspaceTabs([...tabs, config]), [config]);
});

function tab(id: string, kind: WorkspaceObjectTab["kind"]): WorkspaceObjectTab {
  return {
    id,
    kind,
    title: id,
  };
}

test("reorderWorkspaceTabs moves object tabs before or after the target", () => {
  const tabs = [
    tab("conversation:root", "conversation"),
    tab("file:root:/tmp/a.ts", "file"),
    tab("file:root:/tmp/b.ts", "file"),
  ];

  assert.deepEqual(
    reorderWorkspaceTabs(
      tabs,
      "file:root:/tmp/b.ts",
      "file:root:/tmp/a.ts",
    ).map((item) => item.id),
    ["conversation:root", "file:root:/tmp/b.ts", "file:root:/tmp/a.ts"],
  );
  assert.deepEqual(
    reorderWorkspaceTabs(
      tabs,
      "file:root:/tmp/a.ts",
      "file:root:/tmp/b.ts",
      "after",
    ).map((item) => item.id),
    ["conversation:root", "file:root:/tmp/b.ts", "file:root:/tmp/a.ts"],
  );
});

test("reorderWorkspaceTabs returns a copied order when ids cannot move", () => {
  const tabs = [
    tab("conversation:root", "conversation"),
    tab("file:root:/tmp/a.ts", "file"),
  ];

  const sameTab = reorderWorkspaceTabs(
    tabs,
    "conversation:root",
    "conversation:root",
  );
  assert.deepEqual(
    sameTab.map((item) => item.id),
    ["conversation:root", "file:root:/tmp/a.ts"],
  );
  assert.notEqual(sameTab, tabs);

  const missingTarget = reorderWorkspaceTabs(
    tabs,
    "conversation:root",
    "missing",
  );
  assert.deepEqual(
    missingTarget.map((item) => item.id),
    ["conversation:root", "file:root:/tmp/a.ts"],
  );
  assert.notEqual(missingTarget, tabs);
});

test("upsertWorkspaceTab updates an existing object tab without duplicating it", () => {
  const tabs = upsertWorkspaceTab([tab("conversation:root", "conversation")], {
    id: "conversation:root",
    kind: "conversation",
    title: "/root",
    subtitle: "Complete",
    threadId: "root",
  });

  assert.deepEqual(tabs, [
    {
      id: "conversation:root",
      kind: "conversation",
      title: "/root",
      subtitle: "Complete",
      threadId: "root",
    },
  ]);
});

test("replaceWorkspaceTabIfChanged preserves identity for unchanged tabs", () => {
  const tabs = [
    {
      id: "conversation:root",
      kind: "conversation" as const,
      title: "/root",
      subtitle: "Complete",
      threadId: "root",
    },
  ];

  const unchanged = replaceWorkspaceTabIfChanged(tabs, { ...tabs[0]! });
  assert.equal(unchanged, tabs);

  const changed = replaceWorkspaceTabIfChanged(tabs, {
    ...tabs[0]!,
    subtitle: "Running",
  });
  assert.notEqual(changed, tabs);
  assert.equal(changed[0]?.subtitle, "Running");
});

test("syncConversationWorkspaceTabs is idempotent for stable thread labels", () => {
  const tabs = [
    {
      id: "conversation:root",
      kind: "conversation" as const,
      title: "/root",
      subtitle: "Complete",
      threadId: "root",
    },
    tab("terminal:active", "terminal"),
  ];
  const replacement = {
    id: "conversation:root",
    kind: "conversation" as const,
    title: "/root",
    subtitle: "Complete",
    threadId: "root",
  };

  assert.equal(
    syncConversationWorkspaceTabs(tabs, new Map([["root", replacement]])),
    tabs,
  );
  assert.deepEqual(
    syncConversationWorkspaceTabs(tabs, new Map()).map((item) => item.id),
    ["terminal:active"],
  );
});

test("closeWorkspaceTabById removes only the central workspace tab", () => {
  const tabs = [
    tab("conversation:root", "conversation"),
    tab("file:root:/tmp/a.ts", "file"),
    tab("browser:main", "browser"),
    tab("terminal:root", "terminal"),
  ];

  assert.deepEqual(
    closeWorkspaceTabById(tabs, "file:root:/tmp/a.ts").map((item) => item.id),
    ["conversation:root", "browser:main", "terminal:root"],
  );
  assert.deepEqual(
    closeWorkspaceTabById(tabs, "missing").map((item) => item.id),
    tabs.map((item) => item.id),
  );
});

test("resolveActiveWorkspaceTabId keeps tab and panel visibility in sync", () => {
  const tabs = [
    tab("conversation:root", "conversation"),
    tab("file:root:/tmp/a.ts", "file"),
    tab("browser:main", "browser"),
  ];

  assert.equal(
    resolveActiveWorkspaceTabId(
      tabs,
      "file:root:/tmp/a.ts",
      "conversation:root",
    ),
    "file:root:/tmp/a.ts",
  );
  assert.equal(
    resolveActiveWorkspaceTabId(
      tabs,
      "conversation:missing",
      "conversation:root",
    ),
    "conversation:root",
  );
  assert.equal(
    resolveActiveWorkspaceTabId(tabs, null, "conversation:missing"),
    "conversation:root",
  );
  assert.equal(
    resolveActiveWorkspaceTabId([], null, "conversation:root"),
    null,
  );
});

test("sanitizeWorkspaceTabs drops invalid and duplicate object tabs", () => {
  assert.deepEqual(
    sanitizeWorkspaceTabs([
      tab("conversation:root", "conversation"),
      tab("diff:worktree:unstaged:package.json", "diff"),
      tab("conversation:root", "conversation"),
      { id: "", kind: "file", title: "bad" } as WorkspaceObjectTab,
      { id: "surface:files", kind: "files", title: "Files" } as never,
    ]).map((item) => item.id),
    ["conversation:root", "diff:worktree:unstaged:package.json"],
  );
});

test("stored workspace object tab order is best effort", () => {
  const storage = makeStorage(
    JSON.stringify(["file:root:/tmp/b.ts", 1, "conversation:root"]),
  );

  assert.deepEqual(readStoredWorkspaceTabOrder(storage), [
    "file:root:/tmp/b.ts",
    "conversation:root",
  ]);

  const ordered = applyStoredWorkspaceTabOrder(
    [
      tab("conversation:root", "conversation"),
      tab("file:root:/tmp/a.ts", "file"),
      tab("file:root:/tmp/b.ts", "file"),
    ],
    readStoredWorkspaceTabOrder(storage),
  );
  assert.deepEqual(
    ordered.map((item) => item.id),
    ["file:root:/tmp/b.ts", "conversation:root", "file:root:/tmp/a.ts"],
  );

  storeWorkspaceTabOrder(ordered, storage);

  assert.deepEqual(JSON.parse(storage.read() ?? "[]"), [
    "file:root:/tmp/b.ts",
    "conversation:root",
    "file:root:/tmp/a.ts",
  ]);
});

test("stored workspace object tab order ignores unavailable storage and malformed data", () => {
  assert.deepEqual(readStoredWorkspaceTabOrder(null), []);
  assert.deepEqual(readStoredWorkspaceTabOrder(makeStorage("{bad json")), []);
  assert.deepEqual(readStoredWorkspaceTabOrder(makeStorage("{}")), []);

  const throwingStorage = {
    getItem: () => {
      throw new Error("storage unavailable");
    },
    setItem: () => {
      throw new Error("storage unavailable");
    },
    read: () => null,
  };

  assert.deepEqual(readStoredWorkspaceTabOrder(throwingStorage), []);
  assert.deepEqual(
    storeWorkspaceTabOrder(
      [tab("conversation:root", "conversation")],
      throwingStorage,
      [],
    ),
    ["conversation:root"],
  );
});

test("workspace tab order storage preserves ids that are not live yet", () => {
  const storage = makeStorage();
  const liveTabs = [tab("conversation:a", "conversation")];
  const previousOrder = ["conversation:b", "conversation:a"];

  assert.deepEqual(mergeWorkspaceTabOrder(liveTabs, previousOrder), [
    "conversation:b",
    "conversation:a",
  ]);
  assert.deepEqual(storeWorkspaceTabOrder(liveTabs, storage, previousOrder), [
    "conversation:b",
    "conversation:a",
  ]);
  assert.deepEqual(JSON.parse(storage.read() ?? "[]"), [
    "conversation:b",
    "conversation:a",
  ]);
});
