const { execFile } = require("node:child_process");
const fsSync = require("node:fs");
const fs = require("node:fs/promises");
const net = require("node:net");
const os = require("node:os");
const path = require("node:path");
const { randomUUID } = require("node:crypto");
const { promisify } = require("node:util");

const execFileAsync = promisify(execFile);
const MAX_SCREENSHOT_BYTES = 12 * 1024 * 1024;
const NATIVE_APP_HOST_TIMEOUT_MS = 30_000;
const NATIVE_APP_HOST_POLL_INTERVAL_MS = 50;
const NATIVE_SERVICE_TIMEOUT_MS = 30_000;
const NATIVE_SERVICE_RETRY_INTERVAL_MS = 50;
const NATIVE_SERVICE_PROTOCOL = "morpheus-computer-use-service";
const NATIVE_SERVICE_PROTOCOL_VERSION = 1;
const MAX_TRACE_ITEMS = 80;
const MAX_POINTER_PATH_ITEMS = 48;
const DEFAULT_PERCEPTION_LIMIT = 40;
const MAX_PERCEPTION_LIMIT = 80;
const FULL_AX_DETAIL_LIMIT = 400;
const AGENT_CURSOR_MOVE_SAMPLES = 10;
const AGENT_CURSOR_MOVE_DURATION_MS = 180;
const MAX_WAIT_ACTION_MS = 10_000;
const MAC_NATIVE_RESOURCE_RELATIVE_PATH = path.join(
  "native",
  "computerUseMacNative.swift",
);
const MAC_NATIVE_HELPER_EXECUTABLE_FILE = "Root Worker Computer Use";
const LEGACY_MAC_NATIVE_HELPER_EXECUTABLE_FILE = "morpheus-computer-use-native";
const DANGEROUS_TEXT_PATTERN =
  /\b(password|passcode|token|secret|delete|remove|send|submit|purchase|buy|transfer|bank|credit|sudo|rm\s+-rf)\b/i;
const DANGEROUS_PRESS_TEXT_PATTERN =
  /\b(delete|remove|purchase|buy|transfer|bank|credit|sudo|rm\s+-rf)\b/i;
const accessibilityGraphemeSegmenter = new Intl.Segmenter(undefined, {
  granularity: "grapheme",
});

function createComputerUseManager(options = {}) {
  return new ComputerUseManager(options);
}

class ComputerUseManager {
  constructor(options = {}) {
    this.nativeClient =
      options.nativeClient ??
      createMacNativeComputerUseClient({
        scriptPath:
          options.scriptPath ?? resolveMacNativeComputerUseScriptPath(options),
        tmpDir: options.tmpDir,
    });
    this.clock = options.clock ?? (() => Date.now());
    this.overlayController = options.overlayController ?? options.overlay ?? null;
    this.perception = {
      enabled: options.includePerception !== false,
      limit: boundedPerceptionLimit(options.perceptionLimit),
      detail: normalizeAxDetail(options.axDetail),
    };
    this.includeScreenshotData = options.includeScreenshotData === true;
    this.safety = normalizeSafetyOptions(options.safety);
    this.session = null;
    this.visualGeneration = 0;
    this.actionGeneration = 0;
    this.pendingActionGeneration = null;
    this.observationGeneration = 0;
    this.pendingOverlayUpdates = new Set();
  }

  async cleanup() {
    this.cancelActionOwnership();
    this.observationGeneration += 1;
    if (this.session) {
      this.session.status = "stopped";
      this.session.updatedAtMs = this.clock();
    }
    await this.drainOverlayUpdates();
    this.markOverlayStopped();
    await this.nativeClient.cleanup?.();
    await this.destroyOwnedOverlay();
  }

  async startSession(options = {}) {
    if (options.includeScreenshotData !== undefined) {
      this.includeScreenshotData = options.includeScreenshotData === true;
    }
    if (options.axDetail !== undefined) {
      this.perception.detail = normalizeAxDetail(options.axDetail);
    }
    const hasRequestedApp = typeof options.app === "string";
    const hasRequestedWindowId = Number.isSafeInteger(Number(options.windowId));
    const requestedApp =
      hasRequestedApp ? options.app : this.session?.target?.app;
    const appChanged =
      hasRequestedApp && requestedApp !== this.session?.target?.app;
    const requestedWindowId = hasRequestedWindowId
      ? Number(options.windowId)
      : appChanged
        ? null
        : this.session?.target?.windowId;
    const targetChanged =
      this.session &&
      this.session.status !== "stopped" &&
      (requestedApp !== this.session.target?.app ||
        requestedWindowId !== this.session.target?.windowId);
    if (targetChanged) {
      this.cancelActionOwnership();
      this.observationGeneration += 1;
      await this.drainOverlayUpdates();
      this.markOverlayStopped(
        "Agent cursor overlay was retired because the session target changed.",
      );
      await this.destroyOwnedOverlay();
      this.session = createEmptySession(this.clock(), {
        ...options,
        app: requestedApp,
        windowId: requestedWindowId,
      });
    } else if (!this.session || this.session.status === "stopped") {
      this.session = createEmptySession(this.clock(), options);
    }
    await this.observe("start");
    return this.state();
  }

  async stopSession() {
    if (!this.session) {
      this.session = createEmptySession(this.clock(), {});
    }
    this.session.status = "stopped";
    this.session.updatedAtMs = this.clock();
    this.cancelActionOwnership();
    this.observationGeneration += 1;
    await this.drainOverlayUpdates();
    this.markOverlayStopped();
    await this.nativeClient.cleanup?.();
    await this.destroyOwnedOverlay();
    return this.state();
  }

  async observe(reason = "manual") {
    this.ensureSession();
    const hadPendingAction = this.pendingActionGeneration != null;
    this.cancelActionOwnership();
    const observationGeneration = ++this.observationGeneration;
    if (hadPendingAction) {
      this.invalidateOverlayVisualState(
        "Agent cursor overlay proof was cancelled by a newer observation.",
      );
    } else {
      this.visualGeneration += 1;
    }
    this.session.status = "observing";
    this.session.updatedAtMs = this.clock();
    try {
      await this.observeNow(reason, null, observationGeneration);
    } catch (error) {
      if (!this.ownsObservation(observationGeneration)) {
        return this.state();
      }
      this.applyError(error, "observe");
    }
    return this.state();
  }

  configureObservation(options = {}) {
    this.includeScreenshotData = options.includeScreenshotData === true;
    if (options.axDetail !== undefined) {
      this.perception.detail = normalizeAxDetail(options.axDetail);
    }
  }

  async inventory(filters = {}) {
    if (typeof this.nativeClient.inventory !== "function") {
      throw new Error("Native Computer Use inventory is unavailable");
    }
    return this.nativeClient.inventory(filters);
  }

  async permissionsStatus() {
    if (typeof this.nativeClient.permissionsStatus !== "function") {
      return {
        accessibilityTrusted: "unknown",
        screenRecording: "unknown",
      };
    }
    return this.nativeClient.permissionsStatus();
  }

