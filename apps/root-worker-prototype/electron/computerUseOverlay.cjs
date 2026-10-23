"use strict";

const OVERLAY_HTML = `<!doctype html>
<html>
<head>
  <meta charset="utf-8">
  <style>
    html, body {
      width: 100%;
      height: 100%;
      margin: 0;
      overflow: hidden;
      background: transparent;
      pointer-events: none;
    }
    #trail {
      position: absolute;
      inset: 0;
      width: 100%;
      height: 100%;
      overflow: visible;
    }
    #path {
      fill: none;
      stroke: url(#agent-trail-gradient);
      stroke-width: 2;
      stroke-linecap: round;
      stroke-linejoin: round;
      opacity: 0.72;
      filter: drop-shadow(0 0 4px rgba(34, 211, 238, 0.28));
    }
    #trail-tip {
      fill: #ecfeff;
      stroke: rgba(20, 184, 166, 0.8);
      stroke-width: 1.4;
      opacity: 0;
      filter: drop-shadow(0 0 5px rgba(45, 212, 191, 0.35));
    }
    #cursor {
      position: absolute;
      left: 0;
      top: 0;
      width: 24px;
      height: 24px;
      transform: translate(-12px, -12px);
      transition-property: left, top, opacity;
      transition-timing-function: cubic-bezier(0.22, 1, 0.36, 1);
    }
    .cursor-halo {
      content: "";
      position: absolute;
      inset: 1px;
      border-radius: 999px;
      background: radial-gradient(circle, rgba(236, 254, 255, 0.9) 0%, rgba(34, 211, 238, 0.24) 45%, rgba(20, 184, 166, 0) 72%);
      filter: blur(1.5px);
      opacity: 0.74;
    }
    .cursor-gem {
      content: "";
      position: absolute;
      left: 6px;
      top: 3px;
      width: 12px;
      height: 17px;
      border: 1px solid rgba(8, 145, 178, 0.72);
      border-radius: 7px 7px 8px 7px;
      background: linear-gradient(145deg, #ffffff 0%, #ecfeff 38%, #2dd4bf 100%);
      box-shadow:
        0 1px 2px rgba(15, 23, 42, 0.38),
        0 0 0 1px rgba(255, 255, 255, 0.74) inset,
        0 0 10px rgba(45, 212, 191, 0.24);
      transform: rotate(45deg) skew(-5deg, -5deg);
      transform-origin: 50% 64%;
    }
    .cursor-gem::after {
      content: "";
      position: absolute;
      left: 3px;
      top: 2px;
      width: 5px;
      height: 8px;
      border-radius: 999px;
      background: rgba(255, 255, 255, 0.72);
      transform: rotate(-10deg);
    }
    .cursor-dot {
      content: "";
      position: absolute;
      left: 10px;
      top: 9px;
      width: 4px;
      height: 4px;
      border-radius: 999px;
      background: #0f766e;
      box-shadow: 0 0 0 2px rgba(236, 254, 255, 0.86);
    }
    #cursor[data-state="press"] .cursor-halo,
    #cursor[data-state="confirm"] .cursor-halo,
    #cursor[data-state="text-target"] .cursor-halo {
      transform: scale(1.28);
      opacity: 0.96;
    }
    #cursor[data-state="success"] .cursor-halo {
      background: radial-gradient(circle, rgba(240, 253, 244, 0.95) 0%, rgba(34, 197, 94, 0.32) 48%, rgba(34, 197, 94, 0) 74%);
    }
    #cursor[data-state="failure"] .cursor-halo {
      background: radial-gradient(circle, rgba(254, 242, 242, 0.95) 0%, rgba(239, 68, 68, 0.34) 48%, rgba(239, 68, 68, 0) 74%);
    }
    #action-label {
      position: absolute;
      display: none;
      max-width: 220px;
      padding: 4px 7px;
      border: 1px solid rgba(15, 118, 110, 0.38);
      border-radius: 7px;
      color: #ecfeff;
      background: rgba(15, 23, 42, 0.78);
      box-shadow: 0 3px 12px rgba(15, 23, 42, 0.24);
      font: 500 11px/1.25 -apple-system, BlinkMacSystemFont, sans-serif;
      white-space: nowrap;
      text-overflow: ellipsis;
      overflow: hidden;
      transform: translate(14px, 12px);
    }
  </style>
</head>
<body>
  <svg id="trail">
    <defs>
      <linearGradient id="agent-trail-gradient" x1="0%" y1="0%" x2="100%" y2="0%">
        <stop offset="0%" stop-color="#22d3ee" stop-opacity="0" />
        <stop offset="48%" stop-color="#22d3ee" stop-opacity="0.38" />
        <stop offset="100%" stop-color="#2dd4bf" stop-opacity="0.78" />
      </linearGradient>
    </defs>
    <polyline id="path" points=""></polyline>
    <circle id="trail-tip" r="3.1" cx="0" cy="0"></circle>
  </svg>
  <div id="cursor" aria-hidden="true">
    <span class="cursor-halo"></span>
    <span class="cursor-gem"></span>
    <span class="cursor-dot"></span>
  </div>
  <div id="action-label" aria-hidden="true"></div>
  <script>
    const cursor = document.getElementById("cursor");
    const path = document.getElementById("path");
    const trailTip = document.getElementById("trail-tip");
    const actionLabel = document.getElementById("action-label");
    let trailTimer = null;
    let latestGeneration = 0;
    let stagedCursor = null;
    const applyComputerUseCursor = (payload) => {
      const point = payload && payload.agentCursor;
      if (!point) {
        cursor.style.display = "none";
        path.setAttribute("points", "");
        trailTip.style.opacity = "0";
        actionLabel.style.display = "none";
        return true;
      }
      cursor.style.display = "block";
      cursor.dataset.state = payload.status || "active";
      cursor.style.transitionDuration = String(payload.durationMs || 0) + "ms";
      const localX = point.x - payload.bounds.x;
      const localY = point.y - payload.bounds.y;
      cursor.style.left = String(localX) + "px";
      cursor.style.top = String(localY) + "px";
      const label = payload && payload.label;
      const labelText = label && [label.app, label.action, label.state].filter(Boolean).join(" · ");
      if (labelText) {
        actionLabel.textContent = labelText;
        actionLabel.style.display = "block";
        actionLabel.style.left = String(localX) + "px";
        actionLabel.style.top = String(localY) + "px";
      } else {
        actionLabel.style.display = "none";
      }
      const samples = Array.isArray(payload.pathSamples) ? payload.pathSamples : [];
      path.setAttribute(
        "points",
        samples.map((sample) => String(sample.x - payload.bounds.x) + "," + String(sample.y - payload.bounds.y)).join(" ")
      );
      trailTip.setAttribute("cx", String(localX));
      trailTip.setAttribute("cy", String(localY));
      trailTip.style.opacity = samples.length > 1 ? "0.84" : "0";
      if (trailTimer) {
        clearTimeout(trailTimer);
      }
      trailTimer = setTimeout(() => {
        path.setAttribute("points", "");
        trailTip.style.opacity = "0";
        actionLabel.style.display = "none";
      }, 900);
      return true;
    };
    window.__stageComputerUseCursor = (payload, generation = 0) => {
      if (generation < latestGeneration) {
        return false;
      }
      if (stagedCursor && generation < stagedCursor.generation) {
        return false;
      }
      stagedCursor = { payload, generation };
      return true;
    };
    window.__commitComputerUseCursor = (generation = 0) => {
      if (
        generation < latestGeneration ||
        !stagedCursor ||
        stagedCursor.generation !== generation
      ) {
        return false;
      }
      const staged = stagedCursor;
      stagedCursor = null;
      latestGeneration = generation;
      return applyComputerUseCursor(staged.payload);
    };
    window.__setComputerUseCursor = (payload, generation = 0) => {
      return (
        window.__stageComputerUseCursor(payload, generation) &&
        window.__commitComputerUseCursor(generation)
      );
    };
  </script>
</body>
</html>`;

