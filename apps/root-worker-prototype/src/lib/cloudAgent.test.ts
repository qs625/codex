import test from "node:test";
import assert from "node:assert/strict";

import {
  botSetupPollFromPayload,
  botSetupStartFromPayload,
  buildCloudAgentTree,
  isValidAgentName,
  normalizeInstance,
  normalizeInstanceList,
  normalizeRow,
  type CloudAgentRow,
} from "./cloudAgent";

function row(patch: Partial<CloudAgentRow> = {}): CloudAgentRow {
  return {
    threadId: "thread-0c1f0001",
    name: "客服助手",
    status: "running",
    statusLabel: "运行中",
    errorMessage: "",
    ...patch,
  };
}

test("status comes from backend fields only, unknown values stay raw", () => {
  const running = normalizeRow({ thread_id: "t1", status: "running", identity: "bot" });
  assert.equal(running.status, "running");
  assert.equal(running.statusLabel, "running");

  const stopped = normalizeRow({ thread_id: "t2", status: "stopped", identity: "bot" });
  assert.equal(stopped.status, "stopped");
  assert.equal(stopped.statusLabel, "stopped");

  const unknown = normalizeRow({ thread_id: "t3", status: "quarantined", identity: "whatever" });
  assert.equal(unknown.status, "unknown");
  assert.equal(unknown.statusLabel, "quarantined");

  // A startup failure must not collapse into "unknown": it drives the failure
  // alert and composer lock.
  const failed = normalizeRow({ thread_id: "t4", status: "failed" });
  assert.equal(failed.status, "failed");
  const sandboxFailed = normalizeRow({
    thread_id: "t5",
    status: "sandbox_start_failed",
  });
  assert.equal(sandboxFailed.status, "failed");
});

test("list payload accepts both envelopes and drops rows without a thread id", () => {
  assert.equal(normalizeInstanceList({ instances: [{ thread_id: "t" }] }).length, 1);
  assert.equal(normalizeInstanceList([{ threadId: "t2" }]).length, 1);
  assert.equal(normalizeInstanceList({ instances: [{ status: "running" }] }).length, 0);
  assert.equal(normalizeInstanceList(null).length, 0);
});

test("pending spawn rows normalize to the pending status", () => {
  for (const raw of ["pending", "creating", "queued", "provisioning", "创建中"]) {
    const row = normalizeRow({ thread_id: "spawn-1", status: raw, spawn_id: "spawn-1" });
    assert.equal(row.status, "pending", `raw=${raw}`);
    assert.equal(row.spawnId, "spawn-1");
    assert.equal(row.statusLabel, raw);
  }
  const pending = normalizeRow({ thread_id: "spawn-1", status: "pending" });
  assert.equal(pending.status, "pending");
});

test("row errors come from the control service error field, legacy names still work", () => {
  const failed = normalizeRow({
    thread_id: "thread-f",
    status: "failed",
    error: "sandbox quota exhausted",
  });
  assert.equal(failed.errorMessage, "sandbox quota exhausted");
  const legacy = normalizeRow({
    thread_id: "thread-l",
    status: "failed",
    error_code: "sandbox_start_failed",
    error_message: "legacy message",
  });
  assert.equal(legacy.errorMessage, "legacy message");
  const warning = normalizeRow({ thread_id: "thread-w", status: "running", error: "bot bind failed" });
  assert.equal(warning.status, "running");
  assert.equal(warning.errorMessage, "bot bind failed");
});

test("row path and parent_path feed the cloud thread's client agent path", () => {
  const row = normalizeRow({
    thread_id: "thread-p",
    status: "running",
    name: "qs_bot",
    path: "/qs_bot",
    parent_path: "/",
  });
  assert.equal(row.path, "/qs_bot");
  assert.equal(row.parentPath, "/");

  const nested = normalizeRow({
    threadId: "thread-child",
    status: "running",
    path: "  /owner/qs_bot  ",
    parentPath: "/owner",
  });
  assert.equal(nested.path, "/owner/qs_bot");
  assert.equal(nested.parentPath, "/owner");

  // Missing or blank paths degrade to null instead of an empty string.
  const blank = normalizeRow({ thread_id: "thread-b", status: "running", path: "  " });
  assert.equal(blank.path, null);
  assert.equal(blank.parentPath, null);
});