  async act(action, options = {}) {
    this.ensureSession();
    const normalized = normalizeAction(action);
    let policy = this.initialPolicyForAction(normalized);
    const startedAtMs = this.clock();
    const initialObservation = observationAuditEvidence(this.session);
    const traceItem = {
      id: randomUUID(),
      sequence: ++this.session.sequence,
      action: traceAction(normalized),
      policy,
      status: policy.allowed ? "running" : "blocked",
      error: policy.allowed ? null : policy.reason,
      startedAtMs,
      completedAtMs: policy.allowed ? null : startedAtMs,
      observationSequence: this.session.observation?.sequence ?? null,
      audit: createActionAudit(policy, this.session, this.safety, "initial"),
      initialObservation,
    };
    applyUnsupportedCapabilityEvidence(traceItem, policy);
    appendTrace(this.session, traceItem);
    if (!policy.allowed) {
      traceItem.postActionVisual = postActionVisualOmission({
        mode: normalizePostActionVisualMode(options.postActionVisual),
        traceItem,
        session: this.session,
        code: "action-not-executed",
        message:
          "No post-action image was captured because policy blocked native dispatch.",
      });
      completeActionAudit(traceItem, this.session, "blocked");
      if (this.pendingActionGeneration == null) {
        this.session.policy = policy;
        this.session.status = "active";
        this.session.updatedAtMs = this.clock();
      }
      return this.state();
    }

    const hadPendingAction = this.pendingActionGeneration != null;
    const actionGeneration = ++this.actionGeneration;
    const observationGeneration = ++this.observationGeneration;
    this.pendingActionGeneration = actionGeneration;
    this.session.pendingAction = traceAction(normalized);
    traceItem.actionGeneration = actionGeneration;
    const isVisualAction = [
      "move",
      "click",
      "clickText",
      "pressText",
      "setText",
      "selectText",
      "confirmText",
    ].includes(normalized.type);
    if (hadPendingAction) {
      this.invalidateOverlayVisualState(
        "Agent cursor overlay proof was cancelled by a newer action.",
      );
    }
    let visualGeneration = null;

    try {
      const observationApplied = await this.observeNow(
        "pre-action",
        actionGeneration,
        observationGeneration,
      );
      if (!observationApplied) {
        this.markActionSuperseded(traceItem);
        return this.state();
      }
    } catch (error) {
      if (!this.ownsAction(actionGeneration)) {
        this.markActionSuperseded(traceItem, error);
        return this.state();
      }
      traceItem.status =
        traceItem.evidence?.reconciliationRequired === true ||
        traceItem.evidence?.retrySafe === false
          ? "reconciliation-required"
          : "failed";
      traceItem.error = errorMessage(error);
      traceItem.completedAtMs = this.clock();
      completeActionAudit(traceItem, this.session, "failed");
      this.applyError(error, "pre-action");
      this.clearPendingAction(actionGeneration);
      return this.state();
    }

    const beforeActionObservation = observationAuditEvidence(this.session);
    traceItem.observationSequence = this.session.observation?.sequence ?? null;
    traceItem.audit = createActionAudit(policy, this.session, this.safety, "pre-action");
    traceItem.audit.before = beforeActionObservation;
    traceItem.audit.dispatch = beforeActionObservation;
    try {
      validateActionGuard(this.session, options.guard);
    } catch (error) {
      traceItem.status = "failed";
      traceItem.error = errorMessage(error);
      traceItem.completedAtMs = this.clock();
      completeActionAudit(traceItem, this.session, "failed");
      this.applyError(error, "pre-action-guard");
      this.clearPendingAction(actionGeneration);
      return this.state();
    }
    policy = this.policyBeforeAction(normalized);
    traceItem.policy = policy;
    applyUnsupportedCapabilityEvidence(traceItem, policy);
    traceItem.audit.riskLevel = policy.riskLevel ?? "unknown";
    traceItem.audit.riskCategories = Array.isArray(policy.riskCategories)
      ? policy.riskCategories.slice(0, 8)
      : [];
    if (!policy.allowed) {
      traceItem.status = "blocked";
      traceItem.error = policy.reason;
      traceItem.completedAtMs = this.clock();
      completeActionAudit(traceItem, this.session, "blocked");
      this.session.policy = policy;
      this.session.status = "active";
      this.session.updatedAtMs = this.clock();
      this.clearPendingAction(actionGeneration);
      return this.state();
    }

    policy = this.policyForAction(normalized);
    traceItem.policy = policy;
    applyUnsupportedCapabilityEvidence(traceItem, policy);
    traceItem.observationSequence = this.session.observation?.sequence ?? null;
    traceItem.audit = createActionAudit(policy, this.session, this.safety, "pre-action");
    traceItem.audit.before = beforeActionObservation;
    traceItem.audit.dispatch = observationAuditEvidence(this.session);
    if (!policy.allowed) {
      traceItem.status = "blocked";
      traceItem.error = policy.reason;
      traceItem.completedAtMs = this.clock();
      completeActionAudit(traceItem, this.session, "blocked");
      this.session.policy = policy;
      this.session.status = "active";
      this.session.updatedAtMs = this.clock();
      this.clearPendingAction(actionGeneration);
      return this.state();
    }

    try {
      await options.beforeDispatch?.(this.state());
    } catch (error) {
      if (!this.ownsAction(actionGeneration)) {
        this.markActionSuperseded(traceItem, error);
        return this.state();
      }
      traceItem.status =
        error?.computerUseActivation?.status === "reconciliation-required"
          ? "reconciliation-required"
          : "blocked";
      traceItem.error = errorMessage(error);
      traceItem.completedAtMs = this.clock();
      applyActionEvidence(traceItem, {
        ok: false,
        dispatched: false,
        foregroundLease: error?.computerUseActivation ?? null,
        retrySafe:
          error?.computerUseActivation?.status === "reconciliation-required"
            ? false
            : true,
        reconciliationRequired:
          error?.computerUseActivation?.status === "reconciliation-required",
      });
      completeActionAudit(traceItem, this.session, traceItem.status);
      this.clearPendingAction(actionGeneration);
      return this.state();
    }
    if (!this.ownsAction(actionGeneration)) {
      this.markActionSuperseded(traceItem);
      return this.state();
    }

    visualGeneration = isVisualAction ? ++this.visualGeneration : null;
    if (visualGeneration != null) {
      traceItem.visualGeneration = visualGeneration;
    }
    this.session.status = "acting";
    this.session.policy = policy;
    this.session.updatedAtMs = this.clock();
    try {
      if (normalized.type === "findText") {
        applyActionEvidence(traceItem, findTextInObservation(normalized, this.session.observation));
      } else if (normalized.type === "move") {
        await this.moveAgentCursor(normalized, traceItem, visualGeneration);
      } else if (normalized.type === "click") {
        const match = {
          ok: true,
          method: "coordinate-target",
          matchStatus: "unique",
          point: { x: normalized.x, y: normalized.y },
          candidates: [],
        };
        applyActionEvidence(traceItem, {
          ...match,
          targetVisibility: this.session.targetVisibility ?? "unknown",
        });
        await this.moveSemanticCursorBeforeDispatch({
          action: normalized,
          match,
          traceItem,
          visualAction: "press",
          nativeExecution: "targetBoundAX",
          visualGeneration,
        });
        if (!this.ownsAction(actionGeneration)) {
          this.markActionSuperseded(traceItem);
          return this.state();
        }
        applyActionEvidence(traceItem, {
          dispatchAttempted: true,
          dispatched: null,
        });
        const targetWindowId = targetWindowIdentifier(
          this.session.target?.window,
        );
        await this.validateBeforeDispatch(actionGeneration, options.guard, traceItem);
        const actionResult = await this.nativeClient.act({
          type: "click",
          targetApp: this.session.target?.app,
          ...(Number.isSafeInteger(this.session.targetApp?.processIdentifier)
            ? { targetPid: this.session.targetApp.processIdentifier }
            : {}),
          ...(targetWindowId
            ? { targetWindowId }
            : {}),
          ...(options.guard
            ? {
                dispatchGuard: {
                  ...nativeDispatchGuard(options.guard),
                  ...(Number.isSafeInteger(
                    this.session.overlay?.hostProcessIdentifier,
                  ) &&
                  Number.isSafeInteger(this.session.overlay?.hostWindowId)
                    ? {
                        trustedOverlayPid:
                          this.session.overlay.hostProcessIdentifier,
                        trustedOverlayWindowId:
                          this.session.overlay.hostWindowId,
                      }
                    : {}),
                },
              }
            : {}),
          x: normalized.x,
          y: normalized.y,
        });
        applyTargetBoundActionResult(traceItem, actionResult);
        if (!this.ownsAction(actionGeneration)) {
          this.markActionSuperseded(traceItem);
          return this.state();
        }
        const limitationReason =
          targetBoundActionUnsupportedReason(traceItem.evidence);
        await this.recordSemanticVisualProof({
          action: normalized,
          match: {
            ...match,
            candidates: traceItem.evidence?.matchedElement
              ? [traceItem.evidence.matchedElement]
              : [],
          },
          traceItem,
          visualAction: "press",
          nativeExecution: "targetBoundAX",
          visualGeneration,
          proofStatus: limitationReason ? "failed" : "completed",
          error: limitationReason,
        });
        applyActionEvidence(traceItem, { visualProof: traceItem.visualProof });
      } else if (normalized.type === "wait") {
        await delay(normalized.ms);
        applyActionEvidence(traceItem, {
          ok: true,
          method: "timer",
          waitMs: normalized.ms,
        });
      } else if (normalized.type === "clickText") {
        const match = findTextInObservation(
          { ...normalized, requirePressable: true },
          this.session.observation,
        );
        applyActionEvidence(traceItem, match);
        if (!match.ok || match.matchStatus !== "unique") {
          throw new Error(match.reason || `Could not uniquely match visible text: ${normalized.text}`);
        }
        await this.moveSemanticCursorBeforeDispatch({
          action: normalized,
          match,
          traceItem,
          visualAction: "press",
          nativeExecution: "targetBoundAX",
          visualGeneration,
        });
        if (!this.ownsAction(actionGeneration)) {
          this.markActionSuperseded(traceItem);
          return this.state();
        }
        applyActionEvidence(traceItem, {
          dispatchAttempted: true,
          dispatched: null,
        });
        await this.validateBeforeDispatch(actionGeneration, options.guard, traceItem);
        const actionResult = await this.nativeClient.act({
          type: "pressText",
          targetApp: this.session.target?.app,
          ...(this.session.target?.windowId
            ? { targetWindowId: this.session.target.windowId }
            : {}),
          text: normalized.text,
        });
        applyTargetBoundActionResult(traceItem, actionResult);
        if (!this.ownsAction(actionGeneration)) {
          this.markActionSuperseded(traceItem);
          return this.state();
        }
        const limitationReason =
          targetBoundActionUnsupportedReason(traceItem.evidence);
        await this.recordSemanticVisualProof({
          action: normalized,
          match,
          traceItem,
          visualAction: "press",
          nativeExecution: "targetBoundAX",
          visualGeneration,
          proofStatus: limitationReason ? "failed" : "completed",
          error: limitationReason,
        });
        applyActionEvidence(traceItem, { visualProof: traceItem.visualProof });
      } else if (normalized.type === "pressText") {
        const match = findTextInObservation(
          { ...normalized, requirePressable: true },
          this.session.observation,
        );
        applyActionEvidence(traceItem, {
          ...match,
          targetVisibility: this.session.targetVisibility ?? "unknown",
        });
        if (!match.ok || match.matchStatus !== "unique") {
          throw new Error(match.reason || `Could not uniquely match pressable text: ${normalized.text}`);
        }
        await this.moveSemanticCursorBeforeDispatch({
          action: normalized,
          match,
          traceItem,
          visualAction: "press",
          nativeExecution: "targetBoundAX",
          visualGeneration,
        });
        if (!this.ownsAction(actionGeneration)) {
          this.markActionSuperseded(traceItem);
          return this.state();
        }
        applyActionEvidence(traceItem, {
          dispatchAttempted: true,
          dispatched: null,
        });
        await this.validateBeforeDispatch(actionGeneration, options.guard, traceItem);
        const actionResult = await this.nativeClient.act({
          type: "pressText",
          targetApp: this.session.target?.app,
          ...(this.session.target?.windowId
            ? { targetWindowId: this.session.target.windowId }
            : {}),
          text: normalized.text,
        });
        applyTargetBoundActionResult(traceItem, actionResult);
        if (!this.ownsAction(actionGeneration)) {
          this.markActionSuperseded(traceItem);
          return this.state();
        }
        const limitationReason =
          targetBoundActionUnsupportedReason(traceItem.evidence);
        await this.recordSemanticVisualProof({
          action: normalized,
          match,
          traceItem,
          visualAction: "press",
          nativeExecution: "targetBoundAX",
          visualGeneration,
          proofStatus: limitationReason ? "failed" : "completed",
          error: limitationReason,
        });
        applyActionEvidence(traceItem, {
          visualProof: traceItem.visualProof,
        });
      } else if (normalized.type === "setText") {
        const match = findTextInObservation(
          { ...normalized, requireWritable: true },
          this.session.observation,
        );
        applyActionEvidence(traceItem, {
          ...match,
          targetVisibility: this.session.targetVisibility ?? "unknown",
          characterCount: normalized.text.length,
        });
        if (!match.ok || match.matchStatus !== "unique") {
          throw new Error(match.reason || `Could not uniquely match writable text: ${normalized.query}`);
        }
        await this.moveSemanticCursorBeforeDispatch({
          action: normalized,
          match,
          traceItem,
          visualAction: "type",
          nativeExecution: "targetBoundAX",
          visualGeneration,
        });
        if (!this.ownsAction(actionGeneration)) {
          this.markActionSuperseded(traceItem);
          return this.state();
        }
        applyActionEvidence(traceItem, {
          dispatchAttempted: true,
          dispatched: null,
        });
        const selector = accessibilityCandidateSelector(
          match.candidates[0],
          normalized.query,
        );
        await this.validateBeforeDispatch(actionGeneration, options.guard, traceItem);
        const actionResult = await this.nativeClient.act({
          type: "setText",
          targetApp: this.session.target?.app,
          ...(this.session.target?.windowId
            ? { targetWindowId: this.session.target.windowId }
            : {}),
          query: normalized.query,
          text: normalized.text,
          selector,
        });
        applyTargetBoundActionResult(traceItem, actionResult);
        if (!this.ownsAction(actionGeneration)) {
          this.markActionSuperseded(traceItem);
          return this.state();
        }
        const limitationReason =
          targetBoundActionUnsupportedReason(traceItem.evidence);
        await this.recordSemanticVisualProof({
          action: normalized,
          match,
          traceItem,
          visualAction: "type",
          nativeExecution: "targetBoundAX",
          visualGeneration,
          proofStatus: limitationReason ? "failed" : "completed",
          error: limitationReason,
        });
        applyActionEvidence(traceItem, {
          visualProof: traceItem.visualProof,
        });
      } else if (normalized.type === "selectText") {
        const match = findTextInObservation(
          { ...normalized, requireWritable: true },
          this.session.observation,
        );
        applyActionEvidence(traceItem, {
          ...match,
          targetVisibility: this.session.targetVisibility ?? "unknown",
        });
        if (!match.ok || match.matchStatus !== "unique") {
          throw new Error(
            match.reason ||
              `Could not uniquely match writable text: ${normalized.query}`,
          );
        }
        applyActionEvidence(traceItem, {
          dispatchAttempted: true,
          dispatched: null,
        });
        await this.validateBeforeDispatch(actionGeneration, options.guard, traceItem);
        const actionResult = await this.nativeClient.act({
          ...normalized,
          targetApp: this.session.target?.app,
          ...(Number.isSafeInteger(this.session.targetApp?.processIdentifier)
            ? { targetPid: this.session.targetApp.processIdentifier }
            : {}),
          ...(this.session.target?.windowId
            ? { targetWindowId: this.session.target.windowId }
            : {}),
          selector: accessibilityCandidateSelector(
            match.candidates[0],
            normalized.query,
          ),
        });
        applyTargetBoundActionResult(traceItem, actionResult);
      } else if (normalized.type === "confirmText") {
        const match = findTextInObservation(
          { ...normalized, text: normalized.query, requireWritable: true },
          this.session.observation,
        );
        applyActionEvidence(traceItem, match);
        if (!match.ok || match.matchStatus !== "unique") {
          throw new Error(match.reason || `Could not uniquely match writable text: ${normalized.query}`);
        }
        await this.moveSemanticCursorBeforeDispatch({
          action: normalized,
          match,
          traceItem,
          visualAction: "confirm",
          nativeExecution: "targetBoundAX",
          visualGeneration,
        });
        if (!this.ownsAction(actionGeneration)) {
          this.markActionSuperseded(traceItem);
          return this.state();
        }
        applyActionEvidence(traceItem, {
          dispatchAttempted: true,
          dispatched: null,
        });
        await this.validateBeforeDispatch(actionGeneration, options.guard, traceItem);
        const actionResult = await this.nativeClient.act({
          type: "confirmText",
          targetApp: this.session.target?.app,
          ...(this.session.target?.windowId
            ? { targetWindowId: this.session.target.windowId }
            : {}),
          query: normalized.query,
        });
        applyTargetBoundActionResult(traceItem, actionResult);
        if (!this.ownsAction(actionGeneration)) {
          this.markActionSuperseded(traceItem);
          return this.state();
        }
        const limitationReason =
          targetBoundActionUnsupportedReason(traceItem.evidence);
        await this.recordSemanticVisualProof({
          action: normalized,
          match,
          traceItem,
          visualAction: "confirm",
          nativeExecution: "targetBoundAX",
          visualGeneration,
          proofStatus: limitationReason ? "failed" : "completed",
          error: limitationReason,
        });
        applyActionEvidence(traceItem, { visualProof: traceItem.visualProof });
      } else {
        if (["click", "doubleClick", "rightClick", "scroll"].includes(normalized.type)) {
          await this.moveAgentCursor(normalized, traceItem);
        } else if (normalized.type === "drag") {
          await this.dragAgentCursor(normalized, traceItem);
        }
        await this.validateBeforeDispatch(actionGeneration, options.guard, traceItem);
        const keyboardAction = [
          "type",
          "typeText",
          "key",
          "pressKey",
          "hotkey",
        ].includes(normalized.type);
        if (
          normalized.type === "typeText" &&
          Number.isFinite(normalized.x) &&
          Number.isFinite(normalized.y)
        ) {
          const targetWindowId = targetWindowIdentifier(
            this.session.target?.window,
          );
          const focusResult = await this.nativeClient.act({
            type: "click",
            targetApp: this.session.target?.app,
            ...(Number.isSafeInteger(this.session.targetApp?.processIdentifier)
              ? { targetPid: this.session.targetApp.processIdentifier }
              : {}),
            ...(targetWindowId ? { targetWindowId } : {}),
            x: normalized.x,
            y: normalized.y,
            ...(options.guard
              ? {
                  dispatchGuard: {
                    ...nativeDispatchGuard(options.guard),
                    ...(Number.isSafeInteger(
                      this.session.overlay?.hostProcessIdentifier,
                    ) &&
                    Number.isSafeInteger(this.session.overlay?.hostWindowId)
                      ? {
                          trustedOverlayPid:
                            this.session.overlay.hostProcessIdentifier,
                          trustedOverlayWindowId:
                            this.session.overlay.hostWindowId,
                        }
                      : {}),
                  },
                }
              : {}),
          });
          applyTargetBoundActionResult(traceItem, focusResult);
          applyActionEvidence(traceItem, {
            focusDispatch: {
              method: focusResult?.method,
              dispatchMode: focusResult?.dispatchMode,
              dispatched: focusResult?.dispatched === true,
            },
            focusDispatched: focusResult?.dispatched === true,
          });
          if (focusResult?.dispatched !== true) {
            throw new Error(
              focusResult?.limitation?.message ??
                "typeText coordinate focus was not safely dispatched",
            );
          }
          const focusObservationGeneration = ++this.observationGeneration;
          const observationApplied = await this.observeNow(
            "type-text-post-focus",
            actionGeneration,
            focusObservationGeneration,
          );
          if (!observationApplied) {
            applyActionEvidence(traceItem, {
              ok: false,
              dispatched: false,
              dispatchState: "partial",
              partialSideEffect: {
                kind: "coordinate-focus-click",
                focusDispatched: true,
                textDispatched: false,
              },
              retrySafe: false,
              reconciliationRequired: true,
            });
            this.markActionSuperseded(traceItem);
            return this.state();
          }
          await this.validateBeforeDispatch(
            actionGeneration,
            options.guard,
            traceItem,
          );
        }
        const actionResult = await this.nativeClient.act({
          ...normalized,
          targetApp: this.session.target?.app,
          ...(Number.isSafeInteger(this.session.targetApp?.processIdentifier)
            ? { targetPid: this.session.targetApp.processIdentifier }
            : {}),
          ...(this.session.target?.windowId
            ? { targetWindowId: this.session.target.windowId }
            : {}),
          ...(keyboardAction
            ? {
                dispatchGuard: keyboardNativeDispatchGuard(
                  this.session,
                  options.guard,
                ),
              }
            : {}),
        });
        applyTargetBoundActionResult(traceItem, actionResult);
      }
      if (!this.ownsAction(actionGeneration)) {
        this.markActionSuperseded(traceItem);
        return this.state();
      }
      if (
        targetBoundActionUnsupportedReason(traceItem.evidence) &&
        traceItem.evidence?.dispatched !== true
      ) {
        policy = {
          ...traceItem.policy,
          kind: "target-bound-action-unsupported",
          allowed: false,
          reason:
            traceItem.evidence.limitation.message ||
            "No safe target-bound implementation is available for this action.",
        };
        traceItem.policy = policy;
        traceItem.status = "blocked";
        traceItem.error = policy.reason;
        traceItem.completedAtMs = this.clock();
        completeActionAudit(traceItem, this.session, "blocked");
        this.session.lastVisualProof = {
          ...(this.session.lastVisualProof ?? {}),
          proofStatus: "failed",
          error: policy.reason,
        };
        await this.updateOverlay({
          durationMs: 0,
          pathSamples: [],
          visualGeneration,
          targetVisibility:
            this.session.lastVisualProof?.targetVisibility === "background"
              ? "background"
              : null,
        });
        if (!this.ownsAction(actionGeneration)) {
          this.markActionSuperseded(traceItem);
          return this.state();
        }
        this.session.policy = policy;
        this.session.status = "active";
        this.session.updatedAtMs = this.clock();
        traceItem.postActionVisual = postActionVisualOmission({
          mode: normalizePostActionVisualMode(options.postActionVisual),
          traceItem,
          session: this.session,
          code: "action-not-executed",
          message:
            "No post-action image was captured because the action is unsupported.",
        });
        this.clearPendingAction(actionGeneration);
        return this.state();
      }
      traceItem.status = "completed";
      traceItem.completedAtMs = this.clock();
      if (
        traceItem.visualSuperseded !== true &&
        this.ownsAction(actionGeneration)
      ) {
        try {
          const prePostObservationSequence =
            this.session.observation?.sequence ?? 0;
          const observationApplied = await this.observeNow(
            "post-action",
            actionGeneration,
            this.observationGeneration,
          );
          traceItem.postActionObservationApplied =
            observationApplied === true &&
            (this.session.observation?.sequence ?? 0) >
            prePostObservationSequence;
          if (!observationApplied) {
            traceItem.actionSuperseded = true;
          }
        } catch (error) {
          traceItem.postActionObservationError = errorMessage(error);
          if (this.ownsAction(actionGeneration)) {
            this.applyError(error, "observe");
          } else {
            traceItem.actionSuperseded = true;
          }
        }
      }
      traceItem.postActionVisual = await this.capturePostActionVisual(
        normalizePostActionVisualMode(options.postActionVisual),
        traceItem,
        actionGeneration,
      );
      completeActionAudit(traceItem, this.session, "completed");
    } catch (error) {
      if (traceItem.evidence?.focusDispatched === true) {
        applyActionEvidence(traceItem, {
          ok: false,
          dispatched: false,
          dispatchState: "partial",
          partialSideEffect: {
            kind: "coordinate-focus-click",
            focusDispatched: true,
            textDispatched: false,
          },
          retrySafe: false,
          reconciliationRequired: true,
        });
      }
      if (traceItem.evidence?.dispatchAttempted === true) {
        applyActionEvidence(traceItem, {
          ok: false,
          error: errorMessage(error),
          dispatchAttempted: true,
          dispatched: traceItem.evidence?.dispatched ?? null,
        });
      } else if (traceItem.visualProof) {
        applyActionEvidence(traceItem, {
          ok: false,
          error: errorMessage(error),
          dispatchAttempted: false,
          dispatched: false,
        });
      }
      traceItem.status =
        traceItem.evidence?.reconciliationRequired === true ||
        traceItem.evidence?.retrySafe === false
          ? "reconciliation-required"
          : "failed";
      traceItem.error = errorMessage(error);
      traceItem.completedAtMs = this.clock();
      if (this.ownsAction(actionGeneration)) {
        this.applyError(error, "action");
        if (traceItem.visualProof) {
          traceItem.visualProof = {
            ...traceItem.visualProof,
            proofStatus: "failed",
            nativeDispatch:
              traceItem.evidence?.dispatchAttempted === true
                ? "failed"
                : "not-attempted",
            error: errorMessage(error),
          };
          this.session.lastVisualProof = traceItem.visualProof;
          applyActionEvidence(traceItem, {
            visualProof: traceItem.visualProof,
          });
          if (traceItem.evidence?.dispatchAttempted === true) {
            try {
              await this.updateOverlay({
                durationMs: 0,
                pathSamples: [],
                visualGeneration,
              });
            } catch {
              // Preserve the last trusted host and cursor. A later successful
              // observation can republish the failure state.
            }
          }
        }
      } else {
        traceItem.actionSuperseded = true;
      }
      traceItem.postActionVisual = postActionVisualOmission({
        mode: normalizePostActionVisualMode(options.postActionVisual),
        traceItem,
        session: this.session,
        code: "action-not-executed",
        message:
          "No post-action image was captured because native dispatch did not complete successfully.",
      });
      completeActionAudit(traceItem, this.session, "failed");
    } finally {
      this.clearPendingAction(actionGeneration);
    }
    return this.state();
  }

  policyBeforeAction(action) {
    const basePolicy = this.applyRuntimeSafetyPolicy(classifyComputerUseAction(action));
    if (!basePolicy.allowed) {
      return basePolicy;
    }
    if (["wait", "move"].includes(action.type)) {
      return basePolicy;
    }
    if (!this.session.observation) {
      return {
        ...basePolicy,
        kind: "needs-observation",
        allowed: false,
        reason: "Observe the desktop before running Computer Use actions.",
      };
    }
    if (this.session.observation.accessibilityTrusted !== true) {
      return {
        ...basePolicy,
        kind: "needs-permission",
        allowed: false,
        reason:
          "Verified Accessibility permission is required before controlling the desktop.",
      };
    }
    const observedWindow =
      this.session.targetApp?.window ?? this.session.target?.window;
    const observedWindowId = targetWindowIdentifier(observedWindow);
    if (!observedWindowId || observedWindow?.minimized === true) {
      return {
        ...basePolicy,
        kind: "target-window-unavailable",
        allowed: false,
        reason:
          "A non-minimized exact target window id is required before target-bound dispatch.",
      };
    }
    if (
      !this.session.target?.windowId ||
      observedWindowId !== this.session.target.windowId
    ) {
      return {
        ...basePolicy,
        kind: "target-window-mismatch",
        allowed: false,
        reason:
          `Explicit target window id ${this.session.target?.windowId ?? "unknown"} is unavailable; ` +
          "refusing to use a ranked fallback window.",
      };
    }
    return basePolicy;
  }

  policyForAction(action) {
    return this.policyBeforeAction(action);
  }

  applyRuntimeSafetyPolicy(policy) {
    return applyRuntimeSafetyPolicy(policy, this.safety);
  }

  initialPolicyForAction(action) {
    return this.applyRuntimeSafetyPolicy(classifyComputerUseAction(action));
  }

  state() {
    this.ensureSession();
    return snapshotSession(this.session);
  }

  async observeNow(
    reason,
    actionGeneration = null,
    observationGeneration = null,
  ) {
    const observation = await this.nativeClient.observe({
      targetApp: this.session?.target?.app ?? null,
      targetWindowId: this.session?.target?.windowId ?? null,
      includePerception: this.perception.enabled,
      perceptionLimit:
        this.perception.detail === "full"
          ? FULL_AX_DETAIL_LIMIT
          : this.perception.limit,
      axDetail: this.perception.detail,
      includeScreenshotData: this.includeScreenshotData,
    });
    if (
      (actionGeneration != null && !this.ownsAction(actionGeneration)) ||
      (observationGeneration != null &&
        !this.ownsObservation(observationGeneration))
    ) {
      return false;
    }
    this.applyObservation(observation, reason);
    return this.reconcileOverlayAfterObservation(() =>
      (actionGeneration == null || this.ownsAction(actionGeneration)) &&
      (observationGeneration == null ||
        this.ownsObservation(observationGeneration)),
    );
  }