function createComputerUseOverlayController(options = {}) {
  return new ComputerUseOverlayController(options);
}

class ComputerUseOverlayController {
  constructor({
    BrowserWindow,
    hostApp,
    systemPreferences,
    logger = console,
    restoreActivationPolicy = true,
    setTimeoutFn = setTimeout,
    clearTimeoutFn = clearTimeout,
    settleWindowOrdering = null,
    operationTimeoutMs = 900,
  } = {}) {
    this.BrowserWindow = BrowserWindow;
    this.hostApp = hostApp ?? null;
    this.systemPreferences = systemPreferences ?? null;
    this.logger = logger;
    this.restoreActivationPolicy = restoreActivationPolicy;
    this.setTimeoutFn = setTimeoutFn;
    this.clearTimeoutFn = clearTimeoutFn;
    this.settleWindowOrdering = settleWindowOrdering;
    this.operationTimeoutMs = operationTimeoutMs;
    this.window = null;
    this.readyPromise = null;
    this.targetWindowId = null;
    this.ownerId = null;
    this.ownerLease = 0;
    this.hasPublishedHost = false;
    this.hostVisible = false;
    this.operationGeneration = 0;
    this.activeOperation = null;
    this.workspaceActivationSubscriptionId = null;
    this.workspaceActivationSubscriptionToken = null;
    this.workspaceActivationRebindTask = null;
  }

