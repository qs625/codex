import assert from "node:assert/strict";
import test from "node:test";

import {
  runtimeRestartProgressFromBootstrap,
  runtimeRestartProgressFromStatus,
} from "./runtimeRestartProgress";

test("runtime restart progress maps active status snapshots", () => {
  const progress = runtimeRestartProgressFromStatus(
    {
      connected: true,
      runtimeRestart: {
        requestId: "restart-1",
        requestedByThreadId: "thread-1",
        phase: "executing",
        reason: "install update",
        updatedAtMs: 123,
      },
    },
    null,
    () => 999,
  );

  assert.equal(progress?.status, "active");
  assert.equal(progress?.requestId, "restart-1");
  assert.equal(progress?.originThreadId, "thread-1");
  assert.equal(progress?.stageLabel, "Restart accepted");
  assert.equal(progress?.updatedAtMs, 123);
});

test("runtime restart progress overlays lifecycle capsule stages", () => {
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
    {
      status: "active",
      requestId: "restart-1",
      originThreadId: "thread-1",
      stage: "executing",
      stageLabel: "Restart accepted",
      message: "Runtime restart is being executed.",
      reason: null,
      activationId: null,
      releaseId: null,
      updatedAtMs: 1,
    },
    () => 456,
  );

  assert.equal(progress?.status, "active");
  assert.equal(progress?.stageLabel, "Candidate staged");
  assert.equal(progress?.originThreadId, "thread-1");
  assert.equal(progress?.activationId, "activation-1");
  assert.equal(progress?.releaseId, "release-1");
  assert.equal(progress?.updatedAtMs, 456);
});

test("runtime restart progress restores recent restart from bootstrap", () => {
  const progress = runtimeRestartProgressFromBootstrap(
    {
      recoveredThreadIds: ["thread-1"],
      failedThreadIds: [],
      expectedRequestIds: ["restart-1"],
      expectedThreadIds: ["thread-1"],
      recoveryOccurrenceId: "runtime-restart:restart-1",
      focusThreadId: "thread-1",
    },
    () => 789,
  );

  assert.equal(progress?.status, "recovered");
  assert.equal(progress?.requestId, "restart-1");
  assert.equal(progress?.originThreadId, "thread-1");
  assert.equal(progress?.stageLabel, "Recovered");
  assert.equal(progress?.updatedAtMs, 789);
});

test("runtime restart progress ignores unrelated status without clearing recent state", () => {
  const previous = runtimeRestartProgressFromBootstrap({
    recoveredThreadIds: [],
    failedThreadIds: [],
    expectedRequestIds: ["restart-1"],
    expectedThreadIds: ["thread-1"],
    recoveryOccurrenceId: "runtime-restart:restart-1",
    focusThreadId: null,
  });

  assert.equal(
    runtimeRestartProgressFromStatus({ connected: true }, previous),
    previous,
  );
  assert.equal(runtimeRestartProgressFromBootstrap(null), null);
});

test("runtime restart progress ignores lifecycle without restart context", () => {
  assert.equal(
    runtimeRestartProgressFromStatus({
      connected: true,
      lifecycle: {
        type: "installedArtifactUpdate",
        phase: "preparing",
      },
    }),
    null,
  );

  const previous = runtimeRestartProgressFromBootstrap({
    recoveredThreadIds: [],
    failedThreadIds: [],
    expectedRequestIds: ["restart-1"],
    expectedThreadIds: ["thread-1"],
    recoveryOccurrenceId: "runtime-restart:restart-1",
    focusThreadId: null,
  });

  assert.equal(
    runtimeRestartProgressFromStatus(
      {
        connected: true,
        lifecycle: {
          type: "clientRelaunch",
          phase: "completed",
          requestId: "other-restart",
        },
      },
      previous,
    ),
    previous,
  );
});

test("runtime restart progress projects durable non-gating degraded evidence", () => {
  const progress = runtimeRestartProgressFromStatus(
    {
      connected: false,
      runtimeSupervision: {
        kind: "degraded",
        reason: "untracked process group member",
        generation: {
          releaseId: "release-old",
          launchInstanceId: "launch-old",
        },
        observedProcesses: [
          {
            identity: { pid: 42, startIdentity: 9001 },
            parentPid: 1,
            pgid: 40,
          },
        ],
        warnings: [
          {
            code: "cleanup_residual",
            message: "untracked process group member",
            attemptCount: 1,
          },
        ],
      },
    },
    null,
    () => 1000,
  );

  assert.equal(progress?.status, "degraded");
  assert.equal(progress?.stage, "supervisionDegraded");
  assert.equal(progress?.stageLabel, "Supervision degraded");
  assert.equal(progress?.reason, "untracked process group member");
  assert.equal(progress?.releaseId, "release-old");
  assert.equal(progress?.generationId, "launch-old");
  assert.equal(progress?.observedProcessCount, 1);
  assert.equal(progress?.warningCount, 1);
  assert.match(progress?.message ?? "", /continued availability/i);
});