  async capturePostActionVisual(mode, traceItem, actionGeneration) {
    if (mode === "never") {
      return postActionVisualOmission({
        mode,
        traceItem,
        session: this.session,
        code: "post-action-visual-disabled",
        message: "Post-action visual feedback was disabled for this action.",
      });
    }
    if (traceItem.evidence?.dispatched !== true) {
      return postActionVisualOmission({
        mode,
        traceItem,
        session: this.session,
        code: "action-not-executed",
        message:
          "No post-action image was captured because native dispatch did not complete.",
      });
    }
    if (
      traceItem.actionSuperseded === true ||
      !this.ownsAction(actionGeneration)
    ) {
      return postActionVisualOmission({
        mode,
        traceItem,
        session: this.session,
        code: "action-superseded",
        message:
          "Post-action visual feedback was omitted because a newer action or observation took ownership.",
      });
    }
    const observation = this.session.observation;
    if (
      !observation ||
      traceItem.postActionObservationError ||
      traceItem.postActionObservationApplied !== true
    ) {
      return postActionVisualOmission({
        mode,
        traceItem,
        session: this.session,
        code: "post-action-observation-unavailable",
        message: "The post-action observation was unavailable.",
      });
    }
    const controls = observation.perception?.accessibilityElements ?? [];
    if (mode === "auto" && controls.length > 0) {
      return postActionVisualOmission({
        mode,
        traceItem,
        session: this.session,
        code: "accessibility-content-available",
        message:
          "Post-action Accessibility content is available, so adaptive visual capture was not needed.",
      });
    }
    const identity = exactPostActionIdentity(observation);
    const expectedWindowId = this.session.target?.windowId;
    if (
      !identity ||
      !Number.isSafeInteger(expectedWindowId) ||
      identity.windowId !== expectedWindowId
    ) {
      return postActionVisualOmission({
        mode,
        traceItem,
        session: this.session,
        code: "exact-target-window-changed",
        message:
          "The observed target window no longer matches the dispatched target.",
      });
    }
    if (
      this.session.bindingIdentity &&
      !samePostActionIdentity(identity, this.session.bindingIdentity)
    ) {
      return postActionVisualOmission({
        mode,
        traceItem,
        session: this.session,
        code: "exact-target-window-changed",
        message:
          "The bound application/window identity changed before post-action capture.",
      });
    }
    const target = postActionVisualTarget(
      identity,
      observation.sequence ?? this.session.sequence,
    );
    if (observation.screenRecordingGranted === false) {
      return postActionVisualOmission({
        mode,
        traceItem,
        session: this.session,
        target,
        code: "screen-recording-permission-required",
        message:
          "Screen Recording permission is required for post-action visual feedback.",
      });
    }
    const existing = observation.perception?.windowCrop?.screenshot;
    if (existing?.dataUrl) {
      existing.capturePhase = "post-action";
      return postActionVisualCaptured({
        mode,
        traceItem,
        session: this.session,
        target,
        source: "existing-post-action-observation",
      });
    }
    if (typeof this.nativeClient.captureTargetWindow !== "function") {
      return postActionVisualOmission({
        mode,
        traceItem,
        session: this.session,
        target,
        code: "post-action-capture-unsupported",
        message:
          "The native backend does not support an exact target-window post-action capture.",
      });
    }
    try {
      const screenshot = await this.nativeClient.captureTargetWindow(
        expectedWindowId,
      );
      if (
        traceItem.actionSuperseded === true ||
        !this.ownsAction(actionGeneration)
      ) {
        return postActionVisualOmission({
          mode,
          traceItem,
          session: this.session,
          target,
          code: "action-superseded",
          message:
            "Post-action visual feedback was omitted because ownership changed during capture.",
        });
      }
      screenshot.capturePhase = "post-action";
      observation.perception = {
        ...(observation.perception ?? {}),
        windowCrop: {
          ...(observation.perception?.windowCrop ?? {}),
          source: "target-window",
          coordinateSpace: "screen",
          bounds: identity.geometry,
          screenshot,
        },
      };
      return postActionVisualCaptured({
        mode,
        traceItem,
        session: this.session,
        target,
        source: "exact-target-window",
      });
    } catch (error) {
      return {
        ...postActionVisualOmission({
          mode,
          traceItem,
          session: this.session,
          target,
          code: "post-action-capture-failed",
          message: "The exact target-window post-action capture failed.",
        }),
        captureError: errorMessage(error),
      };
    }
  }

  async validateBeforeDispatch(actionGeneration, guard, traceItem) {
    if (!guard) {
      return;
    }
    const observationGeneration = ++this.observationGeneration;
    const applied = await this.observeNow(
      "pre-dispatch-guard",
      actionGeneration,
      observationGeneration,
    );
    if (!applied || !this.ownsAction(actionGeneration)) {
      throw new Error(
        "Computer Use action was superseded before guarded dispatch",
      );
    }
    if (traceItem?.audit) {
      traceItem.observationSequence =
        this.session.observation?.sequence ?? traceItem.observationSequence;
      traceItem.audit.dispatch = observationAuditEvidence(this.session);
    }
    validateActionGuard(this.session, guard);
  }

  ensureSession() {
    if (!this.session) {
      this.session = createEmptySession(this.clock(), {});
    }
  }

  applyObservation(observation, reason) {
    const now = this.clock();
    const previousSequence = this.session.observation?.sequence ?? 0;
    const systemCursor = normalizePoint(observation.systemCursor ?? observation.cursor);
    const frontmostApp = observation.frontmostApp ?? observation.activeApp ?? null;
    const targetApp = resolveObservedTargetApp(this.session.target, observation);
    if (
      !this.session.target.windowId &&
      targetApp?.window?.minimized !== true
    ) {
      this.session.target.windowId =
        targetWindowIdentifier(targetApp?.window) ?? null;
    }
    const targetVisibility = resolveTargetVisibility(
      this.session.target,
      frontmostApp,
      targetApp,
      observation.targetVisibility,
    );
    const limitations = resolveObservationLimitations({
      hasTarget: Boolean(this.session.target.app),
      targetApp,
      targetVisibility,
    });
    const perception = normalizeObservationPerception({
      observation,
      frontmostApp,
      targetApp,
      targetVisibility,
      screenshot: observation.screenshot ?? null,
      explicitWindowId: this.session.target?.windowId ?? null,
      limit:
        this.perception.detail === "full"
          ? FULL_AX_DETAIL_LIMIT
          : this.perception.limit,
      enabled: this.perception.enabled,
    });
    this.session.observation = {
      sequence: previousSequence + 1,
      reason,
      observedAtMs: now,
      cursor: systemCursor,
      systemCursor,
      activeApp: frontmostApp,
      frontmostApp,
      frontmostEvidence: observation.frontmostEvidence ?? null,
      recipientProof: normalizeRecipientProof(observation.recipientProof),
      interference: observation.interference ?? null,
      targetApp,
      targetVisibility,
      limitations,
      accessibilityTrusted:
        typeof observation.accessibilityTrusted === "boolean"
          ? observation.accessibilityTrusted
          : null,
      screenRecordingGranted:
        typeof observation.screenRecordingGranted === "boolean"
          ? observation.screenRecordingGranted
          : null,
      screenshot: observation.screenshot ?? null,
      perception,
      resolution: observation.resolution ?? null,
      error: null,
    };
    if (!this.session.target.app && frontmostApp) {
      this.session.target.app =
        frontmostApp.bundleIdentifier || frontmostApp.name || null;
    }
    this.session.target.window = resolveTargetWindow({
      frontmostApp,
      target: this.session.target,
      targetApp,
      targetVisibility,
    });
    this.session.frontmostApp = frontmostApp;
    this.session.targetApp = targetApp;
    this.session.targetVisibility = targetVisibility;
    this.session.limitations = limitations;
    this.session.systemCursor = systemCursor;
    this.session.resolution = observation.resolution ?? null;
    this.initializeSessionCursor(systemCursor);
    this.session.cursor = this.session.agentCursor;
    this.session.status = "active";
    this.session.error = null;
    this.session.updatedAtMs = now;
  }

  async moveAgentCursor(action, traceItem, visualGeneration = null) {
    const generation = visualGeneration ?? ++this.visualGeneration;
    if (generation !== this.visualGeneration) {
      traceItem.visualSuperseded = true;
      return null;
    }
    const now = this.clock();
    const destination = { x: action.x, y: action.y };
    const origin =
      this.session.agentCursor ??
      this.session.systemCursor ??
      this.session.observation?.systemCursor ??
      destination;
    const pathSamples = buildAgentCursorPath(origin, destination, {
      steps: AGENT_CURSOR_MOVE_SAMPLES,
      atMs: now,
      source: action.visualSource ?? action.type,
    });
    this.session.agentCursor = destination;
    this.session.cursor = destination;
    this.session.cursorEstablished = true;
    this.session.cursorEstablishedByAction = true;
    this.session.cursorSource = "action";
    this.updateCursorAnchor(destination);
    for (const sample of pathSamples) {
      pushPointerPoint(this.session, sample, sample.atMs, sample.source);
    }
    traceItem.agentCursorPath = pathSamples.map(({ x, y, atMs }) => ({
      x,
      y,
      atMs,
    }));
    const overlayVisible = await this.updateOverlay({
      durationMs: action.visualDurationMs ?? AGENT_CURSOR_MOVE_DURATION_MS,
      pathSamples,
      visualGeneration: generation,
      targetVisibility: action.targetVisibilityOverride ?? null,
    });
    if (generation !== this.visualGeneration) {
      traceItem.visualSuperseded = true;
      return null;
    }
    if (overlayVisible === null) {
      traceItem.visualSuperseded = true;
      this.invalidateOverlayVisualState(
        "Agent cursor overlay proof was cancelled before publication.",
      );
      return null;
    }
    return overlayVisible;
  }

  async moveSemanticCursorBeforeDispatch({
    action,
    match,
    traceItem,
    visualAction,
    nativeExecution,
    visualGeneration,
  }) {
    const point = normalizePoint(match.point);
    const targetVisibility = this.session.targetVisibility ?? "unknown";
    const proof = {
      version: "computer-use-visual-proof-v1",
      visualization: "targetBound",
      visualAction,
      nativeExecution,
      targetVisibility,
      method: "target-bound-overlay",
      proofStatus: "targeted",
      logicalMovement: point ? "completed" : "unavailable",
      overlayPublication: "pending",
      nativeDispatch: "pending",
      systemCursorMoved: false,
      backgroundDesktopOverlaySuppressed: false,
      point,
    };
    traceItem.visualProof = proof;
    this.session.lastVisualProof = proof;
    if (!point) {
      return false;
    }
    const visible = await this.moveAgentCursor(
      {
        type: action.type,
        visualSource: `${action.type}-target`,
        visualDurationMs: AGENT_CURSOR_MOVE_DURATION_MS,
        ...point,
      },
      traceItem,
      visualGeneration,
    );
    if (visualGeneration !== this.visualGeneration) {
      return false;
    }
    traceItem.visualProof = {
      ...traceItem.visualProof,
      overlayPublication: visible ? "window-bound" : "failed",
      pathSamples: traceItem.agentCursorPath ?? [],
    };
    this.session.lastVisualProof = traceItem.visualProof;
    if (visible) {
      await delay(AGENT_CURSOR_MOVE_DURATION_MS);
    }
    return visible;
  }

  async recordSemanticVisualProof({
    action,
    match,
    traceItem,
    visualAction,
    nativeExecution,
    visualGeneration,
    proofStatus = "completed",
    error = null,
  }) {
    const point = normalizePoint(match.point);
    const matchedElement = match.candidates?.[0] ?? traceItem.evidence?.matchedElement ?? null;
    const nativeTargetVisibility = traceItem.evidence?.targetVisibility;
    const observedTargetVisibility =
      this.session.targetVisibility === "frontmost" ||
      this.session.targetVisibility === "background"
        ? this.session.targetVisibility
        : "unknown";
    const targetVisibility =
      observedTargetVisibility === "background" ||
      nativeTargetVisibility === "background"
        ? "background"
        : observedTargetVisibility === "frontmost"
          ? "frontmost"
          : "unknown";
    const targetWindow = targetWindowBounds(this.session.target?.window);
    const proof = {
      version: "computer-use-visual-proof-v1",
      visualization: "targetBound",
      visualAction,
      nativeExecution,
      targetVisibility,
      targetApp: compactAppIdentity(this.session.targetApp),
      frontmostApp: compactAppIdentity(this.session.frontmostApp),
      method:
        "target-bound-overlay",
      proofStatus,
      logicalMovement: point ? "completed" : "unavailable",
      overlayPublication: this.session.overlay?.visible
        ? "window-bound"
        : "failed",
      nativeDispatch:
        traceItem.evidence?.dispatched === true
          ? "completed"
          : traceItem.evidence?.dispatchAttempted === true
            ? "failed"
            : "not-attempted",
      systemCursorMoved: false,
      backgroundDesktopOverlaySuppressed: false,
      reason:
        error ??
        "Target-bound proxy cursor is attached directly above the resolved target window.",
      error,
      point,
      targetWindowBounds: targetWindow,
      matchedElement: matchedElement
        ? normalizeAccessibilityElement(matchedElement)
        : traceItem.evidence?.matchedElement ?? null,
      characterCount:
        action.type === "setText" ? String(action.text ?? "").length : undefined,
    };
    const compactProof = Object.fromEntries(
      Object.entries(proof).filter(([, value]) => value !== undefined),
    );
    if (visualGeneration !== this.visualGeneration) {
      traceItem.visualSuperseded = true;
      traceItem.visualProof = {
        ...compactProof,
        proofStatus: "superseded",
      };
      return;
    }
    traceItem.visualProof = {
      ...compactProof,
      pathSamples: traceItem.agentCursorPath ?? [],
    };
    this.session.lastVisualProof = compactProof;
    if (point) {
      try {
        const overlayVisible = await this.updateOverlay({
          durationMs: 0,
          pathSamples: [],
          visualGeneration,
          targetVisibility:
            targetVisibility === "background" ? "background" : null,
        });
        if (visualGeneration !== this.visualGeneration) {
          traceItem.visualSuperseded = true;
          traceItem.visualProof = {
            ...traceItem.visualProof,
            proofStatus: "superseded",
          };
          return;
        }
        if (overlayVisible === false) {
          const overlayError =
            this.session.overlay?.reason ||
            "Computer Use overlay was unavailable for visual proof.";
          traceItem.visualProof = {
            ...traceItem.visualProof,
            proofStatus: "failed",
            overlayPublication: "failed",
            reason: overlayError,
            error: overlayError,
          };
        }
      } catch (error) {
        if (visualGeneration !== this.visualGeneration) {
          traceItem.visualSuperseded = true;
          traceItem.visualProof = {
            ...traceItem.visualProof,
            proofStatus: "superseded",
          };
          return;
        }
        traceItem.visualProof = {
          ...traceItem.visualProof,
          proofStatus: "failed",
          overlayPublication: "failed",
          reason: errorMessage(error),
          error: errorMessage(error),
        };
      }
      if (visualGeneration === this.visualGeneration) {
        this.session.lastVisualProof = traceItem.visualProof;
      }
    } else {
      this.session.lastVisualProof = traceItem.visualProof;
    }
  }

  async dragAgentCursor(action, traceItem) {
    const now = this.clock();
    const origin = { x: action.from.x, y: action.from.y };
    const destination = { x: action.to.x, y: action.to.y };
    const pathSamples = buildAgentCursorPath(origin, destination, {
      steps: AGENT_CURSOR_MOVE_SAMPLES,
      atMs: now,
      source: action.type,
    });
    this.session.agentCursor = destination;
    this.session.cursor = destination;
    for (const sample of pathSamples) {
      pushPointerPoint(this.session, sample, sample.atMs, sample.source);
    }
    traceItem.agentCursorPath = pathSamples.map(({ x, y, atMs }) => ({
      x,
      y,
      atMs,
    }));
    await this.updateOverlay({
      durationMs: AGENT_CURSOR_MOVE_DURATION_MS,
      pathSamples,
    });
  }

  async updateOverlay({
    durationMs,
    pathSamples,
    visualGeneration = null,
    targetVisibility: targetVisibilityOverride = null,
  }) {
    if (
      visualGeneration != null &&
      visualGeneration !== this.visualGeneration
    ) {
      return null;
    }
    const observedTargetVisibility =
      this.session?.targetVisibility ?? "unknown";
    const targetVisibility =
      targetVisibilityOverride === "background"
        ? "background"
        : observedTargetVisibility;
    if (!this.overlayController || !this.session?.agentCursor) {
      if (this.session) {
        this.session.overlay = {
          mode: "target-bound",
          visible: false,
          reason: !this.overlayController
            ? "Computer Use overlay controller is unavailable for this session."
            : "Agent cursor overlay is hidden because no agent cursor is available.",
        };
      }
      if (this.session?.agentCursor == null) {
        await this.destroyOwnedOverlay();
      }
      return false;
    }
    const targetWindow = this.session.target?.window;
    const targetBounds = targetWindowBounds(targetWindow);
    const targetWindowId = targetWindowIdentifier(targetWindow);
    if (
      !targetBounds ||
      !targetWindowId
    ) {
      this.clearLogicalCursor(
        "Agent cursor was cleared because the resolved target window is invalid.",
      );
      await this.destroyOwnedOverlay();
      return false;
    }
    if (targetWindow?.minimized === true) {
      await this.retainHiddenOverlayForMinimizedTarget();
      return false;
    }
    if (!pointInRect(this.session.agentCursor, targetBounds)) {
      return false;
    }
    let overlayResult;
    try {
      overlayResult = await this.publishOverlayUpdate({
        ownerId: this.session.id,
        agentCursor: this.session.agentCursor,
        durationMs,
        pathSamples: pathSamples.filter((point) =>
          pointInRect(point, targetBounds),
        ),
        pointerPath: this.session.pointerPath,
        status:
          overlayActionState(this.session.lastVisualProof, this.session.status),
        targetBounds,
        targetWindowId,
        targetVisibility,
        visualProof: this.session.lastVisualProof ?? null,
        label: {
          app: this.session.target?.app ?? null,
          action: this.session.lastVisualProof?.visualAction ?? null,
          state:
            this.session.lastVisualProof?.proofStatus ?? this.session.status,
        },
      });
    } catch (error) {
      if (
        visualGeneration != null &&
        visualGeneration !== this.visualGeneration
      ) {
        return null;
      }
      return false;
    }
    if (
      visualGeneration != null &&
      visualGeneration !== this.visualGeneration
    ) {
      return null;
    }
    if (overlayResult?.superseded === true || overlayResult?.ignored === true) {
      return null;
    }
    if (
      overlayResult &&
      (overlayResult.visible === false || overlayResult.available === false)
    ) {
      return false;
    }
    this.session.overlay = {
      mode: "target-bound",
      visible: true,
      publication: "window-bound",
      reason: null,
      targetWindowId,
      targetBounds: { ...targetBounds },
      ownerId: this.session.id,
      ...(Number.isSafeInteger(overlayResult?.hostProcessIdentifier)
        ? { hostProcessIdentifier: overlayResult.hostProcessIdentifier }
        : {}),
      ...(Number.isSafeInteger(overlayResult?.hostWindowId)
        ? { hostWindowId: overlayResult.hostWindowId }
        : {}),
    };
    return true;
  }

  async reconcileOverlayAfterObservation(ownsObservation = () => true) {
    if (!this.session?.cursorEstablished || !this.session?.agentCursor) {
      return ownsObservation();
    }
    const targetWindow = this.session.target?.window;
    const targetBounds = targetWindowBounds(targetWindow);
    const targetWindowId = targetWindowIdentifier(targetWindow);
    if (!ownsObservation()) {
      return false;
    }
    if (
      !targetBounds ||
      !targetWindowId ||
      (this.session.cursorTargetWindowId != null &&
        targetWindowId !== this.session.cursorTargetWindowId)
    ) {
      this.clearLogicalCursor(
        "Agent cursor was cleared because the resolved target window is invalid or changed.",
      );
      await this.destroyOwnedOverlay();
      return ownsObservation();
    }
    const previousPoint = { ...this.session.agentCursor };
    const previousBounds = normalizeRect(this.session.overlay?.targetBounds);
    const previousWindowId = Number(this.session.overlay?.targetWindowId);
    this.repositionCursorFromAnchor(targetBounds, targetWindowId);
    if (
      targetWindow?.minimized === true
    ) {
      await this.retainHiddenOverlayForMinimizedTarget();
      return ownsObservation();
    }
    if (
      this.session.overlay?.visible === true &&
      previousWindowId === targetWindowId &&
      sameRect(previousBounds, targetBounds) &&
      samePoint(previousPoint, this.session.agentCursor)
    ) {
      return ownsObservation();
    }
    await this.updateOverlay({
      durationMs: 0,
      pathSamples: [],
    });
    return ownsObservation();
  }

  invalidateOverlayVisualState(reason) {
    this.visualGeneration += 1;
    if (!this.session) {
      return;
    }
    this.session.lastVisualProof = null;
  }

  markOverlayStopped(reason = "Agent cursor overlay is stopped.") {
    this.invalidateOverlayVisualState(reason);
    this.clearLogicalCursor(reason);
  }

