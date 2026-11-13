"use strict";

const fs = require("node:fs");
const path = require("node:path");
const { randomUUID } = require("node:crypto");

// Navigation metadata only. Runtime tabs, capabilities and page state remain
// owned by Electron; this file is not a second tab registry.
function navigationRecord(value) {
  if (!value || typeof value.target !== "string") return null;
  let url;
  try { url = new URL(value.target); } catch { return null; }
  if (!["http:", "https:", "file:"].includes(url.protocol)) return null;
  return {
    target: url.href,
    threadId: typeof value.threadId === "string" && value.threadId ? value.threadId : null,
    mcp: value.mcp === true,
  };
}

function windowRecord(value) {
  if (!value || !Array.isArray(value.tabs)) return null;
  const tabs = value.tabs.map(navigationRecord);
  // Preserve malformed entries as individual visible restore errors, without
  // ever accepting their payload as a navigation or authorization credential.
  const safeTabs = tabs.map(tab => tab ?? { target: null, threadId: null, mcp: false });
  return {
    tabs: safeTabs,
    activeIndex: Number.isInteger(value.activeIndex) &&
      value.activeIndex >= 0 && value.activeIndex < safeTabs.length ? value.activeIndex : null,
  };
}

function createBrowserPanelPersistence({ filePath, debounceMs = 200, onError = () => {} }) {
  let pending = [];
  let corrupt = false;
  try {
    const data = JSON.parse(fs.readFileSync(filePath, "utf8"));
    if (data.version !== 1 || !Array.isArray(data.windows)) throw new Error("Invalid Browser navigation state");
    pending = data.windows.map(windowRecord).filter(record => record?.tabs.length);
  } catch (error) {
    if (error.code !== "ENOENT") { corrupt = true; onError("browser_state_unreadable"); }
  }
  const windows = new Map();
  let timer = null;
  let dirty = false;
  let frozen = false;
  let startupTaken = false;
  function flush() {
    if (timer) clearTimeout(timer);
    timer = null;
    if (!dirty) return;
    const temporary = `${filePath}.${randomUUID()}.tmp`;
    try {
      fs.mkdirSync(path.dirname(filePath), { recursive: true });
      // Keep a corrupt original for diagnosis before the first replacement.
      if (corrupt) {
        fs.copyFileSync(filePath, `${filePath}.${randomUUID()}.invalid`);
        corrupt = false;
      }
      fs.writeFileSync(temporary, JSON.stringify({
        version: 1, windows: [...pending, ...windows.values()].filter(record => record.tabs.length),
      }), { mode: 0o600 });
      fs.renameSync(temporary, filePath);
      dirty = false;
    } catch {
      onError("browser_state_write_failed");
    } finally {
      try { fs.unlinkSync(temporary); } catch {}
    }
  }
  function changed() {
    dirty = true;
    if (timer) clearTimeout(timer);
    timer = setTimeout(flush, debounceMs);
    timer.unref?.();
  }
  return {
    takeStartupWindows() {
      if (startupTaken) return [];
      startupTaken = true;
      // Entries stay pending until their actual windows are registered, so a
      // cancelled startup cannot overwrite them with an empty snapshot.
      return [...pending];
    },
    register(window, restored = null) {
      if (frozen || windows.has(window)) return;
      if (restored) {
        const index = pending.indexOf(restored);
        if (index !== -1) pending.splice(index, 1);
      }
      windows.set(window, restored ?? { tabs: [], activeIndex: null });
    },
    update(window, snapshot) {
      if (frozen || !windows.has(window)) return;
      const next = windowRecord(snapshot);
      if (!next || JSON.stringify(next) === JSON.stringify(windows.get(window))) return;
      windows.set(window, next);
      changed();
    },
    closed(window) {
      if (frozen || !windows.delete(window)) return;
      changed();
      // Actual closed, not cancellable close/beforeunload.
      flush();
    },
    freezeForQuit() {
      frozen = true;
      flush();
    },
    resumeAfterQuitFailure(liveWindows) {
      frozen = false;
      for (const window of windows.keys()) {
        if (!liveWindows.has(window)) windows.delete(window);
      }
      changed();
    },
    flush,
  };
}

// The real launch path and the isolated Electron regression both call this
// same bounded, one-shot restore. Errors belong to one tab, never the batch.
async function restoreBrowserPanelTabs(snapshot, {
  createTab, validateThread, navigate, grantMcp, select, isCancelled, onCreateError = () => {}, onAllocated = () => {}, onSettled = () => {},
}) {
  const tabs = [];
  for (const [index, record] of snapshot.tabs.entries()) {
    if (isCancelled()) break;
    try {
      tabs[index] = await createTab(record);
    } catch (error) {
      tabs[index] = null;
      onCreateError(record, error);
    }
  }
  if (!isCancelled() && snapshot.activeIndex !== null && tabs[snapshot.activeIndex]) {
    select(tabs[snapshot.activeIndex]);
  }
  onAllocated();
  await Promise.all(tabs.map(async (tab, index) => {
    if (!tab) return;
    const record = snapshot.tabs[index];
    try {
      if (isCancelled(tab)) return;
      if (!record.target) throw Object.assign(new Error("Unsupported saved Browser navigation target."), { code: "restore_target_invalid" });
      if (record.threadId) await validateThread(record.threadId);
      else if (record.mcp) throw Object.assign(new Error("Saved Browser thread is unavailable."), { code: "restore_thread_unavailable" });
      if (isCancelled(tab)) return;
      if (record.mcp) grantMcp(tab, record.threadId);
      await navigate(tab, record.target);
    } catch (error) {
      if (!isCancelled(tab)) {
        tab.state.loading = false;
        tab.state.error = `${error.code ?? "restore_navigation_failed"}: ${error.message ?? "Browser navigation could not be restored."}`;
      }
    } finally {
      onSettled(tab);
    }
  }));
  return tabs;
}

module.exports = { createBrowserPanelPersistence, restoreBrowserPanelTabs };
