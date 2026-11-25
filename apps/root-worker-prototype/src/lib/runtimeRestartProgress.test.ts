import test from "node:test";
import assert from "node:assert/strict";

import {
  isAppServerRecovering,
  runtimeRestartPresentation,
  runtimeRestartProgressFromStatus,
} from "./runtimeRestartProgress";
import { localeStore, assertCatalogParity } from "../i18n";
import { en, zhCN } from "../i18n/catalogs/runtime";
import type { NotificationEnvelope } from "../types";

test("app-server recovery is distinct from a disconnected backend", () => {
  // Host supervision is actively recovering the child.
  assert.equal(isAppServerRecovering({ connected: false, restarting: true }), true);
  // A plain disconnect (or a successful recovery) must not show "recovering".
  assert.equal(isAppServerRecovering({ connected: false }), false);
  assert.equal(isAppServerRecovering({ connected: false, restarting: false }), false);
  assert.equal(isAppServerRecovering({ connected: true, restarting: true }), false);
  assert.equal(isAppServerRecovering(undefined), false);
});

test("cached restart facts reproject language without changing raw reasons or identities", () => {
  assertCatalogParity(en, zhCN);
  const progress = runtimeRestartProgressFromStatus({
    connected: true,
    lifecycle: {
      type: "installedArtifactUpdate", phase: "candidateStaged",
      requestId: "raw-id", reason: "RAW_E_PROVIDER",
    },
  })!;
  const original = structuredClone(progress);
  try {
    localeStore.setPreference("zh-CN");
    const zh = runtimeRestartPresentation(progress);
    assert.equal(zh.stageLabel, "候选版本已暂存");
    assert.match(zh.message, /RAW_E_PROVIDER$/);
    localeStore.setPreference("en");
    assert.equal(runtimeRestartPresentation(progress).message, progress.message);
    assert.deepEqual(progress, original);
    const supervision = { ...progress, stage: "supervisionDegraded", warningCount: 1, observedProcessCount: 2 };
    assert.equal(runtimeRestartPresentation(supervision).message,
      "Runtime supervision continued with 1 warning and 2 observed processes.");
    localeStore.setPreference("zh-CN");
    assert.match(runtimeRestartPresentation(supervision).message, /1 条警告和2 个已观察进程/);
  } finally { localeStore.setPreference("en"); }
});

test("projects current Runtime restart lifecycle facts", () => {
  const progress = runtimeRestartProgressFromStatus(
    {
      connected: true,
      lifecycle: {
        type: "installedArtifactUpdate",
        phase: "candidateStaged",
        requestId: "restart-1",
        activationId: "activation-1",
        releaseId: "release-1",
      },
    },
    null,
    () => 42,
  );

  assert.deepEqual(progress, {
    status: "active",
    requestId: "restart-1",
    stage: "candidateStaged",
    stageLabel: "Candidate staged",
    message:
      "The candidate Runtime Capsule is staged pending old-generation shutdown.",
    reason: null,
    activationId: "activation-1",
    releaseId: "release-1",
    updatedAtMs: 42,
  });
});

test("preserves identity only for the same current request", () => {
  const previous = runtimeRestartProgressFromStatus({
    connected: true,
    lifecycle: {
      type: "installedArtifactUpdate",
      phase: "candidateStaged",
      requestId: "restart-1",
      activationId: "activation-1",
      releaseId: "release-1",
    },
  });

  const same = runtimeRestartProgressFromStatus(
    {
      connected: true,
      lifecycle: {
        type: "clientRelaunch",
        phase: "exiting",
        requestId: "restart-1",
      },
    },
    previous,
  );
  assert.equal(same?.activationId, "activation-1");
  assert.equal(same?.releaseId, "release-1");

  const next = runtimeRestartProgressFromStatus(
    {
      connected: true,
      lifecycle: {
        type: "clientRelaunch",
        phase: "failed",
        requestId: "restart-2",
        reason: "blocked",
      },
    },
    same,
  );
  assert.equal(next?.status, "failed");
  assert.equal(next?.activationId, null);
  assert.equal(next?.releaseId, null);
});

test("ignores incomplete direct-payload exit evidence", () => {
  const previous = runtimeRestartProgressFromStatus({
    connected: true,
    lifecycle: {
      type: "clientRelaunch",
      phase: "exiting",
      requestId: "restart-1",
    },
  });
  const progress = runtimeRestartProgressFromStatus(
    {
      connected: true,
      runtimeSupervision: {
        kind: "direct_payload_observed_exited",
        generation: {
          releaseId: "release-1",
          launchInstanceId: "launch-1",
          payload: { pid: 10, startIdentity: 20 },
        },
        observedIdentities: [{ pid: 10, startIdentity: 21 }],
      },
    },
    previous,
  );
  assert.equal(progress, previous);
});

test("completes only from exact Launcher supervision identity", () => {
  const progress = runtimeRestartProgressFromStatus(
    {
      connected: true,
      runtimeSupervision: {
        kind: "direct_payload_observed_exited",
        generation: {
          releaseId: "release-1",
          launchInstanceId: "launch-1",
          payload: { pid: 10, startIdentity: 20 },
        },
        observedIdentities: [{ pid: 10, startIdentity: 20 }],
      },
    },
    null,
    () => 99,
  );

  assert.equal(progress?.status, "completed");
  assert.equal(progress?.supervisionKind, "direct_payload_observed_exited");
  assert.equal(progress?.generationId, "launch-1");
  assert.equal(progress?.releaseId, "release-1");
  assert.equal(progress?.updatedAtMs, 99);
});

