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
      recoveryOutcomes: [
        {
          kind: "committed_active",
          expectedActivationId: "activation-1",
          expectedReleaseId: "release-new",
          launchInstanceId: "launch-new",
          sourceReleaseId: "release-old",
          sourceLaunchInstanceId: "launch-old",
          committedAt: "2026-10-11T00:00:00Z",
          commitRevision: 42,
        },
      ],
      recoveryOccurrenceId: "runtime-restart:restart-1",
      focusThreadId: "thread-1",
    },
    () => 789,
  );

  assert.equal(progress?.status, "recovered");
  assert.equal(progress?.requestId, "restart-1");
  assert.equal(progress?.originThreadId, "thread-1");
  assert.equal(progress?.stageLabel, "Recovered");
  assert.equal(progress?.activationId, "activation-1");
  assert.equal(progress?.releaseId, "release-new");
  assert.equal(progress?.generationId, "launch-new");
  assert.equal(progress?.sourceGenerationId, "launch-old");
  assert.equal(progress?.commitRevision, 42);
  assert.equal(progress?.committedAt, "2026-10-11T00:00:00Z");
  assert.match(progress?.message ?? "", /durable receipt revision 42/);
  assert.equal(progress?.updatedAtMs, 789);
});

test("bootstrap does not claim an old release relaunch started the new capsule", () => {
  const progress = runtimeRestartProgressFromBootstrap({
    recoveredThreadIds: [],
    failedThreadIds: [],
    expectedRequestIds: ["restart-1"],
    expectedThreadIds: ["thread-1"],
    recoveryOutcomes: [
      {
        kind: "mismatch",
        expectedActivationId: "activation-1",
        expectedReleaseId: "release-new",
        actualSelectedKind: "external",
        actualSelectedReleaseId: "release-old",
        reason: "Launcher control does not prove the expected release",
      },
    ],
    recoveryOccurrenceId: "runtime-restart:restart-1",
    focusThreadId: null,
  });

  assert.equal(progress?.status, "unknown");
  assert.equal(progress?.proofKind, "mismatch");
  assert.equal(progress?.releaseId, "release-new");
  assert.doesNotMatch(progress?.message ?? "", /new capsule started/i);
});

test("bootstrap projects typed fallback identity", () => {
  const progress = runtimeRestartProgressFromBootstrap({
    recoveredThreadIds: ["thread-1"],
    failedThreadIds: [],
    expectedRequestIds: ["restart-1"],
    expectedThreadIds: ["thread-1"],
    recoveryOutcomes: [
      {
        kind: "fallback",
        expectedActivationId: "activation-1",
        expectedReleaseId: "release-new",
        fallbackKind: "seed",
        fallbackReleaseId: "release-seed",
        launchInstanceId: "launch-seed",
      },
    ],
    recoveryOccurrenceId: "runtime-restart:restart-1",
    focusThreadId: "thread-1",
  });

  assert.equal(progress?.status, "fallback");
  assert.equal(progress?.proofKind, "fallback");
  assert.match(progress?.message ?? "", /release-seed/);
});

test("bootstrap keeps pending and unavailable proof nonterminal", () => {
  const pending = runtimeRestartProgressFromBootstrap({
    recoveredThreadIds: [],
    failedThreadIds: [],
    expectedRequestIds: ["restart-pending"],
    expectedThreadIds: ["thread-1"],
    recoveryOutcomes: [
      {
        kind: "in_progress",
        stage: "armed_pending_commit",
        expectedActivationId: "activation-1",
        expectedReleaseId: "release-new",
      },
    ],
    recoveryOccurrenceId: "runtime-restart:restart-pending",
    focusThreadId: null,
  });
  const unavailable = runtimeRestartProgressFromBootstrap({
    recoveredThreadIds: [],
    failedThreadIds: [],
    expectedRequestIds: ["restart-unknown"],
    expectedThreadIds: ["thread-1"],
    recoveryOutcomes: [
      {
        kind: "proof_unavailable",
        retryable: true,
        expectedActivationId: "activation-1",
        expectedReleaseId: "release-new",
        reason: "status unavailable",
      },
    ],
    recoveryOccurrenceId: "runtime-restart:restart-unknown",
    focusThreadId: null,
  });

  assert.equal(pending?.status, "active");
  assert.equal(pending?.stageLabel, "Candidate armed");
  assert.equal(unavailable?.status, "unknown");
  assert.equal(unavailable?.stageLabel, "Proof unavailable");
});

