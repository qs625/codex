import test from "node:test";
import assert from "node:assert/strict";
import {
  terminalTabTitle,
  terminalUserTabIndexes,
  type TerminalTabLabelContext,
} from "./terminalTabLabel";

const context = (overrides: Partial<TerminalTabLabelContext> = {}) =>
  ({
    terminal: "Terminal",
    indexed: (index: number) => `Terminal ${index}`,
    userIndex: 1,
    userCount: 1,
    ...overrides,
  }) satisfies TerminalTabLabelContext;

test("user shell tabs are labeled by origin instead of the shell executable", () => {
  assert.equal(
    terminalTabTitle({ origin: "user", title: "" }, context()),
    "Terminal",
  );
  assert.equal(
    terminalTabTitle({ origin: "user", title: "fish" }, context()),
    "Terminal",
    "legacy shell-name titles must not leak into the tab label",
  );
});

test("model command tabs keep their command text", () => {
  assert.equal(
    terminalTabTitle({ origin: "model", title: "pnpm test" }, context()),
    "pnpm test",
  );
  assert.equal(
    terminalTabTitle(
      { origin: "model", title: "", commandItemId: "call-7" },
      context(),
    ),
    "call-7",
  );
  assert.equal(
    terminalTabTitle({ origin: "model", title: null }, context()),
    "Terminal",
  );
});

test("multiple user shells are numbered so tabs stay distinguishable", () => {
  const { indexes, count } = terminalUserTabIndexes([
    { id: "user-1", origin: "user", title: "" },
    { id: "model-1", origin: "model", title: "pnpm test" },
    { id: "user-2", origin: "user", title: "" },
  ]);
  assert.equal(count, 2);
  assert.equal(indexes.get("user-1"), 1);
  assert.equal(indexes.get("user-2"), 2);
  assert.equal(indexes.has("model-1"), false);
  assert.equal(
    terminalTabTitle(
      { origin: "user", title: "" },
      context({ userIndex: 2, userCount: 2 }),
    ),
    "Terminal 2",
  );
});

test("a single user shell is not numbered", () => {
  const { indexes, count } = terminalUserTabIndexes([
    { id: "user-1", origin: "user", title: "zsh" },
  ]);
  assert.equal(count, 1);
  assert.equal(indexes.get("user-1"), 1);
  assert.equal(
    terminalTabTitle(
      { origin: "user", title: "zsh" },
      context({ userIndex: 1, userCount: 1 }),
    ),
    "Terminal",
  );
});
