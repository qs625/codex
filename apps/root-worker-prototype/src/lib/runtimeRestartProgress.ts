import type {
  BootstrapResponse,
  NotificationEnvelope,
  RuntimeRestartRecoveryProof,
} from "../types";

type RuntimeRestartProgressStatus =
  | "active"
  | "completed"
  | "degraded"
  | "failed"
  | "fallback"
  | "unknown"
  | "recovered";

export type RuntimeRestartProgress = {
  status: RuntimeRestartProgressStatus;
  requestId: string | null;
  originThreadId: string | null;
  stage: string;
  stageLabel: string;
  message: string;
  reason: string | null;
  activationId: string | null;
  releaseId: string | null;
  proofKind?: RuntimeRestartRecoveryProof["kind"] | null;
  committedAt?: string | null;
  commitRevision?: number | null;
  sourceReleaseId?: string | null;
  sourceGenerationId?: string | null;
  supervisionKind?:
    | "legacy_takeover_complete"
    | "direct_payload_observed_exited"
    | "degraded"
    | null;
  generationId?: string | null;
  observedIdentityCount?: number;
  observedProcessCount?: number;
  warningCount?: number;
  updatedAtMs: number;
};

export function runtimeRestartProgressFromStatus(
  status: NotificationEnvelope["status"],
  previous: RuntimeRestartProgress | null = null,
  now = Date.now,
): RuntimeRestartProgress | null {
  const supervision = status?.runtimeSupervision;
  const runtimeRestart = status?.runtimeRestart;
  if (runtimeRestart) {
    return progressFromRuntimeRestart(runtimeRestart, previous, now);
  }
  if (previous?.proofKind) {
    return previous;
  }
  if (supervision?.kind === "degraded") {
    if (previous?.status === "failed") {
      return previous;
    }
    return progressFromSupervision(supervision, previous, now);
  }

  const lifecycle = status?.lifecycle;
  if (
    lifecycle?.type !== "installedArtifactUpdate" &&
    lifecycle?.type !== "clientRelaunch"
  ) {
    return ((supervision?.kind === "direct_payload_observed_exited" &&
      supervision.generation) ||
      supervision?.kind === "legacy_takeover_complete") &&
      previous &&
      (previous.status === "completed" ||
        previous.status === "recovered" ||
        previous.status === "degraded")
      ? progressFromSupervision(supervision, previous, now)
      : previous;
  }
  const requestId = stringOrNull(lifecycle.requestId);
  if (!requestId || !previous || previous.requestId !== requestId) {
    return previous;
  }
  return {
    status: statusForStage(lifecycle.phase),
    requestId: previous.requestId,
    originThreadId: previous?.originThreadId ?? null,
    stage: lifecycle.phase,
    stageLabel: stageLabel(lifecycle.phase),
    message: stageMessage(lifecycle.phase, lifecycle.reason),
    reason: stringOrNull(lifecycle.reason),
    activationId:
      stringOrNull(lifecycle.activationId) ?? previous?.activationId ?? null,
    releaseId: stringOrNull(lifecycle.releaseId) ?? previous?.releaseId ?? null,
    updatedAtMs: now(),
  };
}