  async update(payload) {
    if (!this.acceptsOwnerLease(payload)) {
      return supersededOverlayResult();
    }
    const operation = this.beginOperation();
    try {
      return await this.updateOperation(payload, operation);
    } finally {
      if (this.activeOperation === operation) {
        this.activeOperation = null;
      }
    }
  }

  async updateOperation(payload, operation) {
    const generation = operation.generation;
    const ownerId = normalizeOwnerId(payload?.ownerId);
    const ownerLease = parseOwnerLease(payload);
    const targetBounds = normalizeOverlayBounds(payload?.targetBounds);
    const targetWindowId = normalizeTargetWindowId(payload?.targetWindowId);
    const agentCursor = normalizeOverlayPoint(payload?.agentCursor);
    if (
      ownerLease.present &&
      (!ownerLease.valid ||
        this.ownerId !== ownerId ||
        this.ownerLease !== ownerLease.value)
    ) {
      return supersededOverlayResult();
    }
    if (
      !agentCursor ||
      !targetBounds ||
      !targetWindowId ||
      !pointInOverlayBounds(agentCursor, targetBounds)
    ) {
      if (
        payload?.lifecycleEvent === "target-window-miniaturized" &&
        this.ownerId === ownerId &&
        this.window &&
        !this.window.isDestroyed()
      ) {
        this.window.hide?.();
        this.hostVisible = false;
        return {
          available: true,
          visible: false,
          retained: true,
          ownerLease: this.ownerLease,
          targetWindowId: this.targetWindowId,
        };
      }
      return {
        available: true,
        visible: this.hostVisible,
        retained: true,
        ownerLease: this.ownerLease,
        reason:
          "Computer Use overlay retained the last trusted exact-window cursor state.",
      };
    }
    if (this.ownerId !== ownerId) {
      await this.destroyWindow();
      if (!this.ownsOperation(generation)) {
        return supersededOverlayResult();
      }
      this.ownerId = ownerId;
      this.ownerLease += 1;
    }
    if (this.targetWindowId !== null && this.targetWindowId !== targetWindowId) {
      await this.destroyWindow();
      if (!this.ownsOperation(generation)) {
        return supersededOverlayResult();
      }
    }
    const overlayWindow = this.ensureWindow();
    const readyPromise = this.readyPromise;
    try {
      const readyResult = await this.waitForOperation(operation, readyPromise);
      if (readyResult.cancelled) {
        return supersededOverlayResult();
      }
    } catch (error) {
      return this.handleOperationError(generation, overlayWindow, error);
    }
    if (!this.ownsOperation(generation, overlayWindow)) {
      return supersededOverlayResult();
    }
    if (overlayWindow.isDestroyed()) {
      return this.handleOperationError(
        generation,
        overlayWindow,
        new Error("Computer Use overlay window was destroyed while becoming ready."),
      );
    }
    if (typeof overlayWindow.moveAbove !== "function") {
      await this.destroy({ ownerId });
      return {
        available: false,
        visible: false,
        reason: "Computer Use overlay cannot bind to the resolved target window.",
      };
    }
    if (
      payload?.lifecycleEvent ===
        "AXWindowDeminiaturized" &&
      typeof this.settleWindowOrdering === "function"
    ) {
      try {
        overlayWindow.hide?.();
        this.hostVisible = false;
      } catch (error) {
        return this.handleOperationError(generation, overlayWindow, error);
      }
      try {
        const settlement = await this.waitForOperation(
          operation,
          this.settleWindowOrdering(),
        );
        if (settlement.cancelled) {
          return this.hasPublishedHost
            ? this.retainedHostResult(
                "Computer Use overlay retained a hidden host while exact-window restoration was cancelled.",
              )
            : supersededOverlayResult();
        }
        const targetSourceId = `window:${targetWindowId}:`;
        if (
          !Array.isArray(settlement.value) ||
          !settlement.value.some(
            (source) =>
              typeof source?.id === "string" &&
              source.id.startsWith(targetSourceId),
          )
        ) {
          if (!this.hasPublishedHost) {
            await this.destroy({ force: true });
            return {
              available: false,
              visible: false,
              reason:
                "Computer Use overlay could not publish because the restored target window is unavailable.",
            };
          }
          return {
            available: true,
            visible: false,
            retained: true,
            ownerLease: this.ownerLease,
            reason:
              "Computer Use overlay is hidden because the restored target window is not available.",
          };
        }
      } catch (error) {
        return this.handleOperationError(generation, overlayWindow, error);
      }
    }
    const overlayPayload = {
      agentCursor,
      bounds: targetBounds,
      durationMs: payload.durationMs ?? 0,
      pathSamples: Array.isArray(payload.pathSamples)
        ? payload.pathSamples
            .map(normalizeOverlayPoint)
            .filter(
              (point) => point && pointInOverlayBounds(point, targetBounds),
            )
        : [],
      status: payload.status ?? "active",
      targetBounds,
      targetWindowId,
      ownerLease: this.ownerLease,
      label: payload.label ?? null,
      visualProof: payload.visualProof ?? null,
      ownerId,
      generation,
    };
    try {
      const publishResult = await this.waitForOperation(
        operation,
        overlayWindow.webContents.executeJavaScript(
          `window.__stageComputerUseCursor(${JSON.stringify(overlayPayload)}, ${generation})`,
        ),
      );
      if (publishResult.cancelled) {
        if (this.hasPublishedHost && !this.hostVisible) {
          return this.retainedHostResult(
            "Computer Use overlay retained a hidden host after cursor staging was cancelled.",
          );
        }
        return supersededOverlayResult();
      }
      if (publishResult.value === false) {
        return supersededOverlayResult();
      }
    } catch (error) {
      return this.handleOperationError(generation, overlayWindow, error);
    }
    if (!this.ownsOperation(generation, overlayWindow)) {
      return supersededOverlayResult();
    }
    if (overlayWindow.isDestroyed()) {
      return this.handleOperationError(
        generation,
        overlayWindow,
        new Error("Computer Use overlay window was destroyed while publishing proof."),
      );
    }
    try {
      overlayWindow.hide?.();
      this.hostVisible = false;
    } catch (error) {
      return this.handleOperationError(generation, overlayWindow, error);
    }
    try {
      overlayWindow.setBounds(targetBounds);
      // Keep the overlay immediately above the resolved target window, not at a
      // global level. Any other window above the target therefore occludes it.
      // Do not expose the newly published renderer state until exact-window
      // ordering succeeds.
      overlayWindow.moveAbove(`window:${targetWindowId}:0`);
    } catch (error) {
      return this.handleOperationError(generation, overlayWindow, error, {
        visible: false,
      });
    }
    try {
      const commitResult = await this.waitForOperation(
        operation,
        overlayWindow.webContents.executeJavaScript(
          `window.__commitComputerUseCursor(${generation})`,
        ),
      );
      if (commitResult.cancelled) {
        return this.hasPublishedHost
          ? this.retainedHostResult(
              "Computer Use overlay retained a hidden host after cursor commit was cancelled.",
            )
          : supersededOverlayResult();
      }
      if (commitResult.value === false) {
        throw new Error(
          "Computer Use overlay renderer rejected a stale cursor commit.",
        );
      }
      if (!this.ownsOperation(generation, overlayWindow)) {
        return this.hasPublishedHost
          ? this.retainedHostResult(
              "Computer Use overlay retained a hidden host after cursor commit was superseded.",
            )
          : supersededOverlayResult();
      }
      if (typeof overlayWindow.showInactive === "function") {
        overlayWindow.showInactive();
      } else {
        overlayWindow.show();
      }
      this.hostVisible = true;
    } catch (error) {
      if (!overlayWindow.isDestroyed()) {
        try {
          overlayWindow.hide?.();
        } catch (hideError) {
          this.logger.warn?.(
            "Computer Use overlay failed to hide after an incomplete cursor commit",
            hideError,
          );
        }
      }
      return this.handleOperationError(generation, overlayWindow, error, {
        visible: false,
      });
    }
    this.targetWindowId = targetWindowId;
    this.restoreRegularActivationPolicy();
    const hostWindowId = overlayWindowIdentifier(overlayWindow);
    this.hasPublishedHost = true;
    return {
      available: true,
      visible: true,
      targetWindowId,
      ownerLease: this.ownerLease,
      hostProcessIdentifier: process.pid,
      ...(hostWindowId ? { hostWindowId } : {}),
    };
  }

