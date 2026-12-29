const path = require("node:path");
const nodeFs = require("node:fs");
const fs = require("node:fs/promises");
const { createRendererOutputCapture } = require("./rendererOutputCapture.cjs");
const http = require("node:http");
const { randomUUID } = require("node:crypto");
const { errorMessage } = require("./errorMessage.cjs");
const { createBrowserMcpServer } = require("./browserMcpServer.cjs");
const { createMcpThreadTokenStore } = require("./mcpThreadTokens.cjs");
const { agentRpcTimeoutOptions } = require("./agentRpcTimeouts.cjs");
const { createBrowserMcpTools } = require("./browserMcpTools.cjs");
const { createUserInputBroker } = require("./userInputRequest.cjs");
const { createBrowserPanelPersistence, restoreBrowserPanelTabs } = require("./browserPanelPersistence.cjs");
const { createBrowserMcpLocalFiles } = require("./browserMcpLocalFiles.cjs");
const { createModelCacheWatcher } = require("./modelCacheWatch.cjs");
const { delay } = require("./delay.cjs");
const { pathToFileURL } = require("node:url");
const { normalizeThreadCacheUsage } = require("./cacheUsage.cjs");
const {
  ProjectTaskStore,
  normalizeProjectPath,
} = require("./projectTaskStore.cjs");
const { InterAgentStore } = require("./interAgentStore.cjs");
const { registerThreadIdentity } = require("./threadIdentity.cjs");
const { createRootAgentPathGate } = require("./rootAgentPathGate.cjs");
const {
  archiveThreadIdentityCleanup,
  deleteAgentIdentityCleanup,
} = require("./archiveIdentity.cjs");
const { ScheduleStore } = require("./scheduleStore.cjs");
const {
  recomputeNextFire,
  scheduleTriggerText,
} = require("./scheduleSpec.cjs");
const { previewWorkspaceResource, readBoundedResourceText } = require("./workspaceResourcePreview.cjs");
const { createWorkspaceConfigTransport } = require("./workspaceConfigTransport.cjs");
const {
  app,
  BaseWindow,
  dialog,
  ipcMain: electronIpcMain,
  Menu,
  net,
  Notification,
  protocol,
  session,
  shell,
  systemPreferences,
  webContents: electronWebContents,
  WebContentsView,
} = require("electron");
const { resolveMorpheusHome } = require("./morpheusHome.cjs");
const {
  configurePayloadDiagnostics,
  writeMainDiagnostic,
  writePayloadLifecycle,
} = require("./payloadStderrCapture.cjs");
// Packaged payloads have no terminal (fd 1/2 -> /dev/null), so app-server
// stderr and key Electron diagnostics are mirrored to bounded files under
// $MORPHEUS_HOME before anything else can fail.
const payloadDiagnostics = configurePayloadDiagnostics(resolveMorpheusHome());
writePayloadLifecycle("payload_main_loaded", {
  pid: process.pid,
  releaseId: process.env.RUNTIME_CAPSULE_RELEASE_ID ?? null,
});
// Fatal shutdown may briefly await evidence/child cleanup. Do not admit new
// renderer work during that bounded interval; use the existing fatal latch.
const ipcMain = {
  handle(channel, handler) {
    electronIpcMain.handle(channel, (...args) => {
      if (fatalPayloadExitRequested) throw new Error("Electron Main is terminating");
      return handler(...args);
    });
  },
  on(channel, handler) {
    electronIpcMain.on(channel, (...args) => {
      if (!fatalPayloadExitRequested) handler(...args);
    });
  },
};
const {
  adaptApplicationMenu,
  applicationWindowForEvent,
  compositionForWindow,
  createApplicationWindow,
  rootContentsForWindow,
} = require("./applicationWindow.cjs");
const {
  AppServerClient,
  findPackagedComputerUseHelper,
  materializeCurrentComputerUseHelperApp,
} = require("./appServerClient.cjs");
const { createCloudProvider } = require("./cloud/provider.cjs");
const { RemoteAppServerClient } = require("./remoteAppServerClient.cjs");
const { createRemoteThreadRegistry } = require("./remoteThreadRegistry.cjs");
const { createThreadTransportRouter } = require("./threadTransport.cjs");
const { createAcpProviderCatalog } = require("./acp/acpProviders.cjs");
const { createAcpThreadService } = require("./acp/acpThreadService.cjs");
const { applyAcpThreadRunConfig } = require("./acp/acpRunConfig.cjs");
const {
  createTerminalTransportRouter,
  terminalNotificationBelongsToPanel,
} = require("./terminalTransport.cjs");
const {
  buildRemoteNotificationEnvelope,
  buildRemoteServerRequestEnvelope,
} = require("./remoteRouting.cjs");
const {
  createComputerUseHttpSupervisor,
} = require("./computerUseHttpSupervisor.cjs");
const {
  createComputerUseHttpProxy,
  idleTimeoutMsFromEnvironment,
  isComputerUseDisabled,
} = require("./computerUseHttpProxy.cjs");
const {
  browserNavigationDecision,
  browserNavigationEventDecision,
  browserNavigationEventTarget,
  browserPopupTargetAllowed,
  normalizeBrowserDebugTarget,
  normalizeBrowserTarget,
} = require("./browserPanelSecurity.cjs");
const {
  normalizeThreadReadResponse,
} = require("./threadReadResponse.cjs");
const {
  normalizeRunConfig,
  threadRunConfigFromNotification,
  buildThreadRunConfigUpdatedNotification,
} = require("./runConfigNotification.cjs");
const {
  browserPanelWebPreferences,
  browserSessionPartition,
} = require("./browserPanelConfig.cjs");
const {
  BROWSER_ANNOTATION_RENDERER_EVENT_CHANNEL,
  BROWSER_PAGE_ANNOTATION_COMMAND_CHANNEL,
  BROWSER_PAGE_ANNOTATION_EVENT_CHANNEL,
  BROWSER_PAGE_ANNOTATION_VERSION,
  createBrowserPageAnnotationCommand,
  createBrowserPageAnnotationSelectionCommand,
  resolveBrowserPageAnnotationEvent,
} = require("./browserPageAnnotation.cjs");
const { normalizeUiLocale, updateBrowserUiLocale } = require("./browserUiLocale.cjs");
const {
  createBrowserPanelDevToolsController,
} = require("./browserPanelDevTools.cjs");
const {
  browserPanelLoadErrorMessage,
  browserPanelNavigationTimeoutMessage,
  isEmptyBrowserPanelNavigationUrl,
  shouldAcceptBrowserPanelCommittedNavigation,
  shouldCompleteBrowserPanelStoppedNavigation,
  shouldCompleteBrowserPanelTimedOutNavigation,
  shouldCompleteRejectedBrowserPanelNavigation,
  shouldDeferBrowserPanelFailure: shouldDeferBrowserPanelLoadFailureState,
  shouldExposeBrowserPanelLoading,
  shouldStopBrowserPanelLoadBeforeNavigation,
  waitForBrowserPanelNavigationResult,
} = require("./browserPanelNavigationState.cjs");
const {
  browserPanelBoundsAreVisible,
  normalizeBrowserBoundsUpdate,
} = require("./browserPanelBounds.cjs");
const {
  DEFAULT_BROWSER_SURFACE_ID,
  browserBoundsFromPayload,
  browserPanelBoundsForSurface,
  browserPanelTabOwnerSurfaceIds,
  browserSurfaceIdForVisibleAction,
  browserSurfaceIdFromPayload,
  browserTabIdFromPayload,
  browserTargetFromPayload,
  createBrowserPanelSurfaceState,
  forgetBrowserPanelAttachedSurface,
  forgetBrowserPanelTabFromSurfaces,
  hideAllBrowserPanelSurfaces,
  hideBrowserPanelSurface,
  openBrowserPanelDevToolsForSurface,
  rememberBrowserPanelAttachedTab,
  showBrowserPanelSurface,
} = require("./browserPanelSurface.cjs");
const {
  allowBrowserPanelPermission,
  allowDefaultSessionPermission,
  configurePermissionHandlers,
} = require("./permissionHandlers.cjs");
const {
  closeBrowserPanelTabLifecycle,
  createBrowserPanelTabLifecycle,
  createBrowserPanelTabWithNavigation,
  isBrowserPanelTabAlreadyAttached,
  shouldAttachBrowserPanelView,
  shouldDetachAttachedBrowserPanelView,
} = require("./browserPanelTabs.cjs");
const {
  isLocalLinkTarget,
  localFilePathFromTarget,
  parseLocalFileTarget,
} = require("./fileTargets.cjs");
const { selectLocalFileWithDialog } = require("./localFileDialog.cjs");
const {
  localFileDisplayPath,
  localFilePreviewBase,
} = require("./localFileFallback.cjs");
const {
  buildPdfPreview,
  createPdfPreviewTargetRegistry,
  FILE_PREVIEW_PROTOCOL,
} = require("./localFilePreview.cjs");
const {
  createLocalHtmlDocumentRegistry,
  isOutsideProjectRootError,
  persistedProjectRoot,
  resolveLocalHtmlDocument,
  sameLocalHtmlDocumentTarget,
} = require("./localHtmlDocument.cjs");
const { readMarkdownImage } = require("./localMarkdownImage.cjs");
const {
  createReviewImageAssetRegistry,
  normalizeReviewImageRequest,
  resolveTrustedReviewImage,
  REVIEW_IMAGE_GUEST_COMMAND_CHANNEL,
  REVIEW_IMAGE_GUEST_EVENT_CHANNEL,
  REVIEW_IMAGE_HOST_EVENT_CHANNEL,
  REVIEW_IMAGE_VERSION,
} = require("./reviewImagePreview.cjs");
const { writeLocalFileTarget } = require("./localFileWrite.cjs");
const {
  createBackendDirectoryWatchManager,
  createLocalDirectoryWatchCoordinator,
  nextDirectoryWatchConnectedState,
  shouldReconnectDirectoryWatches,
} = require("./localDirectoryWatch.cjs");
const {
  isSameOrDescendantDirectory,
  listLocalDirectory: listLocalDirectoryViaAppServer,
  resolveLocalDirectoryPath: resolveLocalDirectoryPathViaAppServer,
} = require("./localDirectoryListing.cjs");
const { languageForFilePath } = require("./filePreviewLanguages.cjs");
const {
  configureGitPanelTransport,
  readGitCommitFileDiff,
  readGitCommitFiles,
  readGitFileDiff,
  readGitSnapshot,
} = require("./gitPanel.cjs");
const { LspManager } = require("./lsp/manager.cjs");
const {
  normalizeThreadLifecycleStatus,
} = require("./threadLifecycleStatus.cjs");
const { normalizeThreadSnapshot } = require("./threadSnapshots.cjs");
const {
  buildChatCompatCwd,
  buildCreateThreadStartParams,
  buildThreadListParams,
} = require("./threadConfig.cjs");
const {
  listThreads: listAllThreads,
} = require("./threadList.cjs");
const {
  ensureSelfProjectSync,
  readSelfProjectWorkspaceSync,
  recordSystemSelfThreadIdSync,
} = require("./selfProject.cjs");
const {
  ensureSelfProjectThread,
  sendSelfCommandToThread,
} = require("./selfProjectThread.cjs");
const {
  buildThreadInputRequest,
} = require("./sendMessageRequest.cjs");
const {
  applyThreadRuntimeOverlay,
  mergeRuntimeOverride,
  resolveRuntimeForResume,
} = require("./turnStart.cjs");
const {
  ensureDefaultWorkspace,
  isPackagedApp,
  resolveDefaultWorkspace,
} = require("./workspace.cjs");
const { showSystemNotification } = require("./systemNotification.cjs");
const {
  createAppRelaunchAdapter,
  createRendererCrashRecoveryController,
  createRendererRecoveryBudget,
  rendererCrashRecoveryHtml,
} = require("./appLifecycle.cjs");
const { createAppServerSupervisor } = require("./appServerSupervisor.cjs");
const {
  createThreadAutoResumeCoordinator,
} = require("./threadAutoResume.cjs");
const {
  createBootstrapRuntimeRecovery,
  createBootstrapRecoveryLogger,
  recordBootstrapRecovery,
} = require("./bootstrapRuntimeRecovery.cjs");
const { resolveInitialThreadName } = require("./threadCreateName.cjs");
const { createRuntimeLauncher } = require("./runtimeLauncher.cjs");
const { createClientUpdateService } = require("./clientUpdateFeed.cjs");
const { writePayloadFailureEvidence } = require("./runtimeLaunchState.cjs");
const { applyRemoteDebuggingConfig } = require("./remoteDebugging.cjs");
const { startRemoteDebuggingProxy } = require("./remoteDebuggingProxy.cjs");
const {
  activeUserResumeTokens,
  addUserTerminal,
  appendTerminalOutput,
  applyCommandOutputCacheToDescriptor,
  closeTerminalTab,
  createTerminalRefreshScheduler,
  commandFocusDescriptorForTerminalFocus,
  focusCommandTerminal,
  createTerminalPanelState,
  liveCommandSessionForTerminalFocus,
  markRunningTerminalsLost,
  markTerminalTabsLostForThread,
  markTerminalExited,
  mergeTerminalSessions,
  pruneInactiveUserResumeTokens,
  pruneLostUserResumeTokens,
  isTerminalSessionDetached,
  isTerminalRelevantNotification,
  setTerminalTabSize,
  selectTerminalTab,
  terminalPanelSnapshot,
  terminalTabMetadata,
  terminalTabNeedsLiveSessionRefresh,
  terminalTabsNeedLiveSessionRefresh,
  terminalTabSupports,
  terminalSessionKey,
} = require("./terminalPanel.cjs");
const { createTerminalPanelBuckets } = require("./terminalPanelBuckets.cjs");
const {
  MAX_PENDING_TERMINAL_NOTIFICATIONS,
  CLOSED_CONNECTION_ERROR,
  normalizeTerminalSize,
  candidateProcessIdIsPlaceholder,
  terminalControlThreadId,
  terminalControlTarget,
  cacheTerminalNotification,
  terminalNotificationNeedsFallbackRefresh,
} = require("./terminalShellShared.cjs");
const { createPayloadLaunchGuard } = require("./payloadLaunch.cjs");

const rendererMode = process.env.ROOT_WORKER_RENDERER_MODE ?? "built";
const isDev = rendererMode === "dev";
let resolvePayloadStartupReady;
const payloadStartupReady = new Promise((resolve) => {
  resolvePayloadStartupReady = resolve;
});
const payloadLaunchGuard = createPayloadLaunchGuard({
  app,
  env: process.env,
  onActivate: () => requestPayloadWindowActivation(),
  logger: console,
});
const payloadLaunchClaim = payloadLaunchGuard.claimLaunch();
if (!payloadLaunchClaim.ok) {
  console.error(
    "[prototype] rejected unmanaged packaged payload launch",
    JSON.stringify({ reason: payloadLaunchClaim.reason }),
  );
  app.exit(payloadLaunchClaim.exitCode);
}
const computerUseHelperMaterialization =
  materializeCurrentComputerUseHelperApp();
const packagedComputerUseHelper = findPackagedComputerUseHelper({
  ignoreStableComputerUseHelperApp:
    computerUseHelperMaterialization.status === "failed",
});
// `MORPHEUS_COMPUTER_USE_DISABLED=1` disables the feature end to end: no
// helper supervision, no proxy, and app-server drops the MCP server.
const computerUseHttpSupervisor =
  !isComputerUseDisabled() && packagedComputerUseHelper?.executablePath
  ? createComputerUseHttpSupervisor({
      executablePath: packagedComputerUseHelper.executablePath,
      logger: {
        error: (...args) => {
          writeMainDiagnostic(...args);
          console.error(...args);
        },
        warn: (...args) => {
          writeMainDiagnostic(...args);
          console.warn(...args);
        },
      },
    })
  : null;
// The app-server is configured once at spawn with a URL and token, but the
// helper is started on demand and released when idle. This proxy is the stable
// endpoint it points at; it owns only supervision state (start on first
// request, stop after the idle window).
const computerUseHttpProxy = computerUseHttpSupervisor
  ? createComputerUseHttpProxy({
      supervisor: computerUseHttpSupervisor,
      idleTimeoutMs: idleTimeoutMsFromEnvironment(process.env),
      logger: console,
    })
  : null;
let directChildrenStop = null;
let appServerResumeInFlight = null;
let remoteDebuggingProxy = null;
// Overall bound for proving every direct child stopped. Each step is bounded
// on its own, but a hung listener close (or a future step without a timeout)
// must never wedge quit / restart exit forever.
let directChildrenStopDeadlineMs = 25_000;
function stopRootWorkerDirectChildren(reason) {
  freezeBrowserNavigationForQuit();
  // Fatal, quit and update exits share the current attempt. A failed normal
  // quit may be retried after its caller restores normal operation.
  directChildrenStop ??= stopRootWorkerDirectChildrenOnce(reason).catch(error => {
    if (!fatalPayloadExitRequested) directChildrenStop = null;
    throw error;
  });
  return directChildrenStop;
}
async function stopRootWorkerDirectChildrenOnce(reason) {
  const deadlineMs =
    typeof directChildrenStopDeadlineMs === "number" &&
    Number.isFinite(directChildrenStopDeadlineMs) &&
    directChildrenStopDeadlineMs > 0
      ? directChildrenStopDeadlineMs
      : 25_000;
  let deadlineTimer = null;
  const deadline = new Promise((resolve) => {
    deadlineTimer = setTimeout(() => {
      console.error(
        "[prototype] direct child shutdown deadline passed; exiting anyway",
        JSON.stringify({ reason, deadlineMs }),
      );
      resolve({
        appServer: { ok: false, timedOut: true },
        computerUse: { stopped: false, timedOut: true },
        timedOut: true,
      });
    }, deadlineMs);
    deadlineTimer.unref?.();
  });
  const stop = (async () => {
    // Close the proxy listener first: once it is gone no late MCP request can
    // re-start the helper between the two stops.
    await computerUseHttpProxy?.stop();
    const computerUseStop =
      (await computerUseHttpSupervisor?.stop()) ??
      { stopped: true, pid: null };
    if (computerUseStop.stopped !== true) {
      const error = new Error(
        computerUseStop.reason ??
          "Computer Use helper direct child exit could not be proven",
      );
      error.code = "computer-use-helper-exit-unproven";
      throw error;
    }
    // Stop the app-server only after the helper is proven stopped. A helper
    // shutdown failure then leaves the app-server connected instead of leaving
    // the app running without a backend.
    const appServerStop = appServerClient.status.connected
      ? await appServerClient.stop(reason)
      : { ok: true };
    if (appServerStop?.ok === false) {
      const error = new Error(
        appServerStop.reason ?? "app-server direct child exit could not be proven",
      );
      error.code = "app-server-exit-unproven";
      throw error;
    }
    await (typeof acpThreadService !== "undefined"
      ? acpThreadService?.closeAll?.(reason)
      : null);
    // Remote app-server sockets are not child processes; close them before the
    // process exits so sandbox connections are released promptly.
    await remoteThreadRegistry.closeAll(reason);
    await browserMcpServer.stop();
    return { appServer: appServerStop, computerUse: computerUseStop };
  })();
  try {
    return await Promise.race([stop, deadline]);
  } finally {
    clearTimeout(deadlineTimer);
  }
}

async function exitPayloadAfterOwnedChildrenStopped(code, reason) {
  freezeBrowserNavigationForQuit();
  writePayloadLifecycle("payload_exit", {
    code,
    reason: reason ?? null,
    pid: process.pid,
    releaseId: process.env.RUNTIME_CAPSULE_RELEASE_ID ?? null,
    appServerPid: appServerClient?.status?.pid ?? null,
  });
  try {
    await stopRootWorkerDirectChildren(reason);
    closeProjectTaskStoreForQuit();
    modelCacheWatcher.close();
    app.exit(code);
    return true;
  } catch (error) {
    writePayloadLifecycle("payload_exit_blocked", {
      code,
      reason: reason ?? null,
      error: errorMessage(error),
    });
    writeMainDiagnostic(
      "[prototype] payload exit blocked by direct child shutdown",
      JSON.stringify({
        code,
        reason,
        error: errorMessage(error),
      }),
    );
    console.error(
      "[prototype] payload exit blocked by direct child shutdown",
      JSON.stringify({
        code,
        reason,
        error: errorMessage(error),
      }),
    );
    throw error;
  }
}
const appServerClient = new AppServerClient({
  autoStart: false,
  // Packaged payloads have no terminal: mirror the app-server's stderr
  // (Rust panics included) into the bounded diagnostics log.
  onStderr: (chunk, { pid } = {}) =>
    payloadDiagnostics.stderr(chunk, { label: "app-server", pid }),
});
// Cloud threads live on sandbox app-servers reached over one authenticated
// WebSocket each. The control service mints a short-lived ticket per connect;
// this process owns the session cookie and the per-thread connections. The
// local stdio client above stays the transport for every other thread.
const cloudProvider = createCloudProvider({
  openExternal: (url) => shell.openExternal(url),
});
const cloudAuth = cloudProvider.auth;
let cloudAuthLastStatus = null;
let cloudRefreshTimer = null;
let cloudRefreshPromise = null;
let cloudUnauthorizedRefreshPromise = null;

function cloudAuthSnapshot() {
  const session = cloudAuth.session();
  return {
    loggedIn: Boolean(session.ok),
    username: session.ok ? session.username : null,
  };
}

function broadcastCloudAuthChanged() {
  const snapshot = cloudAuthSnapshot();
  const previous = cloudAuthLastStatus;
  cloudAuthLastStatus = snapshot;
  if (
    previous &&
    previous.loggedIn === snapshot.loggedIn &&
    previous.username === snapshot.username
  ) {
    return;
  }
  broadcast("codex:cloudAuthChanged", snapshot);
}

function scheduleCloudSessionRefresh(delayMs = 60_000) {
  if (cloudRefreshTimer) {
    clearTimeout(cloudRefreshTimer);
  }
  if (typeof cloudAuth.ensureSession !== "function") {
    return;
  }
  const current = cloudAuth.session();
  if (!current.ok) {
    return;
  }
  const delay =
    typeof cloudAuth.nextRefreshDelayMs === "function"
      ? cloudAuth.nextRefreshDelayMs(current)
      : delayMs;
  cloudRefreshTimer = setTimeout(() => {
    cloudRefreshTimer = null;
    void runCloudSessionRefresh();
  }, Math.max(1_000, Number(delay) || delayMs));
  cloudRefreshTimer.unref?.();
}

async function runCloudSessionRefresh() {
  if (typeof cloudAuth.ensureSession !== "function") {
    return cloudAuthSnapshot();
  }
  if (cloudRefreshPromise) {
    return cloudRefreshPromise;
  }
  const pending = (async () => {
    try {
      await cloudAuth.ensureSession();
    } catch {
      // The status snapshot below still reports signed-out on failure.
    }
    broadcastCloudAuthChanged();
    const snapshot = cloudAuthSnapshot();
    if (snapshot.loggedIn) {
      scheduleCloudSessionRefresh();
    }
    return snapshot;
  })().finally(() => {
    if (cloudRefreshPromise === pending) {
      cloudRefreshPromise = null;
    }
  });
  cloudRefreshPromise = pending;
  return pending;
}

// A remote WebSocket can reject the session before its local expiry, so an
// unauthorized close must force one refresh attempt instead of trusting
// ensureSession's local expiry check. A rejected refresh marks authInvalidated
// in cloudAuth and the broadcast flips the renderer to signed-out immediately.
async function refreshCloudSessionAfterUnauthorized() {
  if (cloudUnauthorizedRefreshPromise) {
    return cloudUnauthorizedRefreshPromise;
  }
  const pending = (async () => {
    try {
      if (typeof cloudAuth.refresh === "function") {
        await cloudAuth.refresh();
      } else if (typeof cloudAuth.ensureSession === "function") {
        await cloudAuth.ensureSession();
      }
    } catch {
      // The snapshot below still reports the resulting auth state.
    }
    broadcastCloudAuthChanged();
    const snapshot = cloudAuthSnapshot();
    if (snapshot.loggedIn) {
      scheduleCloudSessionRefresh();
    }
    return snapshot;
  })().finally(() => {
    if (cloudUnauthorizedRefreshPromise === pending) {
      cloudUnauthorizedRefreshPromise = null;
    }
  });
  cloudUnauthorizedRefreshPromise = pending;
  return pending;
}