  hideOverlay(reason) {
    if (!this.session) {
      return;
    }
    this.session.overlay = {
      mode: "target-bound",
      visible: false,
      reason,
    };
  }

  clearLogicalCursor(reason) {
    if (!this.session) {
      return;
    }
    this.session.agentCursor = null;
    this.session.cursor = null;
    this.session.cursorEstablished = false;
    this.session.cursorEstablishedByAction = false;
    this.session.cursorSource = null;
    this.session.cursorTargetWindowId = null;
    this.session.cursorWindowOffset = null;
    this.session.pointerPath = [];
    this.session.overlay = {
      mode: "target-bound",
      visible: false,
      reason,
    };
  }

  updateCursorAnchor(point) {
    const bounds = targetWindowBounds(this.session.target?.window);
    const windowId = targetWindowIdentifier(this.session.target?.window);
    if (!bounds || !windowId) {
      this.session.cursorTargetWindowId = null;
      this.session.cursorWindowOffset = null;
      return;
    }
    this.session.cursorTargetWindowId = windowId;
    this.session.cursorWindowOffset = {
      x: point.x - bounds.x,
      y: point.y - bounds.y,
    };
  }

  initializeSessionCursor(systemCursor) {
    if (this.session.cursorEstablished || this.session.agentCursor) {
      return;
    }
    const bounds = targetWindowBounds(this.session.target?.window);
    const windowId = targetWindowIdentifier(this.session.target?.window);
    if (!bounds || !windowId || this.session.target?.window?.minimized === true) {
      return;
    }
    const point =
      systemCursor && pointInRect(systemCursor, bounds)
        ? systemCursor
        : {
            x: bounds.x + bounds.width / 2,
            y: bounds.y + bounds.height / 2,
          };
    this.session.agentCursor = point;
    this.session.cursor = point;
    this.session.cursorEstablished = true;
    this.session.cursorEstablishedByAction = false;
    this.session.cursorSource = "session-start";
    this.updateCursorAnchor(point);
  }

  repositionCursorFromAnchor(bounds, windowId) {
    const offset = normalizePoint(this.session.cursorWindowOffset);
    if (!offset || this.session.cursorTargetWindowId !== windowId) {
      return;
    }
    const point = {
      x: bounds.x + offset.x,
      y: bounds.y + offset.y,
    };
    this.session.agentCursor = point;
    this.session.cursor = point;
  }

  async destroyOwnedOverlay() {
    if (!this.overlayController || !this.session?.id) {
      return;
    }
    await this.overlayController.destroy?.({
      ownerId: this.session.id,
    });
  }

  async claimHiddenOverlay() {
    if (!this.overlayController || !this.session?.id) {
      return;
    }
    try {
      await this.publishOverlayUpdate({
        ownerId: this.session.id,
        agentCursor: this.session.agentCursor,
        targetVisibility: "hidden",
        status: overlayActionState(
          this.session.lastVisualProof,
          this.session.status,
        ),
        visualProof: this.session.lastVisualProof ?? null,
      });
    } catch {
      // Hidden publication is best-effort. Background target-bound AX actions
      // must remain executable without activating or raising the target app.
    }
  }

  async retainHiddenOverlayForMinimizedTarget() {
    if (!this.overlayController || !this.session?.id) {
      return;
    }
    try {
      const result = await this.publishOverlayUpdate({
        ownerId: this.session.id,
        lifecycleEvent: "target-window-miniaturized",
        targetVisibility: "hidden",
      });
      if (result?.retained === true) {
        this.session.overlay = {
          ...this.session.overlay,
          visible: false,
          publication: "window-hidden-retained",
          reason:
            "Agent cursor overlay host is retained while the exact target window is minimized.",
        };
      }
    } catch {
      // Preserve the last trusted state; a later exact-window observation can
      // restore the same host without creating a replacement.
    }
  }

  async publishOverlayUpdate(payload) {
    const publication = Promise.resolve().then(() =>
      this.overlayController?.update?.(payload),
    );
    this.pendingOverlayUpdates.add(publication);
    try {
      return await publication;
    } finally {
      this.pendingOverlayUpdates.delete(publication);
    }
  }

  async drainOverlayUpdates() {
    if (this.pendingOverlayUpdates.size === 0) {
      return;
    }
    await Promise.allSettled([...this.pendingOverlayUpdates]);
  }

  ownsAction(generation) {
    return (
      generation != null &&
      generation === this.actionGeneration &&
      generation === this.pendingActionGeneration
    );
  }

  ownsObservation(generation) {
    return (
      generation != null &&
      generation === this.observationGeneration
    );
  }

  clearPendingAction(generation) {
    if (this.pendingActionGeneration !== generation) {
      return;
    }
    this.pendingActionGeneration = null;
    if (this.session) {
      this.session.pendingAction = null;
    }
  }

  cancelActionOwnership() {
    this.actionGeneration += 1;
    this.pendingActionGeneration = null;
    if (this.session) {
      this.session.pendingAction = null;
    }
  }

  markActionSuperseded(traceItem, error = null) {
    traceItem.actionSuperseded = true;
    traceItem.status = "superseded";
    traceItem.error = error ? errorMessage(error) : traceItem.error ?? null;
    if (traceItem.visualProof) {
      traceItem.visualProof = {
        ...traceItem.visualProof,
        proofStatus: "superseded",
        nativeDispatch:
          traceItem.evidence?.dispatchAttempted === true
            ? traceItem.evidence?.dispatched === true
              ? "completed"
              : "failed"
            : "not-attempted",
      };
      applyActionEvidence(traceItem, {
        visualProof: traceItem.visualProof,
      });
    }
    traceItem.completedAtMs = this.clock();
    completeActionAudit(traceItem, this.session, "superseded");
  }

  applyError(error, phase) {
    const now = this.clock();
    this.session.status = "error";
    this.session.error = {
      phase,
      message: errorMessage(error),
      atMs: now,
    };
    this.session.updatedAtMs = now;
  }
}

function createEmptySession(now, options) {
  return {
    id: randomUUID(),
    status: "idle",
    createdAtMs: now,
    updatedAtMs: now,
    target: {
      app: typeof options.app === "string" ? options.app : null,
      windowId:
        options.windowId != null &&
        Number.isSafeInteger(Number(options.windowId))
        ? Number(options.windowId)
        : null,
      window: null,
    },
    sequence: 0,
    observation: null,
    resolution: null,
    frontmostApp: null,
    targetApp: null,
    targetVisibility: "unknown",
    systemCursor: null,
    agentCursor: null,
    cursor: null,
    cursorEstablished: false,
    cursorEstablishedByAction: false,
    cursorSource: null,
    cursorTargetWindowId: null,
    cursorWindowOffset: null,
    pointerPath: [],
    limitations: [],
    overlay: { mode: "target-bound", visible: false, reason: null },
    lastVisualProof: null,
    trace: [],
    pendingAction: null,
    policy: null,
    error: null,
  };
}

function normalizeSafetyOptions(options = {}) {
  return {
    operationBoundary:
      typeof options.operationBoundary === "string" && options.operationBoundary.length > 0
        ? options.operationBoundary
        : "manager-session",
    confirmRisk: normalizeConfirmedRisk(options.confirmRisk ?? options.confirmRiskLevel),
    planOnly: options.planOnly === true || options.dryRun === true,
  };
}

function normalizeConfirmedRisk(value) {
  if (value === true) {
    return "high";
  }
  if (typeof value !== "string") {
    return null;
  }
  const normalized = value.toLowerCase();
  if (["high", "all"].includes(normalized)) {
    return normalized;
  }
  return null;
}

function createActionAudit(policy, session, safety, phase) {
  return {
    version: "computer-use-audit-v1",
    phase,
    operationBoundary: safety.operationBoundary,
    planOnly: safety.planOnly,
    riskLevel: policy.riskLevel ?? "unknown",
    riskCategories: Array.isArray(policy.riskCategories)
      ? policy.riskCategories.slice(0, 8)
      : [],
    requiresConfirmation: policy.requiresConfirmation === true,
    confirmationSatisfied: policy.confirmationSatisfied === true,
    confirmation: {
      required: policy.requiresConfirmation === true,
      satisfied: policy.confirmationSatisfied === true,
      confirmedRisk: safety.confirmRisk ?? null,
    },
    before: observationAuditEvidence(session),
    after: null,
    completion: null,
  };
}

function completeActionAudit(traceItem, session, phase) {
  if (!traceItem.audit) {
    return;
  }
  traceItem.audit.phase = phase;
  traceItem.audit.after = observationAuditEvidence(session);
  traceItem.audit.completion = {
    status: traceItem.status,
    completedAtMs: traceItem.completedAtMs ?? null,
    actionEvidence: actionEvidenceSummary(traceItem),
    afterObservationSequence: session.observation?.sequence ?? null,
  };
}

function observationAuditEvidence(session) {
  const observation = session?.observation ?? null;
  return {
    observationSequence: observation?.sequence ?? null,
    targetVisibility: session?.targetVisibility ?? observation?.targetVisibility ?? "unknown",
    frontmostApp: compactAppIdentity(session?.frontmostApp ?? observation?.frontmostApp),
    targetApp: compactAppIdentity(session?.targetApp ?? observation?.targetApp),
    accessibilityTrusted: observation?.accessibilityTrusted ?? null,
    recipientProof: observation?.recipientProof ?? null,
  };
}

function actionEvidenceSummary(traceItem) {
  const evidence = traceItem.evidence ?? {};
  if (traceItem.action?.type === "move") {
    return { source: "agent-cursor", pathSamples: traceItem.agentCursorPath?.length ?? 0 };
  }
  if (traceItem.action?.type === "findText") {
    return { source: "perception", matchStatus: evidence.matchStatus ?? null };
  }
  if (traceItem.action?.type === "wait") {
    return { source: "timer", waitMs: evidence.waitMs ?? null };
  }
  if (traceItem.action?.type === "clickText") {
    const source =
      evidence.dispatchAttempted === true ||
      evidence.method === "accessibility-press"
        ? "native-bridge"
        : "perception";
    return {
      source,
      ok: evidence.ok === true,
      method: evidence.method ?? null,
      matchStatus: evidence.matchStatus ?? null,
      targetVisibility: evidence.targetVisibility ?? null,
      compiledAction: evidence.compiledAction ?? null,
      dispatchAttempted: evidence.dispatchAttempted === true,
      dispatched: evidence.dispatched ?? null,
      error: evidence.error ?? null,
      visualProof: evidence.visualProof
        ? visualProofSummary(evidence.visualProof)
        : null,
    };
  }
  if (traceItem.action?.type === "setText") {
    return {
      source:
        evidence.dispatchAttempted === true ||
        evidence.method === "accessibility-set-value"
          ? "native-bridge"
          : "perception",
      ok: evidence.ok === true,
      method: evidence.method ?? null,
      matchStatus: evidence.matchStatus ?? null,
      targetVisibility: evidence.targetVisibility ?? null,
      characterCount: evidence.characterCount ?? null,
      dispatchAttempted: evidence.dispatchAttempted === true,
      dispatched: evidence.dispatched ?? null,
      error: evidence.error ?? null,
      visualProof: evidence.visualProof
        ? visualProofSummary(evidence.visualProof)
        : null,
    };
  }
  if (traceItem.action?.type === "pressText") {
    return {
      source:
        evidence.dispatchAttempted === true ||
        evidence.method === "accessibility-press"
          ? "native-bridge"
          : "perception",
      ok: evidence.ok === true,
      method: evidence.method ?? null,
      matchStatus: evidence.matchStatus ?? null,
      targetVisibility: evidence.targetVisibility ?? null,
      dispatchAttempted: evidence.dispatchAttempted === true,
      dispatched: evidence.dispatched ?? null,
      error: evidence.error ?? null,
      visualProof: evidence.visualProof
        ? visualProofSummary(evidence.visualProof)
        : null,
    };
  }
  if (traceItem.action?.type === "confirmText") {
    const summary = {
      source: "native-bridge",
      ok: evidence.ok === true,
      method: evidence.method ?? null,
      dispatchAttempted: evidence.dispatchAttempted === true,
      dispatched: evidence.dispatched ?? null,
      error: evidence.error ?? null,
    };
    if (evidence.visualProof) {
      summary.visualProof = visualProofSummary(evidence.visualProof);
    }
    return summary;
  }
  return {
    source: isSideEffectAction(traceItem.action) ? "native-bridge" : "manager",
    ok: evidence.ok ?? null,
    method: evidence.method ?? null,
    dispatchAttempted: evidence.dispatchAttempted === true,
    dispatched: evidence.dispatched ?? null,
    error: evidence.error ?? null,
  };
}

function snapshotSession(session) {
  return JSON.parse(JSON.stringify(session));
}

function traceAction(action) {
  if (!action || typeof action !== "object") {
    return action;
  }
  if (
    ["setText", "selectText", "type", "typeText", "paste"].includes(
      action.type,
    )
  ) {
    const { text, ...rest } = action;
    delete rest.prefix;
    delete rest.suffix;
    return {
      ...rest,
      textOmitted: true,
      characterCount: String(text ?? "").length,
    };
  }
  return { ...action };
}

function classifyComputerUseAction(action) {
  if (action.type === "observe") {
    return withRisk({
      kind: "read-only",
      allowed: true,
      reason: null,
    }, "low", ["read-only"]);
  }
  const modifiers = normalizeModifiers(action.modifiers);
  const riskyTextPattern =
    action.type === "pressText" ? DANGEROUS_PRESS_TEXT_PATTERN : DANGEROUS_TEXT_PATTERN;
  const riskyText = textIntentForRisk(action);
  if (
    ((action.type === "type" ||
      action.type === "typeText" ||
      action.type === "paste" ||
      action.type === "clickText" ||
      action.type === "pressText" ||
      action.type === "setText" ||
      action.type === "selectText" ||
      action.type === "confirmText") &&
      riskyTextPattern.test(riskyText ?? "")) ||
    ((action.type === "key" || action.type === "pressKey" || action.type === "hotkey") &&
      modifiers.includes("cmd") &&
      ["delete", "q", "w"].includes(String(action.key ?? "").toLowerCase()))
  ) {
    return withRisk({
      kind: "side-effect-warning",
      allowed: true,
      reason:
        "Potentially destructive or sensitive Computer Use action requires explicit risk confirmation before native input is sent.",
    }, "high", riskyActionCategories(action));
  }
  if (
    [
      "click",
      "clickText",
      "pressText",
      "doubleClick",
      "rightClick",
      "scroll",
      "type",
      "typeText",
      "paste",
      "key",
      "pressKey",
      "hotkey",
      "drag",
      "setText",
      "selectText",
      "confirmText",
    ].includes(action.type)
  ) {
    return withRisk({
      kind: "side-effect",
      allowed: true,
      reason: "Computer Use side-effect action.",
    }, "medium", ["native-side-effect"]);
  }
  return withRisk({ kind: "low-risk", allowed: true, reason: null }, "low", ["agent-evidence"]);
}

function withRisk(policy, riskLevel, riskCategories) {
  return {
    ...policy,
    riskLevel,
    riskCategories,
    requiresConfirmation: false,
    confirmationSatisfied: false,
    operationBoundary: null,
  };
}

function riskyActionCategories(action) {
  const categories = ["native-side-effect", "sensitive-or-destructive"];
  if (
    action.type === "type" ||
    action.type === "typeText" ||
    action.type === "paste" ||
    action.type === "clickText" ||
    action.type === "pressText" ||
    action.type === "setText" ||
    action.type === "selectText" ||
    action.type === "confirmText"
  ) {
    categories.push("text-intent");
  }
  if (action.type === "key" || action.type === "pressKey" || action.type === "hotkey") {
    categories.push("destructive-shortcut");
  }
  return categories;
}

function textIntentForRisk(action) {
  if (action.type === "type" || action.type === "typeText" || action.type === "paste" || action.type === "clickText" || action.type === "pressText") {
    return action.text;
  }
  if (action.type === "setText" || action.type === "selectText") {
    return action.text;
  }
  if (action.type === "confirmText") {
    return action.query;
  }
  return "";
}

function applyRuntimeSafetyPolicy(policy, safety) {
  const operationBoundary = safety.operationBoundary;
  const requiresConfirmation =
    policy.riskLevel === "high" && policy.allowed === true;
  const confirmationSatisfied =
    requiresConfirmation && riskLevelAllowed(policy.riskLevel, safety.confirmRisk);
  if (safety.planOnly && isRiskySideEffectPolicy(policy)) {
    return {
      ...policy,
      kind: "plan-only",
      allowed: false,
      reason:
        "Computer Use plan-only mode blocked this real desktop side-effect before native input.",
      requiresConfirmation,
      confirmationSatisfied,
      operationBoundary,
    };
  }
  if (requiresConfirmation && !confirmationSatisfied) {
    return {
      ...policy,
      kind: "requires-confirmation",
      allowed: false,
      reason:
        "High-risk Computer Use action requires --confirm-risk high before native input is sent.",
      requiresConfirmation: true,
      confirmationSatisfied: false,
      operationBoundary,
    };
  }
  return {
    ...policy,
    requiresConfirmation,
    confirmationSatisfied,
    operationBoundary,
  };
}

function isRiskySideEffectPolicy(policy) {
  return policy.riskLevel === "medium" || policy.riskLevel === "high";
}

function riskLevelAllowed(riskLevel, confirmedRisk) {
  const order = { low: 0, medium: 1, high: 2 };
  if (!confirmedRisk) {
    return false;
  }
  if (confirmedRisk === "all") {
    return true;
  }
  return order[confirmedRisk] >= order[riskLevel];
}

function isSideEffectAction(action) {
  return [
    "click",
    "clickText",
    "pressText",
    "doubleClick",
    "rightClick",
    "scroll",
    "type",
    "typeText",
    "paste",
    "key",
    "pressKey",
    "hotkey",
    "drag",
    "setText",
    "selectText",
    "confirmText",
  ].includes(action?.type);
}

function isUnsupportedTargetBoundAction(action) {
  return [
    "doubleClick",
    "rightClick",
    "scroll",
    "drag",
  ].includes(action?.type);
}

function applyUnsupportedCapabilityEvidence(traceItem, policy) {
  if (policy?.kind !== "target-bound-action-unsupported") {
    return;
  }
  traceItem.evidence = {
    ok: false,
    dispatched: false,
    limitation: {
      code: "target-bound-action-unsupported",
      message: policy.reason,
    },
  };
}

function targetBoundActionUnsupportedReason(evidence) {
  if (
    evidence?.ok !== false ||
    evidence?.dispatched === true ||
    (evidence?.dispatchMode !== "unsupported" &&
      evidence?.limitation?.code !== "target-bound-action-unsupported")
  ) {
    return null;
  }
  return (
    evidence.limitation.message ||
    "No safe target-bound implementation is available for this action."
  );
}

function overlayActionState(visualProof, fallback) {
  if (visualProof?.proofStatus === "failed") {
    return "failure";
  }
  if (visualProof?.proofStatus === "completed") {
    return "success";
  }
  return visualProof?.visualAction ?? fallback;
}

