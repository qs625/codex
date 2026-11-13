"use strict";

const fs = require("node:fs/promises");
const path = require("node:path");
const { fileURLToPath } = require("node:url");
const { localHtmlDocumentKind } = require("./localHtmlDocument.cjs");
const typed = (code, message) => Object.assign(new Error(message), { code });

async function localDocument(url) {
  let canonicalTarget;
  try {
    canonicalTarget = await fs.realpath(fileURLToPath(url));
    const stat = await fs.stat(canonicalTarget);
    if (!stat.isFile()) throw typed("local_file_not_file", "Local preview requires a regular HTML file.");
    await fs.access(canonicalTarget, fs.constants.R_OK);
  } catch (error) {
    if (error.code === "local_file_not_file") throw error;
    throw typed(error.code === "ENOENT" ? "local_file_not_found" : "local_file_unreadable",
      error.code === "ENOENT" ? "Local HTML file was not found." : "Local HTML file cannot be read.");
  }
  if (![".html", ".htm"].includes(path.extname(canonicalTarget).toLowerCase())) {
    throw typed("unsupported_local_file", "Browser local preview supports HTML and HTM files.");
  }
  return { canonicalTarget, canonicalRoot: path.dirname(canonicalTarget), kind: "local-html" };
}

// Uses the existing preview protocol/registry. A temporary capability belongs
// to exactly one tab; no global path whitelist, server, or persistent IDs.
function createBrowserMcpLocalFiles({ registry, navigate, localHtmlContext }) {
  const states = new WeakMap();
  function bind(tab) {
    let state = states.get(tab);
    if (state) return state;
    const contents = tab.view?.webContents;
    if (!contents || contents.isDestroyed()) throw typed("tab_closed", "Browser tab was closed.");
    state = { current: null, pending: null, contents, destroyed: false };
    states.set(tab, state);
    const release = key => { state[key]?.release(); state[key] = null; };
    const updateSource = url => {
      tab.mcpLocalSourceUrl = state.current && new URL(url).href === state.current.targetUrl
        ? state.current.sourceUrl : null;
    };
    state.reconcile = url => {
      const token = registry.tokenForUrl(url);
      if (state.pending?.handle === token) {
        release("current");
        state.current = state.pending;
        state.pending = null;
      } else if (!state.current || state.current.handle !== token) {
        release("current");
      }
      if (!state.current) {
        tab.localDocumentToken = null;
        tab.localDocumentEntryUrl = null;
      } else {
        tab.localDocumentToken = state.current.handle;
        tab.localDocumentEntryUrl = state.current.url;
      }
      updateSource(url);
    };
    const guard = (event, legacyUrl) => {
      const url = event?.url ?? legacyUrl;
      let protocol;
      try { protocol = new URL(url).protocol; } catch { event.preventDefault(); return; }
      const token = registry.tokenForUrl(url);
      if (["http:", "https:"].includes(protocol) || url === "about:blank" ||
          (token && [state.current?.handle, state.pending?.handle].includes(token))) return;
      event.preventDefault();
    };
    const committed = (event, legacyUrl) => state.reconcile(event?.url ?? legacyUrl);
    const inPage = (event, legacyUrl, isMainFrame) => {
      const mainFrame = typeof event?.isMainFrame === "boolean" ? event.isMainFrame : isMainFrame;
      if (mainFrame === true) updateSource(event?.url ?? legacyUrl);
    };
    const destroyed = () => {
      state.destroyed = true;
      release("current");
      release("pending");
      for (const name of ["will-navigate", "will-frame-navigate", "will-redirect"]) contents.off(name, guard);
      contents.off("did-navigate", committed);
      contents.off("did-navigate-in-page", inPage);
      states.delete(tab);
      tab.localDocumentToken = null;
      tab.localDocumentEntryUrl = null;
      tab.mcpLocalSourceUrl = null;
    };
    for (const name of ["will-navigate", "will-frame-navigate", "will-redirect"]) contents.on(name, guard);
    contents.on("did-navigate", committed);
    contents.on("did-navigate-in-page", inPage);
    contents.once("destroyed", destroyed);
    return state;
  }
  return {
    manage: bind,
    isManaged: tab => states.has(tab),
    popupAllowed: (tab, url) => !states.has(tab) || ["http:", "https:"].includes(new URL(url).protocol),
    async navigate(entry, url, signal) {
      signal.throwIfAborted();
      const state = bind(entry.tab);
      let target = url;
      let lease;
      if (new URL(url).protocol === "file:") {
        const document = await localDocument(url);
        // A marker is never authority. Reuse the persisted caller project's
        // exact review classification, while keeping this token directory-scoped.
        const candidateRoot = path.resolve(path.dirname(document.canonicalTarget), "../../..");
        if (localHtmlContext &&
            localHtmlDocumentKind(candidateRoot, document.canonicalTarget) === "trusted-local-review") {
          if (!entry.tab.state?.threadId) throw typed("local_context_unavailable", "Local document thread context is unavailable.");
          let context;
          try {
            context = await localHtmlContext(entry.tab.state.threadId);
            const projectRoot = await fs.realpath(context.projectRoot);
            document.kind = localHtmlDocumentKind(projectRoot, document.canonicalTarget);
          } catch {
            throw typed("local_context_unavailable", "Local document thread context is unavailable.");
          }
        }
        signal.throwIfAborted();
        if (state.destroyed || state.contents.isDestroyed()) throw typed("tab_closed", "Browser tab was closed.");
        lease = registry.register(document, { temporary: true });
        lease.sourceUrl = url;
        state.pending = lease;
        const source = new URL(url);
        target = lease.url + source.search + source.hash;
        lease.targetUrl = new URL(target).href;
      }
      try {
        await navigate(entry, target, signal);
      } finally {
        if (state.pending === lease && lease) {
          lease.release();
          state.pending = null;
        }
      }
    },
  };
}

module.exports = { createBrowserMcpLocalFiles };