const acpProviderCatalog = createAcpProviderCatalog();
const remoteThreadRegistry = createRemoteThreadRegistry({
  connectTicket: cloudProvider.connectTicket,
  createClient: (options) => new RemoteAppServerClient(options),
  onNotification: (threadId, notification) => {
    routeRemoteNotification(threadId, notification);
  },
  onRequest: (threadId, request) => {
    routeRemoteServerRequest(threadId, request);
  },
  onStatus: (threadId, status) => {
    if (status?.connected) {
      threadTransport.rememberRemoteThread(threadId);
    }
    broadcast("codex:notification", {
      method: "cloud/threadConnection/changed",
      params: {
        threadId,
        connected: Boolean(status?.connected),
        reason: typeof status?.reason === "string" ? status.reason : null,
      },
    });
    handleRemoteTerminalConnectionChange(threadId, Boolean(status?.connected));
  },
  onExit: (threadId, facts) => {
    const unauthorized =
      facts?.code === 4401 ||
      facts?.code === 1008 ||
      facts?.reason === "unauthorized";
    broadcast("codex:notification", {
      method: "cloud/threadConnection/changed",
      params: {
        threadId,
        connected: false,
        reason: unauthorized
          ? "unauthorized"
          : typeof facts?.reason === "string"
            ? facts.reason
            : null,
      },
    });
    handleRemoteTerminalConnectionChange(threadId, false);
    if (unauthorized) {
      void refreshCloudSessionAfterUnauthorized().catch(() => {});
    }
  },
});
let acpThreadService = null;
const threadTransport = createThreadTransportRouter({
  localClient: appServerClient,
  registry: remoteThreadRegistry,
  acpService: () => acpThreadService,
});
// Terminal panel RPCs route by thread the same way: a cloud thread's terminal
// lives on its sandbox app-server, a local thread's on the local stdio one.
// The thread transport owns the set of cloud thread ids seen so far.
const terminalTransport = createTerminalTransportRouter({
  localClient: appServerClient,
  threadTransport,
});
function terminalTransportForThread(threadId) {
  return terminalTransport.transportFor(threadId);
}
function terminalRequest(threadId, method, params) {
  return terminalTransportForThread(threadId).request(method, params);
}
configureGitPanelTransport((method, params) =>
  appServerClient.request(method, params),
);
const browserMcpAdapter = {
  // Cloud threads get the control-plane MCP (which owns schedule_* and
  // manage_project_tasks there, T69-32 step 7); the client server hides its
  // own twins for those threads. Local threads keep the client tools.
  isCloudThread: threadId => threadTransport.isKnownRemoteThread(threadId),
  isAcpThread: (threadId) =>
    typeof browserMcpThreadTokens !== "undefined" &&
    Boolean(browserMcpThreadTokens?.isAcpThread?.(threadId)),
  ownershipChanged: tab => {
    const panel = browserPanelForTab(tab);
    if (panel) captureBrowserWindowNavigation(panel);
  },
  entries: () => fatalPayloadExitRequested ? [] : Array.from(browserPanelsByWindowId.values()).flatMap((panel) =>
    panel.destroying || panel.window.isDestroyed() ? [] : panel.tabs.map((tab) => ({ panel, tab }))),
  // The App main window's own renderer, exposed to `/self` threads as the
  // read/write pseudo-tab `app-ui`. It is never a Browser panel tab.
  // With several windows, drive the focused one (what the user is looking at),
  // falling back to window insertion order.
  appUiWebContents: () => {
    if (fatalPayloadExitRequested) return null;
    const live = [...windows].filter((window) => !window.isDestroyed());
    // `BaseWindow` is only bound in the real main process; some sandboxes that
    // run this slice inject a subset of globals.
    const focused =
      typeof BaseWindow !== "undefined" ? BaseWindow.getFocusedWindow?.() ?? null : null;
    const ordered = focused && live.includes(focused)
      ? [focused, ...live.filter((window) => window !== focused)]
      : live;
    for (const window of ordered) {
      if (window.isDestroyed()) continue;
      const contents = rootContentsForWindow(window);
      if (contents && !contents.isDestroyed()) return contents;
    }
    return null;
  },
  open: async (url, threadId, signal) => {
    if (fatalPayloadExitRequested) throw new Error("Electron Main is terminating");
    const ownedPanel = Array.from(browserPanelsByWindowId.values()).find((panel) =>
      !panel.destroying && !panel.window.isDestroyed() && panel.tabs.some((tab) => tab.state.threadId === threadId));
    const window = ownedPanel?.window ?? [...windows].find((candidate) =>
      !candidate.isDestroyed() && rendererThreadContextByWindowId.get(candidate.id) === threadId) ??
      [...windows].find((candidate) => !candidate.isDestroyed());
    if (!window) {
      throw Object.assign(new Error("Open a Morpheus client window, then retry."), { code: "window_unavailable" });
    }
    const panel = browserPanelForWindow(window);
    // Do not select a tab, switch threads, or steal the user's current surface.
    const tab = await createBrowserPanelTab(panel, { activate: false, threadId });
    try {
      await navigateBrowserMcpTab({ panel, tab }, url, signal);
      return { panel, tab };
    } catch (error) {
      await closeBrowserPanelTab(panel, tab.id);
      throw error;
    }
  },
  navigate: navigateBrowserMcpTab,
  close: async ({ panel, tab }) => {
    await closeBrowserPanelTab(panel, tab.id);
    sendBrowserPanelState(panel);
  },
  // Project tasks ride the same MCP server. The main process stays the sole
  // owner of the store and the thread -> cwd map; the adapter only exposes
  // them, so the model never sees thread identity or touches SQLite directly.
  projectTaskStore: () => getProjectTaskStore(),
  // Inter-agent tools: agent identity is client-owned; thread lifecycle comes
  // from app-server. The adapter is the only seam between them.
  interAgentStore: () => getInterAgentStore(),
  listThreadsForAgents: async () => {
    const threads = await listAllThreads(appServerClient, normalizeThread, {
      requestOptions: agentRpcTimeoutOptions("thread/list"),
    });
    rememberThreadIdentities(threads);
    // ACP threads are client-owned: they never show up in the native
    // app-server list, so merge the cached ones in for `list_agents` /
    // `read_agent` (provider/model come from the thread snapshot).
    const seen = new Set(threads.map((thread) => thread?.id));
    const acpThreads = (acpThreadService?.listCachedThreads?.() ?? [])
      .filter((thread) => thread?.id && !seen.has(thread.id))
      .map((thread) => normalizeThread(thread));
    return [...threads, ...acpThreads];
  },
  // Caller runtime (provider/model/effort/tier) so `spawn_agent` inherits the
  // caller's configuration when the model arguments are omitted. `providerId`
  // is the agent provider (native or an ACP provider id), not the model
  // provider (`modelProvider`), which stays the model catalog's provider.
  threadRuntime: (threadId) => {
    let runtime = threadRuntimeById.get(threadId) ?? null;
    const isAcp = threadTransport.isAcpThread(threadId);
    if (isAcp && !runtime) {
      // After a restart the ACP thread is only in the ACP cache; read its
      // model/effort from there so a spawned child still inherits it.
      const cached =
        (acpThreadService?.listCachedThreads?.() ?? []).find(
          (thread) => thread.id === threadId,
        ) ?? null;
      if (cached) {
        runtime = {
          model: cached.model ?? null,
          modelProvider: cached.modelProvider ?? null,
          reasoningEffort: cached.reasoningEffort ?? null,
          serviceTier: cached.serviceTier ?? null,
        };
      }
    }
    const acpProviderId = isAcp
      ? (acpThreadService?.providerForThread?.(threadId)?.id ?? runtime?.modelProvider ?? null)
      : null;
    const providerId = isAcp
      ? (acpProviderId ?? "native")
      : "native";
    if (!runtime && !isAcp) {
      return null;
    }
    return {
      providerId,
      model: runtime?.model ?? null,
      modelProvider: runtime?.modelProvider ?? null,
      reasoningEffort: runtime?.reasoningEffort ?? null,
      serviceTier: runtime?.serviceTier ?? null,
    };
  },
  // Provider catalog lookup for `spawn_agent`'s optional `provider` argument.
  resolveAgentProvider: (providerId) =>
    acpProviderCatalog?.get?.(providerId) ?? null,
  startAgentThread: async (payload) => {
    const requestedProvider =
      typeof payload?.threadProvider === "string"
        ? payload.threadProvider.trim()
        : "";
    if (requestedProvider && acpProviderCatalog?.has?.(requestedProvider)) {
      // ACP child: created by the client-owned ACP service. A model override is
      // applied through the adapter's config option after the session starts.
      const created = await acpThreadService.createThread({
        ...payload,
        threadProvider: requestedProvider,
      });
      let applied;
      try {
        applied = await applyAcpThreadRunConfig({
          acpThreadService,
          thread: created.thread,
          providerId: requestedProvider,
          model: payload?.model,
          reasoningEffort: payload?.reasoningEffort,
          serviceTier: payload?.serviceTier,
        });
      } catch (error) {
        // The ACP session was created but never handed to the caller: tear it
        // down instead of leaking a live adapter behind a failed spawn.
        await Promise.resolve(acpThreadService.archiveThread?.(created.thread.id)).catch(
          () => {},
        );
        throw error;
      }
      const thread = applied.thread;
      rememberThreadRuntime(thread.id, {
        model: thread.model ?? null,
        modelProvider: thread.modelProvider ?? requestedProvider,
        reasoningEffort: thread.reasoningEffort ?? null,
        serviceTier: thread.serviceTier ?? null,
      });
      rememberThreadIdentity(thread);
      pendingAgentSpawnThreadIds.add(thread.id);
      return { thread };
    }
    const params = buildCreateThreadStartParams(payload, {
      chatCompatCwd: buildChatCompatCwd(app.getPath("userData")),
    });
    const start = await appServerClient.request(
      "thread/start",
      params,
      agentRpcTimeoutOptions("thread/start"),
    );
    // A spawned child gets its identity from `spawn_agent` (allocatePath +
    // attachThread); do not derive a root path for it here.
    rememberThreadCwd(start.thread?.id, normalizePathValue(start.thread?.cwd));
    // Keep the child's runtime so a grandchild can inherit it.
    if (typeof start.thread?.id === "string" && start.thread.id) {
      rememberThreadRuntime(start.thread.id, {
        model: start.model ?? start.thread.model ?? null,
        modelProvider: start.modelProvider ?? start.thread.modelProvider ?? null,
        reasoningEffort:
          start.reasoningEffort ?? start.thread.reasoningEffort ?? null,
        serviceTier: start.serviceTier ?? start.thread.serviceTier ?? null,
      });
    }
    // Mark the thread in-flight so a concurrent list backfill (bootstrap, or
    // the caller's list retry) cannot register it as a root before
    // `spawn_agent` attaches its real child path.
    if (typeof start.thread?.id === "string" && start.thread.id) {
      pendingAgentSpawnThreadIds.add(start.thread.id);
    }
    return start;
  },
  // Called by `spawn_agent` after it attaches the child identity, so the
  // renderer learns the client-owned path/parent without waiting for a list.
  onAgentThreadAttached: (threadId) => {
    if (typeof threadId === "string" && threadId) {
      pendingAgentSpawnThreadIds.delete(threadId);
    }
    const record = threadId ? getInterAgentStore().getByThreadId(threadId) : null;
    if (!record) {
      return;
    }
    rememberThreadAgentPath(record.threadId, record.agentPath);
    broadcast("codex:notification", {
      method: "thread/identity/updated",
      params: {
        threadId: record.threadId,
        agentPath: record.agentPath,
        parentThreadId: record.parentThreadId,
      },
    });
  },
  // Called when a spawn finishes without attaching (attach failed). Clears the
  // in-flight flag so list backfill stops skipping the thread.
  onAgentThreadSettled: (threadId) => {
    if (typeof threadId === "string" && threadId) {
      pendingAgentSpawnThreadIds.delete(threadId);
    }
  },
  // Inter-agent follow-up/spawn goes through the turn-agnostic `thread/input`
  // RPC: idle threads start a turn immediately, active threads queue for the
  // next turn. `input` is the inter-agent envelope (author/recipient/operation/
  // content) built by `buildInterAgentInput`, not bare text, so the server
  // persists the @agent envelope instead of a plain user message.
  sendAgentInput: (threadId, input) => {
    const request = buildThreadInputRequest({ threadId, input });
    if (threadTransport.isAcpThread(threadId)) {
      return acpThreadService.request(request.method, request.params);
    }
    return appServerClient.request(
      request.method,
      request.params,
      agentRpcTimeoutOptions(request.method),
    );
  },
  archiveAgentThread: (threadId) => {
    if (typeof browserMcpServer !== "undefined") {
      browserMcpServer.revokeThreadToken?.(threadId);
    }
    if (threadTransport.isAcpThread(threadId)) {
      return acpThreadService.request("thread/archive", { threadId });
    }
    return appServerClient.request(
      "thread/archive",
      { threadId },
      agentRpcTimeoutOptions("thread/archive"),
    );
  },
  threadCwd: (threadId) => threadCwdById.get(threadId) ?? null,
  // Client MCP `request_user_input`: broker the prompt to the renderer and
  // resolve with its answers. Nothing is persisted or derived from app-server.
  requestUserInput: ({ threadId, questions, signal }) =>
    userInputBroker.request({ threadId, questions, signal }),
  // Store-first: the client identity table is authoritative. The map is only a
  // cache populated when a list/start registered the thread.
  threadAgentPath: (threadId) => {
    if (!threadId) {
      return null;
    }
    const stored = getInterAgentStore().getByThreadId(threadId);
    return stored?.agentPath ?? threadAgentPathById.get(threadId) ?? null;
  },
  broadcastProjectTasksChanged,
  scheduleStore: () => getScheduleStore(),
  // Client MCP `request_runtime_restart`: gracefully shut the owned app-server
  // down (active turns are persisted as `interrupted` so they can be resumed),
  // then exit the payload so the Launcher starts the currently selected
  // Capsule. No local build or candidate selection.
  gracefulShutdownAppServer: async (reason) => {
    runtimeRestartInFlight = true;
    try {
      const result = await appServerClient.gracefulShutdown(
        reason ?? "Runtime restart",
      );
      // Keep suppression latched even when the shutdown did not complete:
      // the caller is about to call appExit, and an app-server exit in that
      // window must not be treated as a crash worth restarting. The appExit
      // catch below is the only place that releases the latch when exit is
      // blocked.
      return result;
    } catch (error) {
      throw error;
    }
  },
  appExit: async (code) => {
    try {
      return await exitPayloadAfterOwnedChildrenStopped(code, "Runtime restart");
    } catch (error) {
      // A blocked exit leaves the app running: restore normal operation and
      // do not suppress app-server supervision forever.
      runtimeRestartInFlight = false;
      resumeBrowserNavigationAfterQuitFailure();
      throw error;
    }
  },
};
const browserMcpThreadTokens =
  typeof createMcpThreadTokenStore === "function"
    ? createMcpThreadTokenStore()
    : null;
const browserMcpTools = createBrowserMcpTools(browserMcpAdapter);
const browserMcpServer = createBrowserMcpServer(browserMcpTools, {
  tokenStore: browserMcpThreadTokens,
  onSseConnect: (threadId) => {
    // A thread just became reachable: flush any schedule fires that could not
    // be delivered while it was disconnected (never dropped).
    try {
      getScheduleStore().flushPending(threadId);
    } catch (error) {
      console.warn("[prototype] schedule pending flush skipped", errorMessage(error));
    }
  },
});
function emitAcpNotification(threadId, notification) {
  const normalized = normalizeNotification(notification);
  rememberRunConfigFromNotification(normalized);
  routeTerminalNotification(normalized);
  broadcast("codex:notification", normalized);
}
function emitAcpRequest(threadId, request) {
  if (!hasLiveWindow()) {
    void acpThreadService?.rejectServerRequest?.(request.id, "No renderer available");
    return;
  }
  broadcast("codex:request", request);
}
acpThreadService = createAcpThreadService({
  providers: acpProviderCatalog,
  browserMcpServer,
  cachePath: path.join(app.getPath("userData"), "acp-threads.json"),
  emitNotification: emitAcpNotification,
  emitRequest: emitAcpRequest,
  hasLiveWindow,
  warn: (...args) => console.warn(...args),
});
async function navigateBrowserMcpTab({ panel, tab }, url, signal) {
  signal.throwIfAborted();
  const stop = () => {
    if (!tab.view.webContents.isDestroyed()) stopBrowserPanelWebContentsLoad(tab);
  };
  signal.addEventListener("abort", stop, { once: true });
  try {
    await browserMcpLocalFiles.navigate({ panel, tab }, url, signal);
    signal.throwIfAborted();
    sendBrowserPanelState(panel);
  } finally {
    signal.removeEventListener("abort", stop);
  }
}
if (payloadLaunchClaim.ok) {
  void (
    computerUseHttpProxy?.start() ??
    Promise.resolve({ MORPHEUS_COMPUTER_USE_DISABLED: "1" })
  )
    .then(async (computerUseEndpoint) => {
      const browserMcpUrl = await browserMcpServer.start();
      const browserMcpAdminEnvironment =
        browserMcpServer.getAdminEnvironment?.() ?? {};
      Object.assign(
        appServerClient.privateEnvironment,
        computerUseEndpoint?.url
          ? {
              MORPHEUS_COMPUTER_USE_HTTP_URL: computerUseEndpoint.url,
              MORPHEUS_COMPUTER_USE_HTTP_BEARER_TOKEN:
                computerUseEndpoint.token,
            }
          : computerUseEndpoint,
        { MORPHEUS_BROWSER_MCP_URL: browserMcpUrl },
        browserMcpAdminEnvironment,
      );
      return appServerClient.start();
    })
    .catch((error) => {
      const startupError =
        error instanceof Error ? error : new Error(String(error));
      console.error(
        "[prototype] payload backend admission failed",
        startupError.message,
      );
      appServerClient.readyReject(startupError);
    });
}
const lspManager = new LspManager();
const runtimeLauncher = createRuntimeLauncher();
const clientVersion =
  process.env.MORPHEUS_CLIENT_VERSION?.trim() || app.getVersion();
const clientUpdateService = createClientUpdateService({
  runtimeLauncher,
  currentVersion: clientVersion,
  // Pin the update capsule signing authority. Self-signed dev builds use the
  // "Codex Dev Local Signer" default inside clientUpdateFeed; production
  // builds must set MORPHEUS_CLIENT_UPDATE_AUTHORITY (or the legacy
  // MORPHEUS_UPDATE_SIGNING_AUTHORITY) to the Developer ID authority that
  // signs release capsules.
  expectedAuthority:
    process.env.MORPHEUS_CLIENT_UPDATE_AUTHORITY?.trim() ||
    process.env.MORPHEUS_UPDATE_SIGNING_AUTHORITY?.trim() ||
    undefined,
});
let rendererRecoveryBudget;
function broadcastRuntimeStatus(status) {
  broadcast("codex:status", {
    ...appServerClient.status,
    ...status,
  });
}
// A relaunch exits the payload without emitting before-quit / will-quit, so
// the client-owned SQLite stores and the model cache watcher are closed in
// beforeExit once the children are proven stopped (a blocked cleanup leaves
// them open).
const appRelaunch = createAppRelaunchAdapter({
  app,
  onFailure: resumeBrowserNavigationAfterQuitFailure,
  beforeExit: (reason) =>
    stopRootWorkerDirectChildren(reason ?? "application relaunch").then(
      (result) => {
        writePayloadLifecycle("app_relaunch_exit", {
          reason: reason ?? null,
          pid: process.pid,
          releaseId: process.env.RUNTIME_CAPSULE_RELEASE_ID ?? null,
          appServerPid: appServerClient?.status?.pid ?? null,
        });
        closeProjectTaskStoreForQuit();
        modelCacheWatcher.close();
        return result;
      },
    ),
});
// Host supervision for the owned app-server child. An unexpected exit is
// restarted with bounded backoff; exhausting the budget (or a fatal native
// fault) escalates to a full Host exit so the Launcher rebuilds the tree.
const appServerSupervisor = createAppServerSupervisor({
  restart: async ({ attempt, maxAttempts, lastExit }) =>
    appServerClient.restart(
      `app-server crashed (attempt ${attempt}/${maxAttempts}, exit ${lastExit?.code ?? "null"} / ${lastExit?.signal ?? "null"})`,
    ),
  escalate: async (facts) => {
    writePayloadLifecycle("supervisor_escalate", {
      reason: facts?.reason ?? null,
      attempts: facts?.attempts ?? 0,
      lastExit: {
        code: facts?.code ?? null,
        signal: facts?.signal ?? null,
        pid: facts?.pid ?? null,
        at: facts?.at ?? null,
        reason: facts?.reason ?? null,
      },
      restartFailure: facts?.restartFailure ?? null,
      releaseId: process.env.RUNTIME_CAPSULE_RELEASE_ID ?? null,
      pid: process.pid,
      appServerPid: appServerClient?.status?.pid ?? null,
    });
    writeMainDiagnostic(
      "[prototype] app-server supervision escalating to Host relaunch",
      JSON.stringify({ reason: facts?.reason ?? null, attempts: facts?.attempts ?? 0 }),
    );
    console.error(
      "[prototype] app-server supervision escalating to Host relaunch",
      JSON.stringify({ reason: facts?.reason ?? null, attempts: facts?.attempts ?? 0 }),
    );
    writePayloadLifecycle("app_relaunch_requested", {
      reason: facts?.reason ?? "app-server supervision failed",
      pid: process.pid,
      releaseId: process.env.RUNTIME_CAPSULE_RELEASE_ID ?? null,
      appServerPid: appServerClient?.status?.pid ?? null,
    });
    const relaunch = await appRelaunch.requestRelaunch(
      facts?.reason ?? "app-server supervision failed",
    );
    if (relaunch?.ok === true) {
      return relaunch;
    }
    // Without Launcher relaunch support (for example a dev `electron .` run)
    // the Host still has to exit so an outer supervisor can rebuild the tree.
    writeMainDiagnostic(
      "[prototype] app-server supervision relaunch unavailable; exiting Host",
      JSON.stringify({ reason: relaunch?.reason ?? null }),
    );
    console.error(
      "[prototype] app-server supervision relaunch unavailable; exiting Host",
      JSON.stringify({ reason: relaunch?.reason ?? null }),
    );
    writePayloadLifecycle("supervisor_relaunch_unavailable", {
      reason: relaunch?.reason ?? null,
      releaseId: process.env.RUNTIME_CAPSULE_RELEASE_ID ?? null,
      pid: process.pid,
    });
    await exitPayloadAfterOwnedChildrenStopped(
      1,
      "app-server supervision failed",
    );
    return { ok: true, exited: true, reason: relaunch?.reason ?? null };
  },
  shouldSuppress: () => {
    if (fatalPayloadExitRequested) {
      return "fatal payload exit requested";
    }
    if (quittingAfterAppServerStop) {
      return "application quit in progress";
    }
    if (runtimeRestartInFlight) {
      return "controlled runtime restart in progress";
    }
    return null;
  },
  broadcastStatus: broadcastRuntimeStatus,
  logger: {
    error: (...args) => {
      writeMainDiagnostic(...args);
      console.error(...args);
    },
    warn: (...args) => {
      writeMainDiagnostic(...args);
      console.warn(...args);
    },
  },
});
const windows = new Set();
function hasLiveWindow() {
  return [...windows].some((window) => !window.isDestroyed());
}
const rendererRecoveryByWindowId = new Map();
const rendererThreadContextByWindowId = new Map();
const browserPanelsByWindowId = new Map();
const terminalPanelsByWindowId = new Map();
const commandOutputCache = new Map();
const BROWSER_PANEL_NAVIGATION_TIMEOUT_MS = 15_000;
const DEBUG_BROWSER_PANEL = process.env.ROOT_WORKER_DEBUG_BROWSER_PANEL === "1";
const browserNavigationPersistence = createBrowserPanelPersistence({
  filePath: path.join(app.getPath("userData"), "browser-navigation.json"),
  onError: code => console.warn("[browser-panel]", code),
});
let browserStartupRestorePromise = null;
let browserRestoreThreadsPromise = null;

const threadRuntimeById = new Map();
// threadId -> cwd, so client-owned tools can scope writes to the thread's
// project. Dynamic tool calls carry only threadId, not cwd.
const threadCwdById = new Map();
// threadId -> agent path, so client-owned tools scope tasks by project
// membership (`/self/owner_dev` -> `/self`) instead of the dev checkout cwd.
const threadAgentPathById = new Map();
// Thread ids whose `spawn_agent` is mid-flight (thread/start returned, identity
// not attached yet). List backfill must not derive a root path for these.
const pendingAgentSpawnThreadIds = new Set();
// Lazily opened client-owned project task store (its own SQLite file under
// userData; never app-server state).
let projectTaskStore = null;
// Lazily opened client-owned schedule store (its own SQLite file under
// userData; never app-server state). Schedules persist across App restarts.
let scheduleStore = null;
const localFilePreviewTargetsByToken = createPdfPreviewTargetRegistry();
const localHtmlDocumentRegistry = createLocalHtmlDocumentRegistry({
  protocolName: FILE_PREVIEW_PROTOCOL,
});
const browserMcpLocalFiles = createBrowserMcpLocalFiles({
  registry: localHtmlDocumentRegistry,
  localHtmlContext: persistedLocalHtmlContext,
  navigate: ({ panel, tab }, url, signal) =>
    loadBrowserPanelTabUrl(panel, tab, url, { requireVisiblePanel: false, signal }),
});
const reviewImageAssetRegistry = createReviewImageAssetRegistry();
const localDirectoryWatchCoordinator = createLocalDirectoryWatchCoordinator();
const backendDirectoryWatchManager = createBackendDirectoryWatchManager({
  request: (method, params) => appServerClient.request(method, params),
});
const localDirectoryWatchOwnerByWebContentsId = new Map();
let autoResumeCoordinator = null;
let bootstrapRuntimeRecovery = null;
const bootstrapRecoveryLogger = createBootstrapRecoveryLogger(resolveMorpheusHome());
// Local model catalogs are written by app-server. The client only watches the
// cache directory and asks renderers to re-run `model/list`; it never parses or
// copies cache contents, so app-server stays the single catalog authority.
const modelCacheWatcher = createModelCacheWatcher({
  directory: resolveMorpheusHome(),
  onChanged: () => broadcast("codex:models:changed", { reason: "cache-file" }),
});
app.on("will-quit", () => modelCacheWatcher.close());
// Set while the client MCP `request_runtime_restart` tool is stopping the
// app-server and exiting the payload, so the supervisor treats the resulting
// app-server exit as a controlled restart rather than a crash to recover.
let runtimeRestartInFlight = false;
let quittingAfterAppServerStop = false;
let fatalPayloadExitRequested = false;
require("./mainEntryGuard.cjs").setMainFatalShutdown(() => {
  fatalPayloadExitRequested = true;
  quittingAfterAppServerStop = true;
  bootstrapRuntimeRecovery?.dispose?.();
  autoResumeCoordinator?.dispose?.();
  return stopRootWorkerDirectChildren("fatal Electron Main error");
});
const defaultWorkspace = resolveDefaultWorkspace();
const devServerUrl =
  process.env.ROOT_WORKER_DEV_SERVER_URL ?? "http://127.0.0.1:5173";

const remoteDebuggingConfig = applyRemoteDebuggingConfig(
  app,
  process.env,
  console,
);
function browserPanelTrace(event, tab, details = {}) {
  if (!DEBUG_BROWSER_PANEL) {
    return;
  }
  const webContents = tab?.view?.webContents ?? null;
  const panel = tab ? browserPanelForTab(tab) : null;
  let webContentsState = {};
  if (webContents && !webContents.isDestroyed()) {
    webContentsState = {
      webContentsId: webContents.id,
      webContentsUrl: webContents.getURL() || null,
      webContentsTitle: webContents.getTitle() || null,
      webContentsLoading: webContents.isLoading(),
      webContentsFocused:
        typeof webContents.isFocused === "function"
          ? webContents.isFocused()
          : null,
      webContentsCrashed:
        typeof webContents.isCrashed === "function"
          ? webContents.isCrashed()
          : null,
      webContentsProcessId:
        typeof webContents.getProcessId === "function"
          ? webContents.getProcessId()
          : null,
      webContentsOSProcessId:
        typeof webContents.getOSProcessId === "function"
          ? webContents.getOSProcessId()
          : null,
    };
  } else if (webContents) {
    webContentsState = {
      webContentsId: webContents.id,
      webContentsDestroyed: true,
    };
  }
  console.warn(
    "[prototype] browser-panel trace",
    JSON.stringify({
      event,
      tabId: tab?.id ?? null,
      navigationSequence: tab?.navigationSequence ?? null,
      pendingNavigationSequence: tab?.pendingNavigationSequence ?? null,
      pendingNavigationStartUrl: tab?.pendingNavigationStartUrl ?? null,
      pendingNavigationTarget: tab?.pendingNavigationTarget ?? null,
      finishedNavigationSequence: tab?.finishedNavigationSequence ?? null,
      finishedUrl: tab?.finishedUrl ?? null,
      stateUrl: tab?.state?.url ?? null,
      stateTitle: tab?.state?.title ?? null,
      stateLoading: tab?.state?.loading ?? null,
      stateError: tab?.state?.error ?? null,
      panelVisible: panel?.visible ?? null,
      panelBounds: panel?.bounds ?? null,
      panelActiveTabId: panel?.activeTabId ?? null,
      panelAttachedTabId: panel?.attachedTabId ?? null,
      panelWindowVisible:
        panel && !panel.window.isDestroyed() ? panel.window.isVisible() : null,
      panelWindowFocused:
        panel && !panel.window.isDestroyed() ? panel.window.isFocused() : null,
      panelWindowMinimized:
        panel && !panel.window.isDestroyed()
          ? panel.window.isMinimized()
          : null,
      browserSessionPartition,
      ...webContentsState,
      ...details,
    }),
  );
}

function browserPanelEventTrace(event, tab, details = {}) {
  browserPanelTrace(`webContents:${event}`, tab, details);
}

protocol.registerSchemesAsPrivileged([
  {
    scheme: FILE_PREVIEW_PROTOCOL,
    privileges: {
      standard: true,
      secure: true,
      supportFetchAPI: true,
      stream: true,
    },
  },
]);

let rendererOutputCapture;
function getRendererOutputCapture() {
  return rendererOutputCapture ??= isDev
    ? Promise.resolve(null)
    : createRendererOutputCapture(resolveMorpheusHome()).then((capture) => {
        appServerClient.onThreadReadSent = capture?.recordThreadRead;
        return capture;
      });
}

async function createWindow({ browserSnapshot = null, background = false } = {}) {
  const captureOutput = await getRendererOutputCapture();
  const { window, rootContents } = createApplicationWindow({
    BaseWindow, WebContentsView,
    getPanel: candidate => browserPanelsByWindowId.get(candidate.id),
    options: {
    show: !background,
    width: 1520,
    height: 980,
    minWidth: 1400,
    minHeight: 820,
    title: "Root Worker Prototype",
    ...(process.platform === "darwin"
      ? {
          titleBarStyle: "hiddenInset",
          trafficLightPosition: { x: 14, y: 14 },
        }
      : {}),
    backgroundColor: "#0c1117",
    },
    webPreferences: {
      contextIsolation: true,
      nodeIntegration: false,
      // The desktop bridge is a self-contained CommonJS preload. Keep its
      // Electron APIs available while the renderer remains isolated.
      sandbox: false,
      preload: path.join(__dirname, "preload.cjs"),
    },
  });
  adaptApplicationMenu(Menu, BaseWindow);
  captureOutput?.(rootContents, pathToFileURL(builtRendererPath()).href);

  const rendererRecovery = createRendererCrashRecoveryController({
    recoveryBudget: getRendererRecoveryBudget(),
    showRecoveryShell: (state) =>
      rootContents.loadURL(
        `data:text/html;charset=utf-8,${encodeURIComponent(
          rendererCrashRecoveryHtml(state),
        )}`,
      ),
    reloadRenderer: (request) => loadRendererEntry(window, request),
    requestPayloadExit: requestFatalPayloadExit,
    recordEvidence: (record) => {
      writeMainDiagnostic(
        "[prototype] renderer process gone",
        JSON.stringify({
          reason: record.reason,
          exitCode: record.exitCode,
          generation: record.generation,
          timestamp: record.timestamp,
          threadId: record.threadId,
        }),
      );
      console.error(
        "[prototype] renderer process gone",
        JSON.stringify({
          reason: record.reason,
          exitCode: record.exitCode,
          generation: record.generation,
          timestamp: record.timestamp,
          threadId: record.threadId,
        }),
      );
    },
  });
  rendererRecoveryByWindowId.set(window.id, rendererRecovery);
  windows.add(window);
  browserNavigationPersistence.register(window, browserSnapshot);
  const rendererWebContentsId = rootContents.id;
  window.on("closed", () => {
    browserNavigationPersistence.closed(window);
    rendererRecovery.dispose();
    destroyBrowserPanel(window);
    disposeWindowTerminalPanels(terminalPanelsByWindowId.get(window.id));
    terminalPanelsByWindowId.delete(window.id);
    rendererRecoveryByWindowId.delete(window.id);
    rendererThreadContextByWindowId.delete(window.id);
    stopLocalDirectoryWatch(rendererWebContentsId);
    windows.delete(window);
    if (!hasLiveWindow()) userInputBroker.cancelAll("window_unavailable");
  });
  rootContents.on("render-process-gone", (_event, details) => {
    if (quittingAfterAppServerStop || fatalPayloadExitRequested) {
      return;
    }
    if (![...windows].some((candidate) => !candidate.isDestroyed() && candidate !== window && !rootContentsForWindow(candidate)?.isDestroyed?.())) {
      userInputBroker.cancelAll("renderer_unavailable");
    }
    void rendererRecovery
      .handleRenderProcessGone({
        reason: details?.reason,
        exitCode: details?.exitCode,
        threadId: rendererThreadContextByWindowId.get(window.id) ?? null,
        reportedGeneration: rendererGenerationFromUrl(
          rootContents.getURL(),
        ),
      })
      .catch((error) => {
        console.error(
          "[prototype] renderer recovery failed",
          JSON.stringify({
            reason: errorMessage(error),
          }),
        );
      });
  });
  rootContents.on("will-prevent-unload", cancelBrowserQuitAfterBeforeUnload);
  rootContents.on(
    "did-fail-load",
    (_event, errorCode, errorDescription, validatedUrl, isMainFrame) => {
      if (
        !isMainFrame ||
        quittingAfterAppServerStop ||
        fatalPayloadExitRequested
      ) {
        return;
      }
      void rendererRecovery.handleFatal({
        reason: errorDescription || `did-fail-load (${errorCode})`,
        exitCode: errorCode,
        threadId: rendererThreadContextByWindowId.get(window.id) ?? null,
        reportedGeneration: rendererGenerationFromUrl(validatedUrl),
      });
    },
  );
  rootContents.on("preload-error", (_event, _preloadPath, error) => {
    if (quittingAfterAppServerStop || fatalPayloadExitRequested) {
      return;
    }
    void rendererRecovery.handleFatal({
      reason:
        error instanceof Error
          ? error.message
          : `renderer preload failed: ${String(error)}`,
      threadId: rendererThreadContextByWindowId.get(window.id) ?? null,
      reportedGeneration: rendererGenerationFromUrl(
        rootContents.getURL(),
      ),
    });
  });

  if (browserSnapshot) {
    void restoreBrowserWindowTabs(window, browserSnapshot);
  }
  try {
    await loadRendererEntry(window, { generation: 1, safeMode: false, initialPrimary: !background });
  } catch (error) {
    await rendererRecovery.handleFatal({
      reason: errorMessage(error),
      threadId: rendererThreadContextByWindowId.get(window.id) ?? null,
      reportedGeneration: 1,
    });
  }
  if (isDev) {
    if (process.env.ROOT_WORKER_OPEN_DEVTOOLS !== "0") {
      rootContents.openDevTools({ mode: "detach" });
    }
  }
  if (background && !window.isDestroyed()) window.showInactive();
  return window;
}