function normalizeAction(action) {
  if (!action || typeof action !== "object") {
    throw new Error("Computer Use action is required");
  }
  if (Object.prototype.hasOwnProperty.call(action, "executionMode")) {
    throw new Error(
      "Computer Use executionMode is no longer supported; actions are target-bound or return a typed capability result",
    );
  }
  switch (action.type) {
    case "move":
    case "click":
    case "doubleClick":
    case "rightClick":
      return {
        type: action.type,
        ...requirePoint(action),
      };
    case "scroll":
      return {
        type: "scroll",
        ...requirePoint(action),
        deltaX: finiteNumberOrDefault(action.deltaX, 0, "deltaX"),
        deltaY: finiteNumberOrDefault(action.deltaY, 0, "deltaY"),
      };
    case "findText":
      return {
        type: "findText",
        text: requireTextQuery(action.text),
        maxMatches: boundedMaxMatches(action.maxMatches),
      };
    case "clickText":
      return {
        type: "clickText",
        text: requireTextQuery(action.text),
        maxMatches: boundedMaxMatches(action.maxMatches),
      };
    case "pressText":
      return {
        type: "pressText",
        text: requireTextQuery(action.text ?? action.query ?? action.target),
        maxMatches: boundedMaxMatches(action.maxMatches),
        visualization: normalizeVisualizationMode(action.visualization),
      };
    case "setText":
      if (typeof action.text !== "string") {
        throw new Error("setText text must be a string AXValue");
      }
      return {
        type: "setText",
        query: requireTextQuery(action.query ?? action.target ?? action.textQuery),
        text: action.text,
        maxMatches: boundedMaxMatches(action.maxMatches),
        visualization: normalizeVisualizationMode(action.visualization),
      };
    case "selectText":
      return {
        type: "selectText",
        query: requireTextQuery(action.query ?? action.target),
        selectionType: normalizeSelectionType(action.selectionType),
        text: requireTextQuery(action.text),
        prefix:
          action.prefix == null ? undefined : requireTextContext(action.prefix),
        suffix:
          action.suffix == null ? undefined : requireTextContext(action.suffix),
        maxMatches: boundedMaxMatches(action.maxMatches),
        visualization: normalizeVisualizationMode(action.visualization),
      };
    case "confirmText":
      return {
        type: "confirmText",
        query: requireTextQuery(action.query ?? action.target ?? action.text),
        maxMatches: boundedMaxMatches(action.maxMatches),
        visualization: normalizeVisualizationMode(action.visualization),
      };
    case "type":
    case "typeText":
      if (
        (action.x === undefined) !== (action.y === undefined)
      ) {
        throw new Error("typeText coordinate focus requires both x and y");
      }
      return {
        type: action.type,
        text: String(action.text ?? ""),
        ...(action.x !== undefined
          ? {
              x: finiteNumberOrDefault(action.x, 0, "x"),
              y: finiteNumberOrDefault(action.y, 0, "y"),
            }
          : {}),
      };
    case "key":
    case "pressKey":
    case "hotkey":
      return normalizeKeyboardAction(action);
    case "paste":
      if (typeof action.text !== "string") {
        throw new Error("paste text must be a string");
      }
      return { type: "paste", text: action.text };
    case "drag":
      return {
        type: "drag",
        from: requirePoint(action.from ?? {}),
        to: requirePoint(action.to ?? {}),
      };
    case "wait":
    case "pause":
      return {
        type: "wait",
        ms: boundedWaitMs(action.ms ?? action.waitMs ?? action.durationMs),
      };
    default:
      throw new Error(`Unsupported Computer Use action: ${String(action.type)}`);
  }
}

function normalizeVisualizationMode(value) {
  if (value === undefined || value === null || value === "") {
    return "targetBound";
  }
  if (value === "targetBound") {
    return value;
  }
  throw new Error("Computer Use semantic actions support visualization: targetBound");
}

function finiteNumberOrDefault(value, defaultValue, name) {
  if (value === undefined || value === null || value === "") {
    return defaultValue;
  }
  const parsed = Number(value);
  if (!Number.isFinite(parsed)) {
    throw new Error(`Action requires finite ${name}`);
  }
  return parsed;
}

function requireTextQuery(value) {
  const text = String(value ?? "").trim();
  if (!text) {
    throw new Error("Text targeting action requires non-empty text");
  }
  return text;
}

function requireTextContext(value) {
  const text = String(value ?? "");
  if (!text.trim()) {
    throw new Error("Text selection context requires non-empty text");
  }
  return text;
}

function boundedMaxMatches(value) {
  if (value === undefined || value === null || value === "") {
    return 8;
  }
  const parsed = Number(value);
  if (!Number.isSafeInteger(parsed) || parsed < 1 || parsed > 20) {
    throw new Error("Text targeting maxMatches must be between 1 and 20");
  }
  return parsed;
}

function normalizeAxDetail(value) {
  if (value === undefined || value === null || value === "bounded") {
    return "bounded";
  }
  if (value === "full") {
    return value;
  }
  throw new Error("axDetail must be bounded or full");
}

function normalizeSelectionType(value) {
  if (["text", "cursor_before", "cursor_after"].includes(value)) {
    return value;
  }
  throw new Error(
    "selectText selectionType must be text, cursor_before, or cursor_after",
  );
}

function boundedPerceptionLimit(value) {
  if (value === undefined || value === null || value === "") {
    return DEFAULT_PERCEPTION_LIMIT;
  }
  const parsed = Number(value);
  if (!Number.isSafeInteger(parsed) || parsed < 0 || parsed > MAX_PERCEPTION_LIMIT) {
    throw new Error(`Perception limit must be between 0 and ${MAX_PERCEPTION_LIMIT}`);
  }
  return parsed;
}

function boundedWaitMs(value) {
  const parsed = Number(value);
  if (!Number.isSafeInteger(parsed) || parsed < 0 || parsed > MAX_WAIT_ACTION_MS) {
    throw new Error(`Wait action requires ms between 0 and ${MAX_WAIT_ACTION_MS}`);
  }
  return parsed;
}

function requirePoint(value) {
  const x = Number(value.x);
  const y = Number(value.y);
  if (!Number.isFinite(x) || !Number.isFinite(y)) {
    throw new Error("Action requires finite x and y screen coordinates");
  }
  return { x, y };
}

function normalizeKeyboardAction(action) {
  const parts = keyboardActionParts(action);
  if (parts.length === 0) {
    throw new Error(`${action.type === "hotkey" ? "Hotkey" : "Key"} action requires key`);
  }
  const key = parts.at(-1);
  const parsedModifiers = parts.slice(0, -1);
  const modifiers = normalizeModifiers([
    ...parsedModifiers,
    ...(Array.isArray(action.modifiers) ? action.modifiers : []),
  ]);
  return {
    type: action.type,
    key,
    modifiers,
  };
}

function keyboardActionParts(action) {
  if (Array.isArray(action.keys)) {
    return action.keys
      .map((item) => String(item ?? "").trim())
      .filter(Boolean);
  }
  const rawKey = String(action.key ?? "").trim();
  if (!rawKey) {
    return [];
  }
  return rawKey
    .split("+")
    .map((item) => item.trim())
    .filter(Boolean);
}

function normalizePoint(value) {
  if (!value || typeof value !== "object") {
    return null;
  }
  const x = Number(value.x);
  const y = Number(value.y);
  if (!Number.isFinite(x) || !Number.isFinite(y)) {
    return null;
  }
  return { x, y };
}

function normalizeModifiers(value) {
  if (!Array.isArray(value)) {
    return [];
  }
  return [
    ...new Set(
      value
        .map((item) => normalizedModifierName(String(item).toLowerCase()))
        .filter(Boolean),
    ),
  ];
}

function normalizedModifierName(value) {
  switch (value) {
    case "command":
    case "meta":
      return "cmd";
    case "control":
      return "ctrl";
    case "option":
      return "alt";
    default:
      return value;
  }
}

function targetMismatch(target, activeApp) {
  if (!target?.app) {
    return null;
  }
  if (!activeApp) {
    return `Target app ${target.app} is not active; no active app was observed.`;
  }
  const expected = normalizeTargetApp(target.app);
  const observed = [
    activeApp.bundleIdentifier,
    activeApp.name,
  ]
    .filter((value) => typeof value === "string" && value.length > 0)
    .map(normalizeTargetApp);
  if (observed.includes(expected)) {
    return null;
  }
  return `Target app ${target.app} is not active; active app is ${activeApp.name || activeApp.bundleIdentifier || "unknown"}.`;
}

function resolveObservedTargetApp(target, observation) {
  if (observation.targetApp) {
    return observation.targetApp;
  }
  const frontmostApp = observation.frontmostApp ?? observation.activeApp ?? null;
  if (!target?.app) {
    return frontmostApp;
  }
  return targetMismatch(target, frontmostApp) ? null : frontmostApp;
}

function resolveTargetVisibility(target, frontmostApp, targetApp, nativeVisibility) {
  if (nativeVisibility === "frontmost" || nativeVisibility === "background") {
    return nativeVisibility;
  }
  if (!target?.app) {
    return frontmostApp ? "frontmost" : "unknown";
  }
  if (!targetApp) {
    return "unknown";
  }
  return targetMismatch(target, frontmostApp) ? "background" : "frontmost";
}

function resolveObservationLimitations({ hasTarget, targetApp, targetVisibility }) {
  const limitations = [];
  if (hasTarget && !targetApp) {
    limitations.push({
      code: "target-app-not-observed",
      message: "The target app is not visible to the current macOS observation pass.",
    });
  }
  return limitations;
}

function resolveTargetWindow({ frontmostApp, target, targetApp, targetVisibility }) {
  if (target?.windowId) {
    return Number(targetApp?.window?.windowId) === target.windowId
      ? targetApp.window
      : null;
  }
  if (targetApp?.window) {
    return targetApp.window;
  }
  if (!target?.app || targetVisibility === "frontmost") {
    return frontmostApp?.window ?? null;
  }
  return null;
}

function normalizeTargetApp(value) {
  return String(value).trim().toLowerCase();
}

function compactAppIdentity(app) {
  if (!app || typeof app !== "object") {
    return null;
  }
  const result = {};
  for (const key of ["name", "bundleIdentifier", "processIdentifier", "frontmost"]) {
    if (app[key] !== undefined && app[key] !== null) {
      result[key] = app[key];
    }
  }
  if (app.window && typeof app.window === "object") {
    result.window = {};
    for (const key of ["windowId", "title", "role", "subrole"]) {
      if (app.window[key] !== undefined && app.window[key] !== null) {
        result.window[key] = app.window[key];
      }
    }
  }
  return Object.keys(result).length > 0 ? result : null;
}

function canonicalAppFact(app) {
  if (!app || typeof app !== "object") {
    return null;
  }
  const result = {};
  if (typeof app.name === "string" && app.name.length > 0) {
    result.name = app.name;
  }
  const identifier =
    typeof app.identifier === "string"
      ? app.identifier
      : typeof app.bundleIdentifier === "string"
        ? app.bundleIdentifier
        : null;
  if (identifier) {
    result.identifier = identifier;
  }
  return Object.keys(result).length > 0 ? result : null;
}

function canonicalAppMatchesTarget(app, target) {
  if (!target) {
    return false;
  }
  const fact = canonicalAppFact(app);
  if (!fact) {
    return false;
  }
  const expected = normalizeTargetApp(target);
  return [fact.identifier, fact.name]
    .filter((value) => typeof value === "string")
    .map(normalizeTargetApp)
    .includes(expected);
}

function canonicalWindowCategory(window) {
  if (!window || typeof window !== "object") {
    return "unknown";
  }
  if (["standard", "dialog", "transient", "unknown"].includes(window.category)) {
    return window.category;
  }
  const width = Number(window.size?.width ?? window.bounds?.width ?? 0);
  const height = Number(window.size?.height ?? window.bounds?.height ?? 0);
  const hasDimensions = width > 0 && height > 0;
  if (
    hasDimensions &&
    (width < 120 ||
      height < 80 ||
      (Number.isFinite(width) &&
        Number.isFinite(height) &&
        width * height < 20_000))
  ) {
    return "transient";
  }
  if (window.subrole === "AXStandardWindow") {
    return "standard";
  }
  if (window.subrole === "AXDialog" || window.subrole === "AXSystemDialog") {
    return "dialog";
  }
  return "unknown";
}

function canonicalWindowFact(window) {
  if (!window || typeof window !== "object") {
    return null;
  }
  const result = {
    category: canonicalWindowCategory(window),
  };
  const id = Number(window.id ?? window.windowId);
  if (Number.isSafeInteger(id)) {
    result.id = id;
  }
  const bounds =
    normalizeRect(window.bounds) ??
    normalizeRect(
      window.position && window.size
        ? {
            x: window.position.x,
            y: window.position.y,
            width: window.size.width,
            height: window.size.height,
          }
        : null,
    );
  if (bounds) {
    result.bounds = bounds;
  }
  return result;
}

function normalizeRecipientProof(proof) {
  if (!proof || typeof proof !== "object") {
    return null;
  }
  return {
    kind: "keyboard-recipient",
    verified: proof.verified === true,
    source:
      typeof proof.source === "string" ? proof.source : "unavailable",
    application: canonicalAppFact(proof.application),
    window: canonicalWindowFact(proof.window),
    verifiedBy: Array.isArray(proof.verifiedBy)
      ? proof.verifiedBy
          .filter((value) => typeof value === "string")
          .slice(0, 8)
      : [],
    limitations: Array.isArray(proof.limitations)
      ? proof.limitations.slice(0, 8).map((limitation) => ({
          code:
            typeof limitation?.code === "string"
              ? limitation.code
              : "recipient-proof-limitation",
          message:
            typeof limitation?.message === "string"
              ? limitation.message
              : "Keyboard recipient proof is incomplete.",
        }))
      : [],
  };
}

function appendTrace(session, item) {
  session.trace.push(item);
  if (session.trace.length > MAX_TRACE_ITEMS) {
    session.trace.splice(0, session.trace.length - MAX_TRACE_ITEMS);
  }
}

function pushPointerPoint(session, point, atMs, source) {
  session.pointerPath.push({ ...point, atMs, source });
  if (session.pointerPath.length > MAX_POINTER_PATH_ITEMS) {
    session.pointerPath.splice(
      0,
      session.pointerPath.length - MAX_POINTER_PATH_ITEMS,
    );
  }
}

function buildAgentCursorPath(origin, destination, options = {}) {
  const steps = Math.max(2, Math.trunc(options.steps ?? AGENT_CURSOR_MOVE_SAMPLES));
  const atMs = options.atMs ?? Date.now();
  const source = options.source ?? "move";
  const pathSamples = [];
  for (let index = 0; index < steps; index += 1) {
    const ratio = index / (steps - 1);
    pathSamples.push({
      x: roundPointCoordinate(origin.x + (destination.x - origin.x) * ratio),
      y: roundPointCoordinate(origin.y + (destination.y - origin.y) * ratio),
      atMs: atMs + Math.round(ratio * AGENT_CURSOR_MOVE_DURATION_MS),
      source,
    });
  }
  return pathSamples;
}

function roundPointCoordinate(value) {
  return Math.round(value * 100) / 100;
}

function applyTargetBoundActionResult(traceItem, actionResult) {
  applyActionEvidence(traceItem, actionResult);
  if (
    actionResult?.ok === true &&
    actionResult?.dispatchMode === "verified-foreground-fallback" &&
    (actionResult.dispatched !== true ||
      actionResult.dispatchState !== "complete" ||
      !["recipientInitial", "recipientBefore", "recipientAfter"].every(
        (key) => actionResult[key]?.verified === true,
      ))
  ) {
    throw new Error(
      "Verified foreground dispatch completed without full recipient proof",
    );
  }
  if (
    actionResult?.ok === true &&
    !Object.hasOwn(actionResult, "dispatched")
  ) {
    applyActionEvidence(traceItem, { dispatched: true });
  }
  if (
    actionResult?.ok === false &&
    !targetBoundActionUnsupportedReason(actionResult)
  ) {
    throw new Error(
      actionResult.error ||
        actionResult.reason ||
        "Target-bound Computer Use action failed",
    );
  }
}