  async destroy(options = {}) {
    const ownerId = options?.ownerId ?? null;
    const force = options?.force === true;
    const normalizedOwnerId = normalizeOwnerId(ownerId);
    const normalizedOwnerLease = parseOwnerLease(options);
    if (
      !force &&
      this.ownerId !== null &&
      (this.ownerId !== normalizedOwnerId ||
        (normalizedOwnerLease.present &&
          (!normalizedOwnerLease.valid ||
            normalizedOwnerLease.value !== this.ownerLease)))
    ) {
      return {
        available: true,
        visible: this.hostVisible,
        ignored: true,
        ownerId: this.ownerId,
        reason: "Computer Use overlay destroy was ignored because another session owns the host.",
      };
    }
    this.cancelActiveOperation();
    this.operationGeneration += 1;
    const restoredActivation = await this.destroyWindow();
    if (!restoredActivation) {
      this.restoreRegularActivationPolicy();
    }
    this.ownerId = null;
    return {
      available: true,
      visible: false,
      destroyed: true,
      ownerId: normalizedOwnerId,
      ownerLease: normalizedOwnerLease.valid
        ? normalizedOwnerLease.value
        : null,
    };
  }

  async destroyWindow() {
    const overlayWindow = this.window;
    const shouldRestoreActivation =
      overlayWindow !== null && !overlayWindow.isDestroyed();
    this.window = null;
    this.readyPromise = null;
    this.targetWindowId = null;
    this.hasPublishedHost = false;
    this.hostVisible = false;
    this.unsubscribeFromWorkspaceActivation();
    if (shouldRestoreActivation) {
      overlayWindow.close();
      this.restoreRegularActivationPolicy();
    }
    return shouldRestoreActivation;
  }