async function restoreBrowserStartupWindows() {
  if (quittingAfterAppServerStop || fatalPayloadExitRequested) return null;
  if (browserStartupRestorePromise) return browserStartupRestorePromise;
  browserStartupRestorePromise = (async () => {
    const snapshots = browserNavigationPersistence.takeStartupWindows();
    if (!snapshots.length) return activateCurrentPayloadWindow();
    let first = null;
    for (const snapshot of snapshots) {
      if (quittingAfterAppServerStop || fatalPayloadExitRequested) break;
      const window = await createWindow({ browserSnapshot: snapshot, background: Boolean(first) });
      first ??= window;
    }
    return first;
  })();
  return browserStartupRestorePromise;
}

async function validateBrowserRestoreThread(threadId) {
  browserRestoreThreadsPromise ??= (async () => {
    const threads = new Map();
    for (const archived of [false, true]) {
      let cursor = null;
      const seen = new Set();
      do {
        const page = await appServerClient.request("thread/list", {
          ...buildThreadListParams(cursor), archived,
        });
        rememberThreadIdentities(page.data);
        for (const thread of page.data) threads.set(thread.id, { thread, archived });
        cursor = page.nextCursor ?? null;
        if (cursor && seen.has(cursor)) throw new Error("Repeated thread cursor");
        if (cursor) seen.add(cursor);
      } while (cursor);
    }
    return threads;
  })();
  let threads;
  try { threads = await browserRestoreThreadsPromise; }
  catch {
    // A failed thread/list must not be cached forever: the app may simply be
    // offline or still starting its backend. Clear the cached promise so the
    // next restore attempt can retry instead of permanently reporting
    // restore_backend_unavailable.
    browserRestoreThreadsPromise = null;
    throw Object.assign(new Error("Core thread metadata is temporarily unavailable."), { code: "restore_backend_unavailable" });
  }
  const entry = threads.get(threadId);
  if (!entry) throw Object.assign(new Error("Saved Browser thread no longer exists."), { code: "restore_thread_missing" });
  if (entry.archived) throw Object.assign(new Error("Saved Browser thread is archived."), { code: "restore_thread_archived" });
  if ((entry.thread.lifecycleStatus ?? entry.thread.status)?.type === "closed") {
    throw Object.assign(new Error("Saved Browser thread is closed."), { code: "restore_thread_closed" });
  }
  // notLoaded is a valid durable thread, not a reason to resume or run it.
}

async function restoreBrowserWindowTabs(window, snapshot) {
  const panel = browserPanelForWindow(window);
  const initialActive = panel.activeTabId;
  panel.restoringNavigation = true;
  try {
    await restoreBrowserPanelTabs(snapshot, {
      createTab: async record => {
        const tab = await createBrowserPanelTab(panel, { activate: false, threadId: record.threadId });
        tab.browserRestoreRecord = record;
        tab.browserRestoreAbort = new AbortController();
        tab.browserRestorePending = true;
        return tab;
      },
      validateThread: validateBrowserRestoreThread,
      navigate: async (tab, target) => {
        await navigateBrowserMcpTab({ panel, tab }, target, tab.browserRestoreAbort.signal);
        tab.browserRestoreRecord = null;
      },
      grantMcp: (tab, threadId) => browserMcpTools.restoreOwnership(tab, threadId),
      select: tab => {
        // Setting owner selection does not attach a surface or focus native
        // contents. The renderer's existing show/bounds flow does that later.
        if (panel.activeTabId === initialActive) panel.activeTabId = tab.id;
      },
      onAllocated: () => { panel.restoringNavigation = false; sendBrowserPanelState(panel); },
      onSettled: tab => { tab.browserRestorePending = false; },
      onCreateError: () => console.warn("[browser-panel] restore_tab_creation_failed"),
      isCancelled: tab => quittingAfterAppServerStop || fatalPayloadExitRequested || panel.destroying || window.isDestroyed() ||
        Boolean(tab && (tab.browserRestoreAbort.signal.aborted || tab.view.webContents.isDestroyed())),
    });
  } finally {
    panel.restoringNavigation = false;
    if (!panel.destroying && !window.isDestroyed()) sendBrowserPanelState(panel);
  }
}

function browserPanelNavigationSnapshot(panel) {
  const tabs = panel.tabs.map(tab => {
    let target = tab.pendingNavigationTarget || tab.view.webContents.getURL();
    try {
      const parsed = new URL(target);
      const token = localHtmlDocumentRegistry.tokenForUrl(target);
      if (token) {
        const document = localHtmlDocumentRegistry.documentForToken(token);
        if (tab.browserNavigationSourceCache?.url === target) {
          target = tab.browserNavigationSourceCache.source;
        } else {
          const segments = parsed.pathname.split("/").filter(Boolean).slice(1).map(decodeURIComponent);
          const canonical = nodeFs.realpathSync(path.resolve(document.canonicalRoot, ...segments));
          const relative = path.relative(document.canonicalRoot, canonical);
          if (relative === ".." || relative.startsWith(`..${path.sep}`) || path.isAbsolute(relative)) {
            throw new Error("Local navigation is outside its current capability");
          }
          const source = pathToFileURL(canonical);
          source.search = parsed.search;
          source.hash = parsed.hash;
          tab.browserNavigationSourceCache = { url: target, source: source.href };
          target = source.href;
        }
      } else if (!["http:", "https:", "file:"].includes(parsed.protocol)) {
        target = tab.browserRestoreRecord?.target ?? null;
      }
    } catch { target = tab.browserRestoreRecord?.target ?? null; }
    return {
      target, threadId: tab.state.threadId,
      mcp: browserMcpTools.isOwned(tab) || tab.browserRestoreRecord?.mcp === true,
    };
  });
  const activeIndex = panel.tabs.findIndex(tab => tab.id === panel.activeTabId);
  return { tabs, activeIndex: activeIndex < 0 ? null : activeIndex };
}

function captureBrowserWindowNavigation(panel) {
  if (panel.destroying || panel.restoringNavigation || panel.window.isDestroyed()) return;
  browserNavigationPersistence.update(panel.window, browserPanelNavigationSnapshot(panel));
}

function freezeBrowserNavigationForQuit() {
  for (const panel of browserPanelsByWindowId.values()) captureBrowserWindowNavigation(panel);
  browserNavigationPersistence.freezeForQuit();
  for (const panel of browserPanelsByWindowId.values()) {
    for (const tab of panel.tabs) {
      if (tab.browserRestorePending) {
        tab.browserRestoreCancelledForQuit = true;
        tab.browserRestoreAbort.abort();
      }
    }
  }
}

function resumeBrowserNavigationAfterQuitFailure() {
  if (fatalPayloadExitRequested) return;
  directChildrenStop = null;
  // A failed quit may already have closed the Computer Use proxy listener.
  // The app-server keeps the endpoint it was spawned with, so reopen it on the
  // same port/token; the helper itself stays lazy and starts on demand.
  const proxyResume = computerUseHttpProxy?.start
    ? computerUseHttpProxy.start().catch((error) => {
        console.error(
          "[prototype] Computer Use proxy resume failed",
          errorMessage(error),
        );
        return null;
      })
    : Promise.resolve(null);
  computerUseQuitReady = false;
  quittingAfterAppServerStop = false;
  // A blocked runtime restart (or a quit that failed after the app-server was
  // already stopped) leaves the app running without a backend. Bring the
  // owned app-server back instead of stranding the UI.
  if (appServerClient.status?.connected === false && !appServerResumeInFlight) {
    appServerResumeInFlight = (async () => {
      try {
        // The MCP and Computer Use listeners may have been stopped by the
        // failed exit; start() is idempotent while still listening and
        // re-allocates a port if closed. The restarted app-server must get
        // the current URLs.
        const browserMcpResume = browserMcpServer.start().catch((error) => {
          console.error(
            "[prototype] Browser MCP resume after blocked exit failed",
            errorMessage(error),
          );
          return null;
        });
        const [browserMcpUrl, computerUseEndpoint] = await Promise.all([
          browserMcpResume,
          proxyResume,
        ]);
        const browserMcpAdminEnvironment =
          browserMcpServer.getAdminEnvironment?.() ?? {};
        Object.assign(appServerClient.privateEnvironment, {
          ...(browserMcpUrl ? { MORPHEUS_BROWSER_MCP_URL: browserMcpUrl } : {}),
          ...browserMcpAdminEnvironment,
          ...(computerUseEndpoint?.url
            ? {
                MORPHEUS_COMPUTER_USE_HTTP_URL: computerUseEndpoint.url,
                MORPHEUS_COMPUTER_USE_HTTP_BEARER_TOKEN: computerUseEndpoint.token,
              }
            : {}),
        });
        const result = await appServerClient.restart(
          "blocked exit cancelled after app-server stop",
        );
        if (result?.ok === false) {
          console.error(
            "[prototype] app-server resume after blocked exit failed",
            JSON.stringify({ reason: result.reason ?? null }),
          );
        }
      } catch (error) {
        console.error(
          "[prototype] app-server resume after blocked exit failed",
          errorMessage(error),
        );
      }
    })().finally(() => {
      appServerResumeInFlight = null;
    });
    void appServerResumeInFlight;
  }
  browserNavigationPersistence.resumeAfterQuitFailure(
    new Set([...windows].filter(window => !window.isDestroyed())),
  );
  for (const panel of browserPanelsByWindowId.values()) {
    for (const tab of panel.tabs) {
      if (tab.browserRestoreRecord && tab.browserRestoreCancelledForQuit) {
        tab.state.loading = false;
        tab.state.error ??= "restore_cancelled: Browser navigation was cancelled by a quit attempt.";
      }
      tab.browserRestoreCancelledForQuit = false;
    }
    captureBrowserWindowNavigation(panel);
  }
}

function cancelBrowserQuitAfterBeforeUnload() {
  if (computerUseQuitReady && !fatalPayloadExitRequested) {
    resumeBrowserNavigationAfterQuitFailure();
  }
}

async function loadRendererEntry(
  window,
  { generation = 1, safeMode = false, crashedThreadId = null, initialPrimary = false } = {},
) {
  if (window.isDestroyed()) {
    throw new Error("Renderer window is destroyed");
  }
  const captureMode = (await getRendererOutputCapture())?.entryMode(rootContentsForWindow(window), initialPrimary);
  const query = {
    rendererGeneration: String(generation),
    ...(captureMode ? { rendererOutputTrace: captureMode } : {}),
    ...(safeMode ? { rendererRecovery: "safe" } : {}),
    ...(!safeMode && typeof crashedThreadId === "string"
      ? { rendererRetryThreadId: crashedThreadId.slice(0, 240) }
      : {}),
  };
  if (safeMode) {
    rendererThreadContextByWindowId.set(window.id, null);
  } else if (typeof crashedThreadId === "string") {
    rendererThreadContextByWindowId.set(
      window.id,
      crashedThreadId.slice(0, 240),
    );
  }
  if (isDev) {
    const target = new URL(devServerUrl);
    for (const [key, value] of Object.entries(query)) {
      target.searchParams.set(key, value);
    }
    await rootContentsForWindow(window).loadURL(target.toString());
    return;
  }
  await ensureBuiltRenderer();
  await rootContentsForWindow(window).loadFile(builtRendererPath(), { query });
}

function normalizeRendererGeneration(value) {
  const generation = Number(value);
  return Number.isSafeInteger(generation) && generation > 0 ? generation : null;
}

function rendererGenerationFromUrl(value) {
  try {
    return normalizeRendererGeneration(
      new URL(value).searchParams.get("rendererGeneration"),
    );
  } catch {
    return null;
  }
}

function currentPayloadIdentity() {
  try {
    const control = runtimeLauncher.status()?.control;
    const selected = control?.selected?.capsule;
    const directChild = control?.directChild;
    if (
      typeof selected?.releaseId !== "string" ||
      selected.releaseId.length === 0 ||
      selected.releaseId !== directChild?.releaseId ||
      directChild?.pid !== process.pid
    ) {
      return null;
    }
    return {
      releaseId: directChild.releaseId,
      pid: directChild.pid,
      startIdentity: directChild.startIdentity,
    };
  } catch {
    return null;
  }
}

function getRendererRecoveryBudget() {
  if (rendererRecoveryBudget === undefined) {
    rendererRecoveryBudget = createRendererRecoveryBudget(
      currentPayloadIdentity(),
    );
  }
  return rendererRecoveryBudget;
}

async function primeMicrophoneAccessPrompt() {
  if (process.platform !== "darwin") {
    return;
  }
  const before = systemPreferences.getMediaAccessStatus("microphone");
  if (before !== "not-determined") {
    return;
  }
  try {
    await systemPreferences.askForMediaAccess("microphone");
  } catch (error) {
    console.error(
      "[prototype] microphone access prime failed",
      JSON.stringify({
        message: errorMessage(error),
      }),
    );
  }
}

function broadcast(channel, payload) {
  for (const window of windows) {
    if (!window.isDestroyed()) {
      rootContentsForWindow(window).send(channel, payload);
    }
  }
}

// Client-owned `request_user_input`: the MCP call waits here until the
// renderer posts answers, the user cancels, the call aborts, or no window can
// answer. Broadcast reaches every window; the first response wins.
const userInputBroker = createUserInputBroker({
  sendRequest: (payload) => {
    if (!hasLiveWindow()) {
      throw Object.assign(new Error("Open a Morpheus client window, then retry."), {
        code: "window_unavailable",
      });
    }
    broadcast("codex:userInput:request", payload);
  },
  sendResolved: (payload) => broadcast("codex:userInput:resolved", payload),
});

appServerClient.on("notification", (notification) => {
  if (
    notification.method === "fs/changed" &&
    backendDirectoryWatchManager.handleNotification(notification.params)
  ) {
    // Directory watches are consumed here, not broadcast to every renderer.
    return;
  }
  if (notification.method === "thread/started") {
    const thread = notification.params?.thread ?? null;
    rememberThreadIdentity(thread);
    console.error(
      "[prototype] thread/started",
      JSON.stringify({
        threadId: thread?.id ?? null,
        threadSource: thread?.threadSource ?? null,
        source: thread?.source ?? null,
      }),
    );
  }
  const normalizedNotification = normalizeNotification(notification);
  rememberRunConfigFromNotification(normalizedNotification);
  routeTerminalNotification(normalizedNotification);
  // The started event carries a server-generated resume capability. Keep it
  // in Electron main-process state rather than exposing it to renderer IPC.
  if (normalizedNotification.method === "command/exec/started") {
    return;
  }
  broadcast("codex:notification", normalizedNotification);
});

function rejectUnsupportedServerRequest(client, request) {
  return client.rejectServerRequest(
    request.id,
    `Unsupported server request from app-server: ${request.method}`,
  );
}

function rejectNoRendererServerRequest(client, request) {
  return client.rejectServerRequest(
    request.id,
    `No renderer available for app-server request: ${request.method}`,
  );
}

appServerClient.on("request", (request) => {
  if (!isApprovalServerRequest(request)) {
    void rejectUnsupportedServerRequest(appServerClient, request);
    return;
  }
  if (!hasLiveWindow()) {
    void rejectNoRendererServerRequest(appServerClient, request);
    return;
  }
  broadcast("codex:request", request);
});

// Remote app-server events are per thread. Every notification and server
// request forwarded to renderers carries the thread id it belongs to, so a
// cloud event can never be mistaken for a local thread or another cloud
// thread. Local notifications above keep their existing shape untouched.
function routeRemoteNotification(threadId, notification) {
  if (!notification || typeof notification !== "object") {
    return;
  }
  const scoped = remoteThreadRegistry.scopeResolvedNotification(threadId, notification);
  const normalized = normalizeNotification(scoped);
  rememberRunConfigFromNotification(normalized);
  const envelope = buildRemoteNotificationEnvelope(threadId, normalized);
  if (isTerminalRelevantNotification(envelope)) {
    routeTerminalNotification(envelope);
  }
  broadcast("codex:notification", envelope);
}

function routeRemoteServerRequest(threadId, request) {
  const client = remoteThreadRegistry.clientFor(threadId);
  // When the remote socket has already closed there is no connection left to
  // carry a rejection back; the server drops the request with the socket.
  if (!isApprovalServerRequest(request)) {
    if (client) {
      void rejectUnsupportedServerRequest(client, request).catch(() => {});
    }
    return;
  }
  if (!hasLiveWindow()) {
    if (client) {
      void rejectNoRendererServerRequest(client, request).catch(() => {});
    }
    return;
  }
  const scoped = remoteThreadRegistry.scopeServerRequest(threadId, request);
  broadcast(
    "codex:request",
    buildRemoteServerRequestEnvelope(threadId, scoped),
  );
}

function getProjectTaskStore() {
  if (!projectTaskStore) {
    projectTaskStore = new ProjectTaskStore({
      filePath: projectTaskDatabasePath(),
    });
    // One-time move of the `/self` board from the old cwd identity to the
    // agent-path project id. Never blocks opening the store; failures are
    // logged and the original data is kept.
    try {
      const selfWorkspace = readSelfProjectWorkspaceSync(process.env);
      projectTaskStore.migrateSelfProjectPath(selfWorkspace);
    } catch (error) {
      console.warn(
        "[prototype] project task self-path migration skipped",
        errorMessage(error),
      );
    }
  }
  return projectTaskStore;
}

function projectTaskDatabasePath() {
  return path.join(app.getPath("userData"), "project-tasks.sqlite");
}

function getInterAgentStore() {
  if (!interAgentStore) {
    interAgentStore = new InterAgentStore({
      filePath: interAgentDatabasePath(),
    });
  }
  return interAgentStore;
}

// Root agent paths are a client-owned namespace: the backend never sees them,
// so `codex:createThread` must reject a root whose derived path
// (`/source_workspace`, `/self`, ...) is already claimed by another live thread
// instead of silently sharing it.
const rootAgentPathGate = createRootAgentPathGate({
  getStore: () => getInterAgentStore(),
  // The in-memory cache can outlive a `close_agent` that archived the thread
  // through the MCP tool; only report paths whose identity row is still live.
  liveAgentPaths: () =>
    [...threadAgentPathById.entries()].filter(([threadId]) => {
      const row = getInterAgentStore().getByThreadId(threadId);
      return !row || row.closedAt == null;
    }),
});

function interAgentDatabasePath() {
  return path.join(app.getPath("userData"), "inter-agents.sqlite");
}

// Deliver a schedule fire to the owning thread via `mcp-input`. The server
// returns true only when the thread has a live SSE stream; otherwise the
// store keeps the row pending for a later reconnect (never dropped).
function deliverScheduleFire(entry) {
  const inputId = `schedule:${entry.subscription_id}:${entry.next_fire_at_ms}`;
  // Use the summary persisted at creation time. Recomputing it at delivery is
  // wrong for one-shots: a `once_at` whose time has passed fails validation and
  // a `once_after` would re-derive a bogus future time.
  const text = scheduleTriggerText(entry.label, entry.summary, entry.message);
  const content = {
    tool: "schedule_subscribe",
    title: "Schedule triggered",
    text,
  };
  try {
    return browserMcpServer.pushMcpInput(entry.thread_id, inputId, content, text);
  } catch {
    return false;
  }
}

function getScheduleStore() {
  if (!scheduleStore) {
    scheduleStore = new ScheduleStore({
      filePath: scheduleDatabasePath(),
      deliver: deliverScheduleFire,
    });
    // Catch up on anything that came due while the App was closed. A missed
    // one-shot fires now; a recurring schedule advances to its next future
    // occurrence without replaying missed ticks.
    try {
      scheduleStore.recoverOnStartup(recomputeNextFire);
    } catch (error) {
      console.warn(
        "[prototype] schedule startup recovery skipped",
        errorMessage(error),
      );
    }
    scheduleStore.start(recomputeNextFire);
  }
  return scheduleStore;
}

function scheduleDatabasePath() {
  return path.join(app.getPath("userData"), "schedules.sqlite");
}

// Drop every schedule owned by a thread that is being archived or deleted, so a
// reactivated thread cannot fire a stale reminder. Best-effort: a failure here
// must never block the archive/delete operation.
function purgeSchedulesForThread(threadId) {
  if (typeof threadId !== "string" || !threadId) return;
  try {
    getScheduleStore().deleteForThread(threadId);
  } catch (error) {
    console.warn(
      "[prototype] schedule purge skipped",
      errorMessage(error),
    );
  }
}

// Tell renderers that a project's task board changed. The payload carries the
// project path and new version only; the board re-reads a whole snapshot, so
// there is no incremental patch to trust.
function broadcastProjectTasksChanged(projectPath, version) {
  if (typeof projectPath !== "string" || !projectPath) {
    return;
  }
  broadcast("codex:projectTasks:changed", { projectPath, version });
}

function rememberThreadCwd(threadId, cwd) {
  if (typeof threadId === "string" && threadId && typeof cwd === "string" && cwd) {
    threadCwdById.set(threadId, cwd);
  }
}

function rememberThreadAgentPath(threadId, agentPath) {
  if (
    typeof threadId === "string" &&
    threadId &&
    typeof agentPath === "string" &&
    agentPath
  ) {
    threadAgentPathById.set(threadId, agentPath);
  }
}

// Client-owned identity lookup shared by the MCP task tool and the renderer's
// task snapshot IPC: the client identity table is authoritative, the in-memory
// map is a cache populated when a list/start registered the thread.
function threadAgentPathFor(threadId) {
  if (typeof threadId !== "string" || !threadId) {
    return null;
  }
  try {
    const stored = getInterAgentStore().getByThreadId(threadId);
    return stored?.agentPath ?? threadAgentPathById.get(threadId) ?? null;
  } catch {
    return threadAgentPathById.get(threadId) ?? null;
  }
}

// Record cwd plus the client-owned agent identity for a listed thread. The
// identity table (`inter-agents.sqlite`) is authoritative; the in-memory map is
// only a fast cache for tool calls between a list and the next read. Identity
// registration is idempotent and never overwrites an existing row.
function rememberThreadIdentity(thread) {
  rememberThreadCwd(thread?.id, normalizePathValue(thread?.cwd));
  // Attach-only: never derive a root path here. A freshly spawned child is not
  // yet attached and must not be mistaken for a root before `spawn_agent`
  // records its real path.
  const record = registerThreadIdentity(getInterAgentStore(), thread);
  if (record?.agentPath) {
    rememberThreadAgentPath(record.threadId, record.agentPath);
  }
}

// List-time backfill: derive root identities for parentless threads so an
// upgraded client can address roots that predate client-owned identity. Runs
// over a whole list (startup/bootstrap) and is idempotent.
function rememberThreadIdentities(threads) {
  for (const thread of threads ?? []) {
    rememberThreadCwd(thread?.id, normalizePathValue(thread?.cwd));
    // Skip a thread whose `spawn_agent` is mid-flight: it has no identity row
    // yet and would be mis-registered as a root before its real path is
    // attached. `onAgentThreadAttached` clears the flag and records the path.
    if (pendingAgentSpawnThreadIds.has(thread?.id)) {
      continue;
    }
    const record = registerThreadIdentity(getInterAgentStore(), thread, {
      deriveRoot: true,
    });
    if (record?.agentPath) {
      rememberThreadAgentPath(record.threadId, record.agentPath);
      // The normalized thread objects are freshly built per list, so attach the
      // client identity directly: the renderer reads `agentPath` from them and
      // must not depend on a second lookup.
      thread.agentPath = record.agentPath;
      thread.agentParentThreadId = record.parentThreadId;
    }
  }
}

let appServerWasConnected = false;
appServerClient.on("status", (status) => {
  if (!status.connected) {
    appServerWasConnected = false;
    for (const panel of terminalPanels()) {
      // Cloud thread buckets follow their own remote connection (see
      // handleRemoteTerminalConnectionChange); the local app-server owns the
      // rest, including local threads and the no-thread bucket.
      if (terminalTransport.isRemoteThread(panel.threadId)) {
        continue;
      }
      markRunningTerminalsLost(panel.state);
      sendTerminalPanelState(panel);
    }
  } else {
    if (shouldReconnectDirectoryWatches(appServerWasConnected, status)) {
      void backendDirectoryWatchManager.reconnect();
    }
    appServerWasConnected = nextDirectoryWatchConnectedState(status);
    for (const panel of terminalPanels()) {
      if (terminalTransport.isRemoteThread(panel.threadId)) {
        continue;
      }
      void refreshTerminalPanelSessions(panel);
    }
  }
  broadcastRuntimeStatus(status);
});

appServerClient.on("exit", (facts) => {
  void appServerSupervisor.handleExit(facts);
});

function registerAppServerRequestHandler(channel, method, buildParams) {
  ipcMain.handle(channel, async (_event, ...args) => {
    await ensureDefaultWorkspace();
    return appServerClient.request(method, buildParams(...args));
  });
}

function registerIpcHandler(channel, handler) {
  ipcMain.handle(channel, async (_event, ...args) => handler(...args));
}

registerIpcHandler("codex:clientUpdateCheck", () =>
  // The renderer cannot choose the feed or current version; main owns both
  // (clientUpdateService config + MORPHEUS_CLIENT_VERSION).
  clientUpdateService.check(),
);

registerIpcHandler("codex:clientUpdateInstall", async (options = {}) => {
  let downloadedTempDir = null;
  try {
    // The renderer cannot fetch and verify the artifact itself, so main
    // downloads the zip reported by `clientUpdateCheck` first.
    const downloaded = await clientUpdateService.download({
      zipUrl: options?.zipUrl,
      sha512: options?.sha512,
      size: options?.size,
    });
    if (!downloaded?.ok) {
      return downloaded;
    }
    downloadedTempDir = downloaded.tempDir ?? null;
    return await clientUpdateService.install({ zipPath: downloaded.zipPath });
  } finally {
    if (downloadedTempDir) {
      try {
        nodeFs.rmSync(downloadedTempDir, { force: true, recursive: true });
      } catch {}
    }
  }
});

registerIpcHandler("codex:clientUpdateRelaunch", async () => {
  const result = await appRelaunch.requestRelaunch("client update");
  if (result?.ok === true && result.relaunching === true) {
    return { ok: true, relaunching: true };
  }
  return {
    ok: false,
    relaunching: false,
    reason: result?.reason ?? "Application relaunch is unavailable",
  };
});

ipcMain.handle("codex:showSystemNotification", async (_event, payload) =>
  showSystemNotification(payload, { Notification }),
);

ipcMain.handle("codex:reportRendererContext", async (event, payload = {}) => {
  const window = applicationWindowForEvent(windows, event);
  if (!window || window.isDestroyed()) {
    return { ok: false };
  }
  const threadId =
    typeof payload?.threadId === "string"
      ? payload.threadId.slice(0, 240)
      : null;
  rendererThreadContextByWindowId.set(window.id, threadId);
  return { ok: true };
});

ipcMain.handle("codex:reportRendererFatal", async (event, payload = {}) => {
  const { window, controller } = rendererRecoveryControllerForEvent(event);
  if (!controller || quittingAfterAppServerStop || fatalPayloadExitRequested) {
    return { ok: false };
  }
  const generation = normalizeRendererGeneration(payload?.generation);
  if (generation === null || generation !== controller.state().generation) {
    return { ok: false };
  }
  const result = await controller.handleFatal({
    reason:
      typeof payload?.reason === "string"
        ? payload.reason.slice(0, 240)
        : "renderer root fatal",
    threadId: rendererThreadContextByWindowId.get(window.id) ?? null,
    reportedGeneration: generation,
  });
  return { ok: result.mode !== "terminal" };
});

ipcMain.handle("codex:reportRendererHealthy", async (event, payload = {}) => {
  const { controller } = rendererRecoveryControllerForEvent(event);
  const generation = normalizeRendererGeneration(payload?.generation);
  if (!controller || generation === null) {
    return { ok: false };
  }
  return controller.reportHealthy(generation);
});

ipcMain.handle("codex:retryRendererCrash", async (event) => {
  const { controller } = rendererRecoveryControllerForEvent(event);
  if (!controller) {
    return { ok: false, reason: "Renderer recovery is unavailable" };
  }
  const result = await controller.retryCurrentThread();
  return {
    ok: Boolean(result?.ok),
    reason: result?.reason,
  };
});

ipcMain.handle("codex:openRendererSafeEntry", async (event) => {
  const { controller } = rendererRecoveryControllerForEvent(event);
  if (!controller) {
    return { ok: false, reason: "Renderer recovery is unavailable" };
  }
  const result = await controller.openSafeWorkspace();
  return {
    ok: Boolean(result?.ok),
    reason: result?.reason,
  };
});

function rendererRecoveryControllerForEvent(event) {
  const window = applicationWindowForEvent(windows, event);
  if (!window) {
    return { window: null, controller: null };
  }
  return {
    window,
    controller: rendererRecoveryByWindowId.get(window.id) ?? null,
  };
}

