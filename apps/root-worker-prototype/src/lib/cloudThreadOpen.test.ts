import test from "node:test";
import assert from "node:assert/strict";

import type { CloudAgentRow } from "./cloudAgent";
import {
  findCloudRowByIdOrSpawnId,
  resolveCloudThreadOpenPlan,
} from "./cloudThreadOpen";

function row(patch: Partial<CloudAgentRow> = {}): CloudAgentRow {
  return {
    threadId: "cloud-thread-1",
    name: "客服助手",
    status: "running",
    statusLabel: "running",
    errorMessage: "",
    ...patch,
  };
}

test("findCloudRowByIdOrSpawnId resolves a pending placeholder through either map", () => {
  const pending = row({ threadId: "spawn-1", spawnId: "spawn-1", status: "pending" });
  const promoted = row({ threadId: "thread-real", spawnId: "spawn-1", status: "running" });
  assert.equal(
    findCloudRowByIdOrSpawnId("spawn-1", new Map(), new Map([["spawn-1", pending]])),
    pending,
  );
  assert.equal(
    findCloudRowByIdOrSpawnId(
      "spawn-1",
      new Map([["thread-real", promoted]]),
      new Map([["spawn-1", promoted]]),
    ),
    promoted,
  );
  assert.equal(findCloudRowByIdOrSpawnId("", new Map(), new Map()), null);
  assert.equal(findCloudRowByIdOrSpawnId("missing", new Map(), new Map()), null);
});

test("clicking a pending row opens it and keeps polling without connecting", () => {
  const plan = resolveCloudThreadOpenPlan({
    row: row({ status: "pending" }),
    loggedIn: true,
    connectionStatus: "unconnected",
    loaded: false,
  });
  assert.deepEqual(plan, { trackPendingSpawn: true, connect: false });
});

test("a running row connects unless already connecting, connected+loaded, or signed out", () => {
  const running = row();
  assert.deepEqual(
    resolveCloudThreadOpenPlan({
      row: running,
      loggedIn: true,
      connectionStatus: "unconnected",
      loaded: false,
    }),
    { trackPendingSpawn: false, connect: true },
  );
  // A stale/disconnected connection or an unhydrated connected one reconnects.
  assert.equal(
    resolveCloudThreadOpenPlan({
      row: running,
      loggedIn: true,
      connectionStatus: "disconnected",
      loaded: false,
    }).connect,
    true,
  );
  assert.equal(
    resolveCloudThreadOpenPlan({
      row: running,
      loggedIn: true,
      connectionStatus: "connected",
      loaded: false,
    }).connect,
    true,
  );
  assert.equal(
    resolveCloudThreadOpenPlan({
      row: running,
      loggedIn: true,
      connectionStatus: "connected",
      loaded: true,
    }).connect,
    false,
  );
  assert.equal(
    resolveCloudThreadOpenPlan({
      row: running,
      loggedIn: true,
      connectionStatus: "connecting",
      loaded: false,
    }).connect,
    false,
  );
  assert.equal(
    resolveCloudThreadOpenPlan({
      row: running,
      loggedIn: false,
      connectionStatus: "unconnected",
      loaded: false,
    }).connect,
    false,
  );
});

test("stopped and failed rows never auto-connect on click", () => {
  for (const status of ["stopped", "failed"] as const) {
    assert.deepEqual(
      resolveCloudThreadOpenPlan({
        row: row({ status }),
        loggedIn: true,
        connectionStatus: "disconnected",
        loaded: false,
      }),
      { trackPendingSpawn: false, connect: false },
    );
  }
});