  acceptsOwnerLease(payload) {
    const ownerLease = parseOwnerLease(payload);
    return (
      !ownerLease.present ||
      (ownerLease.valid &&
        this.ownerId === normalizeOwnerId(payload?.ownerId) &&
        this.ownerLease === ownerLease.value)
    );
  }

  ownsOperation(generation, overlayWindow = null) {
    return (
      generation === this.operationGeneration &&
      (!overlayWindow || this.window === overlayWindow)
    );
  }

  beginOperation() {
    this.cancelActiveOperation();
    const generation = ++this.operationGeneration;
    let cancel;
    const cancellation = new Promise((resolve) => {
      cancel = resolve;
    });
    const operation = {
      generation,
      cancellation,
      cancel,
      cancelled: false,
    };
    this.activeOperation = operation;
    return operation;
  }

  cancelActiveOperation() {
    const operation = this.activeOperation;
    if (operation && !operation.cancelled) {
      operation.cancelled = true;
      operation.cancel();
    }
    this.activeOperation = null;
  }

  async waitForOperation(operation, promise) {
    let timeoutId = null;
    const timeout = new Promise((resolve) => {
      timeoutId = this.setTimeoutFn(
        () => resolve({ kind: "timeout" }),
        this.operationTimeoutMs,
      );
      timeoutId?.unref?.();
    });
    const outcome = await Promise.race([
      Promise.resolve(promise).then(
        (value) => ({ kind: "value", value }),
        (error) => ({ kind: "error", error }),
      ),
      operation.cancellation.then(() => ({ kind: "cancelled" })),
      timeout,
    ]);
    if (timeoutId !== null) {
      this.clearTimeoutFn(timeoutId);
    }
    if (outcome.kind === "timeout") {
      if (this.activeOperation === operation) {
        operation.cancelled = true;
        operation.cancel();
        this.activeOperation = null;
        this.operationGeneration += 1;
        if (!this.hasPublishedHost) {
          await this.destroyWindow();
          this.ownerId = null;
        }
      }
      return { cancelled: true };
    }
    if (outcome.kind === "cancelled") {
      return { cancelled: true };
    }
    if (outcome.kind === "error") {
      throw outcome.error;
    }
    return { cancelled: false, value: outcome.value };
  }

