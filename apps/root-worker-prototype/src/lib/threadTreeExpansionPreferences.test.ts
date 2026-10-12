import assert from "node:assert/strict";
import test from "node:test";

import {
  collapsedThreadIdsFromPreferences,
  emptyThreadTreeSelectionRevealState,
  expandedThreadIdsFromPreferences,
  MAX_THREAD_TREE_EXPANSION_PREFERENCES,
  readThreadTreeExpansionPreferences,
  reconcileThreadTreeSelectionReveal,
  reconcileThreadTreeExpansionPreferences,
  removeThreadTreeExpansionPreferences,
  removeThreadTreeSelectionRevealIds,
  setThreadTreeExpansionPreference,
  storeThreadTreeExpansionPreferences,
  suppressProjectTreeSelectionReveal,
  suppressThreadTreeSelectionReveal,
  type ThreadTreeExpansionPreferences,
} from "./threadTreeExpansionPreferences";

function makeStorage(initialValue: string | null = null) {
  let value = initialValue;
  return {
    getItem: () => value,
    setItem: (_key: string, next: string) => {
      value = next;
    },
    read: () => value,
  };
}

const emptyPreferences = (): ThreadTreeExpansionPreferences => ({
  version: 1,
  entries: [],
});

test("thread tree preferences default collapsed and preserve explicit identities", () => {
  let preferences = emptyPreferences();
  assert.deepEqual([...expandedThreadIdsFromPreferences(preferences)], []);

  preferences = setThreadTreeExpansionPreference(
    preferences,
    "thread-a",
    true,
    10,
  );
  preferences = setThreadTreeExpansionPreference(
    preferences,
    "thread-b",
    false,
    20,
  );

  assert.deepEqual(
    [...expandedThreadIdsFromPreferences(preferences)],
    ["thread-a"],
  );
  assert.deepEqual(
    preferences.entries.map((entry) => [entry.threadId, entry.expanded]),
    [
      ["thread-a", true],
      ["thread-b", false],
    ],
  );
});

test("expanding a parent does not recursively expand its descendants", () => {
  const preferences = setThreadTreeExpansionPreference(
    emptyPreferences(),
    "parent",
    true,
    10,
  );

  assert.deepEqual(
    [...collapsedThreadIdsFromPreferences(["parent", "child"], preferences)],
    ["child"],
  );
});

test("selection reveal only opens the supplied ancestor chain", () => {
  const collapsed = collapsedThreadIdsFromPreferences(
    ["parent", "child", "unrelated"],
    emptyPreferences(),
    new Set(["parent", "child"]),
  );

  assert.deepEqual([...collapsed], ["unrelated"]);
});

test("thread tree preferences restore across reload and ignore malformed storage", () => {
  const storage = makeStorage();
  const preferences = setThreadTreeExpansionPreference(
    emptyPreferences(),
    "thread-a",
    true,
    10,
  );
  storeThreadTreeExpansionPreferences(preferences, storage);

  assert.deepEqual(readThreadTreeExpansionPreferences(storage), preferences);
  assert.deepEqual(
    readThreadTreeExpansionPreferences(makeStorage("{broken")),
    emptyPreferences(),
  );
  assert.deepEqual(
    readThreadTreeExpansionPreferences({
      getItem: () => {
        throw new Error("storage unavailable");
      },
      setItem: () => undefined,
    }),
    emptyPreferences(),
  );
});

test("thread tree preference restore ignores invalid entries without losing valid choices", () => {
  const storage = makeStorage(
    JSON.stringify({
      version: 1,
      entries: [
        { threadId: 42, expanded: true, updatedAt: 5 },
        { threadId: "valid", expanded: true, updatedAt: 10 },
      ],
    }),
  );

  assert.deepEqual(readThreadTreeExpansionPreferences(storage).entries, [
    { threadId: "valid", expanded: true, updatedAt: 10 },
  ]);
});

test("thread tree preferences keep interaction state when persistence fails", () => {
  const preferences = setThreadTreeExpansionPreference(
    emptyPreferences(),
    "thread-a",
    true,
    10,
  );

  assert.doesNotThrow(() =>
    storeThreadTreeExpansionPreferences(preferences, {
      getItem: () => null,
      setItem: () => {
        throw new Error("storage unavailable");
      },
    }),
  );
  assert.deepEqual(
    [...expandedThreadIdsFromPreferences(preferences)],
    ["thread-a"],
  );
});