function applyActionEvidence(traceItem, actionResult) {
  if (!actionResult || typeof actionResult !== "object") {
    return;
  }
  const evidence = { ...(traceItem.evidence ?? {}) };
  if (
    Object.hasOwn(actionResult, "systemCursorRestored") ||
    Object.hasOwn(actionResult, "systemCursorBefore") ||
    Object.hasOwn(actionResult, "systemCursorAfter")
  ) {
    evidence.systemCursorRestored = actionResult.systemCursorRestored === true;
    evidence.systemCursorBefore = normalizePoint(actionResult.systemCursorBefore);
    evidence.systemCursorAfter = normalizePoint(actionResult.systemCursorAfter);
  }
  if (Object.hasOwn(actionResult, "ok")) {
    evidence.ok = actionResult.ok === true;
  }
  if (Number.isFinite(actionResult.characterCount)) {
    evidence.characterCount = actionResult.characterCount;
  }
  if (actionResult.valueType === "string") {
    evidence.valueType = "string";
  }
  if (
    ["text", "cursor_before", "cursor_after"].includes(
      actionResult.selectionType,
    )
  ) {
    evidence.selectionType = actionResult.selectionType;
  }
  if (
    Number.isSafeInteger(actionResult.range?.location) &&
    actionResult.range.location >= 0 &&
    Number.isSafeInteger(actionResult.range?.length) &&
    actionResult.range.length >= 0 &&
    Number.isSafeInteger(
      actionResult.range.location + actionResult.range.length,
    )
  ) {
    evidence.range = {
      location: actionResult.range.location,
      length: actionResult.range.length,
    };
  }
  if (typeof actionResult.method === "string") {
    evidence.method = actionResult.method;
  }
  if (supportedDispatchMode(actionResult.dispatchMode)) {
    evidence.dispatchMode = actionResult.dispatchMode;
  }
  if (["complete", "partial"].includes(actionResult.dispatchState)) {
    evidence.dispatchState = actionResult.dispatchState;
  }
  if (typeof actionResult.button === "string") {
    evidence.button = actionResult.button;
  }
  if (Number.isFinite(actionResult.clickCount)) {
    evidence.clickCount = actionResult.clickCount;
  }
  if (Number.isFinite(actionResult.deltaX)) {
    evidence.deltaX = actionResult.deltaX;
  }
  if (Number.isFinite(actionResult.deltaY)) {
    evidence.deltaY = actionResult.deltaY;
  }
  if (Number.isFinite(actionResult.waitMs)) {
    evidence.waitMs = actionResult.waitMs;
  }
  if (typeof actionResult.matchStatus === "string") {
    evidence.matchStatus = actionResult.matchStatus;
  }
  if (typeof actionResult.query === "string") {
    evidence.query = actionResult.query;
  }
  if (typeof actionResult.reason === "string") {
    evidence.reason = actionResult.reason;
  }
  if (typeof actionResult.dispatched === "boolean") {
    evidence.dispatched = actionResult.dispatched;
  } else if (
    Object.hasOwn(actionResult, "dispatched") &&
    actionResult.dispatched === null
  ) {
    evidence.dispatched = null;
  }
  if (typeof actionResult.dispatchAttempted === "boolean") {
    evidence.dispatchAttempted = actionResult.dispatchAttempted;
  }
  for (const key of [
    "focusDispatched",
    "retrySafe",
    "reconciliationRequired",
  ]) {
    if (typeof actionResult[key] === "boolean") {
      evidence[key] = actionResult[key];
    }
  }
  if (
    actionResult.focusDispatch &&
    typeof actionResult.focusDispatch === "object"
  ) {
    const focusDispatchMode = supportedDispatchMode(
      actionResult.focusDispatch.dispatchMode,
    )
      ? actionResult.focusDispatch.dispatchMode
      : undefined;
    evidence.focusDispatch = {
      method: boundedString(actionResult.focusDispatch.method, 64) ?? undefined,
      dispatchMode: focusDispatchMode,
      dispatched: actionResult.focusDispatch.dispatched === true,
    };
  }
  if (
    actionResult.partialSideEffect &&
    typeof actionResult.partialSideEffect === "object"
  ) {
    const partialKind =
      actionResult.partialSideEffect.kind === "coordinate-focus-click"
        ? actionResult.partialSideEffect.kind
        : "computer-use-partial-side-effect";
    evidence.partialSideEffect = {
      kind: partialKind,
      focusDispatched:
        actionResult.partialSideEffect.focusDispatched === true,
      textDispatched:
        actionResult.partialSideEffect.textDispatched === true,
    };
  }
  if (typeof actionResult.error === "string") {
    evidence.error = actionResult.error;
  }
  if (actionResult.limitation && typeof actionResult.limitation === "object") {
    evidence.limitation = {
      code:
        typeof actionResult.limitation.code === "string"
          ? actionResult.limitation.code
          : "computer-use-limitation",
      message:
        typeof actionResult.limitation.message === "string"
          ? actionResult.limitation.message
          : "Computer Use action could not be dispatched safely.",
    };
  }
  const coordinateHitTest = normalizeCoordinateHitTestDiagnostics(
    actionResult.coordinateHitTest,
  );
  if (coordinateHitTest) {
    evidence.coordinateHitTest = coordinateHitTest;
  }
  if (Number.isSafeInteger(actionResult.matchCount)) {
    evidence.matchCount = actionResult.matchCount;
  }
  if (Number.isSafeInteger(actionResult.characterCount)) {
    evidence.characterCount = actionResult.characterCount;
  }
  if (Array.isArray(actionResult.candidates)) {
    evidence.candidates = actionResult.candidates.slice(0, 20);
  }
  if (actionResult.matchedElement && typeof actionResult.matchedElement === "object") {
    evidence.matchedElement = normalizeAccessibilityElement(actionResult.matchedElement);
  }
  if (typeof actionResult.targetVisibility === "string") {
    evidence.targetVisibility = actionResult.targetVisibility;
  }
  if (actionResult.point) {
    evidence.point = normalizePoint(actionResult.point);
  }
  for (const key of ["recipientInitial", "recipientBefore", "recipientAfter"]) {
    if (actionResult[key] && typeof actionResult[key] === "object") {
      const visibility = actionResult[key].visibility;
      evidence[key] = {
        verified: actionResult[key].verified === true,
        targetPid: Number.isSafeInteger(actionResult[key].targetPid)
          ? actionResult[key].targetPid
          : null,
        targetBundleIdentifier:
          typeof actionResult[key].targetBundleIdentifier === "string"
            ? actionResult[key].targetBundleIdentifier
            : null,
        targetWindowId: Number.isSafeInteger(actionResult[key].targetWindowId)
          ? actionResult[key].targetWindowId
          : null,
        verifiedBy: Array.isArray(actionResult[key].verifiedBy)
          ? actionResult[key].verifiedBy
              .filter((item) => typeof item === "string")
              .slice(0, 8)
          : [],
        ...(visibility && typeof visibility === "object"
          ? {
              visibility: {
                verified: visibility.verified === true,
                source:
                  typeof visibility.source === "string"
                    ? visibility.source
                    : "unknown",
                topmostCoveringPid: Number.isSafeInteger(
                  visibility.topmostCoveringPid,
                )
                  ? visibility.topmostCoveringPid
                  : null,
                topmostCoveringWindowId: Number.isSafeInteger(
                  visibility.topmostCoveringWindowId,
                )
                  ? visibility.topmostCoveringWindowId
                  : null,
                point: normalizePoint(visibility.point),
                trustedOverlayPid: Number.isSafeInteger(
                  visibility.trustedOverlayPid,
                )
                  ? visibility.trustedOverlayPid
                  : null,
                trustedOverlayWindowId: Number.isSafeInteger(
                  visibility.trustedOverlayWindowId,
                )
                  ? visibility.trustedOverlayWindowId
                  : null,
                verifiedBy: Array.isArray(visibility.verifiedBy)
                  ? visibility.verifiedBy
                      .filter((item) => typeof item === "string")
                      .slice(0, 8)
                  : [],
              },
            }
          : {}),
      };
    }
  }
  if (
    actionResult.executionEvidence &&
    typeof actionResult.executionEvidence === "object"
  ) {
    evidence.executionEvidence = {
      strength:
        typeof actionResult.executionEvidence.strength === "string"
          ? actionResult.executionEvidence.strength
          : "unknown",
      consumptionAcknowledged:
        actionResult.executionEvidence.consumptionAcknowledged === true,
      verifiedBy: Array.isArray(actionResult.executionEvidence.verifiedBy)
        ? actionResult.executionEvidence.verifiedBy
            .filter((item) => typeof item === "string")
            .slice(0, 8)
        : [],
    };
  }
  if (actionResult.compiledAction) {
    evidence.compiledAction = actionResult.compiledAction;
  }
  if (actionResult.visualProof && typeof actionResult.visualProof === "object") {
    evidence.visualProof = normalizeVisualProof(actionResult.visualProof);
  }
  if (Object.hasOwn(actionResult, "pasteboardRestored")) {
    evidence.pasteboardRestored = actionResult.pasteboardRestored === true;
  }
  if (typeof actionResult.key === "string") {
    evidence.key = actionResult.key;
  }
  if (Array.isArray(actionResult.modifiers)) {
    evidence.modifiers = actionResult.modifiers
      .filter((value) => typeof value === "string")
      .slice(0, 8);
  }
  if (Object.keys(evidence).length > 0) {
    traceItem.evidence = evidence;
  }
}

function normalizeCoordinateHitTestDiagnostics(value) {
  if (
    !value ||
    typeof value !== "object" ||
    value.version !== "coordinate-hit-test-v1" ||
    typeof value.stage !== "string" ||
    typeof value.reason !== "string"
  ) {
    return null;
  }
  const diagnostics = {
    version: "coordinate-hit-test-v1",
    stage: value.stage.slice(0, 40),
    reason: value.reason.slice(0, 64),
  };
  for (const key of [
    "hitIdentityStatus",
    "trustedOverlayStatus",
    "hitRole",
    "elementRole",
    "elementIdentityStatus",
  ]) {
    if (typeof value[key] === "string") {
      diagnostics[key] = value[key].slice(0, 64);
    }
  }
  for (const key of [
    "axError",
    "depth",
    "targetPid",
    "targetWindowId",
    "trustedOverlayPid",
    "trustedOverlayWindowId",
    "hitPid",
    "hitWindowId",
    "elementPid",
    "elementWindowId",
  ]) {
    if (Number.isSafeInteger(value[key])) {
      diagnostics[key] = value[key];
    }
  }
  return diagnostics;
}

function normalizeVisualProof(proof) {
  const normalized = {
    version: boundedString(proof.version, 80),
    visualization: boundedString(proof.visualization, 80),
    visualAction: boundedString(proof.visualAction, 80),
    nativeExecution: boundedString(proof.nativeExecution, 80),
    targetVisibility: boundedString(proof.targetVisibility, 40),
    method: boundedString(proof.method, 80),
    proofStatus: boundedString(proof.proofStatus, 40),
    logicalMovement: boundedString(proof.logicalMovement, 40),
    overlayPublication: boundedString(proof.overlayPublication, 40),
    nativeDispatch: boundedString(proof.nativeDispatch, 40),
    error: boundedString(proof.error, 240),
    systemCursorMoved: proof.systemCursorMoved === true,
    backgroundDesktopOverlaySuppressed:
      proof.backgroundDesktopOverlaySuppressed === true,
    reason: boundedString(proof.reason, 240),
    point: normalizePoint(proof.point),
    targetWindowBounds: normalizeRect(proof.targetWindowBounds),
    matchedElement: normalizeAccessibilityElement(proof.matchedElement),
    characterCount: Number.isSafeInteger(proof.characterCount)
      ? proof.characterCount
      : undefined,
    pathSamples: Array.isArray(proof.pathSamples)
      ? proof.pathSamples
          .map((point) => ({
            ...normalizePoint(point),
            atMs: Number.isFinite(point?.atMs) ? point.atMs : undefined,
            source: boundedString(point?.source, 80),
          }))
          .filter((point) => point.x !== undefined && point.y !== undefined)
          .slice(0, AGENT_CURSOR_MOVE_SAMPLES)
      : undefined,
  };
  return Object.fromEntries(
    Object.entries(normalized).filter(([, value]) => value !== null && value !== undefined),
  );
}

function visualProofSummary(proof) {
  return {
    visualization: proof.visualization ?? null,
    visualAction: proof.visualAction ?? null,
    nativeExecution: proof.nativeExecution ?? null,
    targetVisibility: proof.targetVisibility ?? null,
    method: proof.method ?? null,
    proofStatus: proof.proofStatus ?? null,
    logicalMovement: proof.logicalMovement ?? null,
    overlayPublication: proof.overlayPublication ?? null,
    nativeDispatch: proof.nativeDispatch ?? null,
    systemCursorMoved: proof.systemCursorMoved === true,
    backgroundDesktopOverlaySuppressed:
      proof.backgroundDesktopOverlaySuppressed === true,
    ...(proof.overlayPublication === "failed"
      ? { reason: proof.reason ?? proof.error ?? null }
      : {}),
  };
}

async function delay(ms) {
  if (!Number.isSafeInteger(ms) || ms <= 0) {
    return;
  }
  await new Promise((resolve) => setTimeout(resolve, ms));
}

function targetWindowBounds(window) {
  const position = normalizePoint(window?.position);
  const width = Number(window?.size?.width);
  const height = Number(window?.size?.height);
  if (
    !position ||
    !Number.isFinite(width) ||
    !Number.isFinite(height) ||
    width <= 0 ||
    height <= 0
  ) {
    return null;
  }
  return { x: position.x, y: position.y, width, height };
}

function normalizePostActionVisualMode(value) {
  return ["auto", "always", "never"].includes(value) ? value : "auto";
}

function exactPostActionIdentity(observation) {
  const app = observation?.targetApp;
  const window = app?.window;
  const processIdentifier = Number(app?.processIdentifier);
  const windowId = Number(window?.windowId ?? window?.id);
  const geometry = targetWindowBounds(window);
  if (
    !Number.isSafeInteger(processIdentifier) ||
    processIdentifier <= 0 ||
    typeof app?.bundleIdentifier !== "string" ||
    !app.bundleIdentifier ||
    !Number.isSafeInteger(windowId) ||
    windowId <= 0 ||
    window?.minimized === true ||
    !geometry
  ) {
    return null;
  }
  return {
    processIdentifier,
    bundleIdentifier: app.bundleIdentifier,
    windowId,
    geometry,
  };
}

function samePostActionIdentity(left, right) {
  return (
    left?.processIdentifier === right?.processIdentifier &&
    left?.bundleIdentifier === right?.bundleIdentifier &&
    left?.windowId === right?.windowId
  );
}

function postActionVisualTarget(identity, generation) {
  return {
    application: {
      processIdentifier: identity.processIdentifier,
      identifier: identity.bundleIdentifier,
    },
    window: {
      id: identity.windowId,
      bounds: identity.geometry,
      geometryGeneration: generation,
    },
  };
}

function postActionVisualBase({ mode, traceItem, session, target }) {
  return {
    capturePhase: "post-action",
    mode,
    executed:
      traceItem?.status === "completed" &&
      traceItem?.evidence?.dispatched === true,
    dispatch: traceItem?.evidence?.dispatchMode ?? "none",
    observationSequence: session?.observation?.sequence ?? null,
    stability: "immediate",
    settled: false,
    ...(target ? { target } : {}),
  };
}

function postActionVisualOmission({
  mode,
  traceItem,
  session,
  target,
  code,
  message,
}) {
  return {
    ...postActionVisualBase({ mode, traceItem, session, target }),
    status: "omitted",
    omission: { code, message },
  };
}

function postActionVisualCaptured({
  mode,
  traceItem,
  session,
  target,
  source,
}) {
  return {
    ...postActionVisualBase({ mode, traceItem, session, target }),
    status: "captured",
    source,
  };
}

function targetWindowIdentifier(window) {
  const value = Number(window?.windowId ?? window?.id);
  return Number.isSafeInteger(value) && value > 0 ? value : null;
}

function validateActionGuard(session, guard) {
  if (!guard || typeof guard !== "object") {
    return;
  }
  const targetApp = session?.targetApp;
  const targetWindow = targetApp?.window ?? session?.target?.window;
  const currentIdentity = {
    processIdentifier: Number.isSafeInteger(targetApp?.processIdentifier)
      ? targetApp.processIdentifier
      : null,
    bundleIdentifier:
      typeof targetApp?.bundleIdentifier === "string"
        ? targetApp.bundleIdentifier
        : null,
    windowId: targetWindowIdentifier(targetWindow),
  };
  const expected = guard.binding;
  if (
    expected &&
    (!Number.isSafeInteger(expected.processIdentifier) ||
      expected.processIdentifier <= 0 ||
      typeof expected.bundleIdentifier !== "string" ||
      expected.bundleIdentifier.length === 0 ||
      !Number.isSafeInteger(expected.windowId) ||
      expected.windowId <= 0 ||
      currentIdentity.processIdentifier !== expected.processIdentifier ||
      currentIdentity.bundleIdentifier !== expected.bundleIdentifier ||
      currentIdentity.windowId !== expected.windowId)
  ) {
    throw new Error(
      "Computer Use app binding is stale because the exact application/window identity changed",
    );
  }
  if (
    guard.requireGeometry === true &&
    (!normalizeRect(guard.geometry) ||
      !sameRect(targetWindowBounds(targetWindow), guard.geometry))
  ) {
    throw new Error(
      "Computer Use observation is stale because the exact target window geometry changed",
    );
  }
  if (guard.element && !matchesGuardedElement(session, guard.element)) {
    throw new Error(
      "Computer Use element reference is stale because the observed Accessibility element changed",
    );
  }
}

function nativeDispatchGuard(guard) {
  return {
    processIdentifier: guard?.binding?.processIdentifier,
    bundleIdentifier: guard?.binding?.bundleIdentifier,
    windowId: guard?.binding?.windowId,
    requireGeometry: guard?.requireGeometry === true,
    geometry: guard?.geometry,
  };
}

function keyboardNativeDispatchGuard(session, guard) {
  const targetApp = session?.targetApp;
  const targetWindow = targetApp?.window ?? session?.target?.window;
  const processIdentifier = targetApp?.processIdentifier;
  const bundleIdentifier =
    targetApp?.bundleIdentifier ?? session?.target?.app ?? null;
  const windowId = targetWindowIdentifier(targetWindow);
  const geometry = targetWindowBounds(targetWindow);
  const external = nativeDispatchGuard(guard);
  return {
    processIdentifier:
      external.processIdentifier ?? processIdentifier,
    bundleIdentifier:
      external.bundleIdentifier ?? bundleIdentifier,
    windowId: external.windowId ?? windowId,
    requireGeometry: true,
    geometry: external.geometry ?? geometry,
    ...(Number.isSafeInteger(session?.overlay?.hostProcessIdentifier) &&
    Number.isSafeInteger(session?.overlay?.hostWindowId)
      ? {
          trustedOverlayPid: session.overlay.hostProcessIdentifier,
          trustedOverlayWindowId: session.overlay.hostWindowId,
        }
      : {}),
  };
}

function matchesGuardedElement(session, expected) {
  const elements = session?.observation?.perception?.accessibilityElements;
  const windowBounds = targetWindowBounds(
    session?.targetApp?.window ?? session?.target?.window,
  );
  if (!Array.isArray(elements) || !windowBounds) {
    return false;
  }
  return (
    elements.filter((element) =>
      sameAccessibilityFingerprint(
        accessibilityElementFingerprint(element, windowBounds),
        expected,
      ),
    ).length === 1
  );
}

function accessibilityElementFingerprint(element, windowBounds) {
  const bounds = normalizeRect(element?.bounds);
  if (!bounds || !windowBounds) {
    return null;
  }
  return {
    role: boundedString(element?.role, 64),
    subrole: boundedString(element?.subrole, 64),
    title: normalizeAccessibilityText(element?.title),
    value: normalizeAccessibilityText(element?.value),
    description: normalizeAccessibilityText(element?.description),
    writable: element?.writable === true,
    pressable: element?.pressable === true,
    relativeBounds: {
      x: roundPointCoordinate(bounds.x - windowBounds.x),
      y: roundPointCoordinate(bounds.y - windowBounds.y),
      width: bounds.width,
      height: bounds.height,
    },
  };
}

function sameAccessibilityFingerprint(left, right) {
  return (
    left !== null &&
    right !== null &&
    left.role === right.role &&
    left.subrole === right.subrole &&
    left.title === right.title &&
    left.value === right.value &&
    left.description === right.description &&
    left.writable === right.writable &&
    left.pressable === right.pressable &&
    sameRect(left.relativeBounds, right.relativeBounds)
  );
}

function sameRect(left, right) {
  return (
    left !== null &&
    right !== null &&
    left.x === right.x &&
    left.y === right.y &&
    left.width === right.width &&
    left.height === right.height
  );
}

function samePoint(left, right) {
  return (
    left != null &&
    right != null &&
    left.x === right.x &&
    left.y === right.y
  );
}