  async handleOperationError(
    generation,
    overlayWindow,
    error,
    { visible = this.hostVisible } = {},
  ) {
    if (!this.ownsOperation(generation, overlayWindow)) {
      return supersededOverlayResult();
    }
    if (this.hasPublishedHost) {
      this.logger.warn?.(
        "Computer Use overlay retained its last trusted host after an update failure",
        error,
      );
      return {
        available: false,
        visible,
        retained: true,
        ownerId: this.ownerId,
        ownerLease: this.ownerLease,
        targetWindowId: this.targetWindowId,
        reason: error instanceof Error ? error.message : String(error),
      };
    }
    await this.destroy({ force: true });
    throw error;
  }

  retainedHostResult(reason) {
    return {
      available: true,
      visible: this.hostVisible,
      retained: true,
      ownerId: this.ownerId,
      ownerLease: this.ownerLease,
      targetWindowId: this.targetWindowId,
      reason,
    };
  }

  ensureWindow() {
    if (this.window && !this.window.isDestroyed()) {
      return this.window;
    }
    this.window = null;
    this.readyPromise = null;
    this.targetWindowId = null;
    this.hasPublishedHost = false;
    this.hostVisible = false;
    let overlayWindow = null;
    try {
      if (!this.BrowserWindow) {
        throw new Error("Computer Use overlay requires Electron BrowserWindow");
      }
      overlayWindow = new this.BrowserWindow({
        frame: false,
        transparent: true,
        resizable: false,
        movable: false,
        focusable: false,
        skipTaskbar: true,
        show: false,
        hasShadow: false,
        fullscreenable: false,
        webPreferences: {
          contextIsolation: true,
          nodeIntegration: false,
        },
      });
      this.window = overlayWindow;
      overlayWindow.setIgnoreMouseEvents(true);
      this.restoreRegularActivationPolicy();
      this.subscribeToWorkspaceActivation();
      this.readyPromise = Promise.resolve(
        overlayWindow.loadURL(
          `data:text/html;charset=utf-8,${encodeURIComponent(OVERLAY_HTML)}`,
        ),
      ).catch((error) => {
        this.logger.warn?.("Computer Use overlay failed to load", error);
        throw error;
      });
      return overlayWindow;
    } catch (error) {
      if (this.window === overlayWindow) {
        this.window = null;
        this.readyPromise = null;
        this.targetWindowId = null;
        this.unsubscribeFromWorkspaceActivation();
      }
      try {
        if (overlayWindow && !overlayWindow.isDestroyed()) {
          overlayWindow.close();
        }
      } catch (closeError) {
        this.logger.warn?.(
          "Computer Use overlay failed to close after initialization error",
          closeError,
        );
      }
      this.restoreRegularActivationPolicy();
      throw error;
    }
  }

