const { test } = require("node:test");
const assert = require("node:assert/strict");
const { createMcpThreadTokenStore } = require("./mcpThreadTokens.cjs");

test("issues random per-thread tokens and resolves them to thread ids", () => {
  const store = createMcpThreadTokenStore();
  const first = store.issue("thread-A", { kind: "acp" });
  const second = store.issue("thread-B");

  assert.equal(first.threadId, "thread-A");
  assert.equal(first.kind, "acp");
  assert.equal(second.kind, "native");
  assert.match(first.token, /^[0-9a-f]{64}$/);
  assert.notEqual(first.token, second.token);
  assert.equal(store.resolve(first.token), "thread-A");
  assert.deepEqual(store.resolveEntry(first.token), {
    threadId: "thread-A",
    kind: "acp",
    issuedAt: first.issuedAt,
  });
  assert.equal(store.resolve("not-a-token"), null);
  assert.equal(store.kindForThread("thread-A"), "acp");
  assert.equal(store.isAcpThread("thread-A"), true);
  assert.equal(store.isAcpThread("thread-B"), false);
  assert.equal(store.isAcpThread("missing"), false);
});

test("re-issuing a thread token rotates and invalidates the previous token", () => {
  let next = 0;
  const store = createMcpThreadTokenStore({
    randomToken: () => `token-${++next}`,
    now: () => 123,
  });
  const first = store.issue("thread-A", { kind: "acp" });
  const second = store.issue("thread-A", { kind: "native" });

  assert.equal(first.token, "token-1");
  assert.equal(second.token, "token-2");
  assert.equal(store.resolve(first.token), null);
  assert.equal(store.resolve(second.token), "thread-A");
  assert.equal(store.kindForThread("thread-A"), "native");
  assert.equal(store.isAcpThread("thread-A"), false);
});

test("revoke invalidates the thread token and clear drops all tokens", () => {
  const store = createMcpThreadTokenStore();
  const a = store.issue("thread-A");
  const b = store.issue("thread-B", { kind: "acp" });

  assert.equal(store.revoke("thread-A"), true);
  assert.equal(store.revoke("thread-A"), false);
  assert.equal(store.resolve(a.token), null);
  assert.equal(store.resolve(b.token), "thread-B");
  assert.equal(store.isAcpThread("thread-A"), false);
  assert.equal(store.isAcpThread("thread-B"), true);

  store.clear();
  assert.equal(store.resolve(b.token), null);
  assert.equal(store.kindForThread("thread-B"), null);
});

test("rejects empty thread ids and defaults unknown kinds to native", () => {
  let next = 0;
  const store = createMcpThreadTokenStore({ randomToken: () => `token-${++next}` });
  assert.throws(() => store.issue("  "), /non-empty threadId/);
  const issued = store.issue("thread-A", { kind: "unknown" });
  assert.equal(issued.kind, "native");
  assert.equal(store.isAcpThread("thread-A"), false);
});

test("forgetThreadKind clears the remembered ACP kind after revoke so the id can be reused as native", () => {
  const store = createMcpThreadTokenStore();
  store.issue("thread-A", { kind: "acp" });
  store.revoke("thread-A");
  // revoke alone keeps the kind so a revoked ACP thread cannot fall back to native.
  assert.equal(store.isAcpThread("thread-A"), true);
  assert.equal(store.forgetThreadKind("thread-A"), true);
  assert.equal(store.isAcpThread("thread-A"), false);
  assert.equal(store.forgetThreadKind("thread-A"), false);
  const native = store.issue("thread-A", { kind: "native" });
  assert.equal(native.kind, "native");
  assert.equal(store.isAcpThread("thread-A"), false);
});