ipcMain.handle("codex:bootstrap", async () => {
  const listResult = await getBootstrapRuntimeRecovery().loadMetadata();
  const acpThreads = acpThreadService?.listCachedThreads?.() ?? [];
  const nativeIds = new Set((listResult.threads ?? []).map((thread) => thread.id));
  const extraThreads = acpThreads
    .filter((thread) => !nativeIds.has(thread.id))
    .map((thread) => normalizeThread(thread));
  for (const thread of extraThreads) {
    registerThreadIdentity(getInterAgentStore(), thread, { deriveRoot: true });
    rememberThreadIdentity(thread);
  }
  return {
    workspace: defaultWorkspace,
    threads: [...(listResult.threads ?? []), ...extraThreads],
    materializedSelfThreadId: listResult.materializedSelfThreadId,
    selfProjectThreadId: listResult.selfProjectThreadId,
    clientVersion,
    appServer: appServerClient.status,
  };
});

[
  [
    "codex:readConfig",
    "config/read",
    (payload = {}) => ({
      includeLayers: Boolean(payload?.includeLayers),
      cwd: payload?.cwd ?? null,
    }),
  ],
  [
    "codex:readAccount",
    "account/read",
    (payload = {}) => ({ refreshToken: Boolean(payload?.refreshToken) }),
  ],
].forEach(([channel, method, buildParams]) =>
  registerAppServerRequestHandler(channel, method, buildParams),
);

// Model catalog is per app-server: a connected cloud thread must read the
// remote sandbox's catalog (its providers/credentials live there), not the
// local stdio app-server's. Any other thread id keeps the local behavior.
ipcMain.handle("codex:listModels", async (_event, threadId) => {
  if (
    typeof threadId === "string" &&
    threadId &&
    typeof threadTransport.isAcpThread === "function" &&
    threadTransport.isAcpThread(threadId)
  ) {
    return threadTransport.request(threadId, "model/list", {
      threadId,
    });
  }
  if (
    typeof threadId === "string" &&
    threadId &&
    threadTransport.isRemoteThread(threadId)
  ) {
    return threadTransport.request(threadId, "model/list", {
      includeHidden: false,
    });
  }
  // A cloud thread whose socket is not open right now must never fall back to
  // the local catalog: its providers and credentials live in the sandbox. Fail
  // loudly so the renderer retries instead of showing local models.
  if (typeof threadId === "string" && threadId && threadTransport.isKnownRemoteThread(threadId)) {
    const error = new Error(
      "the cloud thread is not connected; its model catalog is unavailable",
    );
    error.code = "remote_not_connected";
    throw error;
  }
  await ensureDefaultWorkspace();
  return appServerClient.request("model/list", { includeHidden: false });
});

// Configuration workspace RPCs follow the same per-thread routing as
// `codex:listModels`: every layer of a cloud thread (its project layer and its
// sandbox User layer, including providers) is served by that thread's remote
// app-server; a local thread and a request without a thread stay on the local
// stdio app-server.
const workspaceConfigTransport = createWorkspaceConfigTransport({
  localClient: appServerClient,
  threadTransport,
  readLocalFile: readLocalFileTarget,
  previewResource: previewWorkspaceResource,
});
ipcMain.handle("codex:readWorkspaceConfig", (_event, payload) =>
  workspaceConfigTransport.read(payload),
);
ipcMain.handle("codex:readWorkspaceResource", (_event, payload) =>
  workspaceConfigTransport.readResource(payload),
);
ipcMain.handle("codex:writeWorkspaceConfig", async (_event, payload) => {
  try {
    return { ok: true, response: await workspaceConfigTransport.write(payload) };
  } catch (error) {
    // Only remote cloud-thread failures carry a message the user can act on;
    // local app-server errors keep the generic copy as before.
    const message = error?.configWriteErrorCode
      ? error.rpcMessage
      : error?.workspaceRemote
        ? error.message
        : "Configuration could not be saved. Check the connection and retry.";
    return {
      ok: false,
      error: {
        code: error?.configWriteErrorCode ?? null,
        message,
      },
    };
  }
});

ipcMain.handle("codex:androidConnectionInfo", async () => {
  await ensureDefaultWorkspace();
  await appServerClient.ready();
  return appServerClient.getMobileConnectionInfo();
});

// Cloud agent console: the renderer asks for typed facts; this process owns
// the MCP client and the control-service credentials. Failures resolve as
// typed results so the UI can distinguish "not shipped yet" from "offline".
{
  const cloudAgentApi = cloudProvider.agentApi;
  registerIpcHandler("codex:cloudAgent:instances", wrapCloudAgentIpc(async () => {
    const result = await cloudAgentApi.listInstances();
    // Every instance row names a cloud thread (or its pending placeholder id).
    // Remember them so the terminal panel routes to the remote app-server even
    // before (or without) an open connection, instead of the local one.
    const rows = Array.isArray(result?.structured?.instances)
      ? result.structured.instances
      : [];
    for (const row of rows) {
      for (const id of [row?.thread_id, row?.spawnId]) {
        threadTransport.rememberRemoteThread(id);
      }
    }
    return result;
  }));
  registerIpcHandler("codex:cloudAgent:servers", wrapCloudAgentIpc(() => cloudAgentApi.listServers()));
  registerIpcHandler("codex:cloudAgent:builtinModels", wrapCloudAgentIpc(() =>
    cloudAgentApi.listBuiltinModels(),
  ));
  registerIpcHandler("codex:cloudAgent:spawn", wrapCloudAgentIpc((input) => cloudAgentApi.spawnInstance(input)));
  registerIpcHandler("codex:cloudAgent:get", wrapCloudAgentIpc((threadId) => cloudAgentApi.getInstance(threadId)));
  registerIpcHandler("codex:cloudAgent:botSetupStart", wrapCloudAgentIpc((name) =>
    cloudAgentApi.startBotSetup(name),
  ));
  registerIpcHandler("codex:cloudAgent:botSetupPoll", wrapCloudAgentIpc((setupId) =>
    cloudAgentApi.pollBotSetup(setupId),
  ));
  registerIpcHandler("codex:cloudAgent:delete", wrapCloudAgentIpc(async (threadId) => {
    const result = await cloudAgentApi.deleteInstance(threadId);
    if (result?.ok) {
      try {
        await remoteThreadRegistry.disconnect(threadId);
      } catch {
        // The delete already succeeded; connection cleanup is best effort.
      }
    }
    return result;
  }));
  registerIpcHandler("codex:cloudAgent:resume", wrapCloudAgentIpc((threadId) =>
    cloudAgentApi.resumeInstance(threadId),
  ));
  registerIpcHandler("codex:cloudAgent:projectTasksSnapshot", wrapCloudAgentIpc((threadId) =>
    cloudAgentApi.projectTasksSnapshot(threadId),
  ));
  registerIpcHandler("codex:cloudAgent:projectTasksCreate", wrapCloudAgentIpc((threadId, payload) =>
    cloudAgentApi.projectTasksCreate(threadId, payload),
  ));
}

// Cloud transport: sign in once, then connect one remote app-server per cloud
// thread. The renderer only ever sees typed facts (username, connection
// state); the console session cookie, connect ticket and `?jwt_token=` URL stay
// in this process.
{
  registerIpcHandler("codex:cloudLogin", async () => {
    const result = await cloudAuth.login();
    broadcastCloudAuthChanged();
    if (result?.ok) {
      scheduleCloudSessionRefresh();
    }
    return result;
  });
  registerIpcHandler("codex:cloudLogout", async () => {
    const result = await cloudAuth.logout();
    if (cloudRefreshTimer) {
      clearTimeout(cloudRefreshTimer);
      cloudRefreshTimer = null;
    }
    if (result?.ok) {
      try {
        await remoteThreadRegistry.closeAll("cloud logout");
      } catch {
        // Logout already succeeded; socket cleanup is best effort.
      }
    }
    broadcastCloudAuthChanged();
    return result;
  });
  registerIpcHandler("codex:cloudStatus", async () => {
    const snapshot = await runCloudSessionRefresh();
    if (snapshot.loggedIn) {
      scheduleCloudSessionRefresh();
    }
    return {
      loggedIn: snapshot.loggedIn,
      username: snapshot.username,
      ...remoteThreadRegistry.status(),
    };
  });
  registerIpcHandler("codex:connectCloudThread", (threadId) => {
    threadTransport.rememberRemoteThread(threadId);
    return remoteThreadRegistry.connect(threadId).then((result) => {
      if (result && result.ok === false && result.code === "login_required") {
        broadcastCloudAuthChanged();
      }
      return result;
    });
  });
  registerIpcHandler("codex:disconnectCloudThread", (threadId) =>
    remoteThreadRegistry.disconnect(threadId),
  );
}

function wrapCloudAgentIpc(handler) {
  return async (...args) => {
    const result = await handler(...args);
    if (result && result.ok === false && result.code === "login_required") {
      // The provider already attempted one refresh. Broadcast the resulting
      // auth snapshot so the renderer flips to signed-out immediately without
      // issuing a second refresh request.
      broadcastCloudAuthChanged();
    }
    return result;
  };
}

void runCloudSessionRefresh();

[
  ["codex:startAccountLogin", "account/login/start", (payload) => payload],
  ["codex:cancelAccountLogin", "account/login/cancel", (payload) => payload],
  // `account/logout` takes `Option<()>` params; sending `{}` fails serde
  // (`expected unit`), so omit `params` entirely (JSON.stringify drops
  // undefined), matching the protocol's documented request shape.
  ["codex:logoutAccount", "account/logout", () => undefined],
].forEach(([channel, method, buildParams]) =>
  registerAppServerRequestHandler(channel, method, buildParams),
);

// The native app-server advertises the native runtime; ACP providers are
// client-owned and merged in here so the new-thread form can offer both.
ipcMain.handle("codex:listThreadProviders", async (_event, cwd = defaultWorkspace) => {
  await ensureDefaultWorkspace();
  let native = null;
  try {
    native = await appServerClient.request("threadProvider/list", { cwd });
  } catch (error) {
    console.warn(
      "[acp] native thread provider listing failed; returning ACP providers only",
      error?.message ?? error,
    );
  }
  const acp = acpProviderCatalog?.list?.() ?? [];
  const seen = new Set();
  const data = [];
  for (const provider of [...(native?.data ?? []), ...acp]) {
    if (!provider || typeof provider.id !== "string" || seen.has(provider.id)) {
      continue;
    }
    seen.add(provider.id);
    data.push(provider);
  }
  return { data };
});

ipcMain.handle("codex:selectProjectDirectory", async (event, defaultPath) => {
  const window = applicationWindowForEvent(windows, event);
  const result = await dialog.showOpenDialog(window ?? undefined, {
    defaultPath:
      typeof defaultPath === "string" ? defaultPath : defaultWorkspace,
    properties: ["openDirectory"],
  });
  if (result.canceled || result.filePaths.length === 0) {
    return { path: null };
  }
  return { path: result.filePaths[0] };
});

// VSCode-style "Open file…": a single file anywhere on disk. The chosen path
// is handed to the existing `codex:readLocalFile` path, so it reuses the same
// local-link check and file-type checks as every other preview.
ipcMain.handle("codex:selectLocalFile", async (event, defaultPath) => {
  const window = applicationWindowForEvent(windows, event);
  return selectLocalFileWithDialog({
    dialog,
    window,
    defaultPath,
    fallbackPath: defaultWorkspace,
  });
});

ipcMain.handle("codex:listSkills", async (_event, cwd = defaultWorkspace) => {
  await ensureDefaultWorkspace();
  return listSkills(cwd);
});

ipcMain.handle("codex:createThread", async (_event, payload) => {
  await ensureDefaultWorkspace();
  const chatCompatCwd = buildChatCompatCwd(app.getPath("userData"));
  if (payload?.threadMode === "chat") {
    await fs.mkdir(chatCompatCwd, { recursive: true });
  }
  const requestedProvider =
    typeof payload?.threadProvider === "string" ? payload.threadProvider.trim() : "";
  const createCwd = payload?.threadMode === "chat" ? chatCompatCwd : payload?.cwd;
  // Root agent paths are a client-owned namespace: two roots for the same cwd
  // must not silently share `/source_workspace`. Check before touching the
  // backend so a conflict never creates an orphan thread.
  const plannedPath = rootAgentPathGate.planPath({
    threadMode: payload?.threadMode,
    cwd: createCwd,
  });
  const preConflict = rootAgentPathGate.checkConflict(plannedPath);
  if (preConflict) {
    throw rootAgentPathGate.conflictError(plannedPath, preConflict);
  }
  const releaseReservation = rootAgentPathGate.reserve(plannedPath);
  try {
    if (requestedProvider && acpProviderCatalog?.has?.(requestedProvider)) {
      const name = resolveInitialThreadName(payload);
      const created = await acpThreadService.createThread({
        ...payload,
        ...(createCwd ? { cwd: createCwd } : {}),
        name,
      });
      let applied;
      try {
        applied = await applyAcpThreadRunConfig({
          acpThreadService,
          thread: created.thread,
          providerId: requestedProvider,
          model: payload?.model,
          reasoningEffort: payload?.reasoningEffort,
          serviceTier: payload?.serviceTier,
        });
      } catch (error) {
        await Promise.resolve(acpThreadService.archiveThread?.(created.thread.id)).catch(
          () => {},
        );
        throw error;
      }
      const thread = applied.thread;
      const runtime = {
        model: thread.model ?? null,
        modelProvider: thread.modelProvider ?? null,
        reasoningEffort: thread.reasoningEffort ?? null,
        serviceTier: thread.serviceTier ?? null,
      };
      rememberThreadRuntime(thread.id, runtime);
      const claimed = rootAgentPathGate.claim(thread);
      if (!claimed.ok) {
        // Do not leave an unregistered ACP session behind: tear it down before
        // surfacing the typed conflict.
        await Promise.resolve(acpThreadService.archiveThread?.(thread.id)).catch(
          () => {},
        );
        throw rootAgentPathGate.conflictError(
          plannedPath,
          claimed.error?.message ?? "another thread",
        );
      }
      rememberThreadIdentity(thread);
      return { thread: normalizeThread(thread, runtime) };
    }
    const params = buildCreateThreadStartParams(payload, { chatCompatCwd });
    const start = await appServerClient.request("thread/start", params);

    const name = resolveInitialThreadName(payload);
    if (name) {
      await appServerClient.request("thread/name/set", {
        threadId: start.thread.id,
        name,
      });
    }

    const runtime = {
      model: start.model ?? null,
      modelProvider: start.modelProvider ?? null,
      reasoningEffort: start.reasoningEffort ?? null,
      serviceTier: start.serviceTier ?? null,
    };
    rememberThreadRuntime(start.thread.id, runtime);
    // A UI-created thread is always a root: claim its client identity now (the
    // server no longer assigns one) so a task tool call in between does not fall
    // back to the cwd. `normalizeThread` then attaches the stored path.
    const claimed = rootAgentPathGate.claim({
      ...start.thread,
      name: name ?? start.thread.name,
    });
    if (!claimed.ok) {
      // Roll the backend thread back so a conflict cannot leave an orphan.
      await Promise.resolve(
        appServerClient.request("agent/delete", { threadId: start.thread.id }),
      ).catch(() => {});
      throw rootAgentPathGate.conflictError(
        plannedPath,
        claimed.error?.message ?? "another thread",
      );
    }
    rememberThreadIdentity(start.thread);
    return {
      thread: normalizeThread(
        name ? { ...start.thread, name } : start.thread,
        runtime,
      ),
    };
  } finally {
    releaseReservation();
  }
});

ipcMain.handle("codex:getSelfProject", async () => {
  const project = await ensureSelfProjectForCurrentApp();
  return { project };
});

ipcMain.handle("codex:startSelfCommand", async (_event, payload = {}) => {
  const project = await ensureSelfProjectForCurrentApp();
  if (!project) {
    throw new Error("Self project is only available from a packaged app.");
  }
  const threads = await listAllThreads(appServerClient, normalizeThread);
  rememberThreadIdentities(threads);
  const result = await sendSelfCommandToThread({
    appServerClient,
    loadThreadForTurn: async (threadId) =>
      (await subscribeThread(threadId)).thread ?? null,
    normalizeThread,
    persistSystemThreadId: persistCurrentSystemSelfThreadId,
    project,
    rememberThreadRuntime,
    startThreadTurn,
    text: payload?.text,
    threads,
  });
  return {
    project,
    materializedSelfThreadId: result.materializedSelfThreadId,
    thread: result.thread,
    turn: result.turn,
  };
});

ipcMain.handle("codex:archiveThread", async (_event, threadId) => {
  // Token revoke has one owner per thread kind: the ACP service revokes (and
  // forgets the thread kind) inside its own archive; main only revokes native
  // threads, whose transport never goes through the ACP service.
  const acpThread = threadTransport.isAcpThread(threadId);
  await threadTransport.request(threadId, "thread/archive", { threadId });
  threadRuntimeById.delete(threadId);
  purgeSchedulesForThread(threadId);
  if (!acpThread) browserMcpServer.revokeThreadToken?.(threadId);
  // Retire the client-owned identity too, or the archived agent keeps being
  // listed/addressable (`closed_at IS NULL`). The server archive cascades to the
  // subtree, so retire the client subtree as well. Idempotent: `close_agent`
  // may have closed rows already, and repeat archive must not error.
  archiveThreadIdentityCleanup(getInterAgentStore(), threadId);
  threadAgentPathById.delete(threadId);
  return { ok: true };
});

ipcMain.handle("codex:deleteAgent", async (_event, threadId) => {
  const acpThread = threadTransport.isAcpThread(threadId);
  const response = await threadTransport.request(threadId, "agent/delete", { threadId });
  const deletedThreadIds = Array.isArray(response?.deletedThreadIds)
    ? response.deletedThreadIds
    : [];
  for (const deletedThreadId of deletedThreadIds) {
    threadRuntimeById.delete(deletedThreadId);
    purgeSchedulesForThread(deletedThreadId);
    if (!(acpThread && deletedThreadId === threadId)) {
      browserMcpServer.revokeThreadToken?.(deletedThreadId);
    }
    if (threadTransport.isRemoteThread(deletedThreadId)) {
      void remoteThreadRegistry.disconnect(deletedThreadId);
    }
  }
  if (!acpThread) browserMcpServer.revokeThreadToken?.(threadId);
  // Always retire the requested thread too: `AlreadyDeleted` returns an empty
  // list, but its client identity (and its subtree) must still be closed (the
  // ghost-agent case).
  deleteAgentIdentityCleanup(getInterAgentStore(), threadId, deletedThreadIds);
  threadAgentPathById.delete(threadId);
  for (const deletedThreadId of deletedThreadIds) {
    threadAgentPathById.delete(deletedThreadId);
  }
  return response;
});

ipcMain.handle(
  "codex:readThread",
  async (_event, threadId, includeTurns = true) => {
    return readThread(
      threadId,
      includeTurns,
      threadRuntimeById.get(threadId) ?? null,
    );
  },
);

ipcMain.handle("codex:setThreadRunConfig", async (_event, payload) => {
  return setThreadRunConfig(payload);
});

ipcMain.handle("codex:subscribeThread", async (_event, threadId) => {
  return subscribeThread(threadId);
});

ipcMain.handle("codex:unsubscribeThread", async (_event, threadId) => {
  return unsubscribeThread(threadId);
});

ipcMain.handle("codex:compactThread", async (_event, threadId) => {
  return threadTransport.request(threadId, "thread/compact/start", {
    threadId,
  });
});

ipcMain.handle("codex:getThreadGoal", async (_event, threadId) => {
  const response = await threadTransport.request(threadId, "thread/goal/get", {
    threadId,
  });
  return {
    goal: response.goal ? normalizeThreadGoal(response.goal) : null,
  };
});

ipcMain.handle("codex:setThreadGoal", async (_event, payload) => {
  const response = await threadTransport.request(payload.threadId, "thread/goal/set", {
    threadId: payload.threadId,
    objective: payload.objective,
    status: payload.status,
  });
  return {
    goal: normalizeThreadGoal(response.goal),
  };
});

ipcMain.handle("codex:clearThreadGoal", async (_event, threadId) => {
  return threadTransport.request(threadId, "thread/goal/clear", {
    threadId,
  });
});

ipcMain.handle("codex:openLink", async (_event, target) => {
  await openLinkTarget(target);
  return { ok: true };
});

ipcMain.handle("codex:browser:show", async (event, bounds) => {
  const panel = browserPanelForEvent(event);
  const surfaceId = browserSurfaceIdFromPayload(bounds);
  const tabId = browserTabIdFromPayload(bounds);
  setBrowserPanelBounds(panel, browserBoundsFromPayload(bounds), {
    surfaceId,
    tabId,
  });
  attachBrowserPanel(panel, {
    surfaceId,
    tabId,
  });
  return browserPanelState(panel);
});

ipcMain.handle("codex:browser:hide", async (event, options) => {
  const panel = browserPanelForEvent(event);
  detachBrowserPanel(panel, {
    surfaceId: browserSurfaceIdFromPayload(options),
  });
  return browserPanelState(panel);
});

ipcMain.handle("codex:browser:capture", async (event, options) => {
  const panel = browserPanelForEvent(event);
  const surfaceId = browserSurfaceIdFromPayload(options);
  const tabId =
    browserTabIdFromPayload(options) ??
    panel.attachedTabIdBySurfaceId.get(surfaceId) ??
    null;
  const tab = tabId
    ? findBrowserPanelTab(panel, tabId)
    : activeBrowserPanelTab(panel);
  if (!tab || tab.view.webContents.isDestroyed()) {
    return { dataUrl: null };
  }
  const image = await tab.view.webContents.capturePage();
  return { dataUrl: image.isEmpty() ? null : image.toDataURL() };
});

ipcMain.handle("codex:browser:setBounds", async (event, bounds) => {
  const panel = browserPanelForEvent(event);
  setBrowserPanelBounds(panel, browserBoundsFromPayload(bounds), {
    surfaceId: browserSurfaceIdFromPayload(bounds),
    tabId: browserTabIdFromPayload(bounds),
  });
  return browserPanelState(panel);
});

ipcMain.handle("codex:browser:navigate", async (event, payload) => {
  const panel = browserPanelForEvent(event);
  const tab = browserPanelTabForPayload(panel, payload);
  if (!tab) {
    throw new Error("Browser panel tab not found");
  }
  const normalized = normalizeBrowserTarget(browserTargetFromPayload(payload));
  if (!normalized.ok) {
    throw new Error(normalized.reason);
  }
  tab.state.error = null;
  if (payload && typeof payload === "object") {
    panel.activeTabId = tab.id;
  }
  await loadBrowserPanelTabUrl(panel, tab, normalized.url, {
    surfaceId: browserSurfaceIdFromPayload(payload),
  });
  return browserPanelState(panel);
});

ipcMain.handle("codex:browser:newTab", async (event, targetOrOptions) => {
  const panel = browserPanelForEvent(event);
  const options =
    targetOrOptions && typeof targetOrOptions === "object"
      ? targetOrOptions
      : { target: targetOrOptions, activate: true };
  const target = options.target;
  const activate = options.activate !== false;
  const threadId =
    typeof options.threadId === "string" && options.threadId.trim()
      ? options.threadId
      : null;
  const normalized =
    typeof target === "string" && target.trim()
      ? normalizeBrowserTarget(target)
      : { ok: true, url: null };
  if (!normalized.ok) {
    throw new Error(normalized.reason);
  }
  const surfaceId = browserSurfaceIdForVisibleAction(
    options,
    panel.visibleSurfaceIds,
  );
  const tab = normalized.url
    ? await createBrowserPanelTabWithNavigation(
        panel,
        { activate, surfaceId, target: normalized.url, threadId },
        {
          closeTab: closeBrowserPanelTab,
          createTab: createBrowserPanelTab,
          loadTabUrl: loadBrowserPanelTabUrl,
          selectTab: selectBrowserPanelTab,
        },
      )
    : await createBrowserPanelTab(panel, { activate, threadId });
  return browserPanelState(panel);
});

ipcMain.handle("codex:browser:selectTab", async (event, tabId) => {
  const panel = browserPanelForEvent(event);
  if (!selectBrowserPanelTab(panel, tabId)) {
    throw new Error("Browser tab not found");
  }
  return browserPanelState(panel);
});

ipcMain.handle("codex:browser:closeTab", async (event, tabId) => {
  const panel = browserPanelForEvent(event);
  await closeBrowserPanelTab(panel, tabId);
  return browserPanelState(panel);
});

ipcMain.handle("codex:browser:goBack", async (event, options) => {
  const panel = browserPanelForEvent(event);
  const tab = browserPanelTabForPayload(panel, options);
  if (tab) {
    const navigation = browserNavigation(tab.view.webContents);
    if (navigation.canGoBack()) {
      navigation.goBack();
    }
  }
  return browserPanelState(panel);
});

ipcMain.handle("codex:browser:goForward", async (event, options) => {
  const panel = browserPanelForEvent(event);
  const tab = browserPanelTabForPayload(panel, options);
  if (tab) {
    const navigation = browserNavigation(tab.view.webContents);
    if (navigation.canGoForward()) {
      navigation.goForward();
    }
  }
  return browserPanelState(panel);
});

ipcMain.handle("codex:browser:reload", async (event, options) => {
  const panel = browserPanelForEvent(event);
  const tab = browserPanelTabForPayload(panel, options);
  if (tab && tab.view.webContents.getURL()) {
    const navigationSequence = ++tab.navigationSequence;
    tab.pendingDeferredFailure = null;
    tab.pendingNavigationSequence = navigationSequence;
    tab.pendingNavigationRequiresVisiblePanel = true;
    tab.pendingNavigationSurfaceId = browserSurfaceIdFromPayload(options);
    tab.pendingNavigationStartUrl = tab.state.url || null;
    tab.pendingNavigationTarget = tab.view.webContents.getURL() || null;
    scheduleBrowserPanelPendingNavigationTimeout(
      panel,
      tab,
      navigationSequence,
    );
    tab.state.error = null;
    tab.state.loading = true;
    tab.view.webContents.reload();
  }
  return browserPanelState(panel);
});

ipcMain.handle("codex:browser:openDevTools", async (event, options) => {
  const panel = browserPanelForEvent(event);
  openBrowserPanelDevToolsForSurface(panel, options);
  return browserPanelState(panel);
});

ipcMain.handle("codex:browser:stop", async (event, options) => {
  const panel = browserPanelForEvent(event);
  const tab = browserPanelTabForPayload(panel, options);
  if (tab) {
    stopBrowserPanelNavigation(tab);
  }
  sendBrowserPanelState(panel);
  return browserPanelState(panel);
});

ipcMain.handle("codex:setUiLocale", (event, locale) => {
  const window = applicationWindowForEvent(windows, event);
  if (!window || rootContentsForWindow(window) !== event.sender ||
      event.senderFrame !== event.sender.mainFrame) {
    throw new Error("UI locale requires the application main frame");
  }
  return { locale: updateBrowserUiLocale(browserPanelForWindow(window), locale) };
});

ipcMain.handle("codex:browser:annotation:set", async (event, options) => {
  const panel = browserPanelForEvent(event);
  const tab = requireAttachedBrowserTab(panel, options);
  if (!tab || tab.view.webContents.isDestroyed()) {
    throw new Error("Browser tab is no longer available");
  }
  if (typeof options?.enabled !== "boolean") {
    throw new TypeError("Browser annotation enabled must be a boolean");
  }
  tab.annotationEnabled = options.enabled;
  advanceBrowserPageAnnotationGeneration(tab);
  sendBrowserPageAnnotationCommand(tab, panel.uiLocale);
  return {
    enabled: tab.annotationEnabled,
    generation: tab.annotationGeneration,
    tabId: tab.id,
  };
});

ipcMain.handle("codex:browser:review-image:read", async (event, payload) => {
  const panel = browserPanelForEvent(event);
  const tab = findBrowserPanelTab(panel, payload?.tabId);
  const binding = tab ? trustedReviewImageBinding(tab) : null;
  if (!binding || typeof payload?.assetHandle !== "string") {
    throw new Error("Review image handle is no longer available");
  }
  const asset = reviewImageAssetRegistry.read(payload.assetHandle, binding);
  return {
    bytes: asset.bytes,
    mimeType: asset.mimeType,
  };
});

ipcMain.handle("codex:browser:review-image:close", async (event, payload) => {
  const panel = browserPanelForEvent(event);
  const tab = findBrowserPanelTab(panel, payload?.tabId);
  const binding = tab ? trustedReviewImageBinding(tab) : null;
  if (
    !tab ||
    !binding ||
    typeof payload?.assetHandle !== "string" ||
    typeof payload?.requestId !== "string"
  ) {
    return { ok: false };
  }
  if (!reviewImageAssetRegistry.revoke(payload.assetHandle, binding)) {
    return { ok: false };
  }
  if (!tab.view.webContents.isDestroyed()) {
    tab.view.webContents.send(REVIEW_IMAGE_GUEST_COMMAND_CHANNEL, {
      version: REVIEW_IMAGE_VERSION,
      type: "restore-focus",
      generation: tab.reviewImageGeneration,
      requestId: payload.requestId,
    });
  }
  return { ok: true };
});

ipcMain.handle(
  "codex:browser:annotation:selections",
  async (event, options) => {
    const panel = browserPanelForEvent(event);
    const tab = requireAttachedBrowserTab(panel, options);
    if (!tab || !tab.annotationEnabled || tab.view.webContents.isDestroyed()) {
      throw new Error("Browser annotation session is no longer available");
    }
    tab.view.webContents.send(
      BROWSER_PAGE_ANNOTATION_COMMAND_CHANNEL,
      createBrowserPageAnnotationSelectionCommand({
        acceptedSelectionIds: options?.acceptedSelectionIds,
        error: options?.error,
        generation: tab.annotationGeneration,
        retainedSelectionIds: options?.retainedSelectionIds,
        previewSelectionId: options?.previewSelectionId,
        restoredSelections: options?.restoredSelections,
      }),
    );
    return { ok: true };
  },
);

