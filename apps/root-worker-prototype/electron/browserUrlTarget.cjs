// Shared Browser URL-target normalization.
//
// Imported by both the Electron main process (`browserPanelSecurity.cjs`) and
// the renderer (`src/lib/browserUrl.ts`, through the `browserUrlTarget.d.cts`
// type surface), so the two sides cannot drift on scheme defaulting or on the
// protocol allowlist. This module is pure: no Node-only globals and no i18n.
// Each caller keeps its own user-facing error copy (renderer catalog strings
// vs main-process English) and its own extra policy (e.g. popups rejecting
// `file:`).

const URL_SCHEME_PATTERN = /^[A-Za-z][A-Za-z0-9+.-]*:/;
const INTERNAL_LOCAL_DOCUMENT_PROTOCOL = "morpheus-file-preview:";
const ALLOWED_BROWSER_PROTOCOLS = new Set([
  "file:",
  "http:",
  "https:",
  INTERNAL_LOCAL_DOCUMENT_PROTOCOL,
]);

function isAllowedBrowserProtocol(protocol) {
  return ALLOWED_BROWSER_PROTOCOLS.has(protocol);
}

function browserTargetCandidate(target) {
  const schemeMatch = target.match(URL_SCHEME_PATTERN);
  if (!schemeMatch) {
    return `${defaultBrowserProtocol(target)}://${target}`;
  }

  return isHostPortTarget(target)
    ? `${defaultBrowserProtocol(target)}://${target}`
    : target;
}

function defaultBrowserProtocol(target) {
  return isLocalBrowserHost(target) ? "http" : "https";
}

function isHostPortTarget(target) {
  return /^[^\s:/?#]+:\d{1,5}([/?#]|$)/.test(target);
}

function isLocalBrowserHost(target) {
  const host = target.split(/[/?#]/, 1)[0]?.split("@").pop() ?? "";
  const withoutPort = host.startsWith("[")
    ? host.slice(1, host.indexOf("]"))
    : host.split(":", 1)[0];
  const normalized = withoutPort.toLowerCase();
  return (
    normalized === "localhost" ||
    normalized === "127.0.0.1" ||
    normalized === "::1" ||
    normalized.endsWith(".localhost")
  );
}

module.exports = {
  browserTargetCandidate,
  isAllowedBrowserProtocol,
};