test("bootstrap uses the most conservative associated outcome without merging request ids", () => {
  const progress = runtimeRestartProgressFromBootstrap({
    recoveredThreadIds: ["thread-committed"],
    failedThreadIds: [],
    expectedRequestIds: ["restart-committed", "restart-mismatch"],
    expectedThreadIds: ["thread-committed", "thread-mismatch"],
    recoveryOutcomes: [
      {
        kind: "committed_active",
        requestIds: ["restart-committed"],
        requestedByThreadId: "thread-committed",
        expectedActivationId: "activation-1",
        expectedReleaseId: "release-new",
        launchInstanceId: "launch-new",
      },
      {
        kind: "mismatch",
        requestIds: ["restart-mismatch"],
        requestedByThreadId: "thread-mismatch",
        expectedActivationId: "activation-2",
        expectedReleaseId: "release-other",
        reason: "old release still active",
      },
    ],
    recoveryOccurrenceId: "runtime-restart:restart-committed,restart-mismatch",
    focusThreadId: "thread-committed",
  });

  assert.equal(progress?.status, "unknown");
  assert.equal(progress?.requestId, "restart-mismatch");
  assert.equal(progress?.originThreadId, "thread-mismatch");
  assert.equal(progress?.releaseId, "release-other");
  assert.doesNotMatch(progress?.message ?? "", /release-new/);
});

test("consumed durable outcomes project proof instead of unconditional completed", () => {
  for (const [phase, kind, expectedStatus] of [
    ["proof_unavailable", "proof_unavailable", "unknown"],
    ["fallback", "fallback", "fallback"],
    ["failed", "failed", "failed"],
  ] as const) {
    const progress = runtimeRestartProgressFromStatus({
      connected: true,
      runtimeRestart: {
        requestId: `restart-${kind}`,
        phase,
        activationId: "activation-1",
        releaseId: "release-new",
        proof: {
          kind,
          expectedActivationId: "activation-1",
          expectedReleaseId: "release-new",
          reason: `${kind} reason`,
        },
      },
    });

    assert.equal(progress?.status, expectedStatus);
    assert.equal(progress?.proofKind, kind);
    assert.notEqual(progress?.status, "completed");
  }
});

test("lifecycle completed cannot overwrite an authoritative mismatch proof", () => {
  const previous = runtimeRestartProgressFromBootstrap({
    recoveredThreadIds: [],
    failedThreadIds: [],
    expectedRequestIds: ["restart-1"],
    expectedThreadIds: ["thread-1"],
    recoveryOutcomes: [
      {
        kind: "mismatch",
        requestIds: ["restart-1"],
        requestedByThreadId: "thread-1",
        expectedActivationId: "activation-1",
        expectedReleaseId: "release-new",
        reason: "old release active",
      },
    ],
    recoveryOccurrenceId: "runtime-restart:restart-1",
    focusThreadId: null,
  });

  const progress = runtimeRestartProgressFromStatus(
    {
      connected: true,
      lifecycle: {
        type: "clientRelaunch",
        phase: "completed",
        requestId: "restart-1",
      },
    },
    previous,
  );

  assert.equal(progress, previous);
  assert.equal(progress?.status, "unknown");
});