  moveAboveTargetWindow(
    overlayWindow = this.window,
    targetWindowId = this.targetWindowId,
  ) {
    if (
      !overlayWindow ||
      overlayWindow !== this.window ||
      overlayWindow.isDestroyed() ||
      !targetWindowId ||
      targetWindowId !== this.targetWindowId
    ) {
      return false;
    }
    overlayWindow.moveAbove(`window:${targetWindowId}:0`);
    return true;
  }

  subscribeToWorkspaceActivation() {
    if (
      this.workspaceActivationSubscriptionId !== null ||
      typeof this.systemPreferences?.subscribeWorkspaceNotification !==
        "function"
    ) {
      return;
    }
    const subscriptionToken = {};
    this.workspaceActivationSubscriptionToken = subscriptionToken;
    try {
      this.workspaceActivationSubscriptionId =
        this.systemPreferences.subscribeWorkspaceNotification(
          "NSWorkspaceDidActivateApplicationNotification",
          () => {
            if (
              this.workspaceActivationSubscriptionToken !== subscriptionToken
            ) {
              return;
            }
            const overlayWindow = this.window;
            const targetWindowId = this.targetWindowId;
            if (!overlayWindow || !targetWindowId) {
              return;
            }
            try {
              this.moveAboveTargetWindow(overlayWindow, targetWindowId);
              this.scheduleWorkspaceActivationRebind(
                subscriptionToken,
                overlayWindow,
                targetWindowId,
              );
            } catch (error) {
              this.logger.warn?.(
                "Computer Use overlay failed to rebind after workspace activation",
                error,
              );
              if (
                this.window === overlayWindow &&
                this.targetWindowId === targetWindowId
              ) {
                // Keep the current host; transient workspace activation
                // failures are recoverable on the next activation/update.
              }
            }
          },
        );
    } catch (error) {
      if (this.workspaceActivationSubscriptionToken === subscriptionToken) {
        this.workspaceActivationSubscriptionToken = null;
      }
      throw error;
    }
  }

  unsubscribeFromWorkspaceActivation() {
    this.cancelWorkspaceActivationRebind();
    const subscriptionId = this.workspaceActivationSubscriptionId;
    this.workspaceActivationSubscriptionId = null;
    this.workspaceActivationSubscriptionToken = null;
    if (
      subscriptionId === null ||
      typeof this.systemPreferences?.unsubscribeWorkspaceNotification !==
        "function"
    ) {
      return;
    }
    try {
      this.systemPreferences.unsubscribeWorkspaceNotification(subscriptionId);
    } catch (error) {
      this.logger.warn?.(
        "Computer Use overlay failed to unsubscribe from workspace activation",
        error,
      );
    }
  }

  scheduleWorkspaceActivationRebind(
    subscriptionToken,
    overlayWindow,
    targetWindowId,
  ) {
    this.cancelWorkspaceActivationRebind();
    if (typeof this.settleWindowOrdering !== "function") {
      return;
    }
    const task = {
      cancelled: false,
      timeoutId: null,
    };
    this.workspaceActivationRebindTask = task;
    const settlement = Promise.resolve().then(() =>
      this.settleWindowOrdering(),
    );
    const timeout = new Promise((_, reject) => {
      task.timeoutId = this.setTimeoutFn(
        () =>
          reject(
            new Error(
              "Computer Use overlay window-order confirmation timed out.",
            ),
          ),
        this.operationTimeoutMs,
      );
      task.timeoutId?.unref?.();
    });
    void Promise.race([settlement, timeout])
      .then((sources) => {
        if (task.cancelled) {
          return;
        }
        if (task.timeoutId !== null) {
          this.clearTimeoutFn(task.timeoutId);
          task.timeoutId = null;
        }
        if (this.workspaceActivationRebindTask === task) {
          this.workspaceActivationRebindTask = null;
        }
        if (
          this.workspaceActivationSubscriptionToken !== subscriptionToken ||
          this.window !== overlayWindow ||
          this.targetWindowId !== targetWindowId ||
          overlayWindow.isDestroyed()
        ) {
          return;
        }
        const targetSourceId = `window:${targetWindowId}:`;
        if (
          !Array.isArray(sources) ||
          !sources.some(
            (source) =>
              typeof source?.id === "string" &&
              source.id.startsWith(targetSourceId),
          )
        ) {
          return;
        }
        try {
          this.moveAboveTargetWindow(overlayWindow, targetWindowId);
        } catch (error) {
          this.logger.warn?.(
            "Computer Use overlay failed to confirm its binding after workspace activation",
            error,
          );
          if (
            this.window === overlayWindow &&
            this.targetWindowId === targetWindowId
          ) {
            return;
          }
        }
      })
      .catch((error) => {
        if (task.cancelled) {
          return;
        }
        if (task.timeoutId !== null) {
          this.clearTimeoutFn(task.timeoutId);
          task.timeoutId = null;
        }
        if (this.workspaceActivationRebindTask === task) {
          this.workspaceActivationRebindTask = null;
        }
        this.logger.warn?.(
          "Computer Use overlay could not confirm window ordering after workspace activation",
          error,
        );
        if (
          this.window === overlayWindow &&
          this.targetWindowId === targetWindowId
        ) {
          return;
        }
      });
  }

