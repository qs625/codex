const { contextBridge, ipcRenderer } = require("electron");

function createBrowserPanelPreloadApi() {
  let pendingShow = Promise.resolve();

  return {
    showBrowserView(bounds) {
      const show = ipcRenderer.invoke("codex:browser:show", bounds);
      pendingShow = show.catch(() => undefined);
      return show;
    },
    async createBrowserTab(options) {
      await pendingShow;
      return ipcRenderer.invoke("codex:browser:newTab", options);
    },
  };
}

function subscribeIpcState(channel, listener) {
  if (typeof listener !== "function") {
    return () => {};
  }

  const onState = (_event, state) => {
    listener(state);
  };

  ipcRenderer.on(channel, onState);

  return () => {
    ipcRenderer.removeListener(channel, onState);
  };
}

function createInvokeApi(channels) {
  return Object.fromEntries(
    Object.entries(channels).map(([methodName, channel]) => [
      methodName,
      (...args) => ipcRenderer.invoke(channel, ...args),
    ]),
  );
}

function invokeChannelGroup(prefix, entries) {
  return Object.fromEntries(
    entries.trim().split(/\s+/).map((entry) => {
      const separatorIndex = entry.indexOf(":");
      const methodName =
        separatorIndex < 0 ? entry : entry.slice(0, separatorIndex);
      const channelName =
        separatorIndex < 0 ? entry : entry.slice(separatorIndex + 1);
      return [methodName, `${prefix}${channelName}`];
    }),
  );
}

const invokeChannels = {
  ...invokeChannelGroup(
    "codex:",
    `
      showSystemNotification bootstrap setUiLocale
      readConfig readWorkspaceConfig readWorkspaceResource writeWorkspaceConfig readAccount
      getAndroidConnectionInfo:androidConnectionInfo startAccountLogin
      cancelAccountLogin logoutAccount listThreadProviders selectProjectDirectory selectLocalFile
      listSkills createThread getSelfProject startSelfCommand
      archiveThread deleteAgent setThreadRunConfig subscribeThread
      unsubscribeThread compactThread getThreadGoal setThreadGoal clearThreadGoal
      reportRendererContext reportRendererFatal reportRendererHealthy
      retryRendererCrash openRendererSafeEntry
      listLocalDirectory readLocalFile writeLocalFile readLocalImage
      readMarkdownImage
      readGitSnapshot readGitCommitFiles readGitCommitFileDiff readGitFileDiff
      lspDefinition lspStatus openLink sendMessage
      interruptTurn respondServerRequest rejectServerRequest
    `,
  ),
  ...invokeChannelGroup(
    "codex:browser:",
    `
      hideBrowserView:hide setBrowserViewBounds:setBounds
      navigateBrowserView:navigate selectBrowserTab:selectTab
      closeBrowserTab:closeTab browserGoBack:goBack browserGoForward:goForward
      reloadBrowserView:reload openBrowserDevTools:openDevTools
      stopBrowserView:stop captureBrowserView:capture
      setBrowserAnnotationMode:annotation:set
      setBrowserAnnotationSelections:annotation:selections
      readReviewImageAsset:review-image:read
      closeReviewImagePreview:review-image:close
    `,
  ),
  ...invokeChannelGroup(
    "codex:terminal:",
    `
      getTerminalState:getState createTerminal:create selectTerminalTab:select
      focusTerminalCommand:focusCommand closeTerminalTab:close
      writeTerminal:write resizeTerminal:resize
      updateTerminalPreferredSize:updatePreferredSize
    `,
  ),
  ...invokeChannelGroup(
    "codex:cloudAgent:",
    `
      listCloudAgentInstances:instances
      listCloudAgentServers:servers
      listCloudAgentBuiltinModels:builtinModels
      spawnCloudAgentInstance:spawn
      getCloudAgentInstance:get
      startCloudAgentBotSetup:botSetupStart
      pollCloudAgentBotSetup:botSetupPoll
      deleteCloudAgentInstance:delete
      resumeCloudAgentInstance:resume
      projectTasksSnapshot:projectTasksSnapshot
      projectTasksCreate:projectTasksCreate
    `,
  ),
  ...invokeChannelGroup(
    "codex:",
    `
      cloudLogin cloudLogout cloudStatus
      connectCloudThread disconnectCloudThread
      clientUpdateCheck clientUpdateInstall clientUpdateRelaunch
    `,
  ),
  ...invokeChannelGroup(
    "codex:projectTasks:",
    `
      snapshot:snapshot create:create
    `,
  ),
  ...invokeChannelGroup(
    "codex:userInput:",
    `
      respondUserInputRequest:respond cancelUserInputRequest:cancel
    `,
  ),
};

