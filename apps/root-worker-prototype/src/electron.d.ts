export {};
import type {
  ConfigWorkspaceReadParams,
  ConfigWorkspaceReadResponse,
  ConfigWorkspaceWriteParams,
  ConfigWorkspaceWriteResult,
} from "./types";

type BrowserPanelTabState = {
  id: string;
  threadId: string | null;
  url: string | null;
  title: string | null;
  loading: boolean;
  canGoBack: boolean;
  canGoForward: boolean;
  error: string | null;
};

type BrowserPanelState = Omit<BrowserPanelTabState, "id"> & {
  revision: number;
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
        selectorHint: string;
        element: BrowserAnnotationElementDescriptor;
      }
    | {
        version: 1;
        type: "selected";
        generation: number;
        url: string;
        selectionId: string;
        selectorHint: string;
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
  | { type: "snapshot"; threadId?: string | null; state: TerminalPanelState }
  | {
      type: "delta";
      threadId?: string | null;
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
      setUiLocale: (locale: "en" | "zh-CN") => Promise<{ locale: "en" | "zh-CN" }>;
      listCloudAgentInstances: () => Promise<unknown>;
      listCloudAgentServers: () => Promise<unknown>;
      listCloudAgentBuiltinModels: () => Promise<unknown>;
      spawnCloudAgentInstance: (input: {
        name: string;
        description: string;
        botSetupId?: string;
        builtinModel?: string;
        reasoningEffort?: string;
        contextWindow?: number;
      }) => Promise<unknown>;
      startCloudAgentBotSetup: (name: string) => Promise<unknown>;
      getCloudAgentInstance: (threadId: string) => Promise<unknown>;
      pollCloudAgentBotSetup: (setupId: string) => Promise<unknown>;
      deleteCloudAgentInstance: (threadId: string) => Promise<unknown>;
      resumeCloudAgentInstance: (threadId: string) => Promise<unknown>;
      /** Cloud task board snapshot (GET /api/instances/{id}/project-tasks). */
      projectTasksSnapshot: (
        threadId: string,
      ) => Promise<unknown>;
      /** Cloud task creation (POST /api/instances/{id}/project-tasks). */
      projectTasksCreate: (
        threadId: string,
        payload: {
          title: string;
          description: string;
          idempotencyKey: string;
        },
      ) => Promise<unknown>;
      // Cloud transport: sign in once, then open one remote app-server
      // connection per cloud thread. Typed results only; no secret ever comes
      // back to the renderer.
      cloudLogin: () => Promise<{
        ok: boolean;
        username?: string;
        code?: string;
        message?: string;
      }>;
      clientUpdateCheck: (options?: {
        currentVersion?: string;
        feedUrl?: string;
        enabled?: boolean;
      }) => Promise<{
        ok: boolean;
        available?: boolean;
        reason?: string;
        code?: string;
        message?: string;
        version?: string;
        zipUrl?: string;
        sha512?: string;
        size?: number;
        currentVersion?: string;
        feedUrl?: string;
        checkedAt?: number;
      }>;
      clientUpdateInstall: (options: {
        /// Pre-downloaded ZIP path; when omitted the main process downloads and
        /// verifies the artifact reported by `clientUpdateCheck` first.
        zipPath?: string;
        zipUrl?: string;
        sha512?: string;
        size?: number;
        activationId?: string;
      }) => Promise<{
        ok: boolean;
        code?: string;
        message?: string;
        activationId?: string;
        releaseId?: string;
        incomingRoot?: string;
        authorities?: string[];
        restartRequired?: boolean;
        restartSuggested?: boolean;
      }>;
      clientUpdateRelaunch: () => Promise<{
        ok: boolean;
        relaunching?: boolean;
        reason?: string;
      }>;
      cloudLogout: () => Promise<{ ok: boolean; code?: string; message?: string }>;
      cloudStatus: () => Promise<{
        loggedIn: boolean;
        username: string | null;
        threadIds: string[];
        connections: Array<{
          threadId: string;
          connected: boolean;
          identity: unknown;
          expiresAt: unknown;
        }>;
      }>;
      subscribeCloudAuthChanged?: (listener: (status: {
        loggedIn: boolean;
        username: string | null;
      }) => void) => () => void;
      connectCloudThread: (threadId: string) => Promise<{
        ok: boolean;
        threadId?: string;
        connected?: boolean;
        reused?: boolean;
        code?: string;
        message?: string;
      }>;
      disconnectCloudThread: (threadId: string) => Promise<{
        ok: boolean;
        threadId: string;
        disconnected: boolean;
      }>;
      bootstrap: () => Promise<{
        workspace: string;
        threads: unknown[];
        materializedSelfThreadId?: string | null;
        selfProjectThreadId?: string | null;
        clientVersion?: string;
        appServer: {
          connected: boolean;
          pid: number | null;
          mobileConnection?: AndroidConnectionInfo;
        };
      }>;
      listModels: (threadId?: string | null) => Promise<unknown>;
      readConfig: (payload?: {
        includeLayers?: boolean;
        cwd?: string | null;
      }) => Promise<unknown>;
      readWorkspaceConfig: (payload: ConfigWorkspaceReadParams) => Promise<ConfigWorkspaceReadResponse>;
      readWorkspaceResource: (payload: {
        request: ConfigWorkspaceReadParams;
        context: ConfigWorkspaceReadResponse["context"];
        section: "instructions" | "skills";
        path: string;
      }) => Promise<{ path: string; content: string }>;
      writeWorkspaceConfig: (payload: ConfigWorkspaceWriteParams) => Promise<ConfigWorkspaceWriteResult>;
      readAccount: (payload?: { refreshToken?: boolean }) => Promise<unknown>;
      getAndroidConnectionInfo: () => Promise<AndroidConnectionInfo>;
      startAccountLogin: (
        payload:
          | { type: "apiKey"; apiKey: string }
          | { type: "chatgpt"; codexStreamlinedLogin?: boolean }
          | { type: "chatgptDeviceCode" },
      ) => Promise<unknown>;
      cancelAccountLogin: (payload: { loginId: string }) => Promise<unknown>;
      logoutAccount: () => Promise<unknown>;
      listThreadProviders: (cwd?: string) => Promise<{
        data: Array<{
          id: string;
          displayName: string;
          kind: "native" | "acp";
          description: string;
          available?: boolean;
          unavailableReason?: string | null;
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
      selectLocalFile: (
        defaultPath?: string,
      ) => Promise<{ path: string | null }>;
      listSkills: (cwd?: string) => Promise<{
        skills: unknown[];
        errors: string[];
      }>;
      createThread: (payload: {
        threadMode?: "chat" | "project";
        cwd?: string;
        name?: string;
        agentPath?: string | null;
        taskName?: string | null;
        threadProvider?: string | null;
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
      archiveThread: (threadId: string) => Promise<{ ok: boolean }>;
      deleteAgent: (threadId: string) => Promise<{
        outcome: "deleted" | "alreadyDeleted";
        deletedThreadIds: string[];
      }>;
      readThread: (
        threadId: string,
        includeTurns?: boolean,
      ) => Promise<{
        thread: unknown;
        effectiveInitContext?: {
          id: string;
          effectiveFromTurnId: string;
        } | null;
      }>;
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
      compactThread: (threadId: string) => Promise<Record<string, never>>;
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
      readLocalFile: (
        target: string,
        options?: {
          preferLocalHtml?: boolean;
          threadId?: string;
        },
      ) => Promise<{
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
        localDocument?: {
          handle: string;
          url: string;
        } | null;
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
          | {
              target?: string | null;
              activate?: boolean;
              surfaceId?: string | null;
              threadId?: string | null;
            },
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
        acceptedSelectionIds?: string[];
        previewSelectionId: string | null;
        restoredSelections?: Array<{
          id: string;
          selectorHint: string;
          bounds: { x: number; y: number; width: number; height: number };
          comment: string;
        }>;
        error?: string | null;
      }) => Promise<{ ok: true }>;
      readReviewImageAsset: (options: {
        tabId: string;
        assetHandle: string;
      }) => Promise<{
        bytes: Uint8Array;
        mimeType: string;
      }>;
      closeReviewImagePreview: (options: {
        tabId: string;
        assetHandle: string;
        requestId: string;
      }) => Promise<{ ok: boolean }>;
      getTerminalState: (
        threadId?: string | null,
      ) => Promise<TerminalPanelState>;
      createTerminal: (payload: {
        cwd?: string | null;
        size?: { rows: number; cols: number };
        threadId?: string | null;
      }) => Promise<TerminalPanelState>;
      selectTerminalTab: (
        tabId: string,
        threadId?: string | null,
      ) => Promise<TerminalPanelState>;
      focusTerminalCommand: (command: {
        threadId: string;
        commandItemId: string;
        processId?: string | null;
        command?: string | null;
        cwd?: string | null;
        status?: string | null;
      }) => Promise<{ state: TerminalPanelState; tabId: string }>;
      closeTerminalTab: (
        tabId: string,
        threadId?: string | null,
      ) => Promise<TerminalPanelState>;
      writeTerminal: (payload: {
        tabId: string;
        deltaBase64: string;
        threadId?: string | null;
      }) => Promise<{ ok: true }>;
      resizeTerminal: (payload: {
        tabId: string;
        size: { rows: number; cols: number };
        threadId?: string | null;
      }) => Promise<{ ok: true }>;
      updateTerminalPreferredSize: (payload: {
        threadId: string;
        size: { rows: number; cols: number };
      }) => Promise<{ ok: true }>;
      subscribeBrowserState: (
        listener: (state: BrowserPanelState) => void,
      ) => () => void;
      subscribeBrowserAnnotation: (
        listener: (event: BrowserAnnotationEvent) => void,
      ) => () => void;
      subscribeReviewImagePreview: (
        listener: (event: {
          version: 1;
          type: "open" | "invalidate";
          tabId: string;
          surfaceId?: string;
          requestId?: string;
          assetHandle?: string;
          alt?: string;
          caption?: string | null;
          source?: string | null;
        }) => void,
      ) => () => void;
      subscribeTerminalState: (
        listener: (event: TerminalPanelEvent) => void,
      ) => () => void;
      // Client-owned project task board (own SQLite DB under userData).
      snapshot: (payload: { cwd: string }) => Promise<
        import("./types").ProjectTaskSnapshotResult
      >;
      create: (payload: {
        cwd: string;
        title: string;
        description: string;
        idempotencyKey: string;
        threadId?: string | null;
      }) => Promise<import("./types").ProjectTaskCreateResult>;
      subscribeProjectTasksChanged: (
        listener: (event: { projectPath: string; version: number }) => void,
      ) => () => void;
      subscribeModelsChanged: (
        listener: (event: { reason: "cache-file" }) => void,
      ) => () => void;
      // Client MCP `request_user_input`: main-process broker round trip.
      subscribeUserInputRequests: (
        listener: (event: import("./types").UserInputRequestEvent) => void,
      ) => () => void;
      subscribeUserInputResolved: (
        listener: (event: { requestId: string; reason?: string | null }) => void,
      ) => () => void;
      respondUserInputRequest: (payload: {
        requestId: string;
        answers: Record<string, { answers: string[] }>;
      }) => Promise<{ ok: boolean; code?: string }>;
      cancelUserInputRequest: (payload: {
        requestId: string;
      }) => Promise<{ ok: boolean; code?: string }>;
      sendMessage: (payload: {
        files?: Array<{ name: string; bytes: ArrayBuffer }>;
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
        annotations?: import("./lib/sendMessagePayload").ConversationAnnotationPayload[];
        expectedTurnId?: string | null;
        queueForNextTurn?: boolean;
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
            restarting?: boolean;
            recovered?: boolean;
            lastExit?: {
              code?: number | null;
              signal?: string | null;
              pid?: number | null;
              at?: number;
              expected?: boolean;
              reason?: string | null;
            } | null;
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