ipcMain.on(BROWSER_PAGE_ANNOTATION_EVENT_CHANNEL, (event, payload) => {
  const resolved = resolveBrowserPageAnnotationEvent({
    event,
    payload,
    findTabByWebContents: browserPanelTabOwnerForWebContents,
  });
  if (!resolved || resolved.panel.window.isDestroyed()) {
    return;
  }
  if (
    resolved.annotationEvent.type === "cancelled" ||
    resolved.annotationEvent.type === "error"
  ) {
    disableBrowserPageAnnotation(resolved.panel, resolved.tab, {
      notifyRenderer: false,
    });
  }
  rootContentsForWindow(resolved.panel.window).send(
    BROWSER_ANNOTATION_RENDERER_EVENT_CHANNEL,
    {
      tabId: resolved.tab.id,
      event: resolved.annotationEvent,
    },
  );
});

ipcMain.on(REVIEW_IMAGE_GUEST_EVENT_CHANNEL, (event, payload) => {
  if (
    !event.senderFrame ||
    (() => {
      try {
        return event.senderFrame.top !== event.senderFrame;
      } catch {
        return true;
      }
    })()
  ) {
    return;
  }
  const owner = browserPanelTabOwnerForWebContents(event.sender);
  const request = normalizeReviewImageRequest(payload);
  const binding = owner ? trustedReviewImageBinding(owner.tab) : null;
  if (
    !owner ||
    !request ||
    !binding ||
    request.generation !== owner.tab.reviewImageGeneration
  ) {
    return;
  }
  if (request.errorCode || !request.relativeRef) {
    owner.tab.view.webContents.send(REVIEW_IMAGE_GUEST_COMMAND_CHANNEL, {
      version: REVIEW_IMAGE_VERSION,
      type: "rejected",
      generation: request.generation,
      requestId: request.requestId,
      code: request.errorCode ?? "invalid-ref",
    });
    return;
  }
  void resolveTrustedReviewImage({
    document: localHtmlDocumentRegistry.documentForToken(
      binding.documentToken,
    ),
    relativeRef: request.relativeRef,
  })
    .then((asset) => {
      if (
        owner.tab.view.webContents.isDestroyed() ||
        !reviewImageBindingMatches(owner.tab, binding)
      ) {
        return;
      }
      // The page lives in one surface at a time, but this channel is
      // window-level. Address the handle to the owning surface so a mounted
      // non-owner panel cannot treat it as a foreign handle and revoke it.
      const ownerSurfaceIds = browserPanelTabOwnerSurfaceIds(
        owner.panel,
        owner.tab.id,
      );
      if (ownerSurfaceIds.length === 0) {
        return;
      }
      const assetHandle = reviewImageAssetRegistry.issue({
        ...asset,
        ...binding,
      });
      for (const surfaceId of ownerSurfaceIds) {
        rootContentsForWindow(owner.panel.window).send(
          REVIEW_IMAGE_HOST_EVENT_CHANNEL,
          {
            type: "open",
            version: REVIEW_IMAGE_VERSION,
            tabId: owner.tab.id,
            surfaceId,
            requestId: request.requestId,
            assetHandle,
            alt: request.alt,
            caption: request.caption,
            source: request.source,
          },
        );
      }
    })
    .catch((error) => {
      if (!owner.tab.view.webContents.isDestroyed()) {
        owner.tab.view.webContents.send(REVIEW_IMAGE_GUEST_COMMAND_CHANNEL, {
          version: REVIEW_IMAGE_VERSION,
          type: "rejected",
          generation: request.generation,
          requestId: request.requestId,
          code:
            typeof error?.code === "string"
              ? error.code.slice(0, 64)
              : "rejected",
        });
      }
    });
});

ipcMain.handle("codex:terminal:getState", async (event, threadId) => {
  const panel = terminalPanelForThread(
    terminalPanelForEvent(event),
    threadId ?? null,
  );
  await refreshTerminalPanelSessions(panel, panel.threadId);
  return terminalPanelState(panel);
});

ipcMain.handle("codex:terminal:create", async (event, payload = {}) => {
  const panel = terminalPanelForThread(
    terminalPanelForEvent(event),
    payload.threadId ?? null,
  );
  const processId = randomUUID();
  const command = [resolveInteractiveShell()];
  const descriptor = {
    sessionId: `user:${processId}`,
    generation: processId,
    origin: "user",
    // A user terminal belongs to the thread the panel is showing, so its
    // control RPCs and its output can be routed to that thread's app-server.
    threadId: panel.threadId ?? null,
    commandItemId: null,
    processId,
    title: "",
    cwd: payload.cwd || defaultWorkspace,
    replayBase64: null,
    replayTruncated: false,
    replayThroughSequence: 0,
    size: normalizeTerminalSize(payload.size),
    canResize: true,
    canWrite: true,
    canTerminate: true,
  };
  const tab = addUserTerminal(panel.state, descriptor);
  // User shells are listed by the app-server with threadId null; remember the
  // thread that created this process so no other thread's panel adopts it.
  panel.buckets?.recordUserShellOwner?.(processId, panel.threadId);
  panel.error = null;
  sendTerminalPanelState(panel);
  void terminalRequest(panel.threadId, "command/exec", {
    command,
    processId,
    tty: true,
    disableTimeout: true,
    disableOutputCap: true,
    cwd: descriptor.cwd,
    size: normalizeTerminalSize(payload.size),
  }).catch((error) => {
    // A remote connection that is not open lands here too: the tab is marked
    // lost and never silently falls back to the local app-server.
    tab.status = "lost";
    tab.error = errorMessage(error);
    sendTerminalPanelState(panel);
  });
  return terminalPanelState(panel);
});

ipcMain.handle("codex:terminal:select", async (event, tabId, threadId) => {
  const panel = terminalPanelForTab(
    terminalPanelForEvent(event),
    threadId,
    tabId,
  );
  if (!selectTerminalTab(panel.state, tabId)) {
    throw new Error("Terminal tab not found");
  }
  sendTerminalPanelState(panel);
  return terminalPanelState(panel);
});

ipcMain.handle("codex:terminal:focusCommand", async (event, command) => {
  if (
    !command ||
    typeof command.threadId !== "string" ||
    typeof command.commandItemId !== "string" ||
    (command.processId !== undefined &&
      command.processId !== null &&
      typeof command.processId !== "string")
  ) {
    throw new Error("Live command is no longer available");
  }
  const panel = terminalPanelForThread(
    terminalPanelForEvent(event),
    command.threadId,
  );
  const refreshed = await refreshTerminalPanelSessions(panel, command.threadId);
  const liveSession = refreshed
    ? liveCommandSessionForTerminalFocus(panel.state, command)
    : null;
  const focusDescriptor = commandFocusDescriptorForTerminalFocus(
    command,
    liveSession,
    { liveSessionRefreshed: refreshed },
  );
  if (!focusDescriptor) {
    throw new Error("Live command is no longer available");
  }
  const tab = focusCommandTerminal(
    panel.state,
    applyCommandOutputCacheToDescriptor(panel.state, focusDescriptor),
  );
  panel.error = null;
  sendTerminalPanelState(panel);
  return { state: terminalPanelState(panel), tabId: tab.id };
});

ipcMain.handle("codex:terminal:close", async (event, tabId, threadId) => {
  const panel = terminalPanelForTab(
    terminalPanelForEvent(event),
    threadId,
    tabId,
  );
  const closingTab = panel.state.tabs.find((tab) => tab.id === tabId) ?? null;
  if (!closeTerminalTab(panel.state, tabId)) {
    throw new Error("Terminal tab not found");
  }
  if (closingTab?.origin === "user") {
    panel.userTerminalResumeTokens.delete(closingTab.processId);
  }
  pruneInactiveUserResumeTokens(panel.state.tabs, panel.userTerminalResumeTokens);
  sendTerminalPanelState(panel);
  return terminalPanelState(panel);
});

ipcMain.handle("codex:terminal:write", async (event, payload) => {
  const panel = terminalPanelForTab(
    terminalPanelForEvent(event),
    payload.threadId,
    payload.tabId,
  );
  const tab = requireTerminalTab(panel, payload.tabId);
  if (!terminalTabSupports(tab, "write")) {
    throw new Error(
      "Terminal input is not supported by this execution environment",
    );
  }
  await terminalRequest(
    terminalControlThreadId(panel, tab),
    "terminal/session/write",
    {
      ...terminalControlTarget(panel, tab),
      deltaBase64: payload.deltaBase64,
    },
  );
  return { ok: true };
});

ipcMain.handle("codex:terminal:resize", async (event, payload) => {
  const panel = terminalPanelForTab(
    terminalPanelForEvent(event),
    payload.threadId,
    payload.tabId,
  );
  const tab = requireTerminalTab(panel, payload.tabId);
  if (!terminalTabSupports(tab, "resize")) {
    throw new Error(
      "Terminal resize is not supported by this execution environment",
    );
  }
  const size = normalizeTerminalSize(payload.size);
  await terminalRequest(
    terminalControlThreadId(panel, tab),
    "terminal/session/resize",
    {
      ...terminalControlTarget(panel, tab),
      size,
    },
  );
  if (setTerminalTabSize(tab, size)) {
    sendTerminalPanelState(panel);
  }
  return { ok: true };
});

ipcMain.handle(
  "codex:terminal:updatePreferredSize",
  async (_event, payload) => {
    const threadId =
      typeof payload?.threadId === "string" ? payload.threadId : "";
    if (!threadId) {
      throw new Error("Thread id is required to update terminal size");
    }
    await terminalRequest(threadId, "terminal/preferredSize/update", {
      threadId,
      size: normalizeTerminalSize(payload.size),
    });
    return { ok: true };
  },
);

ipcMain.handle("codex:readLocalFile", async (event, target, options = {}) => {
  const window = applicationWindowForEvent(windows, event);
  const selectedThreadId = window
    ? rendererThreadContextByWindowId.get(window.id) ?? null
    : null;
  const requestedThreadId =
    typeof options?.threadId === "string" ? options.threadId : null;
  if (
    options?.preferLocalHtml === true &&
    (!selectedThreadId || requestedThreadId !== selectedThreadId)
  ) {
    throw new Error("Local document thread context is unavailable");
  }
  const localHtmlContext =
    options?.preferLocalHtml === true
      ? await persistedLocalHtmlContext(selectedThreadId)
      : null;
  return readLocalFileTarget(target, { localHtmlContext });
});
registerIpcHandler("codex:writeLocalFile", (target, content) =>
  writeLocalFileTarget(target, content, defaultWorkspace),
);
// Listing a directory is also the moment the renderer may expand it. Register
// the directory on the renderer's active backend watch so nested changes keep
// reaching the tree without widening the IPC surface.
ipcMain.handle("codex:listLocalDirectory", async (event, target) => {
  const listing = await listLocalDirectoryTarget(target);
  const active = localDirectoryWatchCoordinator.getActive(event.sender.id);
  if (active && isSameOrDescendantDirectory(active.watch.rootPath, listing.path)) {
    await active.watch.addDirectory(listing.path);
  }
  return listing;
});
ipcMain.handle("codex:fileTree:watch", async (event, target) => {
  const sender = event.sender;
  const senderId = sender.id;
  ensureLocalDirectoryWatchOwner(sender);
  const result = await localDirectoryWatchCoordinator.start({
    ownerId: senderId,
    resolveRootPath: resolveLocalDirectoryPath,
    target,
    createWatch: (rootPath) => {
      const watchId = randomUUID();
      const watch = backendDirectoryWatchManager.createWatch({
        rootPath,
        watchId,
        onChanged: (changedPaths) => {
          if (
            sender.isDestroyed() ||
            !localDirectoryWatchCoordinator.isActive(senderId, watchId)
          ) {
            return;
          }
          sender.send("codex:fileTree:change", {
            watchId,
            rootPath,
            changedPaths,
          });
        },
        onError: () => {
          if (!sender.isDestroyed()) {
            sender.send("codex:fileTree:change", {
              watchId,
              rootPath,
              changedPaths: [rootPath],
            });
          }
          localDirectoryWatchCoordinator.stop(senderId, watchId);
        },
      });
      return { watch, watchId };
    },
  });
  if (!result) {
    throw new Error("Directory watch request was superseded");
  }
  return result;
});

ipcMain.handle("codex:fileTree:unwatch", async (event, watchId) => {
  localDirectoryWatchCoordinator.stop(event.sender.id, watchId);
  return { ok: true };
});
registerIpcHandler("codex:readLocalImage", readLocalImageTarget);
registerIpcHandler("codex:readMarkdownImage", readMarkdownImage);
registerIpcHandler("codex:readGitSnapshot", readGitSnapshot);
registerIpcHandler("codex:readGitCommitFiles", readGitCommitFiles);
registerIpcHandler("codex:readGitCommitFileDiff", readGitCommitFileDiff);
registerIpcHandler("codex:readGitFileDiff", readGitFileDiff);

// Client-owned project task board. The renderer reads whole snapshots and
// submits create intents; model-driven reads and writes go through the
// `manage_project_tasks` tool on the morpheus_browser MCP server.
registerIpcHandler("codex:projectTasks:snapshot", (payload) => {
  try {
    return getProjectTaskStore().getSnapshot(payload?.cwd);
  } catch (error) {
    return {
      ok: false,
      error: {
        code: "snapshotFailed",
        message: errorMessage(error),
      },
    };
  }
});
registerIpcHandler("codex:projectTasks:create", (payload) => {
  let result;
  try {
    const creatorThreadId =
      typeof payload?.threadId === "string" && payload.threadId
        ? payload.threadId
        : null;
    result = getProjectTaskStore().createTask({
      projectPath: payload?.cwd,
      title: payload?.title,
      description: payload?.description,
      idempotencyKey: payload?.idempotencyKey,
      creatorThreadId,
      creatorAgentPath: threadAgentPathFor(creatorThreadId),
    });
  } catch (error) {
    return {
      ok: false,
      error: {
        code: "createFailed",
        message: errorMessage(error),
      },
    };
  }
  // Notify other renderers of the new task. The creator refetches on its own,
  // but a second window showing the same project must also update.
  if (result?.ok && !result.replayed) {
    broadcastProjectTasksChanged(
      normalizeProjectPath(payload?.cwd) ?? payload?.cwd,
      result.version,
    );
  }
  return result;
});
registerIpcHandler("codex:lspDefinition", (payload) =>
  lspManager.definition({
    filePath: payload.path,
    line: payload.line,
    column: payload.column,
  }),
);

registerIpcHandler("codex:lspStatus", (filePath) =>
  lspManager.status(filePath),
);

ipcMain.handle("codex:sendMessage", async (_event, payload) => {
  // `thread/input` is the single send entry point. It carries the turn-scoped
  // overrides (model/effort/serviceTier/cwd) on the same params, injects into
  // the running turn or starts a new one when idle, and (with
  // `queueForNextTurn`) parks the item on the idle next-turn queue instead.
  const inputRequest = buildThreadInputRequest(payload);
  if (!inputRequest) {
    throw new Error("sendMessage requires non-empty input");
  }
  return startThreadTurn(payload, inputRequest);
});

ipcMain.handle("codex:interruptTurn", async (_event, payload) => {
  return threadTransport.request(payload.threadId, "turn/interrupt", {
    threadId: payload.threadId,
    turnId: payload.turnId,
  });
});

ipcMain.handle("codex:respondServerRequest", async (_event, payload) => {
  await threadTransport.respondToServerRequest(
    payload.requestId,
    payload.result,
  );
  return { ok: true };
});

ipcMain.handle("codex:rejectServerRequest", async (_event, payload) => {
  await threadTransport.rejectServerRequest(
    payload.requestId,
    payload.message,
    payload.code,
  );
  return { ok: true };
});

function userInputRequestIdFromPayload(payload) {
  const requestId = typeof payload?.requestId === "string" ? payload.requestId : "";
  return requestId || null;
}

ipcMain.handle("codex:userInput:respond", async (_event, payload) => {
  const requestId = userInputRequestIdFromPayload(payload);
  if (!requestId) {
    return { ok: false, code: "invalid_arguments" };
  }
  return userInputBroker.respond(requestId, payload?.answers);
});

ipcMain.handle("codex:userInput:cancel", async (_event, payload) => {
  const requestId = userInputRequestIdFromPayload(payload);
  if (!requestId) {
    return { ok: false, code: "invalid_arguments" };
  }
  return userInputBroker.cancel(requestId, "cancelled");
});

let payloadWindowActivationPromise = null;
async function activateCurrentPayloadWindow() {
  if (payloadWindowActivationPromise) {
    return payloadWindowActivationPromise;
  }
  payloadWindowActivationPromise = (async () => {
    const window = [...windows]
      .reverse()
      .find((candidate) => !candidate.isDestroyed());
    if (window) {
      if (window.isMinimized?.()) {
        window.restore();
      }
      window.show();
      window.focus();
      return window;
    }
    await ensureDefaultWorkspace();
    return createWindow();
  })().finally(() => {
    payloadWindowActivationPromise = null;
  });
  return payloadWindowActivationPromise;
}

function requestPayloadWindowActivation() {
  return payloadStartupReady.then(() =>
    fatalPayloadExitRequested ? null : activateCurrentPayloadWindow());
}

if (payloadLaunchClaim.ok) {
  app
    .whenReady()
    .then(async () => {
      registerLocalFilePreviewProtocol(protocol);
      registerLocalFilePreviewProtocol(
        session.fromPartition(browserSessionPartition).protocol,
      );
      startRemoteDebuggingCompatibilityProxy();
      configurePermissionHandlers(
        session.defaultSession,
        ({ webContents, permission }) =>
          allowDefaultSessionPermission({
            webContents,
            permission,
            isBrowserPanelWebContents,
          }),
      );
      configurePermissionHandlers(
        session.fromPartition(browserSessionPartition),
        allowBrowserPanelPermission,
      );
      void ensureDefaultWorkspace()
        .then(async () => {
          await appServerClient.ready();
          const window = await restoreBrowserStartupWindows();
          resolvePayloadStartupReady();
          // Keep the first window visible before a system permission prompt can
          // wait for user input.
          void primeMicrophoneAccessPrompt();
          return window;
        })
        .catch(handleStartupError);
      app.on("activate", () => {
        void requestPayloadWindowActivation().catch(handleStartupError);
      });
    })
    .catch(handleStartupError);
}

app.on("window-all-closed", () => {
  if (computerUseQuitReady || process.platform !== "darwin") {
    app.quit();
  }
});

let computerUseQuitReady = false;
let computerUseQuitInFlight = null;
// Declared here so the quit-path tests, which evaluate this region of
// main.cjs in isolation, can see the variable `closeProjectTaskStoreForQuit`
// disposes.
let interAgentStore = null;

// Close the client-owned task DB exactly once, on any quit path, so WAL state
// is checkpointed. Idempotent: close() swallows a second call.
function closeProjectTaskStoreForQuit() {
  projectTaskStore?.close();
  projectTaskStore = null;
  scheduleStore?.close();
  scheduleStore = null;
  interAgentStore?.dispose();
  interAgentStore = null;
}

app.on("before-quit", (event) => {
  closeProjectTaskStoreForQuit();
  if (computerUseQuitReady) {
    return;
  }
  event.preventDefault();
  if (computerUseQuitInFlight) {
    return;
  }
  // An application quit supersedes a runtime restart that never got to exit;
  // the quit path owns shutdown and supervision from here.
  runtimeRestartInFlight = false;
  freezeBrowserNavigationForQuit();
  quittingAfterAppServerStop = true;
  computerUseQuitInFlight = Promise.resolve()
    .then(() => stopRootWorkerDirectChildren("application quit"))
    .then(() => {
      computerUseQuitReady = true;
      app.quit();
    })
    .catch((error) => {
      resumeBrowserNavigationAfterQuitFailure();
      console.error(
        "[prototype] application quit blocked by Computer Use helper shutdown",
        errorMessage(error),
      );
    })
    .finally(() => {
      computerUseQuitInFlight = null;
    });
});

// Dispose supervision only once Electron actually commits to quitting. A
// beforeunload cancellation or a failed child cleanup leaves the app running,
// so both supervisor and restart recovery must remain usable for a retry.
app.on("will-quit", () => {
  void remoteDebuggingProxy?.close?.().catch(() => {});
  remoteDebuggingProxy = null;
  appServerSupervisor.dispose();
  bootstrapRuntimeRecovery?.dispose?.();
});

function browserPanelForEvent(event) {
  const window = applicationWindowForEvent(windows, event);
  if (!window) {
    throw new Error("Browser panel requires an active application window");
  }
  return browserPanelForWindow(window);
}

function browserPanelTabForPayload(panel, payload) {
  const tabId = browserTabIdFromPayload(payload);
  if (!tabId) {
    return activeBrowserPanelTab(panel);
  }
  return findBrowserPanelTab(panel, tabId);
}

function findBrowserPanelTab(panel, tabId) {
  return panel.tabs.find((candidate) => candidate.id === tabId) ?? null;
}

function requireAttachedBrowserTab(panel, options) {
  const surfaceId = browserSurfaceIdFromPayload(options);
  const tabId = browserTabIdFromPayload(options);
  if (!tabId || panel.attachedTabIdBySurfaceId.get(surfaceId) !== tabId) {
    throw new Error("Browser tab is no longer active on this surface");
  }
  return findBrowserPanelTab(panel, tabId);
}

function disposeWindowTerminalPanels(entry) {
  entry?.dispose?.();
}

/// Every terminal panel is scoped to one thread: a window owns a bucket map
/// keyed by thread id ("none" for no thread selected), so tabs created on one
/// thread can never leak into another thread's panel.
function terminalPanels() {
  const panels = [];
  for (const buckets of terminalPanelsByWindowId.values()) {
    panels.push(...buckets.values());
  }
  return panels;
}

function terminalPanelForEvent(event) {
  const window = applicationWindowForEvent(windows, event);
  if (!window) {
    throw new Error("Terminal panel requires an active application window");
  }
  return { window, buckets: terminalPanelBucketsForWindow(window) };
}

function terminalPanelBucketsForWindow(window) {
  const existing = terminalPanelsByWindowId.get(window.id);
  if (existing) {
    return existing;
  }
  const buckets = createTerminalPanelBuckets({
    sessionKey: terminalSessionKey,
    createPanel: (threadId) => {
      const panel = {
        window,
        buckets,
        state: createTerminalPanelState(commandOutputCache),
        error: null,
        threadId,
        refreshPromise: null,
        refreshThreadId: null,
        refreshToken: null,
        pendingNotifications: [],
        userTerminalResumeTokens: new Map(),
      };
      panel.fallbackRefreshScheduler = createTerminalRefreshScheduler({
        refresh: (targetThreadId) =>
          refreshTerminalPanelSessions(panel, targetThreadId),
      });
      return panel;
    },
  });
  terminalPanelsByWindowId.set(window.id, buckets);
  return buckets;
}

function terminalPanelForThread(holder, threadId) {
  return holder.buckets.get(threadId ?? null);
}

function terminalPanelForTab(holder, threadId, tabId) {
  return holder.buckets.forTab(threadId ?? null, tabId);
}

function terminalPanelState(panel) {
  return {
    ...terminalPanelSnapshot(panel.state),
    error: panel.error,
  };
}

function sendTerminalPanelState(panel, event = { type: "snapshot" }) {
  if (!panel.window.isDestroyed()) {
    rootContentsForWindow(panel.window).send("codex:terminal:state", {
      ...event,
      threadId: panel.threadId ?? null,
      state: terminalPanelState(panel),
    });
  }
}

function routeTerminalNotification(notification) {
  cacheTerminalNotification({ commandOutputCache }, notification);
  if (!isTerminalRelevantNotification(notification)) {
    return;
  }
  for (const panel of terminalPanels()) {
    // A remote notification is attributed to the thread whose connection sent
    // it; only the panel showing that thread may apply it. Local notifications
    // keep their existing all-panel delivery.
    if (!terminalNotificationBelongsToPanel(panel.threadId, notification)) {
      continue;
    }
    if (panel.refreshPromise) {
      if (terminalNotificationNeedsFallbackRefresh(panel, notification)) {
        panel.fallbackRefreshScheduler.request(
          notification.params?.threadId ?? null,
        );
      }
      panel.pendingNotifications.push(notification);
      if (
        panel.pendingNotifications.length > MAX_PENDING_TERMINAL_NOTIFICATIONS
      ) {
        panel.pendingNotifications.splice(
          0,
          panel.pendingNotifications.length -
            MAX_PENDING_TERMINAL_NOTIFICATIONS,
        );
      }
    } else {
      applyTerminalNotification(panel, notification, true);
    }
  }
}

function applyTerminalNotification(panel, notification, allowRefresh) {
  const params = notification.params ?? {};
  if (notification.method === "command/exec/started") {
    const tab = panel.state.tabs.find(
      (candidate) =>
        candidate.origin === "user" &&
        candidate.processId === params.processId &&
        candidate.status === "starting" &&
        terminalTabBelongsToPanel(panel, candidate, notification),
    );
    if (tab) {
      tab.generation = params.generation;
      tab.status = "running";
      if (typeof params.resumeToken === "string" && params.resumeToken) {
        panel.userTerminalResumeTokens.set(tab.processId, params.resumeToken);
      }
      sendTerminalPanelState(panel);
    }
    return;
  }
  if (
    notification.method === "item/started" &&
    params.item?.type === "commandExecution" &&
    panel.threadId === params.threadId &&
    allowRefresh
  ) {
    // A PTY is interactive as soon as the process starts, even before it
    // writes output. Listing is the runtime fact that makes the tab available.
    void refreshTerminalPanelSessions(panel);
    return;
  }
  if (notification.method === "command/exec/outputDelta") {
    const tab = panel.state.tabs.find(
      (candidate) =>
        candidate.origin === "user" &&
        candidate.processId === params.processId &&
        candidate.generation === params.generation &&
        terminalTabBelongsToPanel(panel, candidate, notification),
    );
    if (tab && appendTerminalOutput(tab, params.deltaBase64, params.sequence)) {
      tab.backgroundActivity = panel.state.activeTabId !== tab.id;
      sendTerminalPanelDelta(panel, {
        type: "delta",
        tabId: tab.id,
        deltaBase64: params.deltaBase64,
        tab: terminalTabMetadata(tab),
      });
      if (tab.hasSequenceGap && allowRefresh) {
        void refreshTerminalPanelSessions(panel);
      }
    } else if (
      !tab &&
      allowRefresh &&
      !isTerminalSessionDetached(panel.state, {
        origin: "user",
        threadId: null,
        processId: params.processId,
        generation: params.generation,
      })
    ) {
      void refreshTerminalPanelSessions(panel);
    }
    return;
  }
  if (notification.method === "command/exec/exited") {
    const tab = panel.state.tabs.find(
      (candidate) =>
        candidate.origin === "user" &&
        candidate.processId === params.processId &&
        candidate.generation === params.generation &&
        terminalTabBelongsToPanel(panel, candidate, notification),
    );
    if (tab) {
      markTerminalExited(tab, params.exitCode);
      panel.userTerminalResumeTokens.delete(tab.processId);
      sendTerminalPanelState(panel);
    }
    return;
  }
  if (notification.method === "item/commandExecution/outputDelta") {
    const tab = panel.state.tabs.find(
      (candidate) =>
        candidate.origin === "model" &&
        candidate.threadId === params.threadId &&
        candidate.commandItemId === params.itemId &&
        (candidate.processId === params.processId ||
          candidate.processId === params.itemId),
    );
    if (
      tab &&
      candidateProcessIdIsPlaceholder(tab.processId, params.itemId) &&
      typeof params.processId === "string" &&
      params.processId.length > 0
    ) {
      tab.processId = params.processId;
    }
    if (
      tab &&
      params.deltaBase64 &&
      appendTerminalOutput(tab, params.deltaBase64, params.sequence)
    ) {
      const needsLiveRefresh = terminalTabNeedsLiveSessionRefresh(tab);
      tab.backgroundActivity = panel.state.activeTabId !== tab.id;
      sendTerminalPanelDelta(panel, {
        type: "delta",
        tabId: tab.id,
        deltaBase64: params.deltaBase64,
        tab: terminalTabMetadata(tab),
      });
      if (allowRefresh && (tab.hasSequenceGap || needsLiveRefresh)) {
        if (tab.hasSequenceGap) {
          void refreshTerminalPanelSessions(panel, params.threadId);
        } else {
          panel.fallbackRefreshScheduler.request(params.threadId);
        }
      }
    } else if (
      !tab &&
      allowRefresh &&
      panel.threadId === params.threadId &&
      !isTerminalSessionDetached(panel.state, {
        origin: "model",
        threadId: params.threadId,
        processId: params.processId,
        generation: params.itemId,
      })
    ) {
      void refreshTerminalPanelSessions(panel);
    }
    return;
  }
  if (
    notification.method === "item/completed" &&
    params.item?.type === "commandExecution"
  ) {
    cacheTerminalNotification({ commandOutputCache }, notification);
    const tab = panel.state.tabs.find(
      (candidate) =>
        candidate.origin === "model" &&
        candidate.threadId === params.threadId &&
        candidate.commandItemId === params.item.id,
    );
    if (tab) {
      markTerminalExited(tab, params.item.exitCode);
      sendTerminalPanelState(panel);
    }
    if (
      !terminalTabsNeedLiveSessionRefresh(panel.state.tabs, params.threadId)
    ) {
      panel.fallbackRefreshScheduler.cancel(params.threadId);
    }
  }
}

