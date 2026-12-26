// Browser implementation of the `window.codexDesktop` bridge.
//
// The web client reuses the whole React renderer, so it installs an object with
// the same surface as the Electron preload bridge, backed by the control
// plane's same-origin `/api/*` routes (console session cookie) and one cloud
// WebSocket per thread (`api/instances/{id}/ws`). Local-only capabilities have
// no browser equivalent: they return empty/typed-unavailable results and the
// web shell hides their entry points.

import {
  controlApiUrl,
  controlBaseFromLocation,
  loginUrlFromLocation,
} from "./runtimeMode";
import {
  broadcastCloudAuthChanged,
  refreshCloudAuthStatus,
} from "./useCloudAuthStatus";
import {
  createWebCloudThreadClient,
  normalizeThreadReadResponse,
  type WebCloudThreadEvent,
  type WebSocketProvider,
} from "./webCloudThreadClient";
import {
  cloudProjectTaskCreateResult,
  cloudProjectTaskSnapshotResult,
} from "./cloudProjectTasks";
import { normalizeThreadGoal, normalizeThread } from "./webNormalize";
import { buildWebThreadInputRequest } from "./webTurnInput";
import {
  decodeWorkspaceResource,
  previewWorkspaceResource,
  webWorkspaceError,
  workspaceConfigThreadId,
} from "./webWorkspaceConfig";
import type {
  CloudAgentIpcBridge,
  CloudThreadBridge,
} from "./cloud/contracts";
import {
  createWebTerminalPanel,
  type WebTerminalEvent,
} from "./webTerminalPanel";

type FetchLike = (input: string, init?: RequestInit) => Promise<Response>;

type RawResult = {
  ok: boolean;
  code?: string;
  message?: string;
  status?: number;
  threadId?: string;
  structured?: unknown;
};

export type WebBridgeOptions = {
  /// Control-plane web base (e.g. `/morpheus/`). Derived from location when
  /// omitted.
  controlBase?: string;
  fetchImpl?: FetchLike;
  webSocketFactory?: WebSocketProvider;
  /// Where to send the browser after a sign-in is required.
  loginUrl?: string;
};

function defaultControlBase(): string {
  if (typeof window === "undefined") return "/";
  return controlBaseFromLocation(window.location);
}

function typedFailure(code: string, message: string, status?: number): RawResult {
  return {
    ok: false,
    code,
    message,
    ...(typeof status === "number" ? { status } : {}),
  };
}

