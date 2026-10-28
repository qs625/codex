function createBrowserPanelPreloadApi(ipcRenderer) {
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

module.exports = {
  createBrowserPanelPreloadApi,
};