function normalizeObservationPerception({
  observation,
  frontmostApp,
  targetApp,
  targetVisibility,
  screenshot,
  explicitWindowId,
  limit,
  enabled,
}) {
  const limitations = [];
  const targetWindow = targetWindowBounds(targetApp?.window);
  const frontmostWindow = targetWindowBounds(frontmostApp?.window);
  const normalizedExplicitWindowId = Number.isSafeInteger(explicitWindowId)
    ? explicitWindowId
    : null;
  const explicitWindowMatches =
    normalizedExplicitWindowId === null ||
    Number(targetApp?.window?.windowId) === normalizedExplicitWindowId;
  const targetIsFrontmost = targetVisibility === "frontmost";
  const targetIsReadable = targetIsFrontmost || targetVisibility === "background";
  if (!enabled) {
    limitations.push({
      code: "perception-disabled",
      message: "Perception extraction was disabled for this observation.",
    });
  }
  if (!targetIsReadable) {
    limitations.push({
      code: "target-unavailable",
      message: "Target window crop and AX element extraction require a resolved target app.",
    });
  }
  if (observation.accessibilityTrusted === false) {
    limitations.push({
      code: "accessibility-permission-required",
      message: "Accessibility permission is required for AX element extraction.",
    });
  }

  const nativePerception =
    observation.perception && typeof observation.perception === "object"
      ? observation.perception
      : {};
  const nativeLimitations = Array.isArray(nativePerception.limitations)
    ? nativePerception.limitations
    : [];
  for (const item of nativeLimitations) {
    const normalized = normalizeLimitation(item);
    if (normalized) {
      limitations.push(normalized);
    }
  }

  const windowBounds = targetIsFrontmost
    ? explicitWindowMatches
      ? targetWindow ?? frontmostWindow
      : null
    : targetVisibility === "background"
      ? targetWindow
      : null;
  const windowCrop =
    enabled && targetIsReadable && windowBounds
      ? {
          source: "target-window",
          coordinateSpace: "screen",
          bounds: windowBounds,
          screenshot: normalizeCropScreenshot(
            nativePerception.windowCrop?.screenshot,
            targetIsFrontmost && explicitWindowMatches ? screenshot : null,
          ),
        }
      : null;
  if (enabled && targetIsReadable && !windowBounds) {
    limitations.push({
      code: "target-window-bounds-unavailable",
      message: "Target window bounds were not available for crop metadata.",
    });
  }
  if (
    enabled &&
    targetVisibility === "background" &&
    windowBounds &&
    !nativePerception.windowCrop?.screenshot
  ) {
    limitations.push({
      code: "background-window-capture-unavailable",
      message: "Background target window bounds were available, but a native window screenshot was not available.",
    });
  }

  const elements = enabled && targetIsReadable
    ? normalizeAccessibilityElements(nativePerception.accessibilityElements, limit)
    : [];
  if (enabled && targetIsReadable && Array.isArray(nativePerception.accessibilityElements)) {
    const total = nativePerception.accessibilityElements.length;
    if (total > elements.length) {
      limitations.push({
        code: "accessibility-elements-truncated",
        message: `Accessibility element output was truncated to ${elements.length} candidates.`,
      });
    }
  }

  return {
    enabled: enabled === true,
    source: "macos-accessibility",
    detail: nativePerception.detail === "full" ? "full" : "bounded",
    hardCap: Number.isSafeInteger(nativePerception.hardCap)
      ? nativePerception.hardCap
      : limit,
    limit,
    coordinateSpace: "screen",
    windowCrop,
    accessibilityElements: elements,
    limitations: dedupeLimitations(limitations),
    truncated: limitations.some((item) =>
      String(item?.code ?? "").includes("truncated"),
    ),
  };
}

function normalizeCropScreenshot(cropScreenshot, fullScreenshot) {
  if (cropScreenshot && typeof cropScreenshot === "object") {
    return {
      mimeType: cropScreenshot.mimeType ?? "image/png",
      byteSize: Number.isFinite(cropScreenshot.byteSize) ? cropScreenshot.byteSize : null,
      dataUrl: typeof cropScreenshot.dataUrl === "string" ? cropScreenshot.dataUrl : undefined,
      path: typeof cropScreenshot.path === "string" ? cropScreenshot.path : undefined,
    };
  }
  if (!fullScreenshot) {
    return null;
  }
  return {
    mimeType: fullScreenshot.mimeType ?? "image/png",
    byteSize: null,
    derivedFrom: "full-screenshot",
    dataUrlOmitted: true,
  };
}

function normalizeAccessibilityElements(elements, limit) {
  if (!Array.isArray(elements) || limit <= 0) {
    return [];
  }
  return elements
    .map(normalizeAccessibilityElement)
    .filter(Boolean)
    .slice(0, limit);
}

function normalizeAccessibilityElement(element) {
  if (!element || typeof element !== "object") {
    return null;
  }
  const bounds = normalizeRect(element.bounds);
  const center = normalizePoint(element.center) ?? rectCenter(bounds);
  if (!bounds || !center) {
    return null;
  }
  const result = {
    role: boundedString(element.role, 64),
    subrole: boundedString(element.subrole, 64),
    title: boundedAccessibilityText(element.title),
    value: boundedAccessibilityText(element.value),
    description: boundedAccessibilityText(element.description),
    writable: element.writable === true,
    pressable: element.pressable === true,
    bounds,
    center,
    confidence: Number.isFinite(element.confidence) ? element.confidence : 0.8,
    source: boundedString(element.source, 64) ?? "macos-accessibility",
  };
  return Object.fromEntries(
    Object.entries(result).filter(([, value]) => value !== null && value !== undefined),
  );
}

function normalizeRect(value) {
  if (!value || typeof value !== "object") {
    return null;
  }
  const x = Number(value.x);
  const y = Number(value.y);
  const width = Number(value.width);
  const height = Number(value.height);
  if (
    !Number.isFinite(x) ||
    !Number.isFinite(y) ||
    !Number.isFinite(width) ||
    !Number.isFinite(height) ||
    width <= 0 ||
    height <= 0
  ) {
    return null;
  }
  return { x, y, width, height };
}

function rectCenter(rect) {
  if (!rect) {
    return null;
  }
  return {
    x: roundPointCoordinate(rect.x + rect.width / 2),
    y: roundPointCoordinate(rect.y + rect.height / 2),
  };
}

function boundedString(value, maxLength) {
  if (typeof value !== "string") {
    return null;
  }
  const trimmed = value.replace(/\s+/g, " ").trim();
  if (!trimmed) {
    return null;
  }
  return trimmed.length > maxLength ? `${trimmed.slice(0, maxLength - 1)}…` : trimmed;
}

function normalizeAccessibilityText(value) {
  if (typeof value !== "string") {
    return null;
  }
  const normalized = value
    .normalize("NFKC")
    .replace(/\s/gu, " ")
    .replace(/[\p{Cc}\p{Cf}]/gu, "")
    .replace(/ +/gu, " ")
    .trim();
  return normalized || null;
}

function normalizeAccessibilityMatchText(value) {
  return normalizeAccessibilityText(value)?.toLowerCase() ?? null;
}

function boundedAccessibilityText(value, maxLength = 160) {
  const normalized = normalizeAccessibilityText(value);
  if (!normalized) {
    return null;
  }
  const characters = Array.from(
    accessibilityGraphemeSegmenter.segment(normalized),
    (entry) => entry.segment,
  );
  return characters.length > maxLength
    ? `${characters.slice(0, maxLength - 1).join("")}…`
    : normalized;
}

function accessibilityCandidateMatchingTextKeys(candidate, normalizedQuery) {
  if (!normalizedQuery) {
    return [];
  }
  return ["title", "value", "description"].filter((key) =>
    normalizeAccessibilityMatchText(candidate?.[key])?.includes(
      normalizedQuery,
    ),
  );
}

function accessibilityCandidateSelector(candidate, query) {
  const selector = {
    version: "ax-candidate-selector-v1",
    role: typeof candidate?.role === "string" ? candidate.role : undefined,
    subrole:
      typeof candidate?.subrole === "string" ? candidate.subrole : undefined,
    bounds: normalizeRect(candidate?.bounds) ?? undefined,
  };
  const normalizedQuery = normalizeAccessibilityMatchText(query);
  for (const key of accessibilityCandidateMatchingTextKeys(
    candidate,
    normalizedQuery,
  )) {
    const normalizedValue = normalizeAccessibilityMatchText(candidate?.[key]);
    if (normalizedValue) {
      selector[key] = normalizedValue;
    }
  }
  return Object.fromEntries(
    Object.entries(selector).filter(([, value]) => value !== undefined),
  );
}

function normalizeLimitation(value) {
  if (!value || typeof value !== "object") {
    return null;
  }
  const code = boundedString(value.code, 80);
  const message = boundedString(value.message, 240);
  return code && message ? { code, message } : null;
}

function dedupeLimitations(limitations) {
  const seen = new Set();
  const result = [];
  for (const item of limitations) {
    const normalized = normalizeLimitation(item);
    if (!normalized || seen.has(normalized.code)) {
      continue;
    }
    seen.add(normalized.code);
    result.push(normalized);
  }
  return result;
}

function findTextInObservation(action, observation) {
  const incompleteReason = perceptionCompletenessReason(observation?.perception);
  if (
    (action.type === "clickText" ||
      action.type === "pressText" ||
      action.type === "setText" ||
      action.type === "selectText") &&
    incompleteReason
  ) {
    return {
      ok: false,
      method: "accessibility-text-match",
      matchStatus: "incomplete",
      query: action.query ?? action.text,
      matchCount: 0,
      candidates: [],
      reason: incompleteReason,
    };
  }
  const rawQuery = action.query ?? action.text;
  const query = normalizeAccessibilityMatchText(rawQuery) ?? "";
  if (!query) {
    return {
      ok: false,
      method: "accessibility-text-match",
      matchStatus: "none",
      query: rawQuery,
      matchCount: 0,
      candidates: [],
      reason: "Text query did not contain any matchable accessibility text.",
    };
  }
  const elements = observation?.perception?.accessibilityElements ?? [];
  const allCandidates = elements
    .map((element, index) => {
      if (
        accessibilityCandidateMatchingTextKeys(element, query).length === 0
      ) {
        return null;
      }
      return {
        index,
        role: element.role ?? null,
        title: element.title ?? null,
        value: element.value ?? null,
        description: element.description ?? null,
        writable: element.writable === true,
        pressable: element.pressable === true,
        bounds: element.bounds,
        center: element.center,
        confidence: element.confidence ?? null,
        source: element.source ?? null,
      };
    })
    .filter(Boolean);
  const writableCandidates = action.requireWritable
    ? allCandidates.filter((candidate) => candidate.writable === true)
    : allCandidates;
  const pressableCandidates = action.requirePressable
    ? allCandidates.filter((candidate) => candidate.pressable === true)
    : allCandidates;
  const consideredCandidates = action.requireWritable
    ? writableCandidates
    : action.requirePressable
      ? pressableCandidates
      : allCandidates;
  const candidates = consideredCandidates.slice(0, action.maxMatches);
  if (candidates.length === 0) {
    return {
      ok: false,
      method: "accessibility-text-match",
      matchStatus: "none",
      query: rawQuery,
      matchCount: consideredCandidates.length,
      candidates: [],
      reason: action.requireWritable && allCandidates.length > 0
        ? `No writable accessibility element matched text: ${rawQuery}`
        : action.requirePressable && allCandidates.length > 0
          ? `No pressable accessibility element matched text: ${rawQuery}`
        : `No visible accessibility element matched text: ${rawQuery}`,
    };
  }
  if (consideredCandidates.length > 1) {
    return {
      ok: false,
      method: "accessibility-text-match",
      matchStatus: "multiple",
      query: rawQuery,
      matchCount: consideredCandidates.length,
      candidates,
      reason: `Multiple visible accessibility elements matched text: ${rawQuery}`,
    };
  }
  const point = normalizePoint(candidates[0].center);
  return {
    ok: Boolean(point),
    method: "accessibility-text-match",
    matchStatus: point ? "unique" : "missing-bounds",
    query: rawQuery,
    matchCount: consideredCandidates.length,
    candidates,
    point,
    reason: point ? null : `Matched text but the candidate has no usable center: ${rawQuery}`,
  };
}

function perceptionCompletenessReason(perception) {
  if (!perception || perception.enabled !== true) {
    return "Text targeting requires enabled target perception.";
  }
  const blockingCodes = new Set([
    "accessibility-elements-truncated",
    "accessibility-traversal-truncated",
    "accessibility-permission-required",
    "perception-disabled",
    "target-not-frontmost",
    "target-unavailable",
    "target-window-unavailable",
  ]);
  const limitation = (perception.limitations ?? []).find((item) =>
    blockingCodes.has(item?.code),
  );
  return limitation?.message ?? null;
}

function pointInRect(point, rect) {
  if (!point || !rect) {
    return false;
  }
  return (
    point.x >= rect.x &&
    point.y >= rect.y &&
    point.x <= rect.x + rect.width &&
    point.y <= rect.y + rect.height
  );
}

function createMacNativeComputerUseClient({ scriptPath, tmpDir } = {}) {
  const backend = resolveMacNativeComputerUseBackend({ scriptPath });
  return createMacNativeComputerUseClientWithAdapters({
    invocationMode: backend.invocationMode,
    scriptPath: backend.scriptPath,
    executablePath: backend.executablePath,
    tmpDir,
    runNative: backend.executablePath
      ? backend.invocationMode === "launchservices-service-socket"
        ? runNativeComputerUseService
        : backend.invocationMode === "launchservices-app-host"
          ? runNativeComputerUseAppHost
          : runNativeComputerUseExecutable
      : runSwiftComputerUse,
    screenshotCapture: backend.executablePath
      ? backend.invocationMode === "launchservices-service-socket"
        ? captureScreenshotWithNativeService
        : backend.invocationMode === "launchservices-app-host"
          ? captureScreenshotWithNativeAppHost
          : captureScreenshotWithNativeExecutable
      : captureScreenshotWithScreencapture,
    removeFile: removeScreenshot,
  });
}

function resolveMacNativeComputerUseBackend(options = {}) {
  const envExecutablePath =
    options.executablePath ??
    process.env.MORPHEUS_COMPUTER_USE_NATIVE_HELPER_EXECUTABLE ??
    null;
  const executablePath = isUsableMacNativeExecutablePath(envExecutablePath, options)
    ? envExecutablePath
    : resolveMacNativeComputerUseExecutablePath(options);
  if (executablePath) {
    const nativeInvocationMode =
      options.nativeInvocationMode ??
      process.env.MORPHEUS_COMPUTER_USE_NATIVE_INVOCATION_MODE ??
      "launchservices-service-socket";
    return {
      mode: "packaged-native-helper-executable",
      executablePath,
      invocationMode: nativeInvocationMode,
      scriptPath: null,
    };
  }
  return {
    mode: "delegated-swift-script",
    executablePath: null,
    invocationMode: "direct-exec",
    scriptPath: options.scriptPath ?? resolveMacNativeComputerUseScriptPath(options),
  };
}

function resolveMacNativeComputerUseExecutablePath(options = {}) {
  const helperBundlePath =
    options.helperBundlePath ?? process.env.MORPHEUS_COMPUTER_USE_HELPER_BUNDLE_PATH;
  const readFileSync = options.readFileSync ?? fsSync.readFileSync;
  const isExecutable =
    options.isExecutable ?? ((targetPath) => isExecutableFile(targetPath));
  if (!helperBundlePath) {
    return null;
  }
  const bundleExecutable = readBundleExecutable(helperBundlePath, { readFileSync });
  const candidates = [
    bundleExecutable
      ? path.join(helperBundlePath, "Contents", "MacOS", bundleExecutable)
      : null,
    path.join(
      helperBundlePath,
      "Contents",
      "MacOS",
      MAC_NATIVE_HELPER_EXECUTABLE_FILE,
    ),
    path.join(
      helperBundlePath,
      "Contents",
      "MacOS",
      LEGACY_MAC_NATIVE_HELPER_EXECUTABLE_FILE,
    ),
  ].filter(Boolean);
  for (const candidate of candidates) {
    if (isExecutable(candidate)) {
      return candidate;
    }
  }
  return null;
}

function readBundleExecutable(bundlePath, { readFileSync = fsSync.readFileSync } = {}) {
  try {
    const plist = readFileSync(
      path.join(bundlePath, "Contents", "Info.plist"),
      "utf8",
    );
    const match = /<key>CFBundleExecutable<\/key>\s*<string>([^<]+)<\/string>/.exec(
      plist,
    );
    return match?.[1] ?? null;
  } catch {
    return null;
  }
}

function isBundleMainExecutablePath(bundlePath, executablePath, options = {}) {
  const bundleExecutable = readBundleExecutable(bundlePath, options);
  if (!bundleExecutable || !executablePath) {
    return false;
  }
  return pathsEqual(
    executablePath,
    path.join(
      bundlePath,
      "Contents",
      "MacOS",
      bundleExecutable,
    ),
  );
}

function pathsEqual(left, right) {
  return path.resolve(String(left)) === path.resolve(String(right));
}

function isUsableMacNativeExecutablePath(targetPath, options = {}) {
  if (!targetPath) {
    return false;
  }
  const isExecutable =
    options.isExecutable ??
    options.fileExists ??
    ((candidate) => isExecutableFile(candidate));
  return isExecutable(targetPath);
}

function isExecutableFile(targetPath) {
  try {
    const stat = fsSync.statSync(targetPath);
    if (!stat.isFile()) {
      return false;
    }
    fsSync.accessSync(targetPath, fsSync.constants.X_OK);
    return true;
  } catch {
    return false;
  }
}

function resolveMacNativeComputerUseScriptPath(options = {}) {
  const sourceDirectory = options.sourceDirectory ?? __dirname;
  const resourcesPath =
    options.resourcesPath === undefined
      ? currentResourcesPath()
      : options.resourcesPath;
  const fileExists =
    options.fileExists ?? ((targetPath) => fsSync.existsSync(targetPath));
  if (resourcesPath) {
    const resourcePath = path.join(resourcesPath, MAC_NATIVE_RESOURCE_RELATIVE_PATH);
    if (fileExists(resourcePath)) {
      return resourcePath;
    }
  }
  return path.join(sourceDirectory, "computerUseMacNative.swift");
}

