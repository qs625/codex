import type { NotificationEnvelope } from "../types";
import { runtimeText } from "../i18n/catalogs/runtime";

type RuntimeRestartProgressStatus =
  | "active"
  | "completed"
  | "degraded"
  | "failed";

export type RuntimeRestartProgress = {
  status: RuntimeRestartProgressStatus;
  requestId: string | null;
  stage: string;
  stageLabel: string;
  message: string;
  reason: string | null;
  activationId: string | null;
  releaseId: string | null;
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

// Reproject cached lifecycle facts at render time without changing lifecycle authority.
export function runtimeRestartPresentation(progress: RuntimeRestartProgress) {
  const t = runtimeText();
  const stage = progress.stage;
  const labels = {
    preparing: t("preparing"), candidateStaged: t("candidateStaged"),
    shuttingDownAppServer: t("shuttingDownAppServer"), exiting: t("exiting"),
    completed: t("completed"), directPayloadObservedExited: t("directPayloadObservedExited"),
    legacyTakeoverComplete: t("legacyTakeoverComplete"), supervisionDegraded: t("supervisionDegraded"),
    failed: t("failed"),
  };
  const stageLabel = Object.hasOwn(labels, stage)
    ? labels[stage as keyof typeof labels] : stage || t("restarting");
  let message: string;
  switch (stage) {
    case "preparing": message = t("preparingMessage"); break;
    case "candidateStaged": message = t("candidateStagedMessage"); break;
    case "shuttingDownAppServer": message = t("shuttingDownAppServerMessage"); break;
    case "exiting": message = t("exitingMessage"); break;
    case "completed": message = t("completedMessage"); break;
    case "failed": return { stageLabel, message: progress.reason || t("failedMessage") };
    case "supervisionDegraded":
      return { stageLabel, message: t("degradedMessage", {
        warnings: t("warnings", { count: progress.warningCount ?? 0 }),
        processes: t("processes", { count: progress.observedProcessCount ?? 0 }),
      }) };
    case "legacyTakeoverComplete":
      return { stageLabel, message: t("legacyMessage", { count: progress.observedIdentityCount ?? 0 }) };
    case "directPayloadObservedExited": return { stageLabel, message: t("directMessage") };
    default: return { stageLabel, message: progress.reason || t("restartingMessage") };
  }
  return { stageLabel, message: progress.reason ? `${message} ${progress.reason}` : message };
}

export function runtimeRestartProgressFromStatus(
  status: NotificationEnvelope["status"],
  previous: RuntimeRestartProgress | null = null,
  now = Date.now,
): RuntimeRestartProgress | null {
  const lifecycle = status?.lifecycle;
  const isRestartLifecycle =
    lifecycle?.type === "installedArtifactUpdate" ||
    lifecycle?.type === "clientRelaunch";
  const requestId = isRestartLifecycle
    ? stringOrNull(lifecycle.requestId)
    : null;
  if (isRestartLifecycle && requestId) {
    const sameRequest = previous?.requestId === requestId;
    return {
      status: statusForStage(lifecycle.phase),
      requestId,
      stage: lifecycle.phase,
      stageLabel: stageLabel(lifecycle.phase),
      message: stageMessage(lifecycle.phase, lifecycle.reason),
      reason: stringOrNull(lifecycle.reason),
      activationId:
        stringOrNull(lifecycle.activationId) ??
        (sameRequest ? previous.activationId : null),
      releaseId:
        stringOrNull(lifecycle.releaseId) ??
        (sameRequest ? previous.releaseId : null),
      updatedAtMs: now(),
    };
  }
  if (previous?.status === "active" || previous?.status === "failed") {
    return previous;
  }
  const supervision = status?.runtimeSupervision;
  if (
    supervision?.kind === "degraded" ||
    supervision?.kind === "legacy_takeover_complete" ||
    (supervision?.kind === "direct_payload_observed_exited" &&
      hasExactDirectPayloadExit(supervision))
  ) {
    const degraded = supervision.kind === "degraded";
    const legacyTakeover = supervision.kind === "legacy_takeover_complete";
    const observedIdentityCount = supervision.observedIdentities?.length ?? 0;
    const observedProcessCount = supervision.observedProcesses?.length ?? 0;
    const warningCount = supervision.warnings?.length ?? 0;
    const stage = degraded
      ? "supervisionDegraded"
      : legacyTakeover
        ? "legacyTakeoverComplete"
        : "directPayloadObservedExited";
    return {
      status: degraded ? "degraded" : "completed",
      requestId: previous?.requestId ?? null,
      stage,
      stageLabel: stageLabel(stage),
      message: degraded
        ? `Runtime supervision continued with ${warningCount} warning${warningCount === 1 ? "" : "s"} and ${observedProcessCount} observed process${observedProcessCount === 1 ? "" : "es"}.`
        : legacyTakeover
          ? `Legacy Runtime supervision migration completed with ${observedIdentityCount} exited process identit${observedIdentityCount === 1 ? "y" : "ies"}.`
          : "The exact direct Runtime payload identity was observed exited.",
      reason: stringOrNull(supervision.reason),
      activationId: previous?.activationId ?? null,
      releaseId:
        stringOrNull(supervision.generation?.releaseId) ??
        previous?.releaseId ??
        null,
      supervisionKind: supervision.kind,
      generationId: stringOrNull(
        supervision.generation?.launchInstanceId,
      ),
      observedIdentityCount,
      observedProcessCount,
      warningCount,
      updatedAtMs: now(),
    };
  }
  return previous;
}

/**
 * Whether the Host is actively recovering the app-server child after an
 * unexpected exit. This is distinct from a Runtime Capsule restart and from a
 * terminal disconnect, so the UI can say "recovering" instead of "offline".
 */
export function isAppServerRecovering(
  status: NotificationEnvelope["status"],
): boolean {
  return status?.restarting === true && status?.connected !== true;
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

function statusForStage(stage: string): RuntimeRestartProgressStatus {
  if (stage === "failed") {
    return "failed";
  }
  if (stage === "completed") {
    return "completed";
  }
  return "active";
}

function stageLabel(stage: string) {
  switch (stage) {
    case "preparing":
      return "Preparing Runtime Capsule";
    case "candidateStaged":
      return "Candidate staged";
    case "shuttingDownAppServer":
      return "Stopping app-server";
    case "exiting":
      return "Switching capsule";
    case "completed":
      return "Completed";
    case "directPayloadObservedExited":
      return "Direct Runtime payload exited";
    case "legacyTakeoverComplete":
      return "Legacy takeover complete";
    case "supervisionDegraded":
      return "Supervision degraded";
    case "failed":
      return "Failed";
    default:
      return stage || "Restarting";
  }
}

function stageMessage(stage: string, reason: string | null | undefined) {
  const suffix = reason ? ` ${reason}` : "";
  switch (stage) {
    case "preparing":
      return `Building or preparing the candidate Runtime Capsule.${suffix}`;
    case "candidateStaged":
      return `The candidate Runtime Capsule is staged pending old-generation shutdown.${suffix}`;
    case "shuttingDownAppServer":
      return `Stopping the current app-server before switching capsules.${suffix}`;
    case "exiting":
      return `The client is exiting so Launcher can start the selected candidate.${suffix}`;
    case "completed":
      return `Runtime restart completed.${suffix}`;
    case "failed":
      return reason || "Runtime restart failed.";
    default:
      return reason || "Runtime restart is in progress.";
  }
}

function stringOrNull(value: unknown): string | null {
  return typeof value === "string" && value.trim() ? value.trim() : null;
}