function progressFromSupervision(
  supervision: NonNullable<
    NonNullable<NotificationEnvelope["status"]>["runtimeSupervision"]
  >,
  previous: RuntimeRestartProgress | null,
  now: () => number,
): RuntimeRestartProgress | null {
  if (supervision.kind === "unobserved") {
    return previous;
  }
  if (
    supervision.kind === "direct_payload_observed_exited" &&
    !hasExactDirectPayloadExit(supervision)
  ) {
    return previous;
  }
  const degraded = supervision.kind === "degraded";
  const legacyTakeover = supervision.kind === "legacy_takeover_complete";
  const generationId = stringOrNull(supervision.generation?.launchInstanceId);
  const releaseId =
    stringOrNull(supervision.generation?.releaseId) ??
    previous?.releaseId ??
    null;
  const observedIdentityCount = supervision.observedIdentities?.length ?? 0;
  const observedProcessCount = supervision.observedProcesses?.length ?? 0;
  const warningCount = supervision.warnings?.length ?? 0;
  const reason = stringOrNull(supervision.reason);
  return {
    status: degraded ? "degraded" : "completed",
    requestId: previous?.requestId ?? null,
    originThreadId: previous?.originThreadId ?? null,
    stage: degraded
      ? "supervisionDegraded"
      : legacyTakeover
        ? "legacyTakeoverComplete"
        : "directPayloadObservedExited",
    stageLabel: stageLabel(
      degraded
        ? "supervisionDegraded"
        : legacyTakeover
          ? "legacyTakeoverComplete"
          : "directPayloadObservedExited",
    ),
    message: degraded
      ? `Runtime supervision retained non-gating cleanup warnings and continued availability. ${observedProcessCount} observed process${observedProcessCount === 1 ? "" : "es"} remain in the durable evidence.`
      : legacyTakeover
        ? `Legacy Runtime supervision migration completed. ${observedIdentityCount} historical process identit${observedIdentityCount === 1 ? "y was" : "ies were"} recorded as exited.`
        : "The exact direct Runtime payload identity was observed exited.",
    reason,
    activationId: previous?.activationId ?? null,
    releaseId,
    supervisionKind: supervision.kind,
    generationId,
    observedIdentityCount,
    observedProcessCount,
    warningCount,
    updatedAtMs: now(),
  };
}

function hasExactDirectPayloadExit(
  supervision: NonNullable<
    NonNullable<NotificationEnvelope["status"]>["runtimeSupervision"]
  >,
) {
  const payload = supervision.generation?.payload;
  const observed = supervision.observedIdentities;
  return (
    payload?.pid != null &&
    payload.startIdentity != null &&
    observed?.length === 1 &&
    observed[0]?.pid === payload.pid &&
    observed[0]?.startIdentity === payload.startIdentity
  );
}

export function runtimeRestartProgressFromBootstrap(
  expectedRestart: BootstrapResponse["expectedRestart"] | null | undefined,
  now = Date.now,
): RuntimeRestartProgress | null {
  const requestIds = expectedRestart?.expectedRequestIds ?? [];
  if (requestIds.length === 0) {
    return null;
  }
  const proof =
    selectBootstrapOutcome(expectedRestart?.recoveryOutcomes ?? []) ??
    ((expectedRestart?.failedThreadIds?.length ?? 0) > 0
      ? {
          kind: "failed" as const,
          reason: "Runtime restart recovery still needs attention.",
        }
      : null);
  const projection = bootstrapProofProjection(proof);
  const projectedRequestIds =
    proof?.requestIds && proof.requestIds.length > 0
      ? proof.requestIds
      : requestIds;
  return {
    status: projection.status,
    requestId: projectedRequestIds.join(", "),
    originThreadId:
      stringOrNull(proof?.requestedByThreadId) ??
      expectedRestart?.expectedThreadIds?.[0] ??
      null,
    stage: projection.stage,
    stageLabel: stageLabel(projection.stage),
    message: projection.message,
    reason: stringOrNull(proof?.reason),
    activationId: stringOrNull(proof?.expectedActivationId),
    releaseId: stringOrNull(proof?.expectedReleaseId),
    proofKind: proof?.kind ?? null,
    generationId: stringOrNull(proof?.launchInstanceId),
    committedAt: stringOrNull(proof?.committedAt),
    commitRevision: Number.isSafeInteger(proof?.commitRevision)
      ? Number(proof?.commitRevision)
      : null,
    sourceReleaseId: stringOrNull(proof?.sourceReleaseId),
    sourceGenerationId: stringOrNull(proof?.sourceLaunchInstanceId),
    updatedAtMs: now(),
  };
}

function selectBootstrapOutcome(
  outcomes: RuntimeRestartRecoveryProof[],
): RuntimeRestartRecoveryProof | null {
  const rank: Record<RuntimeRestartRecoveryProof["kind"], number> = {
    committed_active: 1,
    in_progress: 2,
    proof_unavailable: 3,
    mismatch: 4,
    fallback: 5,
    failed: 6,
  };
  return (
    outcomes.reduce<RuntimeRestartRecoveryProof | null>(
      (selected, outcome) =>
        !selected || rank[outcome.kind] > rank[selected.kind]
          ? outcome
          : selected,
      null,
    ) ?? null
  );
}

