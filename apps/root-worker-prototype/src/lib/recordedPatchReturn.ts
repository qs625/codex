import type { WorkspaceObjectTab } from "./workspaceTabs";

export function canRetainRecordedPatchOrigin(
  origin: { tabId: string; threadId: string; targetId: string },
  active: WorkspaceObjectTab | null,
  selectedThreadId: string | null,
  tabs: readonly WorkspaceObjectTab[],
) {
  return selectedThreadId === origin.threadId && tabs.some(tab => tab.id === origin.tabId) &&
    (active?.id === origin.tabId ||
      (active?.kind === "diff" && active.gitDiffTargetId === origin.targetId));
}

/** Transient return to an existing conversation. New user input always wins. */
export function restoreRecordedPatchOrigin({
  container, trigger, itemId, path, index, scrollTop, onDone,
  requestFrame = requestAnimationFrame, cancelFrame = cancelAnimationFrame,
}: {
  container: HTMLElement;
  trigger: HTMLElement;
  itemId: string;
  path: string;
  index: number;
  scrollTop: number;
  onDone: () => void;
  requestFrame?: typeof requestAnimationFrame;
  cancelFrame?: typeof cancelAnimationFrame;
}) {
  const doc = container.ownerDocument;
  const initialFocus = doc.activeElement;
  let frame = 0;
  let attempts = 0;
  let stopped = false;
  const cleanup = () => {
    stopped = true;
    cancelFrame(frame);
    doc.removeEventListener("pointerdown", cancel, true);
    doc.removeEventListener("keydown", cancel, true);
    doc.removeEventListener("focusin", cancel, true);
  };
  const cancel = () => { cleanup(); onDone(); };
  // Only the origin row, workspace tab action or an unfocused body can start
  // a return. The composer is a sibling of the scroll container, not its child.
  if (initialFocus && initialFocus !== doc.body && initialFocus !== trigger &&
    !initialFocus.closest('[role="tab"], .workspace-tab-close')) {
    onDone();
    return () => {};
  }
  doc.addEventListener("pointerdown", cancel, true);
  doc.addEventListener("keydown", cancel, true);
  doc.addEventListener("focusin", cancel, true);
  container.scrollTop = scrollTop;
  const restore = () => {
    if (stopped) return;
    if (doc.activeElement !== initialFocus && doc.activeElement !== doc.body) { cancel(); return; }
    const row = trigger.isConnected && container.contains(trigger) ? trigger :
      container.querySelector<HTMLElement>(`[data-conversation-entry-ids="${CSS.escape(itemId)}"] [data-patch-file-index="${index}"][data-patch-file-path="${CSS.escape(path)}"]`);
    if (row || ++attempts >= 3) {
      cleanup();
      (row ?? container).focus({ preventScroll: true });
      onDone();
    } else frame = requestFrame(restore);
  };
  frame = requestFrame(restore);
  return cleanup;
}
