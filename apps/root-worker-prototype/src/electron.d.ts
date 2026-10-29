export {};

type BrowserPanelTabState = {
  id: string;
  url: string | null;
  title: string | null;
  loading: boolean;
  canGoBack: boolean;
  canGoForward: boolean;
  error: string | null;
};

type BrowserPanelState = Omit<BrowserPanelTabState, "id"> & {
  activeTabId: string | null;
  tabs: BrowserPanelTabState[];
};

type BrowserAnnotationElementDescriptor = {
  tag: string;
  role: string | null;
  name: string | null;
  text: string | null;
  attributes: Record<string, string>;
  rect: { x: number; y: number; width: number; height: number };
};

type BrowserAnnotationEvent = {
  tabId: string;
  event:
    | { version: 1; type: "ready"; generation: number; url: string }
    | { version: 1; type: "cancelled"; generation: number; url: string }
    | {
        version: 1;
        type: "editing";
        generation: number;
        url: string;
        selectionId: string;
        element: BrowserAnnotationElementDescriptor;
      }
    | {
        version: 1;
        type: "selected";
        generation: number;
        url: string;
        selectionId: string;
        action: "prompt" | "send";
        comment: string;
        element: BrowserAnnotationElementDescriptor;
      }
    | {
        version: 1;
        type: "error";
        generation: number;
        url: string;
        code: string;
      };
};

type AppAnnotationRect = {
  x: number;
  y: number;
  width: number;
  height: number;
};

type AppAnnotationSelection = {
  id: string;
  comment: string;
  rect: AppAnnotationRect;
};

type AppAnnotationError = {
  code: string;
  message: string;
  retryable: boolean;
};

type AppAnnotationResult<T> =
  | ({ ok: true } & T)
  | { ok: false; error: AppAnnotationError };

type AppAnnotationSessionPayload = {
  requestId: string;
  generation: number;
};

type AppAnnotationSubmissionPayload = AppAnnotationSessionPayload & {
  selections: AppAnnotationSelection[];
};

type AppAnnotationAcknowledgement = {
  type: "SEND_ACKNOWLEDGED";
  requestId: string;
  destinationPath: "/self";
  threadId: string;
  ackId: string;
  selectionCount: number;
  acknowledgedAt: string;
};

type PendingAppAnnotationDelivery = {
  version: 1;
  requestId: string;
  destinationPath: "/self";
  selfThreadId: string | null;
  payload: {
    prompt: string;
    selections: AppAnnotationSelection[];
  };
  screenshot: {
    sha256: string;
    mimeType: "image/png";
    size: number;
  };
  state:
    | "prepared"
    | "dispatching"
    | "delivery_uncertain"
    | "confirmed_unsubmitted";
  createdAt: string;
  updatedAt: string;
  lastError: string | null;
};

type AppAnnotationReconciliationResult = {
  ok: true;
  deliveries: PendingAppAnnotationDelivery[];
  acknowledgements: AppAnnotationAcknowledgement[];
  cleanupErrors: Array<{ path: string; message: string }>;
};

type TerminalPanelTabState = {
  id: string;
  sessionId: string;
  generation: string;
  origin: "user" | "model";
  threadId: string | null;
  commandItemId: string | null;
  processId: string;
  title: string;
  cwd: string;
  status: "starting" | "running" | "exited" | "lost";
  replayBase64: string;
  replayTruncated: boolean;
  replayThroughSequence: number;
  size: { rows: number; cols: number } | null;
  lastSequence: number | null;
  hasSequenceGap: boolean;
  backgroundActivity: boolean;
  canResize: boolean;
  canWrite: boolean;
  canTerminate: boolean;
  readOnlyOutput?: boolean;
  exitCode: number | null;
  error?: string | null;
};

type TerminalPanelState = {
  activeTabId: string | null;
  tabs: TerminalPanelTabState[];
  detachedCount: number;
  error: string | null;
};

type TerminalPanelEvent =
  | { type: "snapshot"; state: TerminalPanelState }
  | {
      type: "delta";
      tabId: string;
      deltaBase64: string;
      tab: Omit<TerminalPanelTabState, "replayBase64">;
    };

