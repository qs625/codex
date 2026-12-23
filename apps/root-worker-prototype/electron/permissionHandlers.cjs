function allowBrowserPanelPermission() {
  return true;
}

function allowDefaultSessionPermission({
  webContents,
  permission,
  isBrowserPanelWebContents,
}) {
  if (isBrowserPanelWebContents(webContents)) {
    return false;
  }
  return (
    permission === "media" ||
    permission === "clipboard-sanitized-write" ||
    permission === "clipboard-read"
  );
}

function configurePermissionHandlers(targetSession, isAllowed) {
  targetSession.setPermissionCheckHandler(
    (webContents, permission, requestingOrigin, details) =>
      Boolean(
        isAllowed({
          webContents,
          permission,
          requestingOrigin,
          details,
          requestType: "check",
        }),
      ),
  );
  targetSession.setPermissionRequestHandler(
    (webContents, permission, callback, details) => {
      callback(
        Boolean(
          isAllowed({
            webContents,
            permission,
            details,
            requestType: "request",
          }),
        ),
      );
    },
  );
}

module.exports = {
  allowBrowserPanelPermission,
  allowDefaultSessionPermission,
  configurePermissionHandlers,
};