test("a new restart request clears proof and identity from the previous request", () => {
  const previous = runtimeRestartProgressFromBootstrap({
    recoveredThreadIds: ["thread-a"],
    failedThreadIds: [],
    expectedRequestIds: ["restart-a"],
    expectedThreadIds: ["thread-a"],
    recoveryOutcomes: [
      {
        kind: "committed_active",
        requestIds: ["restart-a"],
        requestedByThreadId: "thread-a",
        expectedActivationId: "activation-a",
        expectedReleaseId: "release-a",
        launchInstanceId: "launch-a",
        sourceReleaseId: "release-before-a",
        sourceLaunchInstanceId: "launch-before-a",
        committedAt: "2026-10-11T00:00:00Z",
        commitRevision: 41,
      },
    ],
    recoveryOccurrenceId: "runtime-restart:restart-a",
    focusThreadId: "thread-a",
  });

  const received = runtimeRestartProgressFromStatus(
    {
      connected: true,
      runtimeRestart: {
        requestId: "restart-b",
        requestedByThreadId: "thread-b",
        phase: "received",
      },
    },
    previous,
  );
  const staged = runtimeRestartProgressFromStatus(
    {
      connected: true,
      lifecycle: {
        type: "installedArtifactUpdate",
        phase: "candidateStaged",
        requestId: "restart-b",
        activationId: "activation-b",
        releaseId: "release-b",
      },
    },
    received,
  );

  assert.equal(received?.requestId, "restart-b");
  assert.equal(received?.proofKind, null);
  assert.equal(received?.activationId, null);
  assert.equal(received?.releaseId, null);
  assert.equal(received?.generationId, null);
  assert.equal(received?.sourceReleaseId, null);
  assert.equal(received?.sourceGenerationId, null);
  assert.equal(received?.committedAt, null);
  assert.equal(received?.commitRevision, null);
  assert.equal(staged?.stage, "candidateStaged");
  assert.equal(staged?.activationId, "activation-b");
  assert.equal(staged?.releaseId, "release-b");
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
        reason: "direct payload exit could not be confirmed",
        generation: {
          releaseId: "release-old",
          launchInstanceId: "launch-old",
          payload: { pid: 42, startIdentity: 9001 },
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
            message: "direct payload exit could not be confirmed",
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
  assert.equal(progress?.reason, "direct payload exit could not be confirmed");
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

test("direct-payload-exited supervision cannot complete restart without launcher proof", () => {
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
        kind: "direct_payload_observed_exited",
        generation: {
          releaseId: "release-old",
          launchInstanceId: "launch-old",
          payload: { pid: 42, startIdentity: 9001 },
        },
        observedIdentities: [{ pid: 42, startIdentity: 9001 }],
      },
    },
    previous,
    () => 1001,
  );

  assert.equal(progress, previous);
  assert.equal(progress?.status, "unknown");
  assert.equal(progress?.stage, "proof_unavailable");
  assert.equal(progress?.proofKind, null);
});

test("stale direct-payload-exited evidence does not complete an active restart", () => {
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
        kind: "direct_payload_observed_exited",
        generation: {
          releaseId: "release-previous",
          launchInstanceId: "launch-previous",
          payload: { pid: 42, startIdentity: 9001 },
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

test("stale direct-payload-exited evidence does not hide a failed restart", () => {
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
        kind: "direct_payload_observed_exited",
        generation: {
          releaseId: "release-previous",
          launchInstanceId: "launch-previous",
          payload: { pid: 42, startIdentity: 9001 },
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

test("migrated direct-payload-exited projection displays only exact payload evidence", () => {
  const previous = runtimeRestartProgressFromStatus({
    connected: true,
    runtimeSupervision: {
      kind: "degraded",
      reason: "historical supervision evidence",
      observedProcesses: [],
    },
  });
  assert.equal(previous?.status, "degraded");

  const generation = {
    releaseId: "release-old",
    launchInstanceId: "launch-old",
    payload: { pid: 42, startIdentity: 9001 },
  };
  const withDescendant = runtimeRestartProgressFromStatus(
    {
      connected: true,
      runtimeSupervision: {
        kind: "direct_payload_observed_exited",
        generation,
        observedIdentities: [
          generation.payload,
          { pid: 43, startIdentity: 9002 },
        ],
      },
    },
    previous,
  );
  assert.equal(withDescendant, previous);

  const exact = runtimeRestartProgressFromStatus(
    {
      connected: true,
      runtimeSupervision: {
        kind: "direct_payload_observed_exited",
        generation,
        observedIdentities: [generation.payload],
      },
    },
    previous,
  );
  assert.equal(exact?.status, "completed");
  assert.equal(exact?.stage, "directPayloadObservedExited");
  assert.equal(
    exact?.message,
    "The exact direct Runtime payload identity was observed exited.",
  );
});
