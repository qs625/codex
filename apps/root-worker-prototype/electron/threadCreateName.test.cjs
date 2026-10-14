const assert = require("node:assert/strict");
const test = require("node:test");

const {
  resolveInitialThreadName,
} = require("./threadCreateName.cjs");

test("typed Chat placeholder does not become a durable initial name", () => {
  assert.equal(
    resolveInitialThreadName({ threadMode: "chat", name: "Chat" }),
    null,
  );
  assert.equal(
    resolveInitialThreadName({ threadMode: "chat", name: "  Chat  " }),
    null,
  );
});

test("explicit Chat and Project names remain durable", () => {
  assert.equal(
    resolveInitialThreadName({
      threadMode: "chat",
      name: "Release planning",
    }),
    "Release planning",
  );
  assert.equal(
    resolveInitialThreadName({ threadMode: "project", name: "Chat" }),
    "Chat",
  );
  assert.equal(
    resolveInitialThreadName({
      threadMode: "project",
      name: "  Project chat  ",
    }),
    "Project chat",
  );
});

test("missing and blank names do not trigger a durable rename", () => {
  assert.equal(resolveInitialThreadName({ threadMode: "chat" }), null);
  assert.equal(
    resolveInitialThreadName({ threadMode: "project", name: "   " }),
    null,
  );
});