function sendTerminalPanelDelta(panel, event) {
  if (!panel.window.isDestroyed()) {
    rootContentsForWindow(panel.window).send("codex:terminal:state", {
      ...event,
      threadId: panel.threadId ?? null,
    });
  }
}

async function refreshTerminalPanelSessions(panel, threadId = panel.threadId) {
  if (panel.refreshPromise && panel.refreshThreadId === threadId) {
    return panel.refreshPromise;
  }
  const refreshToken = {};
  panel.refreshThreadId = threadId;
  panel.refreshToken = refreshToken;
  const refreshPromise = Promise.resolve().then(async () => {
    try {
      const response = await terminalRequest(threadId, "terminal/session/list", {
        threadId,
        userResumeTokens: activeUserResumeTokens(
          panel.state.tabs,
          panel.userTerminalResumeTokens,
        ),
      });
      if (panel.threadId !== threadId) {
        return;
      }
      const sessions = panel.buckets?.sessionsFor
        ? panel.buckets.sessionsFor(panel, response.data ?? [])
        : (response.data ?? []);
      pruneInactiveUserResumeTokens(panel.state.tabs, panel.userTerminalResumeTokens);
      mergeTerminalSessions(panel.state, sessions, threadId);
      pruneLostUserResumeTokens(
        panel.state.tabs,
        panel.userTerminalResumeTokens,
        sessions,
      );
      const pendingNotifications = panel.pendingNotifications.splice(0);
      for (const notification of pendingNotifications) {
        applyTerminalNotification(panel, notification, false);
      }
      panel.error = null;
      return true;
    } catch (error) {
      if (panel.threadId === threadId) {
        panel.error = errorMessage(error);
      }
      return false;
    } finally {
      if (panel.refreshToken === refreshToken) {
        panel.refreshPromise = null;
        panel.refreshThreadId = null;
        panel.refreshToken = null;
      }
      if (panel.threadId === threadId) {
        sendTerminalPanelState(panel);
      }
    }
  });
  panel.refreshPromise = refreshPromise;
  return refreshPromise;
}

function requireTerminalTab(panel, tabId) {
  const tab = panel.state.tabs.find((candidate) => candidate.id === tabId);
  if (!tab) {
    throw new Error("Terminal tab not found");
  }
  if (tab.status !== "running" && tab.status !== "starting") {
    throw new Error("Terminal session is no longer running");
  }
  return tab;
}

/// A remote terminal notification may only touch a tab attributed to the same
/// thread. Local notifications keep matching by process/generation only.
function terminalTabBelongsToPanel(panel, tab, notification) {
  if (!notification || notification.remote !== true) {
    return true;
  }
  if (typeof tab.threadId === "string" && tab.threadId.length > 0) {
    return tab.threadId === notification.threadId;
  }
  return panel.threadId === notification.threadId;
}

/// A remote connection opened or closed: panels showing that thread either
/// refresh from the remote app-server or mark its running tabs lost.
function handleRemoteTerminalConnectionChange(threadId, connected) {
  if (typeof threadId !== "string" || !threadId) {
    return;
  }
  for (const panel of terminalPanels()) {
    if (panel.threadId !== threadId) {
      continue;
    }
    if (connected) {
      void refreshTerminalPanelSessions(panel, threadId);
    } else {
      markTerminalTabsLostForThread(panel.state, threadId);
      panel.error = CLOSED_CONNECTION_ERROR;
      sendTerminalPanelState(panel);
    }
  }
}

function resolveInteractiveShell() {
  if (process.platform === "win32") {
    return process.env.COMSPEC || "cmd.exe";
  }
  return process.env.SHELL || "/bin/zsh";
}

function browserPanelForWindow(window) {
  const existing = browserPanelsByWindowId.get(window.id);
  if (existing) {
    return existing;
  }

  if (typeof WebContentsView !== "function") {
    throw new Error("This Electron version does not support WebContentsView");
  }

  const initialBoundsUpdate = normalizeBrowserBoundsUpdate(null);
  const panel = {
    window,
    ...createBrowserPanelSurfaceState(initialBoundsUpdate),
    tabs: [],
    activeTabId: null,
    stateRevision: 0,
    uiLocale: "en",
    destroying: false,
  };
  panel.devToolsController = createBrowserPanelDevToolsController();
  panel.openDevToolsForTab = (tab) => panel.devToolsController.openForTab(tab);

  browserPanelsByWindowId.set(window.id, panel);
  return panel;
}

function startRemoteDebuggingCompatibilityProxy() {
  if (!remoteDebuggingConfig.enabled || !remoteDebuggingConfig.proxy?.enabled) {
    return;
  }
  remoteDebuggingProxy = startRemoteDebuggingProxy({
    ...remoteDebuggingConfig.proxy,
    createTarget: createBrowserPanelDebugTarget,
    logger: console,
  });
  // Do not block startup on the listener: observe readiness and surface a
  // port conflict so the user can tell the CDP endpoint never came up.
  void remoteDebuggingProxy?.ready?.then((result) => {
    if (result?.ok === false) {
      console.error(
        "[prototype] remote debugging proxy unavailable",
        JSON.stringify({ reason: result.error ?? null }),
      );
    }
  });
}

async function createBrowserPanelDebugTarget(target) {
  const targetRequest = normalizeBrowserDebugTarget(target);
  if (!targetRequest.ok) {
    throw new Error(targetRequest.reason);
  }

  const window = firstAvailableWindow();
  if (!window) {
    throw new Error(
      "No Root Worker window is available for Browser panel tabs",
    );
  }

  const panel = browserPanelForWindow(window);
  const tab = await createBrowserPanelTab(panel, { activate: true });
  try {
    if (targetRequest.url) {
      void loadBrowserPanelTabUrl(panel, tab, targetRequest.url, {
        requireVisiblePanel: false,
      }).catch((error) => {
        tab.state.loading = false;
        tab.state.error =
          errorMessage(error);
        sendBrowserPanelState(panel);
      });
    } else {
      await loadBrowserPanelTabAboutBlankBootstrap(panel, tab);
    }
    sendBrowserPanelState(panel);
    const targetId = await waitForBrowserPanelDevToolsTarget(
      tab.view.webContents,
    );
    return { targetId, tabId: tab.id };
  } catch (error) {
    await closeBrowserPanelTab(panel, tab.id);
    sendBrowserPanelState(panel);
    throw error;
  }
}

async function loadBrowserPanelTabAboutBlankBootstrap(panel, tab) {
  browserPanelTrace("bootstrap:about-blank:start", tab);
  tab.allowNextAboutBlankNavigation = true;
  try {
    await tab.view.webContents.loadURL("about:blank");
    await waitForBrowserPanelLoadStop(tab.view.webContents);
    tab.initialNavigationBootstrapped = true;
    browserPanelTrace("bootstrap:about-blank:done", tab);
  } finally {
    tab.allowNextAboutBlankNavigation = false;
    updateBrowserPanelLocationState(tab);
    browserPanelTrace("bootstrap:about-blank:state", tab);
    sendBrowserPanelState(panel);
  }
}

async function ensureBrowserPanelTabInitialNavigationBootstrap(panel, tab) {
  if (tab.initialNavigationBootstrapped || tab.view.webContents.isDestroyed()) {
    return;
  }
  const currentUrl = tab.view.webContents.getURL();
  if (!isEmptyBrowserPanelNavigationUrl(currentUrl)) {
    tab.initialNavigationBootstrapped = true;
    return;
  }
  await loadBrowserPanelTabAboutBlankBootstrap(panel, tab);
}

async function waitForBrowserPanelDevToolsTarget(webContents) {
  const deadline = Date.now() + 5_000;
  let lastError = null;
  while (Date.now() < deadline) {
    try {
      const targets = await fetchRemoteDebuggingJson("/json/list");
      const target = targets.find((candidate) => {
        if (!candidate || !candidate.id) {
          return false;
        }
        return (
          electronWebContents.fromDevToolsTargetId(candidate.id) === webContents
        );
      });
      if (target) {
        if (DEBUG_BROWSER_PANEL) {
          console.warn(
            "[prototype] browser-panel trace",
            JSON.stringify({
              event: "devtools-target:matched",
              webContentsId: webContents.id,
              targetId: target.id,
              targetUrl: target.url ?? null,
              targetTitle: target.title ?? null,
            }),
          );
        }
        return target.id;
      }
    } catch (error) {
      lastError = error;
    }
    await delay(100);
  }

  const suffix = lastError
    ? `: ${lastError instanceof Error ? lastError.message : String(lastError)}`
    : "";
  throw new Error(`Browser panel DevTools target was not published${suffix}`);
}

async function waitForBrowserPanelVisibleNavigationTarget(
  panel,
  tab,
  surfaceId = DEFAULT_BROWSER_SURFACE_ID,
) {
  ensureBrowserPanelTabAttachedForNavigation(panel, tab, {
    raise: true,
    surfaceId,
  });
  if (!remoteDebuggingConfig.enabled) {
    return;
  }
  try {
    await waitForBrowserPanelDevToolsTarget(tab.view.webContents);
  } catch (error) {
    if (process.env.ROOT_WORKER_DEBUG_BROWSER_PANEL === "1") {
      console.warn(
        "Browser panel DevTools target was not published for visible navigation",
        error,
      );
    }
  }
}

async function waitForBrowserPanelNavigationTarget(
  panel,
  tab,
  { requireVisiblePanel = true, surfaceId = DEFAULT_BROWSER_SURFACE_ID } = {},
) {
  if (requireVisiblePanel) {
    await waitForBrowserPanelVisibleNavigationTarget(panel, tab, surfaceId);
    return;
  }
  if (!remoteDebuggingConfig.enabled) {
    return;
  }
  await waitForBrowserPanelDevToolsTarget(tab.view.webContents);
}

function fetchRemoteDebuggingJson(pathname) {
  return new Promise((resolve, reject) => {
    const request = http.request(
      {
        host: remoteDebuggingConfig.address,
        port: Number(remoteDebuggingConfig.backendPort),
        path: pathname,
        method: "GET",
      },
      (response) => {
        const chunks = [];
        response.on("data", (chunk) => chunks.push(chunk));
        response.on("end", () => {
          if ((response.statusCode ?? 500) >= 400) {
            reject(
              new Error(
                `remote debugging backend returned HTTP ${response.statusCode}`,
              ),
            );
            return;
          }
          try {
            resolve(JSON.parse(Buffer.concat(chunks).toString("utf8")));
          } catch (error) {
            reject(error);
          }
        });
      },
    );
    request.on("error", reject);
    request.end();
  });
}

function firstAvailableWindow() {
  for (const window of windows) {
    if (!window.isDestroyed()) {
      return window;
    }
  }
  return null;
}

function attachBrowserPanel(
  panel,
  { surfaceId = DEFAULT_BROWSER_SURFACE_ID, tabId = null, raise = true } = {},
) {
  showBrowserPanelSurface(panel, surfaceId);
  attachBrowserPanelTabView(panel, {
    surfaceId,
    tab: tabId ? findBrowserPanelTab(panel, tabId) : activeBrowserPanelTab(panel),
    raise,
  });
}

function detachBrowserPanel(panel, { surfaceId = null } = {}) {
  if (!panel.visible && panel.visibleSurfaceIds.size === 0) {
    return;
  }
  if (surfaceId) {
    hideBrowserPanelSurface(panel, surfaceId);
    detachAttachedBrowserPanelView(panel, { surfaceId });
  } else {
    detachAllBrowserPanelViews(panel);
  }
}

function destroyBrowserPanel(window) {
  const panel = browserPanelsByWindowId.get(window.id);
  if (!panel) {
    return;
  }
  panel.destroying = true;
  browserPanelsByWindowId.delete(window.id);
  panel.devToolsController.closeAll(panel.tabs);
  detachBrowserPanel(panel);
  for (const tab of [...panel.tabs]) {
    void disposeBrowserPanelTab(panel, tab).catch((error) => {
      console.warn(
        "[prototype] failed to dispose Browser tab during window teardown",
        error,
      );
    });
  }
  panel.tabs = [];
  panel.activeTabId = null;
}

function setBrowserPanelBounds(
  panel,
  bounds,
  { surfaceId = DEFAULT_BROWSER_SURFACE_ID, tabId = null } = {},
) {
  const previousSequence =
    panel.boundsSequenceBySurfaceId.get(surfaceId) ?? panel.boundsSequence;
  const update = normalizeBrowserBoundsUpdate(bounds, previousSequence);
  panel.boundsSequenceBySurfaceId.set(surfaceId, update.sequence);
  if (surfaceId === DEFAULT_BROWSER_SURFACE_ID) {
    panel.boundsSequence = update.sequence;
  }
  if (!update.apply) {
    return;
  }
  panel.boundsBySurfaceId.set(surfaceId, update.bounds);
  if (surfaceId === DEFAULT_BROWSER_SURFACE_ID) {
    panel.bounds = update.bounds;
  }
  const tab = tabId ? findBrowserPanelTab(panel, tabId) : activeBrowserPanelTab(panel);
  if (
    panel.visibleSurfaceIds.has(surfaceId) &&
    tab &&
    !panel.window.isDestroyed() &&
    !tab.view.webContents.isDestroyed()
  ) {
    attachBrowserPanelTabView(panel, { surfaceId, tab });
  }
  compositionForWindow(panel.window)?.syncBrowserViews();
}

function sendBrowserPanelState(panel) {
  if (!panel.window.isDestroyed()) {
    if (DEBUG_BROWSER_PANEL) {
      const activeTab = activeBrowserPanelTab(panel);
      browserPanelTrace("state:send", activeTab, {
        activeTabId: panel.activeTabId,
        attachedTabId: panel.attachedTabId,
        tabCount: panel.tabs.length,
      });
    }
    rootContentsForWindow(panel.window).send(
      "codex:browser:state",
      browserPanelState(panel),
    );
  }
}

function browserPanelState(panel) {
  panel.stateRevision += 1;
  const activeTab = activeBrowserPanelTab(panel);
  if (activeTab) {
    updateBrowserPanelLocationState(activeTab);
  }
  const activeState = activeTab?.state ?? emptyBrowserPanelTabState();
  captureBrowserWindowNavigation(panel);
  return {
    ...activeState,
    revision: panel.stateRevision,
    activeTabId: panel.activeTabId,
    tabs: panel.tabs.map((tab) => {
      updateBrowserPanelLocationState(tab);
      return {
        id: tab.id,
        ...tab.state,
      };
    }),
  };
}

function emptyBrowserPanelTabState() {
  return {
    threadId: null,
    url: null,
    title: null,
    loading: false,
    canGoBack: false,
    canGoForward: false,
    error: null,
  };
}

async function createBrowserPanelTab(
  panel,
  { url = null, activate = true, threadId = null, restrictLocalNavigation = false } = {},
) {
  const tab = await createBrowserPanelTabLifecycle(
    panel,
    { activate },
    {
      allocateTab: () => {
        const view = new WebContentsView({
          webPreferences: browserPanelWebPreferences({
            preloadPath: path.join(__dirname, "browserPagePreload.bundle.cjs"),
          }),
        });
        return {
          id: `browser-tab-${randomUUID()}`,
          view,
          state: {
            ...emptyBrowserPanelTabState(),
            threadId,
          },
          allowNextAboutBlankNavigation: false,
          initialNavigationBootstrapped: false,
          navigationSequence: 0,
          finishedNavigationSequence: 0,
          finishedUrl: null,
          pendingNavigationSequence: null,
          pendingNavigationRequiresVisiblePanel: true,
          pendingNavigationSurfaceId: DEFAULT_BROWSER_SURFACE_ID,
          pendingNavigationStartUrl: null,
          pendingNavigationTarget: null,
          pendingNavigationTimeout: null,
          pendingDeferredFailure: null,
          localDocumentToken: null,
          localDocumentEntryUrl: null,
          reviewImageGeneration: 1,
          annotationEnabled: false,
          annotationGeneration: 1,
        };
      },
      bindTab: (panel, tab) => {
        bindBrowserPanelTab(panel, tab);
        if (restrictLocalNavigation) browserMcpLocalFiles.manage(tab);
        compositionForWindow(panel.window).observeFocus(tab.view.webContents);
        compositionForWindow(panel.window).syncBrowserViews();
      },
      disposeTab: disposeBrowserPanelTab,
      selectTab: selectBrowserPanelTab,
    },
  );
  browserPanelTrace("tab:create", tab, {
    activate,
    requestedUrl: url,
  });
  if (url) {
    void loadBrowserPanelTabUrl(panel, tab, url).catch((error) => {
      tab.state.loading = false;
      tab.state.error = errorMessage(error);
      sendBrowserPanelState(panel);
    });
  }
  return tab;
}

async function loadBrowserPanelTabUrl(
  panel,
  tab,
  target,
  { requireVisiblePanel = true, surfaceId = DEFAULT_BROWSER_SURFACE_ID, signal } = {},
) {
  if (tab.browserRestoreAbort && signal !== tab.browserRestoreAbort.signal) {
    tab.browserRestoreAbort.abort();
    tab.browserRestoreRecord = null;
  }
  const normalized = normalizeBrowserTarget(target);
  if (!normalized.ok) {
    tab.state.error = normalized.reason;
    tab.state.loading = false;
    sendBrowserPanelState(panel);
    throw new Error(normalized.reason);
  }
  tab.localDocumentToken =
    localHtmlDocumentRegistry.tokenForUrl(normalized.url);
  tab.localDocumentEntryUrl = tab.localDocumentToken ? normalized.url : null;
  if (requireVisiblePanel === false) {
    await ensureBrowserPanelTabInitialNavigationBootstrap(panel, tab);
  }
  signal?.throwIfAborted();
  const navigationSequence = ++tab.navigationSequence;
  const navigationStartUrl =
    tab.view.webContents.getURL() || tab.state.url || null;
  browserPanelTrace("navigate:start", tab, {
    requestedTarget: target,
    normalizedUrl: normalized.url,
    requireVisiblePanel,
    nextNavigationSequence: navigationSequence,
    navigationStartUrl,
  });
  tab.pendingDeferredFailure = null;
  clearBrowserPanelPendingNavigationTimeout(tab);
  tab.pendingNavigationSequence = navigationSequence;
  tab.pendingNavigationRequiresVisiblePanel = requireVisiblePanel;
  tab.pendingNavigationSurfaceId = surfaceId;
  tab.pendingNavigationStartUrl = navigationStartUrl;
  tab.pendingNavigationTarget = normalized.url;
  tab.state.error = null;
  tab.state.loading = true;
  if (
    shouldStopBrowserPanelLoadBeforeNavigation({ startUrl: navigationStartUrl })
  ) {
    browserPanelTrace("navigate:preload-stop", tab, {
      navigationSequence,
      navigationStartUrl,
    });
    stopBrowserPanelWebContentsLoad(tab);
  }
  if (requireVisiblePanel) {
    ensureBrowserPanelTabAttachedForNavigation(panel, tab, {
      raise: true,
      surfaceId,
    });
  }
  sendBrowserPanelState(panel);
  const observedNavigation = observeBrowserPanelTargetNavigation(
    tab,
    navigationSequence,
  );
  try {
    browserPanelTrace("navigate:load-url", tab, {
      navigationSequence,
      normalizedUrl: normalized.url,
    });
    await waitForBrowserPanelNavigationResult(
      tab.view.webContents.loadURL(normalized.url),
      BROWSER_PANEL_NAVIGATION_TIMEOUT_MS,
      {},
      observedNavigation.promise,
    );
    browserPanelTrace("navigate:result", tab, { navigationSequence });
    observedNavigation.dispose();
    await waitForBrowserPanelLoadStop(tab.view.webContents);
    if (tab.navigationSequence === navigationSequence) {
      await waitForBrowserPanelNavigationTarget(panel, tab, {
        requireVisiblePanel,
        surfaceId,
      });
      completeBrowserPanelNavigation(panel, tab, navigationSequence);
    }
  } catch (error) {
    browserPanelTrace("navigate:error", tab, {
      navigationSequence,
      message: errorMessage(error),
      code: error?.code ?? null,
    });
    observedNavigation.dispose();
    if (isBrowserPanelNavigationTimeoutError(error)) {
      updateBrowserPanelLocationState(tab);
      if (browserPanelTabHasCommittedTarget(tab, normalized.url)) {
        if (tab.navigationSequence === navigationSequence) {
          await completeBrowserPanelNavigationOrFail(
            panel,
            tab,
            { requireVisiblePanel, surfaceId },
            navigationSequence,
            normalized.url,
          );
        }
        return;
      }
      stopBrowserPanelWebContentsLoad(tab);
    }
    await delay(100);
    updateBrowserPanelLocationState(tab);
    if (
      browserPanelTabHasFinishedTarget(tab, normalized.url, navigationSequence)
    ) {
      if (tab.navigationSequence === navigationSequence) {
        await completeBrowserPanelNavigationOrFail(
          panel,
          tab,
          { requireVisiblePanel, surfaceId },
          navigationSequence,
          normalized.url,
        );
      }
      return;
    }
    if (tab.navigationSequence === navigationSequence) {
      failBrowserPanelNavigation(panel, tab, {
        errorDescription:
          errorMessage(error),
        validatedUrl: normalized.url,
      });
    }
    throw error;
  }
}

function bindBrowserPanelTab(panel, tab) {
  tab.view.webContents.setWindowOpenHandler(({ url }) => {
    const normalized = browserPopupTargetAllowed(url);
    if (
      normalized.ok &&
      browserMcpLocalFiles.popupAllowed(tab, normalized.url) &&
      browserTargetAllowedFromLocalDocument(tab, normalized.url)
    ) {
      void createBrowserPanelTab(panel, {
        url: normalized.url,
        activate: true,
        threadId: tab.state.threadId,
        restrictLocalNavigation: browserMcpLocalFiles.isManaged(tab),
      })
        .then(() => sendBrowserPanelState(panel))
        .catch((error) => {
          console.warn("[browser-panel] popup tab creation failed", error);
        });
    }
    return { action: "deny" };
  });

  tab.view.webContents.on("will-navigate", (event, url) => {
    browserPanelEventTrace("will-navigate", tab, {
      url,
      isMainFrame: event?.isMainFrame ?? null,
    });
    guardBrowserPanelNavigation(panel, tab, event, url);
  });
  tab.view.webContents.on("will-frame-navigate", (event, url) => {
    browserPanelEventTrace("will-frame-navigate", tab, {
      url,
      isMainFrame: event?.isMainFrame ?? null,
    });
    guardBrowserPanelNavigation(panel, tab, event, url);
  });
  tab.view.webContents.on("will-redirect", (event, url) => {
    browserPanelEventTrace("will-redirect", tab, {
      url,
      isMainFrame: event?.isMainFrame ?? null,
    });
    guardBrowserPanelNavigation(panel, tab, event, url);
  });
  tab.view.webContents.on(
    "did-start-navigation",
    (event, url, isInPlace, isMainFrame) => {
      const mainFrame =
        typeof event?.isMainFrame === "boolean"
          ? event.isMainFrame
          : isMainFrame;
      browserPanelEventTrace("did-start-navigation", tab, {
        url: browserNavigationEventTarget(event, url),
        legacyUrl: url,
        isInPlace,
        isMainFrame: mainFrame,
      });
      if (mainFrame && !isInPlace) {
        invalidateReviewImageDocument(tab);
        if (tab.annotationEnabled) {
          disableBrowserPageAnnotation(panel, tab);
        } else {
          advanceBrowserPageAnnotationGeneration(tab);
        }
      }
    },
  );
  tab.view.webContents.on(
    "did-redirect-navigation",
    (event, url, isInPlace, isMainFrame) => {
      browserPanelEventTrace("did-redirect-navigation", tab, {
        url: browserNavigationEventTarget(event, url),
        legacyUrl: url,
        isInPlace,
        isMainFrame:
          typeof event?.isMainFrame === "boolean"
            ? event.isMainFrame
            : isMainFrame,
      });
    },
  );
  tab.view.webContents.on("dom-ready", () => {
    browserPanelEventTrace("dom-ready", tab);
    sendBrowserPageAnnotationCommand(tab, panel.uiLocale);
    sendReviewImageCapability(tab);
  });
  tab.view.webContents.on("did-start-loading", () => {
    browserPanelEventTrace("did-start-loading", tab);
    if (tab.pendingNavigationSequence === null) {
      const currentUrl = tab.view.webContents.getURL() || tab.state.url;
      if (!isEmptyBrowserPanelNavigationUrl(currentUrl)) {
        const navigationSequence = ++tab.navigationSequence;
        tab.pendingNavigationSequence = navigationSequence;
        tab.pendingNavigationRequiresVisiblePanel = true;
        tab.pendingNavigationSurfaceId =
          panel.attachedTabIdBySurfaceId.get(DEFAULT_BROWSER_SURFACE_ID) ===
          tab.id
            ? DEFAULT_BROWSER_SURFACE_ID
            : (Array.from(panel.attachedTabIdBySurfaceId.entries()).find(
                ([, attachedTabId]) => attachedTabId === tab.id,
              )?.[0] ?? DEFAULT_BROWSER_SURFACE_ID);
        tab.pendingNavigationStartUrl = tab.state.url || null;
        tab.pendingNavigationTarget = currentUrl || null;
        scheduleBrowserPanelPendingNavigationTimeout(
          panel,
          tab,
          navigationSequence,
        );
      }
    }
    tab.state.loading = shouldExposeBrowserPanelLoading({
      observedLoading: true,
      pendingNavigationSequence: tab.pendingNavigationSequence,
    });
    if (tab.state.loading) {
      tab.state.error = null;
    }
    sendBrowserPanelState(panel);
  });
  tab.view.webContents.on("did-stop-loading", () => {
    browserPanelEventTrace("did-stop-loading", tab);
    updateBrowserPanelLocationState(tab);
    if (
      tab.pendingNavigationSequence !== null &&
      browserPanelTabHasStoppedAtAcceptedUrl(tab)
    ) {
      void completeBrowserPanelNavigationWhenTargetReady(
        panel,
        tab,
        tab.pendingNavigationSequence,
      );
      return;
    }
    tab.state.loading = false;
    sendBrowserPanelState(panel);
  });
  tab.view.webContents.on("did-frame-finish-load", (_event, isMainFrame) => {
    browserPanelEventTrace("did-frame-finish-load", tab, { isMainFrame });
    if (!isMainFrame) {
      return;
    }
    updateBrowserPanelLocationState(tab);
    if (
      tab.pendingNavigationSequence !== null &&
      browserPanelTabHasCommittedTarget(tab, tab.pendingNavigationTarget)
    ) {
      void completeBrowserPanelNavigationWhenTargetReady(
        panel,
        tab,
        tab.pendingNavigationSequence,
      );
      return;
    }
    tab.state.loading = false;
    sendBrowserPanelState(panel);
  });
  tab.view.webContents.on("did-finish-load", () => {
    browserPanelEventTrace("did-finish-load", tab);
    if (tab.pendingNavigationSequence !== null) {
      void completeBrowserPanelNavigationWhenTargetReady(
        panel,
        tab,
        tab.pendingNavigationSequence,
      );
      return;
    }
    updateBrowserPanelLocationState(tab);
    tab.state.loading = false;
    sendBrowserPanelState(panel);
  });
  tab.view.webContents.on("did-navigate", (_event, url) => {
    browserPanelEventTrace("did-navigate", tab, { url });
    tab.state.url = url || null;
    updateBrowserPanelLocationState(tab);
    tab.state.error = null;
    sendBrowserPanelState(panel);
  });
  tab.view.webContents.on("did-navigate-in-page", (_event, url) => {
    browserPanelEventTrace("did-navigate-in-page", tab, { url });
    tab.state.url = url || null;
    updateBrowserPanelLocationState(tab);
    sendBrowserPanelState(panel);
  });
  tab.view.webContents.on("page-title-updated", (_event, title) => {
    browserPanelEventTrace("page-title-updated", tab, { title });
    tab.state.title = title || null;
    sendBrowserPanelState(panel);
  });
  tab.view.webContents.on(
    "did-fail-load",
    (_event, errorCode, errorDescription, validatedUrl, isMainFrame) => {
      browserPanelEventTrace("did-fail-load", tab, {
        errorCode,
        errorDescription,
        validatedUrl,
        isMainFrame,
      });
      if (!isMainFrame || errorCode === -3) {
        return;
      }
      const failure = { errorCode, errorDescription, validatedUrl };
      if (shouldDeferBrowserPanelFailure(tab, failure)) {
        deferBrowserPanelFailure(panel, tab, failure);
        return;
      }
      failBrowserPanelNavigation(panel, tab, failure);
    },
  );
  tab.view.webContents.on("destroyed", () => {
    invalidateReviewImageDocument(tab);
    browserPanelEventTrace("destroyed", tab);
    removeDestroyedBrowserPanelTab(panel, tab);
  });
}

function browserTargetAllowedFromLocalDocument(tab, target) {
  if (!tab.localDocumentToken) {
    return true;
  }
  const targetToken = localHtmlDocumentRegistry.tokenForUrl(target);
  let targetProtocol = null;
  try {
    targetProtocol = new URL(target).protocol;
  } catch {
    return false;
  }
  return (
    targetProtocol === "http:" ||
    targetProtocol === "https:" ||
    targetToken === tab.localDocumentToken
  );
}