declare global {
  interface Window {
    codexDesktop: {
      showSystemNotification: (payload: {
        title: string;
        body?: string | null;
      }) => Promise<{ ok: boolean; reason?: string }>;
      reportRendererContext: (payload: {
        threadId: string | null;
      }) => Promise<{ ok: boolean }>;
      reportRendererFatal: (payload: {
        generation: number;
        reason: string;
      }) => Promise<{ ok: boolean }>;
      reportRendererHealthy: (payload: {
        generation: number;
      }) => Promise<{ ok: boolean; generation?: number }>;
      retryRendererCrash: () => Promise<{
        ok: boolean;
        reason?: string;
      }>;
      openRendererSafeEntry: () => Promise<{
        ok: boolean;
        reason?: string;
      }>;
      bootstrap: () => Promise<{
        workspace: string;
        threads: unknown[];
        autoResume?: {
          resumedThreadIds: string[];
          skippedThreadIds: string[];
          failedThreadIds: string[];
          focusThreadId: string | null;
          errors: Array<{ threadId: string; message: string }>;
        };
        expectedRestart?: {
          recoveredThreadIds: string[];
          failedThreadIds: string[];
          expectedRequestIds: string[];
          expectedThreadIds: string[];
          recoveryOutcomes?: Array<{
            kind: string;
            retryable?: boolean;
            stage?: string | null;
            reason?: string | null;
            expectedActivationId?: string | null;
            expectedReleaseId?: string | null;
            actualSelectedKind?: "external" | "seed" | null;
            actualSelectedReleaseId?: string | null;
            committedActivationId?: string | null;
            committedReleaseId?: string | null;
            committedAt?: string | null;
            commitRevision?: number | null;
            sourceReleaseId?: string | null;
            sourceLaunchInstanceId?: string | null;
            fallbackKind?: "external" | "seed" | null;
            fallbackReleaseId?: string | null;
            launchInstanceId?: string | null;
            requestIds?: string[];
            requestedByThreadId?: string | null;
          }>;
          recoveryOccurrenceId: string | null;
          focusThreadId: string | null;
        };
        appServer: {
          connected: boolean;
          pid: number | null;
          mobileConnection?: AndroidConnectionInfo;
        };
      }>;
      listModels: () => Promise<unknown>;
      readConfig: (payload?: {
        includeLayers?: boolean;
        cwd?: string | null;
      }) => Promise<unknown>;
      batchWriteConfig: (payload: {
        edits: Array<{
          keyPath: string;
          value: unknown;
          mergeStrategy: "replace" | "upsert";
        }>;
        filePath?: string | null;
        expectedVersion?: string | null;
        reloadUserConfig?: boolean;
      }) => Promise<unknown>;
      readAccount: (payload?: { refreshToken?: boolean }) => Promise<unknown>;
      getAndroidConnectionInfo: () => Promise<AndroidConnectionInfo>;
      startAccountLogin: (
        payload:
          | { type: "apiKey"; apiKey: string }
          | { type: "chatgpt"; codexStreamlinedLogin?: boolean }
          | { type: "chatgptDeviceCode" },
      ) => Promise<unknown>;
      cancelAccountLogin: (payload: { loginId: string }) => Promise<unknown>;
      listAgentTypes: (cwd?: string) => Promise<{
        data: Array<{
          name: string;
          description?: string | null;
          builtIn?: boolean;
        }>;
      }>;
      listThreadProviders: (cwd?: string) => Promise<{
        data: Array<{
          id: string;
          displayName: string;
          kind: "native" | "externalCli";
          description: string;
          agentTypes: Array<{
            name: string;
            description?: string | null;
            builtIn?: boolean;
          }>;
          modelSelection: {
            mode: "catalog" | "providerDefault" | "none";
            modelProviders: string[];
          };
          capabilities: {
            startThread: boolean;
            sendInput: boolean;
            closeThread: boolean;
            listChildren: boolean;
            restoreThread: boolean;
            restoreSnapshot: boolean;
            eventStream: boolean;
            spawnChild: boolean;
            compact: boolean;
            workflow: boolean;
            pollEvent: boolean;
            commandSession: boolean;
            permissions: boolean;
            dynamicTools: boolean;
          };
        }>;
      }>;
      selectProjectDirectory: (
        defaultPath?: string,
      ) => Promise<{ path: string | null }>;
      listSkills: (cwd?: string) => Promise<{
        skills: unknown[];
        errors: string[];
      }>;
      listWorkflows: (cwd?: string) => Promise<{
        workflows: unknown[];
        diagnostics: unknown[];
      }>;
      createThread: (payload: {
        threadMode?: "chat" | "project";
        cwd?: string;
        name?: string;
        agentPath?: string | null;
        taskName?: string | null;
        threadProvider?: string | null;
        agentType?: string | null;
        model?: string | null;
        modelProvider?: string | null;
        reasoningEffort?: string | null;
        serviceTier?: string | null;
      }) => Promise<{ thread: unknown }>;
      getSelfProject: () => Promise<{
        project: null | {
          id: "/self";
          path: "/self";
          workspace: string;
          hidden: boolean;
          system: boolean;
        };
      }>;
      startSelfCommand: (payload: { text: string }) => Promise<{
        project: {
          id: "/self";
          path: "/self";
          workspace: string;
          hidden: boolean;
          system: boolean;
        };
        materializedSelfThreadId?: string | null;
        thread: unknown;
        turn: unknown;
      }>;
      probeAppAnnotation: () => Promise<
        AppAnnotationResult<{
          destinationPath: "/self";
          workspace: string;
          windowId: number;
        }>
      >;
      startAppAnnotation: (
        payload: AppAnnotationSessionPayload,
      ) => Promise<
        AppAnnotationResult<{
          requestId: string;
          generation: number;
          destinationPath: "/self";
          captureSize: { width: number; height: number };
        }>
      >;
      cancelAppAnnotation: (
        payload: AppAnnotationSessionPayload,
      ) => Promise<{ ok: true; cancelled: boolean } | { ok: false; error: AppAnnotationError }>;
      submitAppAnnotation: (
        payload: AppAnnotationSubmissionPayload,
      ) => Promise<
        AppAnnotationResult<{
          acknowledgement: AppAnnotationAcknowledgement;
        }>
      >;
      reconcileAppAnnotation: () => Promise<AppAnnotationReconciliationResult>;
      stopWaitingForAppAnnotation: (
        payload: AppAnnotationSessionPayload,
      ) => Promise<
        AppAnnotationResult<
          | { delivery: PendingAppAnnotationDelivery; acknowledgement?: never }
          | { acknowledgement: AppAnnotationAcknowledgement; delivery?: never }
        >
      >;
      destroyAppAnnotationDelivery: (payload: {
        requestId: string;
      }) => Promise<AppAnnotationResult<{ destroyed: boolean }>>;
      archiveThread: (threadId: string) => Promise<{ ok: boolean }>;
      deleteAgent: (threadId: string) => Promise<{
        outcome: "deleted" | "alreadyDeleted";
        deletedThreadIds: string[];
      }>;
      readThread: (
        threadId: string,
        includeTurns?: boolean,
      ) => Promise<{ thread: unknown }>;
      setThreadRunConfig: (payload: {
        threadId: string;
        model: string;
        modelProvider: string | null;
        reasoningEffort: string;
        serviceTier: string | null;
      }) => Promise<{
        ok: boolean;
        runConfig: {
          model: string;
          modelProvider: string;
          reasoningEffort: string | null;
          serviceTier: string | null;
        };
      }>;
      subscribeThread: (
        threadId: string,
      ) => Promise<{ thread?: unknown | null }>;
      unsubscribeThread: (
        threadId: string,
      ) => Promise<{ status: "unsubscribed" | "notSubscribed" }>;
      getThreadGoal: (threadId: string) => Promise<{ goal: unknown | null }>;
      setThreadGoal: (payload: {
        threadId: string;
        objective?: string;
        status?: "active" | "paused" | "budgetLimited" | "complete";
      }) => Promise<{ goal: unknown }>;
      clearThreadGoal: (threadId: string) => Promise<{ cleared: boolean }>;
      listLocalDirectory: (target: string) => Promise<{
        path: string;
        entries: Array<{
          path: string;
          name: string;
          kind: "file" | "directory";
        }>;
      }>;
      startLocalDirectoryWatch: (target: string) => Promise<{
        watchId: string;
        rootPath: string;
      }>;
      stopLocalDirectoryWatch: (
        watchId: string,
      ) => Promise<{ ok: true }>;
      subscribeLocalDirectoryChanges: (
        listener: (event: {
          watchId: string;
          rootPath: string;
          changedPaths: string[];
        }) => void,
      ) => () => void;
      readLocalImage: (target: string) => Promise<{
        path: string;
        name: string;
        mimeType: string;
        byteSize: number;
        bytes: ArrayBuffer;
      }>;
      readMarkdownImage: (payload: {
        target: string;
        cwd: string;
      }) => Promise<
        | {
            ok: true;
            image: {
              path: string;
              name: string;
              mimeType: "image/png" | "image/jpeg" | "image/webp" | "image/gif";
              byteSize: number;
              bytes: ArrayBuffer;
            };
          }
        | {
            ok: false;
            error: {
              code:
                | "invalidTarget"
                | "invalidBasePath"
                | "unsupportedTarget"
                | "unsupportedType"
                | "notFile"
                | "tooLarge"
                | "contentMismatch"
                | "notFound"
                | "readFailed";
              message: string;
            };
          }
      >;
      readGitSnapshot: (
        cwd: string,
        options?: { ref?: string | null },
      ) => Promise<{
        available: boolean;
        root: string | null;
        treeRoot: string | null;
        branch: string | null;
        selectedRef: string | null;
        refs: Array<{
          name: string;
          fullName: string;
          head: boolean;
        }>;
        graph: Array<
          | {
              type: "commit";
              graph: string;
              hash: string;
              shortHash: string;
              parents: string[];
              refs: string[];
              subject: string;
              author: string;
              relativeTime: string;
            }
          | {
              type: "connector";
              graph: string;
            }
        >;
        changes: Array<{
          path: string;
          originalPath: string | null;
          stagedStatus: string | null;
          unstagedStatus: string | null;
          staged: boolean;
          unstaged: boolean;
        }>;
        error: string | null;
      }>;
      readGitCommitFiles: (
        cwd: string,
        hash: string,
      ) => Promise<{
        available: boolean;
        files: Array<{
          path: string;
          originalPath: string | null;
          status: string;
          score: string | null;
        }>;
        error: string | null;
      }>;
      readGitCommitFileDiff: (
        cwd: string,
        options: {
          hash: string;
          path: string;
          originalPath?: string | null;
          status?: string | null;
        },
      ) => Promise<{
        available: boolean;
        root: string | null;
        path: string | null;
        originalPath: string | null;
        staged: boolean;
        status: string | null;
        language: string;
        oldLabel: string | null;
        newLabel: string | null;
        oldContent: string;
        newContent: string;
        unifiedDiff: string;
        error: string | null;
        binary: boolean;
        modeLabel?: string | null;
        commit?: string | null;
        parent?: string | null;
      }>;
      readGitFileDiff: (
        cwd: string,
        options: {
          path: string;
          originalPath?: string | null;
          staged?: boolean;
        },
      ) => Promise<{
        available: boolean;
        root: string | null;
        path: string | null;
        originalPath: string | null;
        staged: boolean;
        status: string | null;
        language: string;
        oldLabel: string | null;
        newLabel: string | null;
        oldContent: string;
        newContent: string;
        unifiedDiff: string;
        error: string | null;
        binary: boolean;
      }>;
      readLocalFile: (target: string) => Promise<{
        path: string;
        displayPath: string;
        content: string;
        language: string;
        line: number | null;
        column: number | null;
        lsp: {
          enabled: boolean;
          languageId: string | null;
          lspStatus: {
            phase:
              | "plain"
              | "unavailable"
              | "starting"
              | "indexing"
              | "ready"
              | "error";
            detail: string | null;
          };
          serverLabel: string | null;
          workspaceRoot: string | null;
          reason: string | null;
        };
        image?: {
          path: string;
          mimeType: string;
          name: string;
          byteSize: number;
        } | null;
        pdf?: {
          path: string;
          mimeType: string;
          name: string;
          byteSize: number;
          url: string;
        } | null;
        browserUrl?: string | null;
      }>;
      writeLocalFile: (
        target: string,
        content: string,
      ) => Promise<{
        ok: true;
        path: string;
        byteSize: number;
      }>;
      lspDefinition: (payload: {
        path: string;
        line: number;
        column: number;
      }) => Promise<{
        enabled: boolean;
        locations: Array<{
          path: string;
          line: number | null;
          column: number | null;
        }>;
        reason: string | null;
      }>;
      lspStatus: (filePath: string) => Promise<{
        enabled: boolean;
        lspStatus: {
          phase:
            | "plain"
            | "unavailable"
            | "starting"
            | "indexing"
            | "ready"
            | "error";
          detail: string | null;
        };
        reason: string | null;
        workspaceRoot: string | null;
      }>;
      openLink: (target: string) => Promise<{ ok: boolean }>;
      showBrowserView: (bounds: {
        x: number;
        y: number;
        width: number;
        height: number;
        sequence?: number;
        surfaceId?: string | null;
        tabId?: string | null;
      }) => Promise<BrowserPanelState>;
      hideBrowserView: (options?: {
        surfaceId?: string | null;
      }) => Promise<BrowserPanelState>;
      captureBrowserView: (options?: {
        surfaceId?: string | null;
        tabId?: string | null;
      }) => Promise<{ dataUrl: string | null }>;
      setBrowserViewBounds: (bounds: {
        x: number;
        y: number;
        width: number;
        height: number;
        sequence?: number;
        surfaceId?: string | null;
        tabId?: string | null;
      }) => Promise<BrowserPanelState>;
      navigateBrowserView: (
        target:
          | string
          | {
              target: string;
              surfaceId?: string | null;
              tabId?: string | null;
            },
      ) => Promise<BrowserPanelState>;
      createBrowserTab: (
        targetOrOptions?:
          | string
          | null
          | { target?: string | null; activate?: boolean },
      ) => Promise<BrowserPanelState>;
      selectBrowserTab: (tabId: string) => Promise<BrowserPanelState>;
      closeBrowserTab: (tabId: string) => Promise<BrowserPanelState>;
      browserGoBack: (options?: {
        surfaceId?: string | null;
        tabId?: string | null;
      }) => Promise<BrowserPanelState>;
      browserGoForward: (options?: {
        surfaceId?: string | null;
        tabId?: string | null;
      }) => Promise<BrowserPanelState>;
      reloadBrowserView: (options?: {
        surfaceId?: string | null;
        tabId?: string | null;
      }) => Promise<BrowserPanelState>;
      openBrowserDevTools?: (options: {
        surfaceId: string;
        tabId: string;
      }) => Promise<BrowserPanelState>;
      stopBrowserView: (options?: {
        surfaceId?: string | null;
        tabId?: string | null;
      }) => Promise<BrowserPanelState>;
      setBrowserAnnotationMode: (options: {
        enabled: boolean;
        surfaceId?: string | null;
        tabId: string;
      }) => Promise<{
        enabled: boolean;
        generation: number;
        tabId: string;
      }>;
      setBrowserAnnotationSelections: (options: {
        surfaceId?: string | null;
        tabId: string;
        retainedSelectionIds: string[];
        previewSelectionId: string | null;
        error?: string | null;
      }) => Promise<{ ok: true }>;
      getTerminalState: (
        threadId?: string | null,
      ) => Promise<TerminalPanelState>;
      createTerminal: (payload: {
        cwd?: string | null;
        size?: { rows: number; cols: number };
      }) => Promise<TerminalPanelState>;
      selectTerminalTab: (tabId: string) => Promise<TerminalPanelState>;
      focusTerminalCommand: (command: {
        threadId: string;
        commandItemId: string;
        processId?: string | null;
        command?: string | null;
        cwd?: string | null;
        status?: string | null;
      }) => Promise<{ state: TerminalPanelState; tabId: string }>;
      closeTerminalTab: (tabId: string) => Promise<TerminalPanelState>;
      reattachTerminalTabs: () => Promise<TerminalPanelState>;
      writeTerminal: (payload: {
        tabId: string;
        deltaBase64: string;
      }) => Promise<{ ok: true }>;
      resizeTerminal: (payload: {
        tabId: string;
        size: { rows: number; cols: number };
      }) => Promise<{ ok: true }>;
      updateTerminalPreferredSize: (payload: {
        threadId: string;
        size: { rows: number; cols: number };
      }) => Promise<{ ok: true }>;
      terminateTerminal: (tabId: string) => Promise<{ ok: true }>;
      subscribeBrowserState: (
        listener: (state: BrowserPanelState) => void,
      ) => () => void;
      subscribeBrowserAnnotation: (
        listener: (event: BrowserAnnotationEvent) => void,
      ) => () => void;
      subscribeTerminalState: (
        listener: (event: TerminalPanelEvent) => void,
      ) => () => void;
      sendMessage: (payload: {
        threadId: string;
        model?: string | null;
        modelProvider?: string | null;
        effort?: string | null;
        serviceTier?: string | null;
        text: string;
        skills?: Array<{
          name: string;
          path: string;
        }>;
        images?: Array<{
          name: string;
          mimeType: string;
          bytes: ArrayBuffer;
        }>;
        browserAnnotations?: import("./lib/browserAnnotation").BrowserAnnotationDraft[];
        expectedTurnId?: string | null;
      }) => Promise<unknown>;
      interruptTurn: (payload: {
        threadId: string;
        turnId: string;
      }) => Promise<unknown>;
      respondServerRequest: (payload: {
        requestId: string | number;
        result: unknown;
      }) => Promise<{ ok: boolean }>;
      rejectServerRequest: (payload: {
        requestId: string | number;
        message: string;
        code?: number;
      }) => Promise<{ ok: boolean }>;
      requestMicrophoneAccess: () => Promise<{
        granted: boolean;
        status: string;
        platform: string;
      }>;
      startRealtime: (payload: {
        threadId: string;
        outputModality?: "text" | "audio";
        prompt?: string | null;
        realtimeSessionId?: string | null;
        transport?:
          | { type: "websocket" }
          | {
              type: "webrtc";
              sdp: string;
            };
        voice?: string | null;
      }) => Promise<unknown>;
      stopRealtime: (payload: { threadId: string }) => Promise<unknown>;
      subscribe: (
        listener: (event: {
          type: "notification" | "request" | "status";
          notification?: { method: string; params?: unknown };
          request?: { id: string | number; method: string; params?: unknown };
          status?: {
            connected: boolean;
            pid?: number | null;
            reason?: string;
            mobileConnection?: AndroidConnectionInfo;
            lifecycle?: {
              type:
                | "rendererReload"
                | "installedArtifactUpdate"
                | "clientRelaunch";
              phase:
                | "received"
                | "executing"
                | "preparing"
                | "selected"
                | "shuttingDownAppServer"
                | "exiting"
                | "building"
                | "updated"
                | "relaunching"
                | "reloading"
                | "reloaded"
                | "fullRelaunchFallback"
                | "completed"
                | "failed";
              requestId?: string;
              activationId?: string | null;
              releaseId?: string | null;
              reason?: string | null;
            };
            runtimeRestart?: {
              requestId?: string | null;
              requestedByThreadId?: string | null;
              phase?: string | null;
              reason?: string | null;
              createdAtMs?: number | null;
              updatedAtMs?: number | null;
              coalescedInto?: string | null;
              activationId?: string | null;
              releaseId?: string | null;
              proof?: {
                kind: string;
                retryable?: boolean;
                stage?: string | null;
                reason?: string | null;
                expectedActivationId?: string | null;
                expectedReleaseId?: string | null;
                committedActivationId?: string | null;
                committedReleaseId?: string | null;
                committedAt?: string | null;
                commitRevision?: number | null;
                sourceReleaseId?: string | null;
                sourceLaunchInstanceId?: string | null;
                fallbackKind?: "external" | "seed" | null;
                fallbackReleaseId?: string | null;
                launchInstanceId?: string | null;
              } | null;
            };
            relaunch?: {
              ok: boolean;
              relaunching: boolean;
              alreadyRequested?: boolean;
              busy?: boolean;
              conflict?: boolean;
              reason?: string | null;
            };
          };
        }) => void,
      ) => () => void;
    };
  }
}

export type AndroidConnectionInfo =
  | {
      enabled: true;
      bindEndpoint: string;
      endpoint: string;
      token: string;
      auth: "capability-token";
    }
  | {
      enabled: false;
      reason: string;
    };