test("normalizeInstance reads the single-instance poll payload and accepts a wrapped row", () => {
  const polled = normalizeInstance({
    ok: true,
    threadId: "thread-real",
    spawnId: "spawn-placeholder",
    status: "running",
    error: "",
    name: "客服助手",
    description: "售前咨询",
    sandbox_session_id: "session-1",
    endpoint_url: "https://sandbox.example",
    created_at: "1796889065Z",
  });
  assert.equal(polled.threadId, "thread-real");
  assert.equal(polled.status, "running");

  const pending = normalizeInstance({
    threadId: "spawn-placeholder",
    spawnId: "spawn-placeholder",
    status: "pending",
  });
  assert.equal(pending.status, "pending");
  assert.equal(pending.threadId, "spawn-placeholder");

  const failed = normalizeInstance({
    instance: {
      thread_id: "thread-f",
      status: "failed",
      error: "spawn interrupted by control-plane restart",
    },
  });
  assert.equal(failed.status, "failed");
  assert.equal(failed.errorMessage, "spawn interrupted by control-plane restart");
});

test("bot setup payloads normalize start and poll states", () => {
  assert.deepEqual(
    botSetupStartFromPayload({ setupId: "setup-1", url: "https://feishu.example/verify" }),
    { setupId: "setup-1", url: "https://feishu.example/verify" },
  );
  assert.deepEqual(botSetupPollFromPayload({ state: "ready", appId: "cli_ready" }), {
    state: "ready",
    appId: "cli_ready",
    warnings: [],
    message: "",
  });
  assert.equal(botSetupPollFromPayload({ state: "denied", message: "no" }).state, "failed");
  assert.equal(botSetupPollFromPayload({ state: "expired" }).state, "expired");
  assert.deepEqual(botSetupPollFromPayload({ state: "pending", warnings: ["a", 1] }).warnings, ["a"]);
});

test("helpers: name validation", () => {
  assert.equal(isValidAgentName("客服助手"), true);
  assert.equal(isValidAgentName("   "), false);
  assert.equal(isValidAgentName("x".repeat(41)), false);
});

test("cloud rows without parentage stay flat under the virtual root", () => {
  const tree = buildCloudAgentTree([
    row({ threadId: "t1", name: "A" }),
    row({ threadId: "t2", name: "B" }),
  ]);

  assert.deepEqual(
    tree.map((node) => [node.row.threadId, node.depth, node.children.length]),
    [
      ["t1", 0, 0],
      ["t2", 0, 0],
    ],
  );
});

test("cloud rows with parentage nest under their parent and ignore orphan or cyclic links", () => {
  const tree = buildCloudAgentTree([
    row({ threadId: "root", name: "Root" }),
    row({ threadId: "child", name: "Child", parentThreadId: "root" }),
    row({ threadId: "grandchild", name: "Grandchild", parentThreadId: "child" }),
    row({ threadId: "orphan", name: "Orphan", parentThreadId: "missing" }),
    row({ threadId: "cycle-a", name: "Cycle A", parentThreadId: "cycle-b" }),
    row({ threadId: "cycle-b", name: "Cycle B", parentThreadId: "cycle-a" }),
  ]);

  assert.deepEqual(
    tree.map((node) => node.row.threadId),
    ["root", "orphan"],
  );
  assert.equal(tree[0]?.children[0]?.row.threadId, "child");
  assert.equal(tree[0]?.children[0]?.depth, 1);
  assert.equal(tree[0]?.children[0]?.children[0]?.row.threadId, "grandchild");
  assert.equal(tree[0]?.children[0]?.children[0]?.depth, 2);
});
