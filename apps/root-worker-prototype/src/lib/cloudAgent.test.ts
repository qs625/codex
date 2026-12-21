import test from "node:test";
import assert from "node:assert/strict";

import {
  botSetupPollFromPayload,
  botSetupStartFromPayload,
  buildCloudAgentTree,
  cloudAgentCounts,
  cloudAgentDotTone,
  cloudAgentTone,
  filterCloudAgents,
  formatCountdown,
  formatCreatedAt,
  isValidAgentName,
  normalizeInstance,
  normalizeInstanceList,
  normalizeProfileList,
  normalizeRow,
  shortSessionId,
  shortThreadId,
  type CloudAgentRow,
} from "./cloudAgent";
import { cloudAgentFailureCopyKey } from "./cloudAgentFailure";
import { en as cloudAgentEn, zhCN as cloudAgentZh } from "../i18n/catalogs/cloudAgent";

function row(patch: Partial<CloudAgentRow> = {}): CloudAgentRow {
  return {
    threadId: "thread-0c1f0001",
    sandboxSessionId: "session-s-8f21abc",
    name: "客服助手",
    botName: "客服小助手",
    appId: "cli_a7f3abcd9c",
    profileName: "morpheus-bot-a7f3",
    identity: "bot",
    status: "running",
    statusLabel: "运行中",
    userExpiryLabel: "",
    userExpired: false,
    createdAt: "1796889065Z",
    feishuUrl: null,
    errorCode: "",
    errorMessage: "",
    messageDelivery: "unknown",
    ...patch,
  };
}

test("status/identity come from backend fields only, unknown values stay raw", () => {
  const running = normalizeRow({ thread_id: "t1", status: "running", identity: "bot" });
  assert.equal(running.status, "running");
  assert.equal(running.statusLabel, "running");
  assert.equal(running.identity, "bot");

  const stopped = normalizeRow({ thread_id: "t2", status: "stopped", identity: "bot" });
  assert.equal(stopped.status, "stopped");
  assert.equal(stopped.statusLabel, "stopped");

  const unknown = normalizeRow({ thread_id: "t3", status: "quarantined", identity: "whatever" });
  assert.equal(unknown.status, "unknown");
  assert.equal(unknown.statusLabel, "quarantined");
  assert.equal(unknown.identity, "unknown");

  // A startup failure must not collapse into "unknown": it drives the failure
  // alert and composer lock.
  const failed = normalizeRow({ thread_id: "t4", status: "failed" });
  assert.equal(failed.status, "failed");
  assert.equal(cloudAgentTone(failed), "failed");
  // Status dots must stay muted; only list label/detail alert use red.
  assert.equal(cloudAgentDotTone(failed), "stopped");
  const sandboxFailed = normalizeRow({
    thread_id: "t5",
    status: "sandbox_start_failed",
  });
  assert.equal(sandboxFailed.status, "failed");
});

test("expiry is rendered verbatim and never computed locally", () => {
  const soon = row({
    identity: "bot+user",
    userExpiryLabel: "6 天后过期",
  });
  assert.equal(soon.userExpiryLabel, "6 天后过期");
  assert.equal(soon.userExpired, false);
  assert.equal(cloudAgentTone(soon), "attention");

  const expired = row({ identity: "bot+user", userExpiryLabel: "已过期", userExpired: true });
  assert.equal(expired.userExpired, true);
  assert.equal(cloudAgentTone(expired), "attention");

  const stopped = row({ status: "stopped", statusLabel: "已停止" });
  assert.equal(cloudAgentTone(stopped), "stopped");

  // A plain authorization label must stay green, not turn amber.
  const authorized = row({ identity: "bot+user", userExpiryLabel: "已授权" });
  assert.equal(cloudAgentTone(authorized), "ok");

  const unknown = row({ status: "unknown", statusLabel: "quarantined" });
  assert.equal(cloudAgentTone(unknown), "unknown");
});

test("filters: authorization-needed counts only expired, not expiring", () => {
  const rows = [
    row({ threadId: "a", name: "客服助手" }),
    row({
      threadId: "b",
      name: "数据小助",
      identity: "bot+user",
      userExpiryLabel: "6 天后过期",
    }),
    row({
      threadId: "c",
      name: "值班助手",
      identity: "bot+user",
      userExpiryLabel: "已过期",
      userExpired: true,
    }),
    row({ threadId: "d", name: "发布机器人", status: "stopped", statusLabel: "已停止" }),
  ];
  const counts = cloudAgentCounts(rows);
  assert.deepEqual(counts, { all: 4, running: 3, pending: 0, needsAuth: 1, stopped: 1 });
  assert.deepEqual(
    filterCloudAgents(rows, "needs_auth").map((item) => item.threadId),
    ["c"],
  );
  assert.deepEqual(
    filterCloudAgents(rows, "running").map((item) => item.threadId),
    ["a", "b", "c"],
  );
  assert.deepEqual(
    filterCloudAgents(rows, "all", "数据").map((item) => item.threadId),
    ["b"],
  );
});

test("list payload accepts both envelopes and drops rows without a thread id", () => {
  assert.equal(normalizeInstanceList({ instances: [{ thread_id: "t" }] }).length, 1);
  assert.equal(normalizeInstanceList([{ threadId: "t2" }]).length, 1);
  assert.equal(normalizeInstanceList({ instances: [{ status: "running" }] }).length, 0);
  assert.equal(normalizeInstanceList(null).length, 0);
});

