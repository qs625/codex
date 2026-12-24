import type { RightPanelView } from "../types";
import { readBrowserLocalStorage } from "./shared";

const RIGHT_PANEL_VIEW_STORAGE_KEY = "root-worker-prototype:right-panel-view";

const DEFAULT_RIGHT_PANEL_VIEW: RightPanelView = "skills";
const RIGHT_PANEL_VIEWS = new Set<RightPanelView>([
  "preview",
  "skills",
  "git",
  "browser",
  "terminal",
  "context-inspector",
]);

type PanelViewStorage = Pick<Storage, "getItem" | "setItem">;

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
 * thread keeps the user's own collapsed state.
 */
export function resolveRightPanelCollapsed(
  isCollapsed: boolean,
  hasSelectedThread: boolean,
): boolean {
  return !hasSelectedThread || isCollapsed;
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

function isRightPanelView(value: string | null): value is RightPanelView {
  return value !== null && RIGHT_PANEL_VIEWS.has(value as RightPanelView);
}
