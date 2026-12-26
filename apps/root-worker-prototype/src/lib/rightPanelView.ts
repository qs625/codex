import type { RightPanelView } from "../types";
import { readBrowserLocalStorage } from "./shared";

const RIGHT_PANEL_VIEW_STORAGE_KEY = "root-worker-prototype:right-panel-view";
const RIGHT_PANEL_THREAD_STATES_STORAGE_KEY =
  "root-worker-prototype:right-panel-thread-states";

const DEFAULT_RIGHT_PANEL_VIEW: RightPanelView = "skills";
const RIGHT_PANEL_VIEWS = new Set<RightPanelView>([
  "preview",
  "skills",
  "git",
  "browser",
  "terminal",
  "context-inspector",
]);
// The web client has no local workspace: file preview, git and browser panels
// all need the Electron preload bridge. Thread analysis (`skills`), Init
// Context (`context-inspector`) and the terminal read the cloud thread over its
// app-server WebSocket (the web terminal reuses the shared terminal state
// machine on that connection), so those are the views the web rail offers.
const WEB_RIGHT_PANEL_VIEWS = new Set<RightPanelView>([
  "skills",
  "context-inspector",
  "terminal",
]);

type PanelViewStorage = Pick<Storage, "getItem" | "setItem">;

export type RightPanelThreadState = {
  view: RightPanelView;
  collapsed: boolean;
};

export type RightPanelThreadStates = Record<string, RightPanelThreadState>;

/** Storage key for a thread's own panel state ("none" while no thread is selected). */
export function rightPanelThreadStorageKey(
  threadId: string | null | undefined,
): string {
  return typeof threadId === "string" && threadId.length > 0 ? threadId : "none";
}

/**
 * Per-thread right-panel state: each thread remembers the view it opened and
 * whether the panel was collapsed, so switching threads restores that
 * thread's own panel instead of carrying one global choice across all threads.
 */
export function readStoredRightPanelThreadStates(
  storage: PanelViewStorage | null | undefined = readBrowserLocalStorage(),
): RightPanelThreadStates {
  if (!storage) {
    return {};
  }
  try {
    const stored = storage.getItem(RIGHT_PANEL_THREAD_STATES_STORAGE_KEY);
    if (!stored) {
      return {};
    }
    const parsed: unknown = JSON.parse(stored);
    if (!parsed || typeof parsed !== "object" || Array.isArray(parsed)) {
      return {};
    }
    const states: RightPanelThreadStates = {};
    for (const [key, value] of Object.entries(parsed as Record<string, unknown>)) {
      if (!key || !value || typeof value !== "object" || Array.isArray(value)) {
        continue;
      }
      const candidate = value as { view?: unknown; collapsed?: unknown };
      if (typeof candidate.view !== "string" || !isRightPanelView(candidate.view)) {
        continue;
      }
      states[key] = {
        view: candidate.view,
        collapsed: candidate.collapsed === true,
      };
    }
    return states;
  } catch {
    return {};
  }
}

export function storeRightPanelThreadStates(
  states: RightPanelThreadStates,
  storage: PanelViewStorage | null | undefined = readBrowserLocalStorage(),
) {
  if (!storage) {
    return;
  }
  try {
    storage.setItem(RIGHT_PANEL_THREAD_STATES_STORAGE_KEY, JSON.stringify(states));
  } catch {
    // Ignore storage failures; the panel should still switch immediately.
  }
}

export function readStoredRightPanelView(
  storage: PanelViewStorage | null | undefined = readBrowserLocalStorage(),
): RightPanelView {
  if (!storage) {
    return DEFAULT_RIGHT_PANEL_VIEW;
  }

  try {
    const stored = storage.getItem(RIGHT_PANEL_VIEW_STORAGE_KEY);
    return isRightPanelView(stored) ? stored : DEFAULT_RIGHT_PANEL_VIEW;
  } catch {
    return DEFAULT_RIGHT_PANEL_VIEW;
  }
}

// Test seam: the App persists the per-thread view state instead, so this
// legacy single-view writer is only exercised by rightPanelView.test.ts.
export function storeRightPanelView(
  view: RightPanelView,
  storage: PanelViewStorage | null | undefined = readBrowserLocalStorage(),
) {
  if (!storage) {
    return;
  }

  try {
    storage.setItem(RIGHT_PANEL_VIEW_STORAGE_KEY, view);
  } catch {
    // Ignore storage failures; the panel should still switch immediately.
  }
}

/**
 * The right panel is bound to the selected thread: with no thread selected
 * (selectedThreadId null / selectedThread unresolved) every thread-scoped view
 * (analysis, terminal, ...) folds away into the collapsed rail. A selected
 * thread keeps the user's own collapsed state, except while the Config
 * workspace tab is active: the panel must stay folded there without changing
 * the user's stored preference.
 */
export function resolveRightPanelCollapsed(
  isCollapsed: boolean,
  hasSelectedThread: boolean,
  isConfigWorkspaceTabActive = false,
): boolean {
  return !hasSelectedThread || isCollapsed || isConfigWorkspaceTabActive;
}

export function resolveRightPanelTabClick({
  activeView,
  clickedView,
  isCollapsed,
}: {
  activeView: RightPanelView;
  clickedView: RightPanelView;
  isCollapsed: boolean;
}): { nextView: RightPanelView; nextCollapsed: boolean } {
  if (clickedView === activeView) {
    return {
      nextView: activeView,
      nextCollapsed: !isCollapsed,
    };
  }
  return {
    nextView: clickedView,
    nextCollapsed: false,
  };
}

/**
 * Whether a runtime offers this rail view. The web client drops the local-only
 * views (preview/git/browser) instead of rendering rail buttons that cannot
 * work without the Electron bridge; the terminal, Thread analysis and Init
 * Context views read the cloud thread over its app-server WebSocket.
 */
export function isRightPanelViewAvailable(
  view: RightPanelView,
  webRuntime: boolean,
): boolean {
  return !webRuntime || WEB_RIGHT_PANEL_VIEWS.has(view);
}

/**
 * Folds a stored or clicked view into one the runtime can render. A desktop
 * thread opened on the web (or a stale stored `git` view) falls back to the
 * default Thread analysis view rather than a blank local-only panel.
 */
export function resolveRightPanelViewForRuntime(
  view: RightPanelView,
  webRuntime: boolean,
): RightPanelView {
  if (!webRuntime || WEB_RIGHT_PANEL_VIEWS.has(view)) {
    return view;
  }
  return DEFAULT_RIGHT_PANEL_VIEW;
}

function isRightPanelView(value: string | null): value is RightPanelView {
  return value !== null && RIGHT_PANEL_VIEWS.has(value as RightPanelView);
}
