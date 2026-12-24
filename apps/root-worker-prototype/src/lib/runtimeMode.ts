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
  // The web client may be served at `{base}/app/` (with optional deep links
  // below it, e.g. `/morpheus/app/threads/1`). Everything from `/app/` on is
  // client routing; the control API lives at `{base}/api`. Note the control
  // plane injects `<base href="{base}/app/">` for deep links.
  const appMarker = withoutQuery.indexOf("/app/");
  let base = appMarker >= 0 ? withoutQuery.slice(0, appMarker + 1) : withoutQuery;
  if (!base.endsWith("/")) base = `${base}/`;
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

/// The post-login return path for the current web-client location, or `null`
/// when there is nothing safe to return to.
///
/// The control plane's `/login?next=<path>` only accepts a same-origin
/// absolute path under its mount (`safe_return_path`): visible ASCII, no
/// `//`, no dot segments, no encoded slashes/dots. The web client lives under
/// `{base}/app/`, so `location.pathname + location.search` is the deep link to
/// come back to (e.g. `/morpheus/app/` or `/morpheus/app/threads/1?x=1`).
export function loginNextFromLocation(
  location: { pathname?: string; search?: string } | undefined,
): string | null {
  if (!location) return null;
  const pathname = location.pathname || "";
  if (!pathname.startsWith("/") || pathname.startsWith("//")) return null;
  // Only the hosted web-client route has a post-login target; the console
  // home and API paths are left alone.
  if (!/(?:^|\/)app(?:\/|$)/.test(pathname)) return null;
  const search = typeof location.search === "string" ? location.search : "";
  const next = `${pathname}${search}`;
  if (next.length > 2048) return null;
  // `safe_return_path` rejects spaces, control chars and non-ASCII (a deep
  // link with non-ASCII text would have to be percent-encoded, which the
  // control plane refuses too), so omit `next` instead of risking a rejected
  // value that would silently land on the console home anyway.
  if (!/^[\x21-\x7e]+$/.test(next)) return null;
  if (next.includes("\\") || next.includes("//") || next.includes("://")) return null;
  const lower = next.toLowerCase();
  if (
    lower.includes("%2e") ||
    lower.includes("%2f") ||
    lower.includes("%5c") ||
    lower.includes("%00")
  ) {
    return null;
  }
  const pathOnly = next.split("?")[0];
  if (pathOnly.split("/").some((segment) => segment === "." || segment === "..")) {
    return null;
  }
  return next;
}

/// The control-plane sign-in URL for the current location, carrying
/// `?next=<pathname+search>` when the browser is on the web client so SSO
/// returns to `/app/` (or the current deep link) instead of the console home.
export function loginUrlFromLocation(
  controlBase: string,
  location: { pathname?: string; search?: string } | undefined,
): string {
  const base = controlApiUrl(controlBase, "login");
  const next = loginNextFromLocation(location);
  return next ? `${base}?next=${encodeURIComponent(next)}` : base;
}