contextBridge.exposeInMainWorld("codexDesktop", {
  ...createInvokeApi(invokeChannels),
  ...createBrowserPanelPreloadApi(),
  readThread: (threadId, includeTurns = true) =>
    ipcRenderer.invoke("codex:readThread", threadId, includeTurns),
  // `threadId` selects the app-server that owns the model catalog: a connected
  // cloud thread reads its remote sandbox; absent/null keeps the local one.
  listModels: (threadId) => ipcRenderer.invoke("codex:listModels", threadId ?? null),
  subscribe(listener) {
    const onRequest = (_event, request) => {
      listener({ type: "request", request });
    };
    const onNotification = (_event, notification) => {
      listener({ type: "notification", notification });
    };
    const onStatus = (_event, status) => {
      listener({ type: "status", status });
    };

    ipcRenderer.on("codex:request", onRequest);
    ipcRenderer.on("codex:notification", onNotification);
    ipcRenderer.on("codex:status", onStatus);

    return () => {
      ipcRenderer.removeListener("codex:request", onRequest);
      ipcRenderer.removeListener("codex:notification", onNotification);
      ipcRenderer.removeListener("codex:status", onStatus);
    };
  },
  subscribeBrowserState(listener) {
    return subscribeIpcState("codex:browser:state", listener);
  },
  subscribeBrowserAnnotation(listener) {
    return subscribeIpcState("codex:browser:annotation", listener);
  },
  subscribeReviewImagePreview(listener) {
    return subscribeIpcState("codex:browser:review-image", listener);
  },
  subscribeTerminalState(listener) {
    return subscribeIpcState("codex:terminal:state", listener);
  },
  // Live task-board change notification. Carries only the affected project
  // path + version; the renderer re-reads a whole snapshot.
  subscribeProjectTasksChanged(listener) {
    return subscribeIpcState("codex:projectTasks:changed", listener);
  },
  // Cloud auth state changed in main (login, logout, automatic session
  // refresh, or a failed refresh). The payload contains only non-secret
  // {loggedIn, username}; the renderer re-reads cloudStatus for connections.
  subscribeCloudAuthChanged(listener) {
    return subscribeIpcState("codex:cloudAuthChanged", listener);
  },
  // Local model cache changed; re-run `model/list` instead of trusting any
  // copied catalog state.
  subscribeModelsChanged(listener) {
    return subscribeIpcState("codex:models:changed", listener);
  },
  // Client MCP `request_user_input`: the main process brokers the prompt and
  // resolves the tool call from the renderer's answer or cancel.
  subscribeUserInputRequests(listener) {
    return subscribeIpcState("codex:userInput:request", listener);
  },
  subscribeUserInputResolved(listener) {
    return subscribeIpcState("codex:userInput:resolved", listener);
  },
  startLocalDirectoryWatch(target) {
    return ipcRenderer.invoke("codex:fileTree:watch", target);
  },
  stopLocalDirectoryWatch(watchId) {
    return ipcRenderer.invoke("codex:fileTree:unwatch", watchId);
  },
  subscribeLocalDirectoryChanges(listener) {
    return subscribeIpcState("codex:fileTree:change", listener);
  },
});