function observeBrowserPanelTargetNavigation(tab, navigationSequence) {
  const webContents = tab.view.webContents;
  browserPanelTrace("observer:create", tab, { navigationSequence });
  let settled = false;
  let navigationStarted = false;
  let committedUrlForSequence = null;
  let resolveObserved;
  let rejectObserved;
  const cleanup = () => {
    webContents.removeListener("did-start-navigation", handleStart);
    webContents.removeListener("did-navigate", handleNavigate);
    webContents.removeListener("did-frame-navigate", handleFrameNavigate);
    webContents.removeListener("did-frame-finish-load", handleFrameFinish);
    webContents.removeListener("did-finish-load", handleFinish);
    webContents.removeListener("did-stop-loading", handleStop);
    webContents.removeListener("did-fail-load", handleFail);
    webContents.removeListener("destroyed", handleDestroyed);
  };
  const settle = (callback, value) => {
    if (settled) {
      return;
    }
    settled = true;
    browserPanelTrace("observer:settle", tab, {
      navigationSequence,
      outcome: callback === resolveObserved ? "resolve" : "reject",
      value: value instanceof Error ? value.message : (value ?? null),
    });
    cleanup();
    callback(value);
  };
  const acceptedCommittedUrl = (url, { committedUrl = null } = {}) => {
    const decision = browserNavigationDecision(url);
    if (!decision.allow) {
      return null;
    }
    return shouldAcceptBrowserPanelCommittedNavigation({
      navigationSequence: tab.navigationSequence,
      pendingNavigationSequence: tab.pendingNavigationSequence,
      navigationStarted,
      committedUrl,
      currentUrl: decision.url,
    })
      ? decision.url
      : null;
  };
  const acceptedCurrentCommittedUrl = () => {
    if (
      tab.navigationSequence !== navigationSequence ||
      tab.pendingNavigationSequence !== navigationSequence ||
      !navigationStarted
    ) {
      return null;
    }
    const decision = browserNavigationDecision(tab.state.url);
    if (!decision.allow) {
      return null;
    }
    return shouldCompleteBrowserPanelTimedOutNavigation({
      currentUrl: decision.url,
      startUrl: tab.pendingNavigationStartUrl,
      targetUrl: tab.pendingNavigationTarget,
    })
      ? decision.url
      : null;
  };
  const handleStart = (event, legacyUrl, _isInPlace, legacyIsMainFrame) => {
    const isMainFrame =
      typeof event?.isMainFrame === "boolean"
        ? event.isMainFrame
        : legacyIsMainFrame !== false;
    if (!isMainFrame || tab.navigationSequence !== navigationSequence) {
      return;
    }
    const decision = browserNavigationEventDecision(event, legacyUrl);
    browserPanelTrace("observer:did-start-navigation", tab, {
      navigationSequence,
      url: browserNavigationEventTarget(event, legacyUrl),
      legacyUrl,
      isMainFrame,
      allow: decision.allow,
      reason: decision.reason ?? null,
    });
    if (decision.allow) {
      navigationStarted = true;
    }
  };
  const handleNavigate = (_event, url) => {
    browserPanelTrace("observer:did-navigate", tab, {
      navigationSequence,
      url,
    });
    const committedUrl = acceptedCommittedUrl(url);
    if (committedUrl) {
      committedUrlForSequence = committedUrl;
      tab.state.url = committedUrl;
      settle(resolveObserved);
    }
  };
  const handleFrameNavigate = (
    _event,
    url,
    _httpResponseCode,
    _httpStatusText,
    isMainFrame,
  ) => {
    browserPanelTrace("observer:did-frame-navigate", tab, {
      navigationSequence,
      url,
      isMainFrame,
    });
    if (!isMainFrame) {
      return;
    }
    const committedUrl = acceptedCommittedUrl(url);
    if (committedUrl) {
      committedUrlForSequence = committedUrl;
      tab.state.url = committedUrl;
      settle(resolveObserved);
    }
  };
  const handleFinish = () => {
    browserPanelTrace("observer:did-finish-load", tab, {
      navigationSequence,
      committedUrlForSequence,
      navigationStarted,
    });
    updateBrowserPanelLocationState(tab);
    const committedUrl = committedUrlForSequence
      ? acceptedCommittedUrl(tab.state.url, {
          committedUrl: committedUrlForSequence,
        })
      : null;
    if (committedUrl) {
      tab.state.url = committedUrl;
      settle(resolveObserved);
    }
  };
  const handleStop = () => {
    browserPanelTrace("observer:did-stop-loading", tab, {
      navigationSequence,
      committedUrlForSequence,
      navigationStarted,
    });
    updateBrowserPanelLocationState(tab);
    const currentCommittedUrl = acceptedCurrentCommittedUrl();
    if (currentCommittedUrl) {
      tab.state.url = currentCommittedUrl;
      settle(resolveObserved);
      return;
    }
    const committedUrl = committedUrlForSequence
      ? acceptedCommittedUrl(tab.state.url, {
          committedUrl: committedUrlForSequence,
        })
      : null;
    if (committedUrl) {
      tab.state.url = committedUrl;
      settle(resolveObserved);
    }
  };
  const handleFrameFinish = (_event, isMainFrame) => {
    browserPanelTrace("observer:did-frame-finish-load", tab, {
      navigationSequence,
      isMainFrame,
      committedUrlForSequence,
      navigationStarted,
    });
    if (!isMainFrame) {
      return;
    }
    updateBrowserPanelLocationState(tab);
    const currentCommittedUrl = acceptedCurrentCommittedUrl();
    if (currentCommittedUrl) {
      tab.state.url = currentCommittedUrl;
      settle(resolveObserved);
    }
  };
  const handleFail = (
    _event,
    errorCode,
    errorDescription,
    validatedUrl,
    isMainFrame,
  ) => {
    browserPanelTrace("observer:did-fail-load", tab, {
      navigationSequence,
      errorCode,
      errorDescription,
      validatedUrl,
      isMainFrame,
    });
    if (!isMainFrame || errorCode === -3) {
      return;
    }
    settle(
      rejectObserved,
      new Error(
        browserPanelLoadErrorMessage({
          errorCode,
          errorDescription,
          validatedUrl,
        }),
      ),
    );
  };
  const handleDestroyed = () => {
    browserPanelTrace("observer:destroyed", tab, { navigationSequence });
    settle(
      rejectObserved,
      new Error("Browser panel webContents was destroyed"),
    );
  };
  const promise = new Promise((resolve, reject) => {
    resolveObserved = resolve;
    rejectObserved = reject;
  });
  webContents.on("did-start-navigation", handleStart);
  webContents.on("did-navigate", handleNavigate);
  webContents.on("did-frame-navigate", handleFrameNavigate);
  webContents.on("did-frame-finish-load", handleFrameFinish);
  webContents.on("did-finish-load", handleFinish);
  webContents.on("did-stop-loading", handleStop);
  webContents.on("did-fail-load", handleFail);
  webContents.on("destroyed", handleDestroyed);
  return {
    promise,
    dispose: cleanup,
  };
}

function completeBrowserPanelNavigation(panel, tab, navigationSequence = null) {
  browserPanelTrace("navigation:complete:attempt", tab, { navigationSequence });
  if (
    navigationSequence !== null &&
    tab.pendingNavigationSequence !== null &&
    tab.pendingNavigationSequence !== navigationSequence
  ) {
    browserPanelTrace("navigation:complete:skip-sequence", tab, {
      navigationSequence,
    });
    return;
  }
  clearBrowserPanelPendingNavigation(tab);
  updateBrowserPanelLocationState(tab);
  tab.finishedNavigationSequence = navigationSequence ?? tab.navigationSequence;
  tab.finishedUrl = tab.state.url;
  tab.state.loading = false;
  tab.state.error = null;
  sendBrowserPanelState(panel);
}

async function completeBrowserPanelNavigationOrFail(
  panel,
  tab,
  { requireVisiblePanel, surfaceId },
  navigationSequence,
  validatedUrl,
) {
  try {
    await waitForBrowserPanelNavigationTarget(panel, tab, {
      requireVisiblePanel,
      surfaceId,
    });
    completeBrowserPanelNavigation(panel, tab, navigationSequence);
  } catch (visibilityError) {
    failBrowserPanelNavigation(panel, tab, {
      errorDescription:
        visibilityError instanceof Error
          ? visibilityError.message
          : String(visibilityError),
      validatedUrl,
    });
    throw visibilityError;
  }
}

async function completeBrowserPanelNavigationWhenTargetReady(
  panel,
  tab,
  navigationSequence,
) {
  try {
    await waitForBrowserPanelNavigationTarget(panel, tab, {
      requireVisiblePanel: tab.pendingNavigationRequiresVisiblePanel !== false,
      surfaceId: tab.pendingNavigationSurfaceId ?? DEFAULT_BROWSER_SURFACE_ID,
    });
  } catch (error) {
    if (tab.pendingNavigationSequence === navigationSequence) {
      failBrowserPanelNavigation(panel, tab, {
        errorDescription:
          errorMessage(error),
        validatedUrl: tab.pendingNavigationTarget,
      });
    }
    return;
  }
  if (tab.pendingNavigationSequence === navigationSequence) {
    completeBrowserPanelNavigation(panel, tab, navigationSequence);
  }
}

function failBrowserPanelNavigation(panel, tab, failure) {
  browserPanelTrace("navigation:fail", tab, failure);
  clearBrowserPanelPendingNavigation(tab);
  tab.state.url = failure.validatedUrl || tab.state.url;
  tab.state.loading = false;
  tab.state.error = browserPanelLoadErrorMessage(failure);
  updateBrowserPanelLocationState(tab);
  sendBrowserPanelState(panel);
}

function stopBrowserPanelNavigation(tab) {
  browserPanelTrace("navigation:stop", tab);
  tab.navigationSequence += 1;
  clearBrowserPanelPendingNavigation(tab);
  stopBrowserPanelWebContentsLoad(tab);
  updateBrowserPanelLocationState(tab);
  tab.state.loading = false;
}

function clearBrowserPanelPendingNavigation(tab) {
  tab.pendingDeferredFailure = null;
  clearBrowserPanelPendingNavigationTimeout(tab);
  tab.pendingNavigationSequence = null;
  tab.pendingNavigationRequiresVisiblePanel = true;
  tab.pendingNavigationSurfaceId = DEFAULT_BROWSER_SURFACE_ID;
  tab.pendingNavigationStartUrl = null;
  tab.pendingNavigationTarget = null;
}

function scheduleBrowserPanelPendingNavigationTimeout(
  panel,
  tab,
  navigationSequence,
  timeoutMs = BROWSER_PANEL_NAVIGATION_TIMEOUT_MS,
) {
  clearBrowserPanelPendingNavigationTimeout(tab);
  tab.pendingNavigationTimeout = setTimeout(() => {
    browserPanelTrace("navigation:timeout", tab, {
      navigationSequence,
      timeoutMs,
    });
    if (
      tab.pendingNavigationSequence !== navigationSequence ||
      tab.view.webContents.isDestroyed()
    ) {
      return;
    }
    updateBrowserPanelLocationState(tab);
    browserPanelTrace("navigation:timeout:state", tab, {
      navigationSequence,
      timeoutMs,
    });
    if (browserPanelTabHasCommittedTarget(tab, tab.pendingNavigationTarget)) {
      void completeBrowserPanelNavigationWhenTargetReady(
        panel,
        tab,
        navigationSequence,
      );
      return;
    }
    stopBrowserPanelWebContentsLoad(tab);
    failBrowserPanelNavigation(panel, tab, {
      errorDescription: browserPanelNavigationTimeoutMessage(timeoutMs),
      validatedUrl: tab.pendingNavigationTarget,
    });
  }, timeoutMs);
}

function clearBrowserPanelPendingNavigationTimeout(tab) {
  if (tab.pendingNavigationTimeout !== null) {
    clearTimeout(tab.pendingNavigationTimeout);
    tab.pendingNavigationTimeout = null;
  }
}

function stopBrowserPanelWebContentsLoad(tab) {
  browserPanelTrace("webContents:stop:attempt", tab);
  if (
    tab &&
    tab.view &&
    !tab.view.webContents.isDestroyed() &&
    tab.view.webContents.isLoading()
  ) {
    tab.view.webContents.stop();
    browserPanelTrace("webContents:stop:called", tab);
  }
}

function isBrowserPanelNavigationTimeoutError(error) {
  return (
    error &&
    typeof error === "object" &&
    error.code === "ERR_BROWSER_PANEL_NAVIGATION_TIMEOUT"
  );
}

function shouldDeferBrowserPanelFailure(tab, failure) {
  return shouldDeferBrowserPanelLoadFailureState({
    ...failure,
    currentUrl: tab.state.url,
    loading: tab.state.loading,
  });
}

function deferBrowserPanelFailure(panel, tab, failure) {
  const deferredFailure = {
    ...failure,
    navigationSequence: tab.navigationSequence,
  };
  tab.pendingDeferredFailure = deferredFailure;
  setTimeout(() => {
    if (
      tab.pendingDeferredFailure !== deferredFailure ||
      tab.navigationSequence !== deferredFailure.navigationSequence ||
      tab.view.webContents.isDestroyed()
    ) {
      return;
    }
    updateBrowserPanelLocationState(tab);
    if (
      browserPanelTabHasFinishedTarget(
        tab,
        deferredFailure.validatedUrl,
        deferredFailure.navigationSequence,
      )
    ) {
      void completeBrowserPanelNavigationWhenTargetReady(
        panel,
        tab,
        deferredFailure.navigationSequence,
      );
      return;
    }
    failBrowserPanelNavigation(panel, tab, deferredFailure);
  }, 100);
}

function browserPanelTabHasFinishedTarget(tab, target, navigationSequence) {
  updateBrowserPanelLocationState(tab);
  return shouldCompleteRejectedBrowserPanelNavigation({
    navigationSequence,
    finishedNavigationSequence: tab.finishedNavigationSequence,
    finishedUrl: tab.finishedUrl,
    currentUrl: tab.state.url,
    targetUrl: target,
  });
}

function browserPanelTabHasStoppedAtAcceptedUrl(tab) {
  return (
    shouldCompleteBrowserPanelStoppedNavigation({
      navigationSequence: tab.navigationSequence,
      pendingNavigationSequence: tab.pendingNavigationSequence,
      currentUrl: tab.state.url,
      targetUrl: tab.pendingNavigationTarget,
    }) || browserPanelTabHasCommittedTarget(tab, tab.pendingNavigationTarget)
  );
}

function browserPanelTabHasCommittedTarget(tab, target) {
  updateBrowserPanelLocationState(tab);
  return shouldCompleteBrowserPanelTimedOutNavigation({
    currentUrl: tab.state.url,
    startUrl: tab.pendingNavigationStartUrl,
    targetUrl: target,
  });
}

function waitForBrowserPanelLoadStop(webContents, timeoutMs = 1_000) {
  if (webContents.isDestroyed() || !webContents.isLoading()) {
    return Promise.resolve();
  }

  return new Promise((resolve) => {
    let timeout = null;
    const cleanup = () => {
      if (timeout !== null) {
        clearTimeout(timeout);
      }
      webContents.removeListener("did-stop-loading", onStop);
      webContents.removeListener("destroyed", onDestroyed);
      resolve();
    };
    const onStop = () => cleanup();
    const onDestroyed = () => cleanup();

    webContents.once("did-stop-loading", onStop);
    webContents.once("destroyed", onDestroyed);
    timeout = setTimeout(cleanup, timeoutMs);
  });
}

function activeBrowserPanelTab(panel) {
  return (
    findBrowserPanelTab(panel, panel.activeTabId) ??
    panel.tabs[0] ??
    null
  );
}

function selectBrowserPanelTab(panel, tabId) {
  const nextTab = findBrowserPanelTab(panel, tabId);
  if (!nextTab) {
    return false;
  }
  if (panel.activeTabId === nextTab.id) {
    browserPanelTrace("tab:select:same", nextTab, {
      activeTabId: panel.activeTabId,
      attachedTabId: panel.attachedTabId,
    });
    if (panel.visibleSurfaceIds.has(DEFAULT_BROWSER_SURFACE_ID)) {
      attachActiveBrowserPanelView(panel, { raise: true });
    }
    return true;
  }
  detachAttachedBrowserPanelView(panel, {
    surfaceId: DEFAULT_BROWSER_SURFACE_ID,
  });
  panel.activeTabId = nextTab.id;
  browserPanelTrace("tab:select", nextTab, {
    activeTabId: panel.activeTabId,
    attachedTabId: panel.attachedTabId,
  });
  if (panel.visibleSurfaceIds.has(DEFAULT_BROWSER_SURFACE_ID)) {
    attachActiveBrowserPanelView(panel, { raise: true });
  }
  return true;
}

async function closeBrowserPanelTab(panel, tabId) {
  const tab = findBrowserPanelTab(panel, tabId);
  browserPanelTrace("tab:close:start", tab, {
    activeTabId: panel.activeTabId,
    attachedTabId: panel.attachedTabId,
    tabCount: panel.tabs.length,
  });
  return closeBrowserPanelTabLifecycle(panel, tabId, {
    detachAttachedView: detachBrowserPanelTabFromAllSurfaces,
    disposeTab: disposeBrowserPanelTab,
    attachActiveView: attachActiveBrowserPanelView,
  });
}

function removeDestroyedBrowserPanelTab(panel, tab) {
  browserPanelTrace("tab:destroyed:remove", tab, {
    activeTabId: panel.activeTabId,
    attachedTabId: panel.attachedTabId,
    tabCount: panel.tabs.length,
  });
  const index = panel.tabs.findIndex((candidate) => candidate.id === tab.id);
  if (index === -1) {
    return;
  }
  panel.devToolsController.closeForTab(tab);
  const wasActive = panel.activeTabId === tab.id;
  panel.tabs.splice(index, 1);
  if (panel.attachedTabId === tab.id) {
    panel.attachedTabId = null;
  }
  detachBrowserPanelTabFromAllSurfaces(panel, tab);
  if (panel.destroying || panel.window.isDestroyed()) {
    return;
  }
  if (wasActive) {
    const nextTab =
      panel.tabs[Math.min(index, panel.tabs.length - 1)] ?? panel.tabs[0];
    panel.activeTabId = nextTab?.id ?? null;
    if (nextTab && panel.visibleSurfaceIds.has(DEFAULT_BROWSER_SURFACE_ID)) {
      attachActiveBrowserPanelView(panel, { raise: true });
    }
  }
  sendBrowserPanelState(panel);
}

async function disposeBrowserPanelTab(panel, tab) {
  tab.browserRestoreAbort?.abort();
  browserPanelTrace("tab:dispose:start", tab, {
    activeTabId: panel.activeTabId,
    attachedTabId: panel.attachedTabId,
  });
  detachBrowserPanelTabFromAllSurfaces(panel, tab);
  if (!panel.window.isDestroyed()) {
    panel.window.contentView.removeChildView(tab.view);
  }
  stopBrowserPanelNavigation(tab);
  panel.devToolsController.closeForTab(tab);
  await destroyBrowserPanelTabWebContents(tab);
  browserPanelTrace("tab:dispose:done", tab);
}

function destroyBrowserPanelTabWebContents(tab) {
  if (!tab.view.webContents.isDestroyed()) {
    return new Promise((resolve) => {
      const webContents = tab.view.webContents;
      let settled = false;
      const cleanup = () => {
        if (settled) {
          return;
        }
        settled = true;
        webContents.removeListener("destroyed", cleanup);
        resolve();
      };
      webContents.once("destroyed", cleanup);
      webContents.destroy();
      if (webContents.isDestroyed()) {
        cleanup();
      }
    });
  }
  return Promise.resolve();
}

function attachActiveBrowserPanelView(
  panel,
  { raise = false, surfaceId = DEFAULT_BROWSER_SURFACE_ID } = {},
) {
  const tab = activeBrowserPanelTab(panel);
  return attachBrowserPanelTabView(panel, { surfaceId, tab, raise });
}

function attachBrowserPanelTabView(
  panel,
  { surfaceId = DEFAULT_BROWSER_SURFACE_ID, tab, raise = false },
) {
  const tabMissing = !tab;
  const windowDestroyed = panel.window.isDestroyed();
  const tabDestroyed = tabMissing || tab.view.webContents.isDestroyed();
  const bounds = browserPanelBoundsForSurface(panel, surfaceId);
  const boundsVisible = browserPanelBoundsAreVisible(bounds);
  if (!boundsVisible) {
    browserPanelTrace("view:attach:detach-no-bounds", tab, {
      bounds,
      panelVisible: panel.visible,
      raise,
      surfaceId,
    });
    detachAttachedBrowserPanelView(panel, { surfaceId });
  }
  if (
    !shouldAttachBrowserPanelView({
      boundsVisible,
      tabMissing,
      tabDestroyed,
      panelVisible: panel.visibleSurfaceIds.has(surfaceId),
      windowDestroyed,
    })
  ) {
    browserPanelTrace("view:attach:skip", tab, {
      boundsVisible,
      tabMissing,
      tabDestroyed,
      panelVisible: panel.visibleSurfaceIds.has(surfaceId),
      windowDestroyed,
      raise,
      surfaceId,
    });
    return false;
  }
  if (
    isBrowserPanelTabAlreadyAttached({
      attachedTabId: panel.attachedTabIdBySurfaceId.get(surfaceId) ?? null,
      tabId: tab.id,
    })
  ) {
    browserPanelTrace("view:attach:already", tab, { raise, bounds, surfaceId });
    compositionForWindow(panel.window).syncBrowserViews();
    return true;
  }
  detachBrowserPanelTabFromAllSurfaces(panel, tab);
  detachAttachedBrowserPanelView(panel, { surfaceId });
  rememberBrowserPanelAttachedTab(panel, surfaceId, tab.id);
  compositionForWindow(panel.window).syncBrowserViews();
  browserPanelTrace("view:attach:done", tab, { raise, bounds, surfaceId });
  return true;
}

function ensureBrowserPanelTabAttachedForNavigation(
  panel,
  tab,
  { raise = false, surfaceId = DEFAULT_BROWSER_SURFACE_ID } = {},
) {
  assertBrowserPanelSurfaceVisible(panel, surfaceId);
  if (!attachBrowserPanelTabView(panel, { surfaceId, tab, raise })) {
    throw new Error("Browser page is not visible in the panel");
  }
}

function assertBrowserPanelSurfaceVisible(panel, surfaceId) {
  if (!panel.visibleSurfaceIds.has(surfaceId)) {
    throw new Error("Browser page is not visible in the panel");
  }
  if (
    !browserPanelBoundsAreVisible(
      browserPanelBoundsForSurface(panel, surfaceId),
    )
  ) {
    throw new Error("Browser page has no visible panel bounds");
  }
}

function detachAttachedBrowserPanelView(
  panel,
  { surfaceId = DEFAULT_BROWSER_SURFACE_ID } = {},
) {
  const attachedTabId = forgetBrowserPanelAttachedSurface(panel, surfaceId);
  const tab = findBrowserPanelTab(panel, attachedTabId);
  browserPanelTrace("view:detach-attached", tab, { attachedTabId, surfaceId });
  if (tab) {
    detachBrowserPanelTabView(panel, tab);
  }
}

function detachAllBrowserPanelViews(panel) {
  panel.attachedTabIdBySurfaceId.clear();
  panel.attachedTabId = null;
  hideAllBrowserPanelSurfaces(panel);
  if (panel.window.isDestroyed()) {
    return;
  }
  for (const tab of panel.tabs) {
    detachBrowserPanelTabView(panel, tab);
  }
}

function detachBrowserPanelTabFromAllSurfaces(panel, tab) {
  forgetBrowserPanelTabFromSurfaces(panel, tab.id);
  detachBrowserPanelTabView(panel, tab);
}

function detachBrowserPanelTabView(panel, tab) {
  const tabDestroyed = !tab || tab.view.webContents.isDestroyed();
  browserPanelTrace("view:detach-tab", tab, {
    attachedTabId: tab?.id,
    tabDestroyed,
  });
  if (
    shouldDetachAttachedBrowserPanelView({
      attachedTabId: tab?.id,
      tabDestroyed,
      windowDestroyed: panel.window.isDestroyed(),
    })
  ) {
    disableBrowserPageAnnotation(panel, tab);
    compositionForWindow(panel.window).syncBrowserViews();
  }
}

function updateBrowserPanelLocationState(tab) {
  if (!tab.view.webContents.isDestroyed()) {
    const navigation = browserNavigation(tab.view.webContents);
    tab.state.url = tab.view.webContents.getURL() || tab.state.url;
    tab.state.title = tab.view.webContents.getTitle() || tab.state.title;
    tab.state.loading = shouldExposeBrowserPanelLoading({
      observedLoading: tab.view.webContents.isLoading(),
      pendingNavigationSequence: tab.pendingNavigationSequence,
    });
    tab.state.canGoBack = navigation.canGoBack();
    tab.state.canGoForward = navigation.canGoForward();
  }
}

function browserNavigation(webContents) {
  return {
    canGoBack: () =>
      webContents.navigationHistory?.canGoBack?.() ?? webContents.canGoBack(),
    canGoForward: () =>
      webContents.navigationHistory?.canGoForward?.() ??
      webContents.canGoForward(),
    goBack: () =>
      webContents.navigationHistory?.goBack?.() ?? webContents.goBack(),
    goForward: () =>
      webContents.navigationHistory?.goForward?.() ?? webContents.goForward(),
  };
}

function isBrowserPanelWebContents(webContents) {
  for (const panel of browserPanelsByWindowId.values()) {
    for (const tab of panel.tabs) {
      if (tab.view.webContents === webContents) {
        return true;
      }
    }
  }
  return false;
}

function browserPanelTabOwnerForWebContents(webContents) {
  for (const panel of browserPanelsByWindowId.values()) {
    const tab = panel.tabs.find(
      (candidate) => candidate.view.webContents === webContents,
    );
    if (tab) {
      return { panel, tab };
    }
  }
  return null;
}

function advanceBrowserPageAnnotationGeneration(tab) {
  tab.annotationGeneration =
    Number.isSafeInteger(tab.annotationGeneration) &&
    tab.annotationGeneration < Number.MAX_SAFE_INTEGER
      ? tab.annotationGeneration + 1
      : 1;
  return tab.annotationGeneration;
}

function advanceReviewImageGeneration(tab) {
  tab.reviewImageGeneration =
    Number.isSafeInteger(tab.reviewImageGeneration) &&
    tab.reviewImageGeneration < Number.MAX_SAFE_INTEGER
      ? tab.reviewImageGeneration + 1
      : 1;
  return tab.reviewImageGeneration;
}

function trustedReviewImageBinding(tab) {
  if (
    !tab?.localDocumentToken ||
    !tab.localDocumentEntryUrl ||
    tab.view.webContents.isDestroyed()
  ) {
    return null;
  }
  const currentToken = localHtmlDocumentRegistry.tokenForUrl(
    tab.view.webContents.getURL(),
  );
  const document = localHtmlDocumentRegistry.documentForToken(
    tab.localDocumentToken,
  );
  if (
    currentToken !== tab.localDocumentToken ||
    !sameLocalHtmlDocumentTarget(
      tab.view.webContents.getURL(),
      tab.localDocumentEntryUrl,
    ) ||
    document?.kind !== "trusted-local-review"
  ) {
    return null;
  }
  return {
    documentToken: tab.localDocumentToken,
    generation: tab.reviewImageGeneration,
    webContentsId: tab.view.webContents.id,
  };
}

function reviewImageBindingMatches(tab, binding) {
  const current = trustedReviewImageBinding(tab);
  return (
    current?.documentToken === binding.documentToken &&
    current.generation === binding.generation &&
    current.webContentsId === binding.webContentsId
  );
}

function sendReviewImageCapability(tab) {
  if (tab.view.webContents.isDestroyed()) {
    return false;
  }
  tab.view.webContents.send(REVIEW_IMAGE_GUEST_COMMAND_CHANNEL, {
    version: REVIEW_IMAGE_VERSION,
    type: "set-capability",
    enabled: trustedReviewImageBinding(tab) !== null,
    generation: tab.reviewImageGeneration,
  });
  return true;
}

function invalidateReviewImageDocument(tab) {
  reviewImageAssetRegistry.revokeForDocument({
    webContentsId: tab.view.webContents.id,
    generation: null,
  });
  advanceReviewImageGeneration(tab);
  const panel = browserPanelForTab(tab);
  if (panel && !panel.window.isDestroyed()) {
    rootContentsForWindow(panel.window).send(REVIEW_IMAGE_HOST_EVENT_CHANNEL, {
      type: "invalidate",
      version: REVIEW_IMAGE_VERSION,
      tabId: tab.id,
    });
  }
}

function sendBrowserPageAnnotationCommand(tab, locale) {
  if (tab.view.webContents.isDestroyed()) {
    return false;
  }
  tab.view.webContents.send(
    BROWSER_PAGE_ANNOTATION_COMMAND_CHANNEL,
    {
      ...createBrowserPageAnnotationCommand({
        enabled: tab.annotationEnabled,
        generation: tab.annotationGeneration,
      }),
      locale: normalizeUiLocale(locale),
    },
  );
  return true;
}

function disableBrowserPageAnnotation(
  panel,
  tab,
  { notifyRenderer = true } = {},
) {
  if (!tab?.annotationEnabled) {
    return false;
  }
  tab.annotationEnabled = false;
  advanceBrowserPageAnnotationGeneration(tab);
  sendBrowserPageAnnotationCommand(tab, panel?.uiLocale ?? "en");
  if (notifyRenderer && panel && !panel.window.isDestroyed()) {
    rootContentsForWindow(panel.window).send(BROWSER_ANNOTATION_RENDERER_EVENT_CHANNEL, {
      tabId: tab.id,
      event: {
        version: BROWSER_PAGE_ANNOTATION_VERSION,
        type: "cancelled",
        generation: tab.annotationGeneration,
        url: tab.view.webContents.isDestroyed()
          ? tab.state.url || ""
          : tab.view.webContents.getURL() || tab.state.url || "",
      },
    });
  }
  return true;
}

function browserPanelForTab(tab) {
  for (const panel of browserPanelsByWindowId.values()) {
    if (panel.tabs.includes(tab)) {
      return panel;
    }
  }
  return null;
}

