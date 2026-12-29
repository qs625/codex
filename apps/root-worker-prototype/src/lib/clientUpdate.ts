// Client update check/install requests for the Application page update entry.
// Only the desktop bridge call and its state mapping live here; the component
// keeps its own pending/visible state.

import { configT } from "../i18n/catalogs/config";

export type ClientUpdateCheckResult = Awaited<
  ReturnType<Window["codexDesktop"]["clientUpdateCheck"]>
>;
export type ClientUpdateInstallResult = Awaited<
  ReturnType<Window["codexDesktop"]["clientUpdateInstall"]>
>;

export type ClientUpdateCheckState =
  | { kind: "upToDate"; version?: string }
  | { kind: "available"; version: string; zipUrl: string; sha512: string; size?: number }
  | { kind: "unavailable"; reason: "disabled" | "not_configured" }
  | { kind: "error"; message: string };

export type ClientUpdateInstallState =
  | {
      kind: "installed";
      activationId?: string;
      restartRequired: boolean;
      restartSuggested: boolean;
    }
  | { kind: "error"; message: string };

/// What the update entry shows for one (check, install, pending) combination.
/// Kept as a pure mapping so the UI states are testable without a DOM.
export type ClientUpdateView = {
  status: { tone: "ok" | "error" | "muted"; text: string } | null;
  availableVersion: string | null;
  checkLabel: "checkingForUpdates" | "checkForUpdates";
  showInstall: boolean;
  showRestart: boolean;
  installLabel: "downloadingUpdate" | "downloadAndInstall";
  busy: boolean;
};

export function clientUpdateView({
  checkState,
  installState,
  checking,
  installing,
}: {
  checkState: ClientUpdateCheckState | null;
  installState: ClientUpdateInstallState | null;
  checking: boolean;
  installing: boolean;
}): ClientUpdateView {
  const available = checkState?.kind === "available" ? checkState : null;
  const installedState = installState?.kind === "installed" ? installState : null;
  const installed = installedState !== null;
  const restartNeeded = Boolean(
    installedState && (installedState.restartRequired || installedState.restartSuggested),
  );
  let status: ClientUpdateView["status"] = null;
  if (installState?.kind === "error") {
    status = { tone: "error", text: installState.message };
  } else if (installed) {
    status = restartNeeded
      ? { tone: "ok", text: configT("updateInstalledRestart") }
      : null;
  } else if (checkState?.kind === "upToDate") {
    status = { tone: "muted", text: configT("upToDate") };
  } else if (checkState?.kind === "unavailable") {
    status = {
      tone: "muted",
      text: configT(
        checkState.reason === "disabled" ? "updateDisabled" : "updateNotConfigured",
      ),
    };
  } else if (checkState?.kind === "error") {
    status = { tone: "error", text: checkState.message };
  }
  return {
    status,
    availableVersion: installed ? null : available?.version ?? null,
    checkLabel: checking ? "checkingForUpdates" : "checkForUpdates",
    showInstall: Boolean(available) && !installed,
    showRestart: restartNeeded,
    installLabel: installing ? "downloadingUpdate" : "downloadAndInstall",
    busy: checking || installing,
  };
}

const UPDATE_CHECK_CODES = new Set([
  "invalid_manifest",
  "missing_zip",
  "missing_sha512",
  "invalid_sha512",
  "invalid_url",
  "invalid_zip_url",
  "invalid_version",
  "invalid_current_version",
  "feed_fetch_failed",
  "feed_http_error",
  "feed_read_failed",
  "fetch_unavailable",
]);

const UPDATE_DOWNLOAD_CODES = new Set([
  "download_failed",
  "download_http_error",
  "artifact_too_large",
  "size_mismatch",
  "sha512_mismatch",
  "invalid_size",
]);

const UPDATE_SIGNATURE_CODES = new Set([
  "adhoc_signature",
  "unsigned_artifact",
  "authority_mismatch",
  "signature_verification_failed",
]);

/// Localized failure copy for one typed update error code. Never echoes the
/// raw main-process message (it can contain file paths or URLs).
export function clientUpdateErrorMessage(code: string | undefined, phase: "check" | "install"): string {
  if (code && UPDATE_DOWNLOAD_CODES.has(code)) {
    return configT("updateDownloadFailed");
  }
  if (code === "unpack_failed") {
    return configT("updateUnpackFailed");
  }
  if (code === "incoming_already_exists") {
    return configT("updateIncomingConflict");
  }
  if (code && UPDATE_SIGNATURE_CODES.has(code)) {
    return configT("updateSignatureRejected");
  }
  if (code && UPDATE_CHECK_CODES.has(code)) {
    return configT("updateCheckFailed");
  }
  return phase === "check" ? configT("updateCheckFailed") : configT("updateInstallFailed");
}

