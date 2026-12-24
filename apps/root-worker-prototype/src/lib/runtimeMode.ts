// Runtime platform detection for the shared renderer.
//
// The same React tree is built twice: the Electron renderer (default) and the
// browser web client (`vite build --mode web`, which defines
// `__MORPHEUS_WEB__` as `true`). Desktop behavior is the default; the web
// runtime only hides local-only entry points and routes cloud calls through the
// browser bridge installed by `web-main.tsx`.

declare const __MORPHEUS_WEB__: boolean | undefined;

/// True only in the web build (or when a test defines `__MORPHEUS_WEB__`).
export function isWebRuntime(): boolean {
  return typeof __MORPHEUS_WEB__ !== "undefined" && __MORPHEUS_WEB__ === true;
}

/// The control-plane web base derived from a browser pathname.
///
/// The web client is served at `{base}/app/` while the console API lives at
/// `{base}/api/...`, so the `/app` suffix is stripped before the API prefix is
/// appended. Works for `/`, `/morpheus/`, `/app/` and `/morpheus/app/`.
export function controlBaseFromPathname(pathname: string): string {
  const withoutQuery = (pathname || "/").split(/[?#]/, 1)[0] || "/";
  let base = withoutQuery.endsWith("/") ? withoutQuery : `${withoutQuery}/`;
  if (base === "/app/") {
    return "/";
  }
  if (base.endsWith("/app/")) {
    base = base.slice(0, -"app/".length);
  }
  return base;
}

/// Control base for the current browser location (`/morpheus/app/` →
/// `/morpheus/`). Exported for tests.
export function controlBaseFromLocation(location: { pathname?: string } | undefined): string {
  return controlBaseFromPathname(location?.pathname || "/");
}

/// Builds `{controlBase}{relative}` with no double slashes.
export function controlApiUrl(controlBase: string, relative: string): string {
  const base = controlBase.endsWith("/") ? controlBase : `${controlBase}/`;
  return `${base}${relative.replace(/^\/+/, "")}`;
}