function guardBrowserPanelNavigation(panel, tab, event, target) {
  const eventTarget = browserNavigationEventTarget(event, target);
  if (tab.allowNextAboutBlankNavigation && eventTarget === "about:blank") {
    return;
  }
  const decision = browserNavigationEventDecision(event, target);
  if (
    decision.allow &&
    !browserTargetAllowedFromLocalDocument(tab, decision.url)
  ) {
      event.preventDefault();
      tab.state.error =
        "Local document navigation is restricted to its project root.";
      tab.state.loading = false;
      sendBrowserPanelState(panel);
      return;
  }
  if (decision.allow) {
    return;
  }

  event.preventDefault();
  tab.state.error = decision.reason;
  tab.state.loading = false;
  sendBrowserPanelState(panel);
}

async function ensureBuiltRenderer() {
  const rendererPath = builtRendererPath();
  try {
    await fs.access(rendererPath);
  } catch (error) {
    throw new Error(
      `Built renderer not found at ${rendererPath}. Run 'pnpm --filter @my-codex/root-worker-prototype build' before 'pnpm --filter @my-codex/root-worker-prototype start'.`,
      { cause: error },
    );
  }
}

function builtRendererPath() {
  return path.join(__dirname, "../dist/index.html");
}

async function handleStartupError(error) {
  console.error("[prototype] failed to start renderer", error);
  await writePayloadFailureEvidence({
    fs,
    reason: errorMessage(error),
  }).catch((evidenceError) => {
    console.error(
      "[prototype] failed to write payload failure evidence",
      evidenceError,
    );
  });
  try {
    await exitPayloadAfterOwnedChildrenStopped(1, "payload startup failure");
  } catch (exitError) {
    console.error(
      "[prototype] fatal payload exit is blocked; Root Worker remains alive",
      exitError,
    );
  }
}

function requestFatalPayloadExit(error) {
  if (fatalPayloadExitRequested) {
    return;
  }
  fatalPayloadExitRequested = true;
  void handleStartupError(error);
}

function getAutoResumeCoordinator() {
  if (!autoResumeCoordinator) {
    autoResumeCoordinator = createThreadAutoResumeCoordinator({
      sendResumeInput: sendAutoResumeInput,
      logger: console,
      diagnosticLogger: bootstrapRecoveryLogger,
    });
  }
  return autoResumeCoordinator;
}

function getBootstrapRuntimeRecovery() {
  if (!bootstrapRuntimeRecovery) {
    bootstrapRuntimeRecovery = createBootstrapRuntimeRecovery({
      ensureWorkspace: ensureDefaultWorkspace,
      listThreads,
      runRecoveryFanout: ({ listedThreads }) =>
        getAutoResumeCoordinator().resumeRestartInterruptedThreads(
          listedThreads,
        ),
      logger: console,
      diagnosticLogger: bootstrapRecoveryLogger,
    });
  }
  return bootstrapRuntimeRecovery;
}

async function sendAutoResumeInput(thread, text) {
  return startThreadTurn({
    threadId: thread.id,
    model: thread?.model ?? null,
    modelProvider: thread?.modelProvider ?? null,
    effort: thread?.reasoningEffort ?? null,
    ...(Object.prototype.hasOwnProperty.call(thread ?? {}, "serviceTier")
      ? { serviceTier: thread.serviceTier ?? null }
      : {}),
    text,
    skills: [],
    images: [],
  });
}

async function listThreads() {
  const threads = await listAllThreads(appServerClient, normalizeThread, {
    includeRestartRecovery: true,
  });
  rememberThreadIdentities(threads);
  recordBootstrapRecovery(bootstrapRecoveryLogger, "selfProject", "begin");
  try {
    const project = await ensureSelfProjectForCurrentApp();
    if (!project) {
      recordBootstrapRecovery(bootstrapRecoveryLogger, "selfProject", "end");
      return {
        materializedSelfThreadId: null,
        selfProjectThreadId: null,
        threads,
      };
    }
    const result = await ensureSelfProjectThread(
      appServerClient,
      normalizeThread,
      persistCurrentSystemSelfThreadId,
      project,
      threads,
    );
    if (result.created) {
      rememberThreadRuntime(result.thread.id, result.runtime);
      // A freshly materialized `/self` root is a root: derive its identity now
      // (the earlier backfill pass ran before this thread existed).
      registerThreadIdentity(getInterAgentStore(), result.thread, {
        deriveRoot: true,
      });
      rememberThreadIdentity(result.thread);
    }
    recordBootstrapRecovery(bootstrapRecoveryLogger, "selfProject", "end");
    return {
      materializedSelfThreadId: result.created ? result.thread.id : null,
      selfProjectThreadId: result.thread.id,
      threads: result.threads,
    };
  } catch (error) {
    recordBootstrapRecovery(bootstrapRecoveryLogger, "selfProject", "error", {}, error);
    throw error;
  }
}

async function listSkills(cwd) {
  const response = await appServerClient.request("skills/list", {
    cwds: [cwd],
  });
  const entry = response.data?.[0];
  return {
    skills: (entry?.skills ?? []).map(normalizeAvailableSkill),
    errors: (entry?.errors ?? []).map(
      (error) => error.message ?? String(error),
    ),
  };
}

async function readThread(threadId, includeTurns, runtime = null) {
  const response = await threadTransport.request(threadId, "thread/read", {
    threadId,
    includeTurns,
  });
  rememberThreadIdentity({ ...response?.thread, id: threadId });
  // A hydration read can stand in for `subscribeThread` when the client merges
  // the two, so it must leave the same run-config bookkeeping behind.
  rememberThreadRuntime(
    threadId,
    resolveRuntimeForResume(
      threadRuntimeById.get(threadId) ?? null,
      applyPersistedRunConfig(response.thread ?? response, response.runConfig),
      Boolean(response.runConfig),
    ),
  );
  const normalized = normalizeThreadReadResponse(
    response,
    normalizeThread,
    applyPersistedRunConfig,
    runtime,
  );
  return normalized;
}

async function subscribeThread(threadId) {
  const response = await threadTransport.request(threadId, "thread/read", {
    threadId,
    includeTurns: false,
  });
  const existingRuntime = threadRuntimeById.get(threadId) ?? null;
  const persistedThread = applyPersistedRunConfig(
    response.thread ?? response,
    response.runConfig,
  );
  const runtime = resolveRuntimeForResume(
    existingRuntime,
    persistedThread,
    Boolean(response.runConfig),
  );
  rememberThreadRuntime(threadId, runtime);
  // Subscribe is often the first thing that touches a thread, so record its
  // identity here too; otherwise a task tool call before any list/read would
  // fall back to the dev-checkout cwd and write to the wrong board.
  rememberThreadIdentity({ ...persistedThread, id: threadId });
  return {
    thread: response.thread
      ? applyPersistedRunConfig(
          normalizeThread({ ...persistedThread, turns: [] }, runtime),
          response.runConfig,
        )
      : null,
  };
}

function applyPersistedRunConfig(thread, runConfig) {
  if (!thread || !runConfig) {
    return thread;
  }
  return {
    ...thread,
    model: runConfig.model,
    modelProvider: runConfig.modelProvider,
    reasoningEffort: Object.prototype.hasOwnProperty.call(
      runConfig,
      "reasoningEffort",
    )
      ? runConfig.reasoningEffort
      : null,
    serviceTier: Object.prototype.hasOwnProperty.call(runConfig, "serviceTier")
      ? runConfig.serviceTier
      : null,
  };
}

function rememberRunConfigFromNotification(notification) {
  const update = threadRunConfigFromNotification(notification);
  if (!update) {
    return;
  }
  rememberThreadRuntime(update.threadId, {
    model: update.runConfig.model,
    modelProvider: update.runConfig.modelProvider,
    reasoningEffort: update.runConfig.reasoningEffort,
    serviceTier: update.runConfig.serviceTier,
  });
}

function broadcastThreadRunConfigUpdated(threadId, runConfig) {
  const notification = buildThreadRunConfigUpdatedNotification(
    threadId,
    runConfig,
  );
  if (!notification) {
    return;
  }
  if (threadTransport.isRemoteThread(threadId)) {
    broadcast(
      "codex:notification",
      buildRemoteNotificationEnvelope(threadId, notification),
    );
    return;
  }
  broadcast("codex:notification", notification);
}

async function unsubscribeThread(threadId) {
  const response = await threadTransport.request(threadId, "thread/unsubscribe", {
    threadId,
  });
  const status =
    response.status === "unsubscribed" ? "unsubscribed" : "notSubscribed";
  // Deliberately keep the `reply` input index here: idle unsubscribe does not
  // mean the thread is gone, and `reply` may still target inputs it already
  // received. The index is cleared on archive/delete instead.
  return { status };
}

async function ensureSelfProjectForCurrentApp() {
  if (!isPackagedApp()) {
    return null;
  }
  const workspace = resolveDefaultWorkspace(process.env, {
    isPackagedApp: true,
    sourceOnly: true,
  });
  if (!workspace) {
    return null;
  }
  return ensureSelfProjectSync(process.env, workspace);
}

function persistCurrentSystemSelfThreadId(threadId) {
  return recordSystemSelfThreadIdSync(process.env, threadId);
}

async function startThreadTurn(payload, inputRequest) {
  const request = inputRequest ?? buildThreadInputRequest(payload);
  if (!request) {
    throw new Error("startThreadTurn requires non-empty input");
  }
  const response = await threadTransport.request(
    request.params?.threadId ?? payload.threadId,
    request.method,
    request.params,
  );
  rememberThreadRuntime(
    payload.threadId,
    mergeRuntimeOverride(threadRuntimeById.get(payload.threadId), payload),
  );
  return response;
}

function rememberThreadRuntime(threadId, runtime) {
  threadRuntimeById.set(threadId, runtime);
}

// Renderer IPC (`codex:setThreadRunConfig`): validate, persist, and update
// the cached thread runtime for one thread.
async function setThreadRunConfig(payload) {
  const model = typeof payload?.model === "string" ? payload.model.trim() : "";
  const modelProvider =
    typeof payload?.modelProvider === "string"
      ? payload.modelProvider.trim()
      : "";
  if (!model || !modelProvider) {
    throw new Error("thread run config requires model and model provider");
  }
  const response = await threadTransport.request(payload.threadId, "thread/runConfig/set", {
    threadId: payload.threadId,
    runConfig: {
      model,
      modelProvider,
      reasoningEffort: payload.reasoningEffort ?? null,
      serviceTier: payload.serviceTier ?? null,
    },
  });
  rememberThreadRuntime(payload.threadId, {
    model: response.runConfig.model,
    modelProvider: response.runConfig.modelProvider,
    reasoningEffort: response.runConfig.reasoningEffort ?? null,
    serviceTier: response.runConfig.serviceTier ?? null,
  });
  broadcastThreadRunConfigUpdated(payload.threadId, response.runConfig);
  return { ok: true, runConfig: response.runConfig };
}

function normalizeNotification(notification) {
  if (notification.method === "thread/started") {
    return {
      ...notification,
      params: {
        thread: normalizeThread(notification.params.thread),
      },
    };
  }

  if (notification.method === "thread/skills/updated") {
    return {
      ...notification,
      params: {
        ...notification.params,
        skills: (notification.params.skills ?? []).map(normalizeThreadSkillUsage),
      },
    };
  }

  if (notification.method === "thread/runConfig/updated") {
    return {
      ...notification,
      params: {
        ...notification.params,
        runConfig: normalizeRunConfig(notification.params?.runConfig),
      },
    };
  }

  if (notification.method === "thread/tokenUsage/updated") {
    return {
      ...notification,
      params: {
        ...notification.params,
        tokenUsage: normalizeThreadTokenUsage(notification.params.tokenUsage),
      },
    };
  }

  if (notification.method === "thread/contextUsage/updated") {
    return {
      ...notification,
      params: {
        ...notification.params,
        tokenUsage: normalizeThreadTokenUsage(notification.params.tokenUsage),
        contextUsage: normalizeThreadContextUsage(
          notification.params.contextUsage,
        ),
      },
    };
  }

  if (notification.method === "thread/cacheUsage/updated") {
    return {
      ...notification,
      params: {
        ...notification.params,
        cacheUsage: normalizeThreadCacheUsage(notification.params.cacheUsage),
      },
    };
  }

  if (notification.method === "thread/status/changed") {
    return {
      ...notification,
      params: {
        ...notification.params,
        lifecycleStatus: normalizeThreadLifecycleStatus(
          notification.params.lifecycleStatus ?? notification.params.status,
        ),
      },
    };
  }

  if (notification.method === "thread/goal/updated") {
    return {
      ...notification,
      params: {
        ...notification.params,
        goal: normalizeThreadGoal(notification.params.goal),
      },
    };
  }

  if (
    notification.method === "turn/started" ||
    notification.method === "turn/completed"
  ) {
    return {
      ...notification,
      params: {
        ...notification.params,
        turn: normalizeTurn(notification.params.turn),
      },
    };
  }

  if (
    notification.method === "item/started" ||
    notification.method === "item/completed"
  ) {
    return {
      ...notification,
      params: {
        ...notification.params,
        item: normalizeItem(notification.params.item),
      },
    };
  }

  return notification;
}

function isApprovalServerRequest(request) {
  return (
    request?.method === "item/commandExecution/requestApproval" ||
    request?.method === "item/fileChange/requestApproval" ||
    request?.method === "item/permissions/requestApproval" ||
    // MCP elicitations (including URL/OAuth prompts) are user-facing
    // interactions, not approvals, but they use the same renderer handoff.
    request?.method === "mcpServer/elicitation/request"
  );
}

function normalizeThread(thread, runtime = null) {
  const tokenUsage = Object.prototype.hasOwnProperty.call(thread, "tokenUsage")
    ? thread.tokenUsage
      ? normalizeThreadTokenUsage(thread.tokenUsage)
      : null
    : null;
  const contextUsage = Object.prototype.hasOwnProperty.call(
    thread,
    "contextUsage",
  )
    ? thread.contextUsage
      ? normalizeThreadContextUsage(thread.contextUsage)
      : null
    : null;
  const threadUsage = { tokenUsage, contextUsage };

  const normalized = normalizeThreadSnapshot({
    ...applyThreadRuntimeOverlay(thread, runtime),
    lifecycleStatus: normalizeThreadLifecycleStatus(
      thread.lifecycleStatus ?? thread.status,
    ),
    skills: (thread.skills ?? []).map(normalizeThreadSkillUsage),
    threadUsage,
    ...(Object.prototype.hasOwnProperty.call(thread, "tokenUsage")
      ? { tokenUsage }
      : {}),
    ...(Object.prototype.hasOwnProperty.call(thread, "contextUsage")
      ? { contextUsage }
      : {}),
    ...(Object.prototype.hasOwnProperty.call(thread, "cacheUsage")
      ? { cacheUsage: normalizeThreadCacheUsage(thread.cacheUsage) }
      : {}),
    turns: (thread.turns ?? []).map(normalizeTurn),
  });
  // Attach the client-owned identity so the renderer never reads a server
  // `agentPath`. A thread already registered on a prior normalize hits the
  // lookup fast path and skips the idempotent write; an unregistered thread is
  // registered once (a legacy sub-agent with no recoverable path stays
  // unregistered).
  const store = getInterAgentStore();
  const record =
    store.getByThreadId(normalized.id) ??
    registerThreadIdentity(store, normalized);
  if (!record) {
    return normalized;
  }
  return {
    ...normalized,
    agentPath: record.agentPath,
    agentParentThreadId: record.parentThreadId,
  };
}

function normalizeThreadContextUsage(contextUsage) {
  if (!contextUsage || typeof contextUsage !== "object") {
    return null;
  }

  return {
    ...contextUsage,
    loadedSkills: {
      ...contextUsage.loadedSkills,
      skills: (contextUsage.loadedSkills?.skills ?? []).map(
        normalizeThreadSkillUsage,
      ),
    },
  };
}

function normalizeThreadTokenUsage(tokenUsage) {
  if (!tokenUsage || typeof tokenUsage !== "object") {
    return null;
  }

  return {
    ...tokenUsage,
    total: normalizeTokenUsageBreakdown(tokenUsage.total),
    last: normalizeTokenUsageBreakdown(tokenUsage.last),
    modelContextWindow:
      typeof tokenUsage.modelContextWindow === "number"
        ? tokenUsage.modelContextWindow
        : null,
  };
}

function normalizeTokenUsageBreakdown(usage) {
  return {
    totalTokens: Number(usage?.totalTokens ?? 0),
    inputTokens: Number(usage?.inputTokens ?? 0),
    cachedInputTokens: Number(usage?.cachedInputTokens ?? 0),
    outputTokens: Number(usage?.outputTokens ?? 0),
    reasoningOutputTokens: Number(usage?.reasoningOutputTokens ?? 0),
  };
}

function normalizeThreadSkillUsage(skill) {
  return {
    ...skill,
    kind: normalizeThreadSkillKind(skill?.kind),
  };
}

function normalizeAvailableSkill(skill) {
  return {
    name: skill?.name ?? "skill",
    path: skill?.path ?? "",
    kind: "all",
  };
}

function normalizeThreadGoal(goal) {
  return {
    threadId: goal?.threadId ?? goal?.thread_id ?? "",
    objective: goal?.objective ?? "",
    status: normalizeStatusValue(goal?.status),
    tokenBudget:
      goal?.tokenBudget === undefined
        ? (goal?.token_budget ?? null)
        : goal.tokenBudget,
    tokensUsed: Number(goal?.tokensUsed ?? goal?.tokens_used ?? 0),
    timeUsedSeconds: Number(
      goal?.timeUsedSeconds ?? goal?.time_used_seconds ?? 0,
    ),
    createdAt: Number(goal?.createdAt ?? goal?.created_at ?? 0),
    updatedAt: Number(goal?.updatedAt ?? goal?.updated_at ?? 0),
  };
}

function normalizeTurn(turn) {
  return {
    ...turn,
    status: normalizeStatusValue(turn.status),
    items: (turn.items ?? []).map(normalizeItem),
  };
}

function normalizeItem(item) {
  if (!item || typeof item !== "object") {
    return item;
  }

  switch (item.type) {
    case "userMessage":
      return {
        ...item,
        content: (item.content ?? []).map(normalizeUserInput),
      };
    case "commandExecution":
      return {
        ...item,
        status: normalizeStatusValue(item.status),
        cwd: normalizePathValue(item.cwd),
      };
    case "fileChange":
      return {
        ...item,
        status: normalizeStatusValue(item.status),
        changes: (item.changes ?? []).map((change) => ({
          ...change,
          kind: normalizePatchChangeKind(change.kind),
          move_path: change.move_path ?? change.kind?.move_path ?? null,
        })),
      };
    case "mcpToolCall":
    case "dynamicToolCall":
    case "eventDrivenToolCall":
    case "builtinToolCall":
      return {
        ...item,
        status: normalizeStatusValue(item.status),
      };
    case "collabAgentToolCall":
      return {
        ...item,
        status: normalizeStatusValue(item.status),
        agentsStates: Object.fromEntries(
          Object.entries(item.agentsStates ?? {}).map(([key, state]) => [
            key,
            normalizeCollabAgentState(state),
          ]),
        ),
      };
    case "collabAgentStatusUpdate":
      return {
        ...item,
        lifecycleStatus: normalizeCollabAgentState(
          item.lifecycleStatus ?? item.status,
        ),
      };
    case "imageView":
      return {
        ...item,
        path: normalizePathValue(item.path),
      };
    case "imageGeneration":
      return {
        ...item,
        savedPath: normalizePathValue(item.savedPath),
      };
    default:
      return item;
  }
}

function normalizeCollabAgentState(state) {
  return {
    ...state,
    lifecycleStatus: normalizeThreadLifecycleStatus(
      state?.lifecycleStatus ?? state?.status,
    ),
  };
}

function normalizeUserInput(input) {
  if (!input || typeof input !== "object") {
    return input;
  }

  if (
    input.type === "image" &&
    typeof input.url === "string" &&
    input.image_url == null
  ) {
    return {
      ...input,
      image_url: input.url,
    };
  }

  return input;
}

function normalizeTypedValue(value, fallback) {
  if (typeof value === "string") {
    return value;
  }
  if (value && typeof value === "object" && typeof value.type === "string") {
    return value.type;
  }
  return fallback;
}

function normalizeStatusValue(status) {
  return normalizeTypedValue(status, "unknown");
}

function normalizePatchChangeKind(kind) {
  return normalizeTypedValue(kind, "unknown");
}

function normalizeThreadSkillKind(kind) {
  return normalizeTypedValue(kind, "all");
}

function normalizePathValue(value) {
  if (typeof value === "string" || value == null) {
    return value;
  }
  if (typeof value === "object" && typeof value.path === "string") {
    return value.path;
  }
  return String(value);
}

function openLinkTarget(target) {
  if (typeof target !== "string" || !target.trim()) {
    throw new Error("Cannot open empty link target");
  }

  const normalizedTarget = target.trim();
  if (isLocalLinkTarget(normalizedTarget)) {
    const filePath = localFilePathFromTarget(
      normalizedTarget,
      defaultWorkspace,
    );
    return openLocalPath(filePath);
  }

  return shell.openExternal(normalizedTarget);
}

function openLocalPath(filePath) {
  return shell.openPath(filePath).then((result) => {
    if (result) {
      throw new Error(result);
    }
  });
}

async function readLocalFileTarget(target, options = {}) {
  if (typeof target !== "string" || !target.trim()) {
    throw new Error("Cannot preview empty link target");
  }
  if (options.resourceTextLimit) {
    return readBoundedResourceText(target, options.resourceTextLimit);
  }

  if (!isLocalLinkTarget(target.trim())) {
    throw new Error("Only local file links can be previewed");
  }

  // Set when an outside-root HTML falls back to the plain text branch, so the
  // relative target keeps the base it was resolved against (`threadCwd`).
  let fallbackBase = null;
  if (
    options?.localHtmlContext &&
    typeof options.localHtmlContext.threadCwd === "string" &&
    typeof options.localHtmlContext.projectRoot === "string"
  ) {
    const { threadCwd, projectRoot } = options.localHtmlContext;
    const threadTarget = parseLocalFileTarget(
      target.trim(),
      threadCwd,
    ).path;
    const requestedExtension = path.extname(threadTarget).toLowerCase();
    let document;
    try {
      document = await resolveLocalHtmlDocument({
        targetPath: threadTarget,
        threadCwd,
        projectRoot,
      });
    } catch (error) {
      // A file outside the active project root cannot be served through the
      // sandboxed local-document protocol. Fall through to the plain text
      // preview below instead of failing: the file never gets a protocol
      // handle, so the sandbox guarantee is unchanged.
      if (isOutsideProjectRootError(error)) {
        document = null;
        fallbackBase = threadCwd;
      } else if (
        requestedExtension !== ".html" &&
        requestedExtension !== ".htm"
      ) {
        document = null;
      } else {
        throw error;
      }
    }
    if (document) {
      const registered = localHtmlDocumentRegistry.register(document);
      const content = await fs.readFile(document.canonicalTarget, "utf8");
      const lsp = await lspManager.describeFile(document.canonicalTarget);
      return {
        path: document.canonicalTarget,
        displayPath:
          path.relative(document.canonicalRoot, document.canonicalTarget) ||
          document.canonicalTarget,
        content,
        language: "html",
        line: null,
        column: null,
        lsp,
        image: null,
        pdf: null,
        localDocument: registered,
      };
    }
  }

  const {
    line,
    column,
    path: filePath,
  } = parseLocalFileTarget(
    target.trim(),
    localFilePreviewBase(fallbackBase, defaultWorkspace),
  );
  // Inside the workspace keep the familiar relative path. A file opened from
  // outside it would otherwise render as `../../../..`, so show its absolute
  // path instead. Workspace-internal display is unchanged.
  const displayPath = localFileDisplayPath(defaultWorkspace, filePath);
  const extension = path.extname(filePath).toLowerCase();
  const imageMime = imageMimeForExtension(extension);
  const stat = await fs.stat(filePath);
  if (!stat.isFile()) {
    throw new Error("Only files can be previewed");
  }

  if (imageMime) {
    return {
      path: filePath,
      displayPath,
      content: "",
      language: "image",
      line: null,
      column: null,
      lsp: {
        enabled: false,
        languageId: null,
        lspStatus: { phase: "plain", detail: "Image preview" },
        serverLabel: null,
        workspaceRoot: null,
        reason: "Image file",
      },
      image: {
        path: filePath,
        mimeType: imageMime,
        name: path.basename(filePath),
        byteSize: stat.size,
      },
      pdf: null,
    };
  }

  const pdfPreviewToken = randomUUID();
  const pdf = buildPdfPreview(filePath, stat.size, pdfPreviewToken);
  if (pdf) {
    localFilePreviewTargetsByToken.set(pdfPreviewToken, {
      path: filePath,
      mimeType: pdf.mimeType,
    });
    return {
      path: filePath,
      displayPath,
      content: "",
      language: "pdf",
      line: null,
      column: null,
      lsp: {
        enabled: false,
        languageId: null,
        lspStatus: { phase: "plain", detail: "PDF preview" },
        serverLabel: null,
        workspaceRoot: null,
        reason: "PDF file",
      },
      image: null,
      pdf,
    };
  }

  const content = await fs.readFile(filePath, "utf8");
  const lsp = await lspManager.describeFile(filePath);

  return {
    path: filePath,
    displayPath,
    content,
    language: languageForFilePath(filePath),
    line,
    column,
    lsp,
    image: null,
    pdf: null,
  };
}

async function persistedLocalHtmlContext(threadId) {
  const threads = await listAllThreads(appServerClient, normalizeThread);
  rememberThreadIdentities(threads);
  return persistedProjectRoot(threads, threadId);
}

function registerLocalFilePreviewProtocol(protocolAuthority = protocol) {
  protocolAuthority.handle(FILE_PREVIEW_PROTOCOL, async (request) => {
    try {
      const documentTarget =
        await localHtmlDocumentRegistry.targetForUrl(request.url);
      if (documentTarget) {
        return await net.fetch(documentTarget.url);
      }
      const target = await localFilePreviewTargetForUrl(request.url);
      if (!target) {
        return new Response("Not found", { status: 404 });
      }
      return await net.fetch(pathToFileURL(target.path).href);
    } catch (error) {
      console.error(
        "[prototype] failed to serve local file preview",
        JSON.stringify({
          message: errorMessage(error),
        }),
      );
      return new Response("Unable to load preview", { status: 500 });
    }
  });
}

async function localFilePreviewTargetForUrl(url) {
  let parsed;
  try {
    parsed = new URL(url);
  } catch {
    return null;
  }
  if (parsed.protocol !== `${FILE_PREVIEW_PROTOCOL}:`) {
    return null;
  }
  let segments;
  try {
    segments = parsed.pathname
      .split("/")
      .filter(Boolean)
      .map((segment) => decodeURIComponent(segment));
  } catch {
    return null;
  }
  const token = segments.shift() ?? "";
  const target = localFilePreviewTargetsByToken.get(token);
  return parsed.hostname === "pdf" &&
    segments.length === 1 &&
    target?.mimeType === "application/pdf"
    ? target
    : null;
}

async function readLocalImageTarget(target) {
  if (typeof target !== "string" || !target.trim()) {
    throw new Error("Cannot load empty image path");
  }
  const trimmed = target.trim();
  const filePath = path.isAbsolute(trimmed)
    ? trimmed
    : path.resolve(defaultWorkspace, trimmed);
  const mimeType = imageMimeForExtension(path.extname(filePath).toLowerCase());
  if (!mimeType) {
    throw new Error(`Unsupported image type for ${path.basename(filePath)}`);
  }
  const data = await fs.readFile(filePath);
  return {
    path: filePath,
    name: path.basename(filePath),
    mimeType,
    byteSize: data.length,
    bytes: Uint8Array.from(data).buffer,
  };
}

async function listLocalDirectoryTarget(target) {
  return listLocalDirectoryViaAppServer({
    defaultWorkspace,
    request: (method, params) => appServerClient.request(method, params),
    target,
  });
}

async function resolveLocalDirectoryPath(target) {
  return resolveLocalDirectoryPathViaAppServer({
    defaultWorkspace,
    request: (method, params) => appServerClient.request(method, params),
    target,
  });
}

function stopLocalDirectoryWatch(webContentsId) {
  localDirectoryWatchCoordinator.dispose(webContentsId);
  const owner = localDirectoryWatchOwnerByWebContentsId.get(webContentsId);
  if (!owner) {
    return;
  }
  localDirectoryWatchOwnerByWebContentsId.delete(webContentsId);
  if (!owner.webContents.isDestroyed()) {
    owner.webContents.removeListener("destroyed", owner.handleDestroyed);
  }
}

function ensureLocalDirectoryWatchOwner(webContents) {
  if (localDirectoryWatchOwnerByWebContentsId.has(webContents.id)) {
    return;
  }
  const webContentsId = webContents.id;
  const handleDestroyed = () => stopLocalDirectoryWatch(webContentsId);
  localDirectoryWatchOwnerByWebContentsId.set(webContentsId, {
    handleDestroyed,
    webContents,
  });
  webContents.once("destroyed", handleDestroyed);
}

function imageMimeForExtension(extension) {
  switch (extension) {
    case ".png":
      return "image/png";
    case ".jpg":
    case ".jpeg":
      return "image/jpeg";
    case ".gif":
      return "image/gif";
    case ".webp":
      return "image/webp";
    case ".bmp":
      return "image/bmp";
    case ".svg":
      return "image/svg+xml";
    case ".avif":
      return "image/avif";
    case ".heic":
    case ".heif":
      return "image/heic";
    default:
      return null;
  }
}