  cancelWorkspaceActivationRebind() {
    if (this.workspaceActivationRebindTask === null) {
      return;
    }
    const task = this.workspaceActivationRebindTask;
    task.cancelled = true;
    if (task.timeoutId !== null) {
      this.clearTimeoutFn(task.timeoutId);
      task.timeoutId = null;
    }
    this.workspaceActivationRebindTask = null;
  }

  restoreRegularActivationPolicy() {
    if (this.restoreActivationPolicy) {
      restoreRegularActivationPolicy(this.hostApp);
    }
  }
}

function normalizeOverlayBounds(value) {
  const x = Number(value?.x);
  const y = Number(value?.y);
  const width = Number(value?.width);
  const height = Number(value?.height);
  if (
    ![x, y, width, height].every(Number.isFinite) ||
    width <= 0 ||
    height <= 0
  ) {
    return null;
  }
  return { x, y, width, height };
}

function normalizeTargetWindowId(value) {
  const parsed = Number(value);
  return Number.isSafeInteger(parsed) && parsed > 0 ? parsed : null;
}

function overlayWindowIdentifier(window) {
  if (!window || typeof window.getMediaSourceId !== "function") {
    return null;
  }
  const match = /^window:(\d+):/.exec(window.getMediaSourceId());
  if (!match) {
    return null;
  }
  const identifier = Number(match[1]);
  return Number.isSafeInteger(identifier) && identifier > 0
    ? identifier
    : null;
}

function normalizeOwnerId(value) {
  return typeof value === "string" && value.length > 0 ? value : "legacy";
}

function parseOwnerLease(payload) {
  if (
    !payload ||
    !Object.prototype.hasOwnProperty.call(payload, "ownerLease")
  ) {
    return { present: false, valid: false, value: null };
  }
  const value = payload.ownerLease;
  const valid =
    typeof value === "number" && Number.isSafeInteger(value) && value > 0;
  return { present: true, valid, value: valid ? value : null };
}

function normalizeOverlayPoint(value) {
  const x = Number(value?.x);
  const y = Number(value?.y);
  return Number.isFinite(x) && Number.isFinite(y) ? { x, y } : null;
}

function pointInOverlayBounds(point, bounds) {
  return (
    point.x >= bounds.x &&
    point.x <= bounds.x + bounds.width &&
    point.y >= bounds.y &&
    point.y <= bounds.y + bounds.height
  );
}

function errorMessage(error) {
  return error instanceof Error ? error.message : String(error);
}

function supersededOverlayResult() {
  return {
    available: true,
    visible: false,
    superseded: true,
    ignored: true,
    reason: "Computer Use overlay update was superseded by newer target state.",
  };
}

function restoreRegularActivationPolicy(hostApp) {
  if (!hostApp) {
    return;
  }
  try {
    hostApp.setActivationPolicy?.("regular");
  } catch {}
  try {
    const result = hostApp.dock?.show?.();
    if (result && typeof result.catch === "function") {
      result.catch(() => {});
    }
  } catch {}
}

module.exports = {
  OVERLAY_HTML,
  createComputerUseOverlayController,
  restoreRegularActivationPolicy,
};
