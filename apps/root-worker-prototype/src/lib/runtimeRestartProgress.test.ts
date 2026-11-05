import test from "node:test";
import assert from "node:assert/strict";

import { runtimeRestartProgressFromStatus } from "./runtimeRestartProgress";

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
      observedProcesses: [{ pid: 10 }],
      warnings: ["unobserved descendant"],
    },
  });

  assert.equal(progress?.status, "degraded");
  assert.equal(progress?.reason, "cleanup warning");
  assert.equal(progress?.observedProcessCount, 1);
  assert.equal(progress?.warningCount, 1);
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