test("pending spawn rows normalize to the pending status and stay out of running/stopped counts", () => {
  for (const raw of ["pending", "creating", "queued", "provisioning", "创建中"]) {
    const row = normalizeRow({ thread_id: "spawn-1", status: raw, spawn_id: "spawn-1" });
    assert.equal(row.status, "pending", `raw=${raw}`);
    assert.equal(row.spawnId, "spawn-1");
    assert.equal(row.statusLabel, raw);
  }
  const pending = normalizeRow({ thread_id: "spawn-1", status: "pending" });
  assert.equal(cloudAgentTone(pending), "unknown");
  assert.equal(cloudAgentDotTone(pending), "unknown");
  assert.equal(filterCloudAgents([pending], "running").length, 0);
  assert.equal(filterCloudAgents([pending], "stopped").length, 0);
  assert.equal(filterCloudAgents([pending], "all").length, 1);
  assert.equal(cloudAgentCounts([pending]).pending, 1);
  // "stopped" filter stays strict: a failed row is not shown under Stopped.
  const failed = normalizeRow({ thread_id: "thread-f", status: "failed" });
  assert.equal(filterCloudAgents([failed], "stopped").length, 0);
});

test("row errors come from the control service error field, legacy names still work", () => {
  const failed = normalizeRow({
    thread_id: "thread-f",
    status: "failed",
    error: "sandbox quota exhausted",
  });
  assert.equal(failed.errorMessage, "sandbox quota exhausted");
  assert.equal(failed.errorCode, "");
  const legacy = normalizeRow({
    thread_id: "thread-l",
    status: "failed",
    error_code: "sandbox_start_failed",
    error_message: "legacy message",
  });
  assert.equal(legacy.errorCode, "sandbox_start_failed");
  assert.equal(legacy.errorMessage, "legacy message");
  const warning = normalizeRow({ thread_id: "thread-w", status: "running", error: "bot bind failed" });
  assert.equal(warning.status, "running");
  assert.equal(warning.errorMessage, "bot bind failed");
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
  assert.equal(polled.spawnId, "spawn-placeholder");
  assert.equal(polled.status, "running");
  assert.equal(polled.error, "");
  assert.equal(polled.sandboxSessionId, "session-1");
  assert.equal(polled.endpointUrl, "https://sandbox.example");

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
  assert.equal(failed.error, "spawn interrupted by control-plane restart");
});

test("profile payload keeps readiness flags and never exposes secrets", () => {
  const profiles = normalizeProfileList({
    profiles: [
      { name: "客服小助手", appId: "cli_a", bot_ready: true, user_ready: false },
      { name: "", appId: "cli_b" },
    ],
  });
  assert.equal(profiles.length, 1);
  assert.equal(profiles[0]!.botReady, true);
  assert.equal(profiles[0]!.userReady, false);
});

test("bot setup payloads normalize start and poll states", () => {
  assert.deepEqual(
    botSetupStartFromPayload({ setupId: "setup-1", url: "https://feishu.example/verify" }),
    { setupId: "setup-1", url: "https://feishu.example/verify" },
  );
  assert.deepEqual(botSetupPollFromPayload({ state: "ready", appId: "cli_ready" }), {
    state: "ready",
    appId: "cli_ready",
    profileName: "",
    warnings: [],
    message: "",
    code: "",
  });
  assert.equal(botSetupPollFromPayload({ state: "denied", message: "no" }).state, "failed");
  assert.equal(botSetupPollFromPayload({ state: "expired" }).state, "expired");
  assert.deepEqual(botSetupPollFromPayload({ state: "pending", warnings: ["a", 1] }).warnings, ["a"]);
});

test("helpers: name validation, short ids, countdown, creation time", () => {
  assert.equal(isValidAgentName("客服助手"), true);
  assert.equal(isValidAgentName("   "), false);
  assert.equal(isValidAgentName("x".repeat(41)), false);
  assert.equal(shortThreadId("thread-0c1f0001"), "0001");
  assert.equal(shortSessionId("session-s-8f21abc"), "21abc");
  assert.equal(formatCountdown(298), "4:58");
  assert.match(formatCreatedAt("1796889065Z", "zh-CN"), /^2026/);
  assert.equal(formatCreatedAt("not-a-time", "zh-CN"), "");
});

test("config failures map to localized copy and unknown codes fall back", () => {
  assert.equal(cloudAgentFailureCopyKey("not_configured"), "errorNotConfigured");
  assert.equal(cloudAgentFailureCopyKey("invalid_config"), "errorInvalidConfig");
  assert.equal(cloudAgentFailureCopyKey("unauthorized"), "errorUnauthorized");
  assert.equal(cloudAgentFailureCopyKey("session_expired"), "errorSessionExpired");
  assert.equal(cloudAgentFailureCopyKey("timeout"), null);
  assert.equal(cloudAgentFailureCopyKey(undefined), null);

  for (const key of ["errorNotConfigured", "errorInvalidConfig", "errorUnauthorized", "errorSessionExpired"] as const) {
    assert.ok(cloudAgentZh[key].length > 0);
    assert.ok(cloudAgentEn[key].length > 0);
    assert.notEqual(cloudAgentZh[key], cloudAgentEn[key]);
  }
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