/// Map one `codex:clientUpdateCheck` payload onto the UI state.
export function mapClientUpdateCheck(
  result: ClientUpdateCheckResult | null | undefined,
): ClientUpdateCheckState {
  if (!result || typeof result !== "object") {
    return { kind: "error", message: configT("updateCheckFailed") };
  }
  if (result.ok === true && result.available === true) {
    if (
      typeof result.version !== "string" ||
      typeof result.zipUrl !== "string" ||
      typeof result.sha512 !== "string"
    ) {
      return { kind: "error", message: configT("updateCheckFailed") };
    }
    return {
      kind: "available",
      version: result.version,
      zipUrl: result.zipUrl,
      sha512: result.sha512,
      size: typeof result.size === "number" ? result.size : undefined,
    };
  }
  if (result.ok === true) {
    if (result.reason === "disabled") {
      return { kind: "unavailable", reason: "disabled" };
    }
    if (result.reason === "not_configured") {
      return { kind: "unavailable", reason: "not_configured" };
    }
    return { kind: "upToDate", version: result.version };
  }
  return { kind: "error", message: clientUpdateErrorMessage(result.code, "check") };
}

/// Ask main to check the update feed. Missing bridge, thrown errors and typed
/// failures all resolve to a localized state instead of rejecting.
export async function requestClientUpdateCheck(): Promise<ClientUpdateCheckState> {
  const bridge = typeof window === "undefined" ? undefined : window.codexDesktop;
  if (!bridge?.clientUpdateCheck) {
    return { kind: "error", message: configT("updateCheckFailed") };
  }
  try {
    return mapClientUpdateCheck(await bridge.clientUpdateCheck());
  } catch {
    return { kind: "error", message: configT("updateCheckFailed") };
  }
}

/// Ask main to download, verify and stage the update reported by the check.
/// The renderer never touches the ZIP itself; it only forwards the feed facts.
export async function requestClientUpdateInstall(update: {
  version?: string;
  zipUrl: string;
  sha512: string;
  size?: number;
}): Promise<ClientUpdateInstallState> {
  const bridge = typeof window === "undefined" ? undefined : window.codexDesktop;
  if (!bridge?.clientUpdateInstall) {
    return { kind: "error", message: configT("updateInstallFailed") };
  }
  try {
    return mapClientUpdateInstall(
      await bridge.clientUpdateInstall({
        zipUrl: update.zipUrl,
        sha512: update.sha512,
        size: update.size,
      }),
    );
  } catch {
    return { kind: "error", message: configT("updateInstallFailed") };
  }
}

/// Map one `codex:clientUpdateInstall` payload onto the UI state.
export function mapClientUpdateInstall(
  result: ClientUpdateInstallResult | null | undefined,
): ClientUpdateInstallState {
  if (!result || typeof result !== "object") {
    return { kind: "error", message: configT("updateInstallFailed") };
  }
  if (result.ok === true) {
    return {
      kind: "installed",
      activationId: result.activationId,
      restartRequired: result.restartRequired !== false,
      restartSuggested: result.restartSuggested === true,
    };
  }
  return { kind: "error", message: clientUpdateErrorMessage(result.code, "install") };
}

export type ClientUpdateRelaunchResult =
  | { ok: true; relaunching: true }
  | { ok: false; message: string };

/// Ask main to relaunch into the selected Runtime Capsule. The renderer never
/// exits the application itself; missing bridges and failures stay visible.
export async function requestClientUpdateRelaunch(): Promise<ClientUpdateRelaunchResult> {
  const bridge = typeof window === "undefined" ? undefined : window.codexDesktop;
  if (!bridge?.clientUpdateRelaunch) {
    return { ok: false, message: configT("updateRestartFailed") };
  }
  try {
    const result = await bridge.clientUpdateRelaunch();
    if (result?.ok === true && result.relaunching === true) {
      return { ok: true, relaunching: true };
    }
    return { ok: false, message: configT("updateRestartFailed") };
  } catch {
    return { ok: false, message: configT("updateRestartFailed") };
  }
}