test("thread tree preferences reconcile deleted identities without label coupling", () => {
  let preferences = setThreadTreeExpansionPreference(
    emptyPreferences(),
    "same-label-a",
    true,
    10,
  );
  preferences = setThreadTreeExpansionPreference(
    preferences,
    "same-label-b",
    false,
    20,
  );

  const reconciled = reconcileThreadTreeExpansionPreferences(
    preferences,
    new Set(["same-label-b"]),
  );
  assert.deepEqual(reconciled.entries, [
    { threadId: "same-label-b", expanded: false, updatedAt: 20 },
  ]);
  assert.deepEqual(
    removeThreadTreeExpansionPreferences(preferences, new Set(["same-label-b"]))
      .entries,
    [{ threadId: "same-label-a", expanded: true, updatedAt: 10 }],
  );
});

test("thread tree preferences remain bounded and retain the newest explicit choices", () => {
  let preferences = emptyPreferences();
  for (
    let index = 0;
    index < MAX_THREAD_TREE_EXPANSION_PREFERENCES + 20;
    index += 1
  ) {
    preferences = setThreadTreeExpansionPreference(
      preferences,
      `thread-${index}`,
      index % 2 === 0,
      index,
    );
  }

  assert.equal(
    preferences.entries.length,
    MAX_THREAD_TREE_EXPANSION_PREFERENCES,
  );
  assert.equal(preferences.entries[0]?.threadId, "thread-20");
  assert.equal(
    preferences.entries.at(-1)?.threadId,
    `thread-${MAX_THREAD_TREE_EXPANSION_PREFERENCES + 19}`,
  );
});

test("selection reveal remains temporary and manual collapse retains ownership through refresh", () => {
  const preferences = emptyPreferences();
  let revealState = reconcileThreadTreeSelectionReveal({
    state: emptyThreadTreeSelectionRevealState(),
    selectedThreadId: "grandchild",
    threadIds: ["child"],
    projectId: "project:alpha",
    explicitlyExpandedThreadIds: expandedThreadIdsFromPreferences(preferences),
    collapsedProjectIds: new Set(["project:alpha"]),
  });

  assert.deepEqual(revealState.revealedThreadIds, ["child"]);
  assert.deepEqual(revealState.revealedProjectIds, ["project:alpha"]);
  assert.deepEqual(preferences, emptyPreferences());

  revealState = suppressThreadTreeSelectionReveal(revealState, "child");
  revealState = suppressProjectTreeSelectionReveal(
    revealState,
    "project:alpha",
  );
  revealState = reconcileThreadTreeSelectionReveal({
    state: revealState,
    selectedThreadId: "grandchild",
    threadIds: ["new-parent", "child"],
    projectId: "project:alpha",
    explicitlyExpandedThreadIds: new Set(),
    collapsedProjectIds: new Set(["project:alpha"]),
  });

  assert.deepEqual(revealState.revealedThreadIds, ["new-parent"]);
  assert.deepEqual(revealState.revealedProjectIds, []);
  assert.deepEqual(revealState.suppressedThreadIds, ["child"]);
});

test("selection change clears suppression while deleted identities are removed", () => {
  let revealState = suppressThreadTreeSelectionReveal(
    reconcileThreadTreeSelectionReveal({
      state: emptyThreadTreeSelectionRevealState(),
      selectedThreadId: "grandchild",
      threadIds: ["child"],
      projectId: "project:alpha",
      explicitlyExpandedThreadIds: new Set(),
      collapsedProjectIds: new Set(["project:alpha"]),
    }),
    "child",
  );
  revealState = removeThreadTreeSelectionRevealIds(
    revealState,
    new Set(["child"]),
  );
  assert.deepEqual(revealState.suppressedThreadIds, []);

  revealState = reconcileThreadTreeSelectionReveal({
    state: revealState,
    selectedThreadId: "other-grandchild",
    threadIds: ["child"],
    projectId: "project:alpha",
    explicitlyExpandedThreadIds: new Set(),
    collapsedProjectIds: new Set(["project:alpha"]),
  });
  assert.deepEqual(revealState.revealedThreadIds, ["child"]);
  assert.deepEqual(revealState.suppressedThreadIds, []);
});