function createMacNativeComputerUseClientWithAdapters({
  scriptPath,
  executablePath,
  tmpDir,
  runNative,
  screenshotCapture,
  removeFile,
} = {}) {
  let lastScreenshotPath = null;
  let lastCropScreenshotPath = null;
  let lastPostActionScreenshotPath = null;
  const root = tmpDir ?? os.tmpdir();
  return {
    async observe(payload = {}) {
      let screenshot = null;
      let cropScreenshot = null;
      try {
        const native = await runNative(
          executablePath ?? scriptPath,
          "observe",
          payload,
        );
        const includeScreenshotData = payload.includeScreenshotData === true;
        if (includeScreenshotData) {
          screenshot = await screenshotCapture(root, null, executablePath);
        }
        const explicitWindowId = Number.isSafeInteger(payload.targetWindowId)
          ? payload.targetWindowId
          : null;
        const observedWindowId = Number(native.targetApp?.window?.windowId);
        const explicitWindowMatches =
          explicitWindowId === null ||
          observedWindowId === explicitWindowId;
        const cropBounds =
          native.targetVisibility === "frontmost" && explicitWindowMatches
            ? targetWindowBounds(native.targetApp?.window ?? native.frontmostApp?.window)
            : null;
        const captureTarget =
          native.targetVisibility === "background" &&
          explicitWindowMatches &&
          Number.isSafeInteger(observedWindowId)
            ? { windowId: observedWindowId }
            : cropBounds;
        if (
          includeScreenshotData &&
          payload.includePerception !== false &&
          captureTarget
        ) {
          try {
            cropScreenshot = await screenshotCapture(
              root,
              captureTarget,
              executablePath,
            );
            native.perception = {
              ...(native.perception ?? {}),
              windowCrop: {
                ...(native.perception?.windowCrop ?? {}),
                screenshot: cropScreenshot,
              },
            };
          } catch (error) {
            if (native.targetVisibility !== "background") {
              throw error;
            }
          }
        }
        const previousScreenshotPath = lastScreenshotPath;
        const previousCropScreenshotPath = lastCropScreenshotPath;
        lastScreenshotPath = screenshot?.path ?? null;
        lastCropScreenshotPath = cropScreenshot?.path ?? null;
        if (previousScreenshotPath) {
          await removeFile(previousScreenshotPath);
        }
        if (previousCropScreenshotPath) {
          await removeFile(previousCropScreenshotPath);
        }
        return {
          ...native,
          ...(screenshot ? { screenshot } : {}),
        };
      } catch (error) {
        if (screenshot?.path) {
          await removeFile(screenshot.path);
        }
        if (cropScreenshot?.path) {
          await removeFile(cropScreenshot.path);
        }
        throw error;
      }
    },
    async act(action) {
      if (![
        "click", "pressText", "setText", "selectText", "confirmText",
        "doubleClick", "rightClick", "scroll", "drag",
        "type", "typeText", "key", "pressKey", "hotkey", "paste",
      ].includes(action?.type)) {
        throw new Error(
          `Native Computer Use action ${String(action?.type)} has no safe target-bound implementation`,
        );
      }
      return runNative(executablePath ?? scriptPath, action.type, action);
    },
    async captureTargetWindow(windowId) {
      if (!Number.isSafeInteger(windowId) || windowId <= 0) {
        throw new Error("Exact target window id is required for post-action capture");
      }
      const screenshot = await screenshotCapture(
        root,
        { windowId },
        executablePath,
      );
      const previousPath = lastPostActionScreenshotPath;
      lastPostActionScreenshotPath = screenshot?.path ?? null;
      if (previousPath) {
        await removeFile(previousPath);
      }
      return screenshot;
    },
    async inventory(filters = {}) {
      return runNative(executablePath ?? scriptPath, "inventory", filters);
    },
    async permissionsStatus() {
      return runNative(
        executablePath ?? scriptPath,
        "permissionsStatus",
        {},
      );
    },
    async cleanup() {
      if (lastScreenshotPath) {
        await removeFile(lastScreenshotPath);
      }
      if (lastCropScreenshotPath) {
        await removeFile(lastCropScreenshotPath);
      }
      if (lastPostActionScreenshotPath) {
        await removeFile(lastPostActionScreenshotPath);
      }
      lastScreenshotPath = null;
      lastCropScreenshotPath = null;
      lastPostActionScreenshotPath = null;
    },
  };
}

function supportedDispatchMode(value) {
  return [
    "target-bound-background",
    "verified-foreground-fallback",
    "unsupported",
  ].includes(value);
}

async function runNativeComputerUseExecutable(executablePath, command, payload) {
  const encoded = Buffer.from(JSON.stringify(payload ?? {})).toString("base64");
  let stdout;
  try {
    ({ stdout } = await execFileAsync(executablePath, [command, encoded], {
      maxBuffer: 1024 * 1024,
    }));
  } catch (error) {
    const nativeResult = parseNativeResult(error.stdout);
    if (isTypedNonDispatchedNativeResult(nativeResult)) {
      return nativeResult;
    }
    throw new Error(nativeResult?.error || errorMessage(error));
  }
  const parsed = JSON.parse(String(stdout || "{}"));
  if (!parsed.ok) {
    if (isTypedNonDispatchedNativeResult(parsed)) {
      return parsed;
    }
    throw new Error(parsed.error || `${command} failed`);
  }
  delete parsed.ok;
  return parsed;
}

async function runNativeComputerUseAppHost(
  executablePath,
  command,
  payload,
  options = {},
) {
  const bundlePath = helperBundlePathForExecutable(executablePath);
  const root =
    options.root ?? path.join(os.tmpdir(), "morpheus-computer-use-app-host");
  await fs.mkdir(root, { recursive: true, mode: 0o700 });
  const id = randomUUID();
  const requestPath = path.join(root, `${id}.request.json`);
  const responsePath = path.join(root, `${id}.response.json`);
  await fs.writeFile(
    requestPath,
    JSON.stringify({ command, payload: payload ?? {} }),
    { mode: 0o600 },
  );
  try {
    const launchAppHost = options.launchAppHost ?? launchNativeAppHost;
    await launchAppHost({ bundlePath, requestPath, responsePath });
    const parsed = await readNativeAppHostResponse(responsePath, command);
    if (!parsed.ok) {
      if (isTypedNonDispatchedNativeResult(parsed)) {
        return parsed;
      }
      throw new Error(parsed.error || `${command} failed`);
    }
    delete parsed.ok;
    return parsed;
  } finally {
    await fs.rm(requestPath, { force: true });
    await fs.rm(responsePath, { force: true });
  }
}

async function launchNativeAppHost({ bundlePath, requestPath, responsePath }) {
  await execFileAsync(
    "/usr/bin/open",
    ["-n", "-a", bundlePath, "--args", "ipc-command", requestPath, responsePath],
    { maxBuffer: 1024 * 1024 },
  );
}

function helperBundlePathForExecutable(executablePath) {
  return path.resolve(executablePath, "..", "..", "..");
}

async function readNativeAppHostResponse(responsePath, command) {
  const deadline = Date.now() + NATIVE_APP_HOST_TIMEOUT_MS;
  let lastError = null;
  while (Date.now() < deadline) {
    try {
      const text = await fs.readFile(responsePath, "utf8");
      if (text.trim()) {
        return JSON.parse(text);
      }
    } catch (error) {
      if (error?.code !== "ENOENT") {
        lastError = error;
      }
    }
    await sleep(NATIVE_APP_HOST_POLL_INTERVAL_MS);
  }
  throw new Error(
    lastError
      ? `Timed out waiting for ${command} app-host response: ${errorMessage(lastError)}`
      : `Timed out waiting for ${command} app-host response`,
  );
}

async function runNativeComputerUseService(
  executablePath,
  command,
  payload,
  options = {},
) {
  const service = await computerUseServiceDescriptor(executablePath, options);
  const request = {
    protocol: NATIVE_SERVICE_PROTOCOL,
    protocolVersion: NATIVE_SERVICE_PROTOCOL_VERSION,
    id: randomUUID(),
    command,
    payload: payload ?? {},
    expected: service.expected,
  };
  await ensureNativeComputerUseService(service, options);
  return sendNativeServiceCommand(service, request, options);
}

async function computerUseServiceDescriptor(executablePath, options = {}) {
  const bundlePath = helperBundlePathForExecutable(executablePath);
  const socketPath =
    options.socketPath ??
    process.env.MORPHEUS_COMPUTER_USE_SERVICE_SOCKET_PATH ??
    nativeComputerUseServiceSocketPath(options);
  return {
    executablePath,
    bundlePath,
    socketPath,
    expected: {
      bundlePath,
      executablePath,
      payloadElectronPath: options.payloadElectronPath ?? process.execPath,
      protocolVersion: NATIVE_SERVICE_PROTOCOL_VERSION,
    },
  };
}

function nativeComputerUseServiceSocketPath(options = {}) {
  const uid =
    options.uid ?? (typeof process.getuid === "function" ? process.getuid() : "user");
  const root =
    options.root ?? path.join(os.tmpdir(), `morpheus-computer-use-service-${uid}`);
  return path.join(root, "service.sock");
}

async function prepareNativeServiceSocketDirectory(socketPath) {
  const directory = path.dirname(socketPath);
  await fs.mkdir(directory, { recursive: true, mode: 0o700 });
  const stat = await fs.lstat(directory);
  if (!stat.isDirectory()) {
    throw new Error("Computer Use service socket directory is not a directory");
  }
  if (stat.isSymbolicLink()) {
    throw new Error("Computer Use service socket directory must not be a symlink");
  }
  const currentUid =
    typeof process.getuid === "function" ? process.getuid() : stat.uid;
  if (stat.uid !== currentUid) {
    throw new Error("Computer Use service socket directory is not owned by the current user");
  }
  if ((stat.mode & 0o077) !== 0) {
    throw new Error("Computer Use service socket directory must not be group/world accessible");
  }
  return directory;
}

async function sendNativeServiceCommand(service, request, options = {}) {
  const response = await writeNativeServiceRequest(service.socketPath, request, options);
  if (response?.ok === false) {
    const code = typeof response.code === "string" ? response.code : null;
    if (code === "service_identity_mismatch") {
      await shutdownNativeComputerUseService(service, options);
      const mismatch = new Error(response.error || "Computer Use service identity mismatch");
      mismatch.code = code;
      throw mismatch;
    }
    if (isTypedNonDispatchedNativeResult(response)) {
      const result = { ...response };
      delete result.id;
      return result;
    }
    throw new Error(response.error || `${request.command} failed`);
  }
  const result = { ...(response ?? {}) };
  delete result.ok;
  delete result.id;
  return result;
}

function isTypedNonDispatchedNativeResult(result) {
  return result?.ok === false && result?.dispatched === false;
}

async function ensureNativeComputerUseService(service, options = {}) {
  try {
    const status = await readNativeComputerUseServiceStatus(service, options);
    if (nativeServiceIdentityMatches(service.expected, status.identity)) {
      return status;
    }
    await shutdownNativeComputerUseService(service, options);
    const mismatch = new Error("Computer Use service identity mismatch");
    mismatch.code = "service_identity_mismatch";
    throw mismatch;
  } catch (error) {
    if (!shouldStartNativeService(error)) {
      throw error;
    }
  }
  await launchNativeComputerUseService(service, options);
  return waitForNativeComputerUseService(service, options);
}

async function readNativeComputerUseServiceStatus(service, options = {}) {
  return sendNativeServiceCommand(
    service,
    {
      protocol: NATIVE_SERVICE_PROTOCOL,
      protocolVersion: NATIVE_SERVICE_PROTOCOL_VERSION,
      id: randomUUID(),
      command: "status",
      payload: {},
      expected: service.expected,
    },
    options,
  );
}

function nativeServiceIdentityMatches(expected, identity) {
  if (!identity) {
    return false;
  }
  if (identity.protocolVersion !== expected.protocolVersion) {
    return false;
  }
  return ["bundlePath", "executablePath", "payloadElectronPath"].every((key) =>
    pathsEqual(identity[key], expected[key]),
  );
}

async function writeNativeServiceRequest(socketPath, request, options = {}) {
  await validateNativeServiceSocketPath(socketPath);
  const timeoutMs = options.timeoutMs ?? NATIVE_SERVICE_TIMEOUT_MS;
  const connect = options.connect ?? net.createConnection;
  return new Promise((resolve, reject) => {
    let settled = false;
    let buffer = "";
    const socket = connect(socketPath);
    const timer = setTimeout(() => {
      finish(reject, new Error(`Timed out waiting for ${request.command} service response`));
    }, timeoutMs);
    function finish(callback, value) {
      if (settled) {
        return;
      }
      settled = true;
      clearTimeout(timer);
      socket.destroy();
      callback(value);
    }
    socket.setEncoding("utf8");
    socket.on("connect", () => {
      socket.write(`${JSON.stringify(request)}\n`);
    });
    socket.on("data", (chunk) => {
      buffer += chunk;
      const newline = buffer.indexOf("\n");
      if (newline === -1) {
        return;
      }
      const line = buffer.slice(0, newline).trim();
      try {
        finish(resolve, JSON.parse(line || "{}"));
      } catch (error) {
        finish(reject, error);
      }
    });
    socket.on("error", (error) => finish(reject, error));
    socket.on("end", () => {
      if (!settled) {
        finish(reject, new Error(`Computer Use service closed during ${request.command}`));
      }
    });
  });
}

async function validateNativeServiceSocketPath(socketPath) {
  const directory = path.dirname(socketPath);
  let directoryStat;
  try {
    directoryStat = await fs.lstat(directory);
  } catch (error) {
    if (error?.code === "ENOENT") {
      return;
    }
    throw error;
  }
  if (!directoryStat.isDirectory()) {
    throw new Error("Computer Use service socket directory is not a directory");
  }
  if (directoryStat.isSymbolicLink()) {
    throw new Error("Computer Use service socket directory must not be a symlink");
  }
  const currentUid =
    typeof process.getuid === "function" ? process.getuid() : directoryStat.uid;
  if (directoryStat.uid !== currentUid) {
    throw new Error("Computer Use service socket directory is not owned by the current user");
  }
  if ((directoryStat.mode & 0o077) !== 0) {
    throw new Error("Computer Use service socket directory must not be group/world accessible");
  }
  let socketStat;
  try {
    socketStat = await fs.lstat(socketPath);
  } catch (error) {
    if (error?.code === "ENOENT") {
      return;
    }
    throw error;
  }
  if (!socketStat.isSocket()) {
    throw new Error("Computer Use service path exists but is not a socket");
  }
  if (socketStat.uid !== currentUid) {
    throw new Error("Computer Use service socket is not owned by the current user");
  }
}

function shouldStartNativeService(error) {
  return (
    error?.code === "ENOENT" ||
    error?.code === "ECONNREFUSED" ||
    error?.code === "service_identity_mismatch"
  );
}

async function launchNativeComputerUseService(service, options = {}) {
  await prepareNativeServiceSocketDirectory(service.socketPath);
  const launchService = options.launchService ?? launchNativeServiceApp;
  await launchService({
    bundlePath: service.bundlePath,
    socketPath: service.socketPath,
  });
}

async function launchNativeServiceApp({ bundlePath, socketPath }) {
  await execFileAsync(
    "/usr/bin/open",
    ["-a", bundlePath, "--args", "service", socketPath],
    { maxBuffer: 1024 * 1024 },
  );
}

async function waitForNativeComputerUseService(service, options = {}) {
  const deadline = Date.now() + (options.timeoutMs ?? NATIVE_SERVICE_TIMEOUT_MS);
  let lastError = null;
  while (Date.now() < deadline) {
    try {
      const status = await readNativeComputerUseServiceStatus(service, options);
      if (
        status.status === "ready" &&
        nativeServiceIdentityMatches(service.expected, status.identity)
      ) {
        return status;
      }
      lastError = new Error("Computer Use service identity mismatch");
    } catch (error) {
      lastError = error;
    }
    await sleep(options.retryIntervalMs ?? NATIVE_SERVICE_RETRY_INTERVAL_MS);
  }
  throw new Error(
    lastError
      ? `Timed out waiting for Computer Use service: ${errorMessage(lastError)}`
      : "Timed out waiting for Computer Use service",
  );
}

async function shutdownNativeComputerUseService(service, options = {}) {
  try {
    await writeNativeServiceRequest(
      service.socketPath,
      {
        protocol: NATIVE_SERVICE_PROTOCOL,
        protocolVersion: NATIVE_SERVICE_PROTOCOL_VERSION,
        id: randomUUID(),
        command: "shutdown",
        payload: {},
      },
      { ...options, timeoutMs: Math.min(options.timeoutMs ?? 1000, 1000) },
    );
  } catch {
    // A stale service from an older build may not understand shutdown.
  }
}

async function runSwiftComputerUse(scriptPath, command, payload) {
  const encoded = Buffer.from(JSON.stringify(payload ?? {})).toString("base64");
  let stdout;
  try {
    ({ stdout } = await execFileAsync("/usr/bin/swift", [scriptPath, command, encoded], {
      maxBuffer: 1024 * 1024,
    }));
  } catch (error) {
    const nativeResult = parseNativeResult(error.stdout);
    if (isTypedNonDispatchedNativeResult(nativeResult)) {
      return nativeResult;
    }
    throw new Error(nativeResult?.error || errorMessage(error));
  }
  const parsed = JSON.parse(String(stdout || "{}"));
  if (!parsed.ok) {
    if (isTypedNonDispatchedNativeResult(parsed)) {
      return parsed;
    }
    throw new Error(parsed.error || `${command} failed`);
  }
  delete parsed.ok;
  return parsed;
}

function parseNativeResult(stdout) {
  try {
    const parsed = JSON.parse(String(stdout || "{}"));
    return parsed && typeof parsed === "object" ? parsed : null;
  } catch {
    return null;
  }
}

async function captureScreenshotWithNativeExecutable(
  tmpDir,
  bounds = null,
  executablePath,
) {
  const result = await runNativeComputerUseExecutable(
    executablePath,
    "screenshot",
    { tmpDir, bounds },
  );
  return readScreenshotFile(result.screenshot?.path);
}

async function captureScreenshotWithNativeAppHost(
  tmpDir,
  bounds = null,
  executablePath,
) {
  const result = await runNativeComputerUseAppHost(
    executablePath,
    "screenshot",
    { tmpDir, bounds },
  );
  return readScreenshotFile(result.screenshot?.path);
}

async function captureScreenshotWithNativeService(
  tmpDir,
  bounds = null,
  executablePath,
) {
  const result = await runNativeComputerUseService(
    executablePath,
    "screenshot",
    { tmpDir, bounds },
  );
  return readScreenshotFile(result.screenshot?.path);
}

async function captureScreenshotWithScreencapture(tmpDir, bounds = null) {
  const file = path.join(tmpDir, `morpheus-computer-use-${randomUUID()}.png`);
  const args = ["-x", "-t", "png"];
  const windowId = Number(bounds?.windowId);
  const rect = Number.isSafeInteger(windowId) ? null : normalizeRect(bounds);
  if (Number.isSafeInteger(windowId)) {
    args.push("-l", String(windowId));
  }
  if (rect) {
    args.push(
      "-R",
      `${Math.round(rect.x)},${Math.round(rect.y)},${Math.round(rect.width)},${Math.round(rect.height)}`,
    );
  }
  args.push(file);
  await execFileAsync("/usr/sbin/screencapture", args, {
    maxBuffer: 1024 * 1024,
  });
  return readScreenshotFile(file);
}

async function readScreenshotFile(file) {
  if (!file) {
    throw new Error("Screenshot backend did not return a file path");
  }
  const stat = await fs.stat(file);
  if (stat.size > MAX_SCREENSHOT_BYTES) {
    await fs.rm(file, { force: true });
    throw new Error("Screenshot is too large to return safely");
  }
  const bytes = await fs.readFile(file);
  return {
    path: file,
    mimeType: "image/png",
    byteSize: stat.size,
    dataUrl: `data:image/png;base64,${bytes.toString("base64")}`,
  };
}

async function removeScreenshot(file) {
  if (file) {
    await fs.rm(file, { force: true });
  }
}

function errorMessage(error) {
  return error instanceof Error ? error.message : String(error);
}

function sleep(ms) {
  return new Promise((resolve) => setTimeout(resolve, ms));
}

function currentResourcesPath() {
  return typeof process.resourcesPath === "string"
    ? process.resourcesPath
    : null;
}

module.exports = {
  MAC_NATIVE_HELPER_EXECUTABLE_FILE,
  buildAgentCursorPath,
  createComputerUseManager,
  createMacNativeComputerUseClient,
  createMacNativeComputerUseClientWithAdapters,
  classifyComputerUseAction,
  normalizeAction,
  resolveMacNativeComputerUseBackend,
  resolveMacNativeComputerUseExecutablePath,
  resolveMacNativeComputerUseScriptPath,
  runNativeComputerUseExecutable,
  runNativeComputerUseAppHost,
  runNativeComputerUseService,
  nativeComputerUseServiceSocketPath,
};