test("projects degraded Launcher supervision without fabricating completion", () => {
  const progress = runtimeRestartProgressFromStatus({
    connected: true,
    runtimeSupervision: {
      kind: "degraded",
      reason: "cleanup warning",
      observedProcesses: [{ identity: { pid: 10 } }],
      warnings: [{ message: "unobserved descendant" }],
    },
  });

  assert.equal(progress?.status, "degraded");
  assert.equal(progress?.reason, "cleanup warning");
  assert.equal(progress?.observedProcessCount, 1);
  assert.equal(progress?.warningCount, 1);
});

test("rejects incomplete direct-exit evidence without sticky progress", () => {
  const cases: NonNullable<NotificationEnvelope["status"]>["runtimeSupervision"][] = [
    {
      kind: "direct_payload_observed_exited",
      generation: { payload: { pid: 10, startIdentity: 20 } },
      observedIdentities: [{ pid: 10, startIdentity: 21 }],
    },
    {
      kind: "direct_payload_observed_exited",
      observedIdentities: [{ pid: 10, startIdentity: 20 }],
    },
    {
      kind: "direct_payload_observed_exited",
      generation: { payload: { pid: 10, startIdentity: 20 } },
      observedIdentities: [
        { pid: 10, startIdentity: 20 },
        { pid: 11, startIdentity: 22 },
      ],
    },
  ];
  for (const runtimeSupervision of cases) {
    assert.equal(
      runtimeRestartProgressFromStatus(
        { connected: true, runtimeSupervision },
        null,
        () => { throw new Error("rejected evidence must not update time"); },
      ),
      null,
    );
  }
});

test("unobserved and missing supervision preserve stable progress", () => {
  const stable = runtimeRestartProgressFromStatus({
    connected: true,
    lifecycle: {
      type: "clientRelaunch",
      phase: "completed",
      requestId: "restart-stable",
    },
  });
  assert.equal(stable?.status, "completed");
  const statuses: NotificationEnvelope["status"][] = [
    undefined,
    { connected: true },
    { connected: true, runtimeSupervision: { kind: "unobserved" } },
  ];
  for (const status of statuses) {
    for (const previous of [null, stable]) {
      assert.equal(
        runtimeRestartProgressFromStatus(status, previous, () => {
          throw new Error("unchanged progress must not update time");
        }),
        previous,
      );
    }
  }
});

test("projects legacy takeover with one timestamp read and unchanged input", () => {
  const status: NotificationEnvelope["status"] = {
    connected: true,
    runtimeSupervision: {
      kind: "legacy_takeover_complete",
      generation: { releaseId: "release-legacy", launchInstanceId: "launch-legacy" },
      observedIdentities: [{ pid: 10, startIdentity: 20 }],
    },
  };
  const original = structuredClone(status);
  let reads = 0;
  const progress = runtimeRestartProgressFromStatus(status, null, () => {
    reads += 1;
    return 123;
  });
  assert.equal(progress?.status, "completed");
  assert.equal(progress?.stage, "legacyTakeoverComplete");
  assert.equal(progress?.supervisionKind, "legacy_takeover_complete");
  assert.equal(progress?.observedIdentityCount, 1);
  assert.equal(progress?.releaseId, "release-legacy");
  assert.equal(progress?.generationId, "launch-legacy");
  assert.equal(progress?.updatedAtMs, 123);
  assert.equal(reads, 1);
  assert.deepEqual(status, original);
});

test("current lifecycle wins over stale Launcher supervision in one snapshot", () => {
  const progress = runtimeRestartProgressFromStatus({
    connected: true,
    lifecycle: {
      type: "installedArtifactUpdate",
      phase: "preparing",
      requestId: "restart-new",
    },
    runtimeSupervision: {
      kind: "direct_payload_observed_exited",
      generation: {
        releaseId: "release-old",
        launchInstanceId: "launch-old",
        payload: { pid: 10, startIdentity: 20 },
      },
      observedIdentities: [{ pid: 10, startIdentity: 20 }],
    },
  });

  assert.equal(progress?.status, "active");
  assert.equal(progress?.requestId, "restart-new");
  assert.equal(progress?.stage, "preparing");
});

test("stale supervision cannot overwrite active or failed restart progress", () => {
  const active = runtimeRestartProgressFromStatus({
    connected: true,
    lifecycle: {
      type: "installedArtifactUpdate",
      phase: "preparing",
      requestId: "restart-new",
    },
  });
  const failed = runtimeRestartProgressFromStatus({
    connected: true,
    lifecycle: {
      type: "clientRelaunch",
      phase: "failed",
      requestId: "restart-failed",
      reason: "selection blocked",
    },
  });
  const staleStatus = {
    connected: true,
    runtimeSupervision: {
      kind: "direct_payload_observed_exited" as const,
      generation: {
        releaseId: "release-old",
        launchInstanceId: "launch-old",
        payload: { pid: 10, startIdentity: 20 },
      },
      observedIdentities: [{ pid: 10, startIdentity: 20 }],
    },
  };

  assert.equal(runtimeRestartProgressFromStatus(staleStatus, active), active);
  assert.equal(runtimeRestartProgressFromStatus(staleStatus, failed), failed);
});