function bootstrapProofProjection(proof: RuntimeRestartRecoveryProof | null): {
  status: RuntimeRestartProgressStatus;
  stage: string;
  message: string;
} {
  switch (proof?.kind) {
    case "committed_active":
      return {
        status: "recovered",
        stage: "recovered",
        message: `Launcher durable receipt revision ${proof.commitRevision ?? "unknown"} proves activation ${proof.expectedActivationId ?? "unknown"} committed release ${proof.expectedReleaseId ?? "unknown"} from source generation ${proof.sourceLaunchInstanceId ?? "unknown"}; active generation ${proof.launchInstanceId ?? "unknown"} is running.`,
      };
    case "fallback":
      return {
        status: "fallback",
        stage: "fallback",
        message: `The expected release ${proof.expectedReleaseId ?? "unknown"} did not become active; Launcher started ${proof.fallbackKind ?? "fallback"} release ${proof.fallbackReleaseId ?? "unknown"}.`,
      };
    case "in_progress":
      return {
        status: "active",
        stage: proof.stage ?? "awaiting_candidate",
        message:
          proof.stage === "armed_pending_commit"
            ? "The expected candidate is armed and waiting for Launcher commit."
            : "The expected candidate has not yet been proven committed and active.",
      };
    case "mismatch":
      return {
        status: "unknown",
        stage: "mismatch",
        message:
          proof.reason ??
          "Launcher status does not match the expected Runtime Capsule identity.",
      };
    case "proof_unavailable":
      return {
        status: "unknown",
        stage: "proof_unavailable",
        message:
          proof.reason ??
          "Authoritative Launcher committed-selection receipt is unavailable.",
      };
    case "failed":
      return {
        status: "failed",
        stage: "failed",
        message: proof.reason ?? "Runtime restart failed.",
      };
    default:
      return {
        status: "unknown",
        stage: "proof_unavailable",
        message:
          "A Runtime restart intent was recovered without an authoritative Launcher committed-selection receipt.",
      };
  }
}

function progressFromRuntimeRestart(
  restart: NonNullable<NotificationEnvelope["status"]>["runtimeRestart"],
  previous: RuntimeRestartProgress | null,
  now: () => number,
): RuntimeRestartProgress | null {
  const requestId = stringOrNull(restart?.requestId);
  if (!requestId) {
    return previous;
  }
  const stage = stringOrNull(restart?.phase) ?? "received";
  const reason = stringOrNull(restart?.reason);
  const proof = restart?.proof ?? null;
  const sameRequest = previous?.requestId === requestId;
  return {
    status: statusForStage(stage),
    requestId,
    originThreadId: stringOrNull(restart?.requestedByThreadId),
    stage,
    stageLabel: stageLabel(stage),
    message: stageMessage(stage, reason),
    reason,
    activationId:
      stringOrNull(restart?.activationId) ??
      stringOrNull(proof?.expectedActivationId) ??
      (sameRequest ? previous?.activationId : null) ??
      null,
    releaseId:
      stringOrNull(restart?.releaseId) ??
      stringOrNull(proof?.expectedReleaseId) ??
      (sameRequest ? previous?.releaseId : null) ??
      null,
    proofKind:
      proof?.kind ?? (sameRequest ? previous?.proofKind : null) ?? null,
    generationId:
      stringOrNull(proof?.launchInstanceId) ??
      (sameRequest ? previous?.generationId : null) ??
      null,
    committedAt:
      stringOrNull(proof?.committedAt) ??
      (sameRequest ? previous?.committedAt : null) ??
      null,
    commitRevision:
      (Number.isSafeInteger(proof?.commitRevision)
        ? Number(proof?.commitRevision)
        : null) ??
      (sameRequest ? previous?.commitRevision : null) ??
      null,
    sourceReleaseId:
      stringOrNull(proof?.sourceReleaseId) ??
      (sameRequest ? previous?.sourceReleaseId : null) ??
      null,
    sourceGenerationId:
      stringOrNull(proof?.sourceLaunchInstanceId) ??
      (sameRequest ? previous?.sourceGenerationId : null) ??
      null,
    updatedAtMs: Number.isFinite(restart?.updatedAtMs)
      ? Number(restart?.updatedAtMs)
      : now(),
  };
}