export function createWebBridge(options: WebBridgeOptions = {}) {
  const controlBase = options.controlBase ?? defaultControlBase();
  const fetchImpl: FetchLike =
    options.fetchImpl ??
    ((input, init) => fetch(input, init));
  // Carry `?next=<pathname+search>` so the control plane's SSO round trip
  // returns to the web client (or its current deep link) instead of the
  // console home. Explicit `loginUrl` overrides (tests) are used verbatim.
  const loginUrl =
    options.loginUrl ??
    loginUrlFromLocation(
      controlBase,
      typeof window === "undefined" ? undefined : window.location,
    );

  const listeners = new Set<(payload: any) => void>();
  const terminalListeners = new Set<(event: WebTerminalEvent) => void>();
  const userInputRequestListeners = new Set<(payload: any) => void>();
  const userInputResolvedListeners = new Set<(payload: any) => void>();

  function broadcast(payload: any) {
    for (const listener of [...listeners]) {
      try {
        listener(payload);
      } catch {
        // A listener must not break the transport.
      }
    }
  }

  const threadClient = createWebCloudThreadClient({
    wsUrlFor: (threadId) => {
      const path = `api/instances/${encodeURIComponent(threadId)}/ws`;
      const url = controlApiUrl(controlBase, path);
      if (typeof window === "undefined") return url;
      const scheme = window.location.protocol === "https:" ? "wss:" : "ws:";
      return `${scheme}//${window.location.host}${url}`;
    },
    webSocketFactory: options.webSocketFactory,
    onEvent: (event: WebCloudThreadEvent) => {
      if (event.type === "notification") {
        terminalPanel.handleNotification({
          threadId: event.threadId,
          remote: true,
          notification: event.notification,
        });
      }
      broadcast(event);
    },
    onConnectionStatus: ({ threadId, connected, reason }) => {
      terminalPanel.connectionChange(threadId, connected);
      if (!connected && reason === "unauthorized") {
        // The proxy rejected the session (expired cookie): re-read /api/me so
        // the shell flips to signed-out and offers the sign-in action instead
        // of a retry that would fail again.
        broadcastCloudAuthChanged();
      }
      broadcast({
        type: "notification",
        threadId,
        remote: true,
        notification: {
          method: "cloud/threadConnection/changed",
          params: { threadId, connected, reason: reason ?? null },
        },
      });
    },
  });

  const terminalPanel = createWebTerminalPanel({
    threadClient,
    onEvent: (event) => {
      for (const listener of [...terminalListeners]) {
        try {
          listener(event);
        } catch {
          // A listener must not break the terminal event stream.
        }
      }
    },
  });

  async function apiFetch(
    path: string,
    init: { method?: string; body?: unknown; broadcastOn401?: boolean } = {},
  ): Promise<RawResult> {
    let response: Response;
    try {
      response = await fetchImpl(controlApiUrl(controlBase, path), {
        method: init.method ?? "GET",
        credentials: "same-origin",
        headers: {
          Accept: "application/json",
          ...(init.body !== undefined ? { "Content-Type": "application/json" } : {}),
        },
        ...(init.body !== undefined ? { body: JSON.stringify(init.body) } : {}),
      });
    } catch {
      return typedFailure("unreachable", "Could not reach the control service");
    }
    let body: any = null;
    try {
      body = await response.json();
    } catch {
      body = null;
    }
    if (response.status === 401) {
      // Let the shell re-read /api/me so it flips to signed-out and shows the
      // sign-in prompt / redirect instead of a stale signed-in sidebar. The
      // `/api/me` read itself is what the auth store runs in response, so it
      // must not re-broadcast (that would loop forever on an expired session).
      if (init.broadcastOn401 !== false) {
        broadcastCloudAuthChanged();
      }
      return typedFailure(
        "login_required",
        "Cloud sign-in is required or has expired. Sign in again.",
        401,
      );
    }
    if (!response.ok) {
      return typedFailure(
        (body && typeof body.code === "string" && body.code) || "http_error",
        (body && typeof body.message === "string" && body.message) ||
          `control service returned HTTP ${response.status}`,
        response.status,
      );
    }
    if (body && typeof body === "object" && body.ok === false) {
      return {
        ok: false,
        code: typeof body.code === "string" ? body.code : "failed",
        message: typeof body.message === "string" ? body.message : "request failed",
        ...(typeof body.threadId === "string" ? { threadId: body.threadId } : {}),
      };
    }
    return { ok: true, structured: body };
  }

  function unavailable(method: string): RawResult {
    return typedFailure(
      "unavailable_in_web",
      `${method} is not available in the web client`,
    );
  }

  async function projectTasksSnapshot(threadId: string) {
    const id = typeof threadId === "string" ? threadId.trim() : "";
    if (!id) {
      return typedFailure("invalid_thread_id", "A thread id is required.");
    }
    const result = await apiFetch(
      `api/instances/${encodeURIComponent(id)}/project-tasks`,
    );
    if (!result.ok) {
      return result;
    }
    return { ok: true, structured: result.structured };
  }

  async function projectTasksCreate(
    threadId: string,
    payload: { title?: string; description?: string; idempotencyKey?: string } = {},
  ) {
    const id = typeof threadId === "string" ? threadId.trim() : "";
    if (!id) {
      return typedFailure("invalid_thread_id", "A thread id is required.");
    }
    const result = await apiFetch(
      `api/instances/${encodeURIComponent(id)}/project-tasks`,
      {
        method: "POST",
        body: {
          title: typeof payload?.title === "string" ? payload.title : "",
          description: typeof payload?.description === "string" ? payload.description : "",
          idempotencyKey:
            typeof payload?.idempotencyKey === "string" ? payload.idempotencyKey : "",
        },
      },
    );
    if (!result.ok) {
      return result;
    }
    return { ok: true, structured: result.structured };
  }

  const bridge = {
    // ---------------------------------------------------------------- cloud API
    listCloudAgentInstances: () => apiFetch("api/instances"),
    listCloudAgentServers: () => apiFetch("api/servers"),
    projectTasksSnapshot,
    projectTasksCreate,
    listCloudAgentBuiltinModels: () => apiFetch("api/model-proxy/v1/models"),
    spawnCloudAgentInstance: async (input: any) => {
      const botSetupId = typeof input?.botSetupId === "string" ? input.botSetupId.trim() : "";
      const builtinModel = typeof input?.builtinModel === "string" ? input.builtinModel.trim() : "";
      const reasoningEffort =
        typeof input?.reasoningEffort === "string" ? input.reasoningEffort.trim() : "";
      const contextWindow =
        typeof input?.contextWindow === "number" &&
        Number.isFinite(input.contextWindow) &&
        input.contextWindow > 0
          ? input.contextWindow
          : null;
      const result = await apiFetch("api/instances", {
        method: "POST",
        body: {
          name: typeof input?.name === "string" ? input.name.trim() : "",
          description: typeof input?.description === "string" ? input.description.trim() : "",
          ...(botSetupId ? { botSetupId, newBot: true } : {}),
          ...(builtinModel ? { builtinModel } : {}),
          ...(reasoningEffort ? { reasoningEffort } : {}),
          ...(contextWindow !== null ? { contextWindow } : {}),
        },
      });
      if (!result.ok) return result;
      const data = (result.structured ?? {}) as Record<string, unknown>;
      const threadId = typeof data.threadId === "string" ? data.threadId : "";
      if (!threadId) {
        return typedFailure("invalid_response", "control service returned no threadId");
      }
      return {
        ok: true,
        structured: {
          threadId,
          status: typeof data.status === "string" ? data.status : "running",
        },
      };
    },
    getCloudAgentInstance: (threadId: string) =>
      apiFetch(`api/instances/${encodeURIComponent(threadId)}`),
    deleteCloudAgentInstance: async (threadId: string) => {
      const result = await apiFetch(`api/instances/${encodeURIComponent(threadId)}`, {
        method: "DELETE",
      });
      if (!result.ok) return result;
      const data = (result.structured ?? {}) as Record<string, unknown>;
      return {
        ok: true,
        structured: {
          ok: true,
          threadId: typeof data.threadId === "string" ? data.threadId : threadId,
        },
      };
    },
    resumeCloudAgentInstance: async (threadId: string) => {
      const result = await apiFetch(
        `api/instances/${encodeURIComponent(threadId)}/resume`,
        { method: "POST" },
      );
      if (!result.ok) return result;
      const data = (result.structured ?? {}) as Record<string, unknown>;
      return {
        ok: true,
        structured: {
          ok: true,
          threadId: typeof data.threadId === "string" ? data.threadId : threadId,
          status: typeof data.status === "string" ? data.status : "",
        },
      };
    },
    startCloudAgentBotSetup: async (name: string) => {
      const result = await apiFetch("api/bots/new", {
        method: "POST",
        body: name ? { name } : {},
      });
      if (!result.ok) return result;
      const data = (result.structured ?? {}) as Record<string, unknown>;
      const setupId = typeof data.setupId === "string" ? data.setupId : "";
      const url = typeof data.url === "string" ? data.url : "";
      if (!setupId || !url) {
        return typedFailure("invalid_response", "control service returned no bot setup");
      }
      return { ok: true, structured: { setupId, url } };
    },
    pollCloudAgentBotSetup: (setupId: string) =>
      apiFetch(`api/bots/new/${encodeURIComponent(setupId)}`),

    // -------------------------------------------------------------- cloud auth
    cloudStatus: async () => {
      const result = await apiFetch("api/me", { broadcastOn401: false });
      if (!result.ok) {
        return { loggedIn: false, username: null, threadIds: [], connections: [] };
      }
      const data = (result.structured ?? {}) as Record<string, unknown>;
      const status = threadClient.status();
      return {
        loggedIn: true,
        username: typeof data.username === "string" ? data.username : null,
        threadIds: status.threadIds,
        connections: status.connections.map((connection) => ({
          ...connection,
          identity: null,
          expiresAt: null,
        })),
      };
    },
    cloudLogin: async () => {
      if (typeof window !== "undefined" && loginUrl) {
        window.location.assign(loginUrl);
      }
      return { ok: true, username: null };
    },
    cloudLogout: async () => {
      await threadClient.disconnectAll();
      try {
        await fetchImpl(controlApiUrl(controlBase, "api/auth/logout"), {
          method: "POST",
          credentials: "same-origin",
          headers: { Accept: "application/json" },
        });
      } catch {
        // Best effort; the page reload below clears in-memory state.
      }
      if (typeof window !== "undefined") {
        window.location.reload();
      }
      return { ok: true };
    },

    // ------------------------------------------------------- cloud thread WS
    connectCloudThread: async (threadId: string) => {
      const outcome = await threadClient.connect(threadId);
      if (!outcome.ok && typeof window !== "undefined") {
        // The browser WebSocket API hides the HTTP status of a rejected
        // upgrade (401 for an expired session, 409 for a stopped instance),
        // so re-read /api/me: a 401 publishes signed-out and the UI shows the
        // sign-in prompt; otherwise the caller's snapshot reload surfaces the
        // instance state.
        await refreshCloudAuthStatus();
      }
      return outcome;
    },
    disconnectCloudThread: (threadId: string) => threadClient.disconnect(threadId),

    // ---------------------------------------------------------------- terminal
    // The web client has no local app-server: a cloud thread's terminal lives
    // on its sandbox app-server, reached over the same-origin thread WebSocket.
    // `webTerminalPanel` reuses Electron main's terminal state machine.
    getTerminalState: (threadId?: string | null) =>
      terminalPanel.getState(threadId ?? null),
    createTerminal: (payload: {
      cwd?: string | null;
      size?: { rows: number; cols: number };
      threadId?: string | null;
    } = {}) => terminalPanel.create(payload),
    selectTerminalTab: (tabId: string, threadId?: string | null) =>
      terminalPanel.select(tabId, threadId ?? null),
    focusTerminalCommand: (command: {
      threadId: string;
      commandItemId: string;
      processId?: string | null;
      command?: string | null;
      cwd?: string | null;
      status?: string | null;
    }) => terminalPanel.focusCommand(command),
    closeTerminalTab: (tabId: string, threadId?: string | null) =>
      terminalPanel.close(tabId, threadId ?? null),
    writeTerminal: (payload: {
      tabId: string;
      deltaBase64: string;
      threadId?: string | null;
    }) => terminalPanel.write(payload),
    resizeTerminal: (payload: {
      tabId: string;
      size: { rows: number; cols: number };
      threadId?: string | null;
    }) => terminalPanel.resize(payload),
    updateTerminalPreferredSize: (payload: {
      threadId: string;
      size: { rows: number; cols: number };
    }) => terminalPanel.updatePreferredSize(payload),
    subscribeTerminalState: (listener: (event: WebTerminalEvent) => void) => {
      terminalListeners.add(listener);
      return () => {
        terminalListeners.delete(listener);
      };
    },

    // ------------------------------------------------------------ local stubs
    bootstrap: async () => ({
      workspace: "",
      threads: [],
      materializedSelfThreadId: null,
      selfProjectThreadId: null,
      appServer: { connected: true, pid: null },
    }),
    readAccount: async () => ({ authFailure: null }),
    listThreadProviders: async () => ({ data: [] }),
    listSkills: async () => ({ skills: [], errors: [] }),
    readConfig: async () => ({}),
    getAndroidConnectionInfo: async () => ({ enabled: false, reason: "web" }),
    listLocalDirectory: async () => ({ path: "", entries: [] }),
    startLocalDirectoryWatch: async () => ({ watchId: "", rootPath: "" }),
    stopLocalDirectoryWatch: async () => ({ ok: true }),
    subscribeLocalDirectoryChanges: () => () => {},
    subscribeModelsChanged: () => () => {},
    subscribeBrowserState: () => () => {},
    subscribeBrowserAnnotation: () => () => {},
    subscribeReviewImagePreview: () => () => {},
    subscribeUserInputRequests: (listener: (payload: any) => void) => {
      userInputRequestListeners.add(listener);
      return () => userInputRequestListeners.delete(listener);
    },
    subscribeUserInputResolved: (listener: (payload: any) => void) => {
      userInputResolvedListeners.add(listener);
      return () => userInputResolvedListeners.delete(listener);
    },
    respondUserInputRequest: async () => ({ ok: false, code: "unavailable_in_web" }),
    cancelUserInputRequest: async () => ({ ok: false, code: "unavailable_in_web" }),
    startAccountLogin: async () => unavailable("startAccountLogin"),
    cancelAccountLogin: async () => unavailable("cancelAccountLogin"),
    logoutAccount: async () => unavailable("logoutAccount"),
    // The web client has no local app-server: workspace configuration belongs
    // to the selected cloud thread's sandbox app-server. The Electron main
    // process routes the same requests through workspaceConfigTransport's
    // remote branch; here they go straight over the thread WebSocket.
    readWorkspaceConfig: async (payload: any) => {
      const threadId = workspaceConfigThreadId(payload);
      return threadClient
        .request(threadId, "config/workspace/read", payload)
        .catch((error) => {
          throw webWorkspaceError(error);
        });
    },
    readWorkspaceResource: async (payload: any) => {
      const threadId = workspaceConfigThreadId(payload?.request);
      const remote = {
        discover: (discoverRequest: unknown) =>
          threadClient
            .request(threadId, "config/workspace/read", discoverRequest)
            .catch((error) => {
              throw webWorkspaceError(error);
            }),
        read: (path: string, limit: number) =>
          threadClient
            .request<any>(threadId, "fs/readFile", { path })
            .catch((error) => {
              throw webWorkspaceError(error);
            })
            .then((response) => decodeWorkspaceResource(response?.dataBase64, limit)),
      };
      return previewWorkspaceResource(payload, remote);
    },
    writeWorkspaceConfig: async (payload: any) => {
      try {
        const threadId = workspaceConfigThreadId(payload);
        const response = await threadClient.request(
          threadId,
          "config/workspace/write",
          payload,
        );
        return { ok: true, response };
      } catch (error) {
        const failure = error as Error & {
          rpcMessage?: string;
          configWriteErrorCode?: string;
          workspaceRemote?: boolean;
        };
        const message = failure?.configWriteErrorCode
          ? failure.rpcMessage ?? failure.message
          : failure?.workspaceRemote
            ? failure.message
            : "Configuration could not be saved. Check the connection and retry.";
        return {
          ok: false,
          error: {
            code: failure?.configWriteErrorCode ?? null,
            message,
          },
        };
      }
    },
    readLocalFile: async () => unavailable("readLocalFile"),
    readLocalImage: async () => unavailable("readLocalImage"),
    readMarkdownImage: async () => ({
      ok: false,
      error: { code: "unsupportedTarget", message: "Not available in the web client." },
    }),
    writeLocalFile: async () => unavailable("writeLocalFile"),
    readGitSnapshot: async () => ({
      available: false,
      root: null,
      treeRoot: null,
      branch: null,
      selectedRef: null,
      refs: [],
      graph: [],
      changes: [],
      error: "Not available in the web client.",
    }),
    readGitCommitFiles: async () => ({
      available: false,
      files: [],
      error: "Not available in the web client.",
    }),
    readGitFileDiff: async () => ({
      available: false,
      root: null,
      path: null,
      originalPath: null,
      staged: false,
      status: null,
      language: "",
      oldLabel: null,
      newLabel: null,
      oldContent: "",
      newContent: "",
      unifiedDiff: "",
      error: "Not available in the web client.",
      binary: false,
    }),
    readGitCommitFileDiff: async () => ({
      available: false,
      root: null,
      path: null,
      originalPath: null,
      staged: false,
      status: null,
      language: "",
      oldLabel: null,
      newLabel: null,
      oldContent: "",
      newContent: "",
      unifiedDiff: "",
      error: "Not available in the web client.",
      binary: false,
    }),
    lspStatus: async () => ({
      enabled: false,
      lspStatus: { phase: "plain", detail: null },
      reason: "Not available in the web client.",
      workspaceRoot: null,
    }),
    lspDefinition: async () => ({ enabled: false, locations: [], reason: null }),
    selectProjectDirectory: async () => ({ path: null }),
    selectLocalFile: async () => ({ path: null }),
    showSystemNotification: async () => ({ ok: false, reason: "unavailable_in_web" }),
    reportRendererContext: async () => ({ ok: true }),
    reportRendererFatal: async () => ({ ok: true }),
    reportRendererHealthy: async () => ({ ok: true }),
    retryRendererCrash: async () => ({ ok: false, reason: "unavailable_in_web" }),
    openRendererSafeEntry: async () => ({ ok: false, reason: "unavailable_in_web" }),
    setUiLocale: async (locale: "en" | "zh-CN") => ({ locale }),
    // Cloud thread task board: the web client has no local project task
    // store, so both calls go through the control service with the thread id
    // the panel passes. The cloud bridge names (`projectTasksSnapshot` /
    // `projectTasksCreate`) are exposed too, so the shared cloud task client
    // talks to the control service in both runtimes; `snapshot` / `create`
    // keep the local-board call shape the panel passes.
    snapshot: async (payload: { cwd?: string; threadId?: string | null } = {}) => {
      const threadId = typeof payload?.threadId === "string" ? payload.threadId.trim() : "";
      if (!threadId) {
        return { ok: true, version: 0, projectPath: payload?.cwd ?? "", tasks: [] };
      }
      return cloudProjectTaskSnapshotResult(await projectTasksSnapshot(threadId));
    },
    create: async (payload: {
      cwd?: string;
      threadId?: string | null;
      title?: string;
      description?: string;
      idempotencyKey?: string;
    } = {}) => {
      const threadId = typeof payload?.threadId === "string" ? payload.threadId.trim() : "";
      if (!threadId) {
        return unavailable("create");
      }
      return cloudProjectTaskCreateResult(await projectTasksCreate(threadId, payload));
    },
    subscribeProjectTasksChanged: () => () => {},

    openLink: async (target: string) => {
      if (typeof window === "undefined") return { ok: false };
      const trimmed = typeof target === "string" ? target.trim() : "";
      if (!trimmed) return { ok: false };
      const lower = trimmed.toLowerCase();
      const safe =
        lower.startsWith("http://") ||
        lower.startsWith("https://") ||
        lower.startsWith("mailto:");
      if (!safe) return { ok: false };
      window.open(trimmed, "_blank", "noopener,noreferrer");
      return { ok: true };
    },

    // -------------------------------------------------- cloud thread JSON-RPC
    readThread: async (threadId: string, includeTurns = true) => {
      const response = await threadClient.request(threadId, "thread/read", {
        threadId,
        includeTurns,
      });
      return normalizeThreadReadResponse(response);
    },
    subscribeThread: async (threadId: string) => {
      const response = await threadClient.request<{ thread?: unknown }>(
        threadId,
        "thread/read",
        { threadId, includeTurns: false },
      );
      return { thread: response?.thread ? normalizeThread(response.thread) : null };
    },
    unsubscribeThread: async () => ({ status: "unsubscribed" }),
    sendMessage: async (payload: any) => {
      const request = buildWebThreadInputRequest(payload);
      if (!request) throw new Error("sendMessage requires non-empty input");
      return threadClient.request(payload.threadId, request.method, request.params);
    },
    interruptTurn: async (payload: { threadId: string; turnId: string }) =>
      threadClient.request(payload.threadId, "turn/interrupt", {
        threadId: payload.threadId,
        turnId: payload.turnId,
      }),
    respondServerRequest: async (payload: { requestId: string | number; result: unknown }) => {
      const handled = await threadClient.respondToServerRequest(
        payload.requestId,
        payload.result,
      );
      if (!handled) {
        throw new Error("the remote app-server request is no longer pending");
      }
      return { ok: true };
    },
    rejectServerRequest: async (payload: {
      requestId: string | number;
      message: string;
      code?: number;
    }) => {
      const handled = await threadClient.rejectServerRequest(
        payload.requestId,
        payload.message,
        payload.code,
      );
      if (!handled) {
        throw new Error("the remote app-server request is no longer pending");
      }
      return { ok: true };
    },
    listModels: async (threadId?: string | null) => {
      if (!threadId) {
        // The web client has no local app-server: with no thread selected
        // there is simply no catalog to show (an empty list, not an error).
        return { data: [] };
      }
      return threadClient.request(threadId, "model/list", { includeHidden: false });
    },
    createThread: async () => unavailable("createThread"),
    setThreadRunConfig: async (payload: any) => {
      const model = typeof payload?.model === "string" ? payload.model.trim() : "";
      const modelProvider =
        typeof payload?.modelProvider === "string"
          ? payload.modelProvider.trim()
          : "";
      if (!model || !modelProvider) {
        throw new Error("thread run config requires model and model provider");
      }
      const response = await threadClient.request<any>(
        payload.threadId,
        "thread/runConfig/set",
        {
          threadId: payload.threadId,
          runConfig: {
            model,
            modelProvider,
            reasoningEffort: payload.reasoningEffort ?? null,
            serviceTier: payload.serviceTier ?? null,
          },
        },
      );
      return { ok: true, runConfig: response?.runConfig ?? {} };
    },
    compactThread: async (threadId: string) =>
      threadClient.request(threadId, "thread/compact/start", { threadId }),
    getThreadGoal: async (threadId: string) => {
      const response = await threadClient.request<any>(threadId, "thread/goal/get", {
        threadId,
      });
      return { goal: response?.goal ? normalizeThreadGoal(response.goal) : null };
    },
    setThreadGoal: async (payload: any) => {
      const response = await threadClient.request<any>(
        payload.threadId,
        "thread/goal/set",
        {
          threadId: payload.threadId,
          objective: payload.objective,
          status: payload.status,
        },
      );
      return { goal: normalizeThreadGoal(response?.goal) };
    },
    clearThreadGoal: async (threadId: string) =>
      threadClient.request(threadId, "thread/goal/clear", { threadId }),
    archiveThread: async (threadId: string) => {
      await threadClient.request(threadId, "thread/archive", { threadId });
      return { ok: true };
    },
    deleteAgent: async (threadId: string) => {
      const response = await threadClient.request<any>(threadId, "agent/delete", {
        threadId,
      });
      const deletedThreadIds = Array.isArray(response?.deletedThreadIds)
        ? response.deletedThreadIds
        : [];
      return { outcome: "deleted", deletedThreadIds };
    },

    // ---------------------------------------------------------- event stream
    subscribe: (listener: (payload: any) => void) => {
      listeners.add(listener);
      return () => {
        listeners.delete(listener);
      };
    },
  };

  return { bridge, threadClient, controlBase, loginUrl };
}

export type WebBridge = ReturnType<typeof createWebBridge>["bridge"];

// Type-only conformance with the shared cloud contracts (T69-32): the web
// bridge must keep exposing the same cloud IPC surface as the Electron
// preload. This alias resolves to `true` only while that holds; it adds no
// runtime behavior and does not change any bridge method.
export type WebBridgeCloudContractConformance = WebBridge extends CloudAgentIpcBridge &
  CloudThreadBridge
  ? true
  : never;