test("active restart status takes precedence over degraded supervision evidence", () => {
  const progress = runtimeRestartProgressFromStatus({
    connected: true,
    runtimeRestart: {
      requestId: "restart-active",
      requestedByThreadId: "thread-active",
      phase: "executing",
    },
    runtimeSupervision: {
      kind: "degraded",
      reason: "historical residual",
      observedProcesses: [],
    },
  });

  assert.equal(progress?.status, "active");
  assert.equal(progress?.stage, "executing");
});

test("degraded supervision evidence does not hide an unrelated failed restart", () => {
  const failed = runtimeRestartProgressFromBootstrap({
    recoveredThreadIds: [],
    failedThreadIds: ["thread-failed"],
    expectedRequestIds: ["restart-failed"],
    expectedThreadIds: ["thread-failed"],
    recoveryOccurrenceId: "runtime-restart:restart-failed",
    focusThreadId: "thread-failed",
  });

  const progress = runtimeRestartProgressFromStatus(
    {
      connected: true,
      runtimeSupervision: {
        kind: "degraded",
        reason: "historical residual",
        observedProcesses: [],
      },
    },
    failed,
  );

  assert.equal(progress, failed);
});

test("runtime restart progress projects observed-empty proof after reconnect", () => {
  const previous = runtimeRestartProgressFromBootstrap({
    recoveredThreadIds: [],
    failedThreadIds: [],
    expectedRequestIds: ["restart-1"],
    expectedThreadIds: ["thread-1"],
    recoveryOccurrenceId: "runtime-restart:restart-1",
    focusThreadId: null,
  });

  const progress = runtimeRestartProgressFromStatus(
    {
      connected: true,
      runtimeSupervision: {
        kind: "cooperative_observed_empty",
        generation: {
          releaseId: "release-old",
          launchInstanceId: "launch-old",
        },
        observedIdentities: [
          { pid: 42, startIdentity: 9001 },
          { pid: 43, startIdentity: 9002 },
        ],
      },
    },
    previous,
    () => 1001,
  );

  assert.equal(progress?.status, "completed");
  assert.equal(progress?.stage, "cooperativeObservedEmpty");
  assert.equal(progress?.stageLabel, "Old generation observed empty");
  assert.equal(progress?.observedIdentityCount, 2);
  assert.equal(progress?.generationId, "launch-old");
});

test("stale observed-empty evidence does not complete an active restart", () => {
  const active = runtimeRestartProgressFromStatus({
    connected: true,
    runtimeRestart: {
      requestId: "restart-2",
      requestedByThreadId: "thread-2",
      phase: "executing",
    },
  });
  assert.equal(active?.status, "active");

  const progress = runtimeRestartProgressFromStatus(
    {
      connected: false,
      runtimeSupervision: {
        kind: "cooperative_observed_empty",
        generation: {
          releaseId: "release-previous",
          launchInstanceId: "launch-previous",
        },
        observedIdentities: [{ pid: 42, startIdentity: 9001 }],
      },
    },
    active,
    () => 1002,
  );

  assert.equal(progress, active);
  assert.equal(progress?.status, "active");
  assert.equal(progress?.stage, "executing");
});

test("stale observed-empty evidence does not hide a failed restart", () => {
  const failed = runtimeRestartProgressFromBootstrap({
    recoveredThreadIds: [],
    failedThreadIds: ["thread-3"],
    expectedRequestIds: ["restart-3"],
    expectedThreadIds: ["thread-3"],
    recoveryOccurrenceId: "runtime-restart:restart-3",
    focusThreadId: "thread-3",
  });
  assert.equal(failed?.status, "failed");

  const progress = runtimeRestartProgressFromStatus(
    {
      connected: false,
      runtimeSupervision: {
        kind: "cooperative_observed_empty",
        generation: {
          releaseId: "release-previous",
          launchInstanceId: "launch-previous",
        },
        observedIdentities: [{ pid: 42, startIdentity: 9001 }],
      },
    },
    failed,
    () => 1003,
  );

  assert.equal(progress, failed);
  assert.equal(progress?.status, "failed");
  assert.equal(progress?.stage, "failed");
});