function statusForStage(stage: string): RuntimeRestartProgressStatus {
  switch (stage) {
    case "completed":
    case "consumed":
      return "completed";
    case "failed":
      return "failed";
    case "fallback":
      return "fallback";
    case "proof_unavailable":
    case "mismatch":
      return "unknown";
    case "recovered":
      return "recovered";
    case "degraded":
      return "degraded";
    default:
      return "active";
  }
}

function stageLabel(stage: string) {
  switch (stage) {
    case "received":
      return "Request received";
    case "executing":
      return "Restart accepted";
    case "preparing":
      return "Preparing Runtime Capsule";
    case "candidateStaged":
      return "Candidate staged";
    case "directPayloadObservedExited":
      return "Direct Runtime payload exited";
    case "legacyTakeoverComplete":
      return "Legacy takeover complete";
    case "supervisionDegraded":
      return "Supervision degraded";
    case "selected":
      return "Candidate selected";
    case "shuttingDownAppServer":
      return "Stopping app-server";
    case "exiting":
      return "Switching capsule";
    case "completed":
      return "Completed";
    case "awaiting_candidate":
      return "Awaiting candidate proof";
    case "pending_commit":
      return "Candidate pending commit";
    case "armed_pending_commit":
      return "Candidate armed";
    case "candidate_spawn_planned":
      return "Candidate spawn planned";
    case "awaiting_candidate_active":
      return "Awaiting active generation";
    case "fallback":
      return "Fallback active";
    case "proof_unavailable":
      return "Proof unavailable";
    case "mismatch":
      return "Release mismatch";
    case "recovered":
      return "Recovered";
    case "failed":
      return "Failed";
    default:
      return stage || "Restarting";
  }
}

function stageMessage(stage: string, reason: string | null | undefined) {
  const suffix = reason ? ` ${reason}` : "";
  switch (stage) {
    case "received":
      return `Runtime restart request is queued.${suffix}`;
    case "executing":
      return `Runtime restart is being executed.${suffix}`;
    case "preparing":
      return `Building or preparing the candidate Runtime Capsule.${suffix}`;
    case "candidateStaged":
      return `The candidate Runtime Capsule is staged pending old-generation shutdown.${suffix}`;
    case "directPayloadObservedExited":
      return `The exact direct Runtime payload identity was observed exited.${suffix}`;
    case "legacyTakeoverComplete":
      return `Legacy Runtime supervision migration completed.${suffix}`;
    case "supervisionDegraded":
      return (
        reason || "Runtime supervision continued with non-gating warnings."
      );
    case "selected":
      return `The candidate Runtime Capsule has been selected.${suffix}`;
    case "shuttingDownAppServer":
      return `Stopping the current app-server before switching capsules.${suffix}`;
    case "exiting":
      return `The client is exiting so the launcher can verify the old generation is empty before selecting and starting the candidate.${suffix}`;
    case "completed":
      return `Runtime restart completed.${suffix}`;
    case "awaiting_candidate":
      return `The restart handoff is durable; waiting for Launcher to commit and start the expected Runtime Capsule.${suffix}`;
    case "fallback":
      return `Launcher started a fallback Runtime Capsule instead of the expected candidate.${suffix}`;
    case "proof_unavailable":
      return `The Runtime host resumed, but authoritative Launcher committed-selection proof is unavailable.${suffix}`;
    case "mismatch":
      return `Launcher status does not match the expected Runtime Capsule identity.${suffix}`;
    case "failed":
      return reason || "Runtime restart failed.";
    case "recovered":
      return "Runtime restart recovery completed.";
    default:
      return reason || "Runtime restart is in progress.";
  }
}

function stringOrNull(value: unknown): string | null {
  return typeof value === "string" && value.trim() ? value.trim() : null;
}
