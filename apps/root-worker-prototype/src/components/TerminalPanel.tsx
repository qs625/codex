import { useCallback, useEffect, useMemo, useRef, useState } from "react";
import { useI18n } from "../i18n/react";
import { getTranslator } from "../i18n";
import "../i18n/catalogs/terminal";
import type { FitAddon as XTermFitAddon } from "@xterm/addon-fit";
import type { Terminal as XTermTerminal } from "@xterm/xterm";

import { PlusIcon, XIcon } from "./icons";
import {
  readTerminalDisplayPreferences,
  currentTerminalDisplayPreferences,
  subscribeTerminalDisplayPreferences,
  terminalFontFamilyValue,
} from "../lib/terminalDisplayPreferences";
import {
  createTerminalStateRequestSequencer,
  isTerminalCommandFocusRequestForThread,
  shouldApplyTerminalViewportFocusRequest,
  type PendingTerminalViewportFocusRequest,
  type TerminalCommandFocusRequest,
} from "../lib/terminalCommandFocus";
import {
  writeWorkspaceObjectDragData,
  type WorkspaceObjectDragPayload,
} from "../lib/workspaceObjectDrag";
import {
  appendPendingTerminalDelta,
  clearPendingTerminalReplay,
  createPendingTerminalReplay,
  renderedTerminalReplay,
  shouldReconcileTerminalSnapshot,
  shouldWriteTerminalDelta,
  terminalReplayForMount,
  type RenderedTerminalReplay,
} from "../lib/terminalReplayReconciliation";
import {
  createTerminalReplayInputGate,
  type TerminalReplayInputGate,
} from "../lib/terminalReplayInputGate";
import {
  terminalTabTitle,
  terminalUserTabIndexes,
} from "../lib/terminalTabLabel";
import { terminalThemeFor } from "../lib/terminalThemes";
import { useResolvedTheme } from "../lib/themePreference";
import { toErrorMessage } from "../lib/shared";
import { terminalEventMatchesThread } from "../lib/terminalPanelThreadBinding";
import {
  createResizeFrameScheduler,
  readResizeSize,
} from "../lib/resizeObserverFrame";
import type { Thread } from "../types";

type TerminalPanelState = Awaited<
  ReturnType<Window["codexDesktop"]["getTerminalState"]>
>;
type TerminalPanelTabState = TerminalPanelState["tabs"][number];
type TerminalSize = { rows: number; cols: number };

/*
 * Design brief: a compact operational surface that extends the Browser panel's
 * scrollable tabs and warm-stone chrome. The emulator owns scrolling inside a
 * soft code viewport; teal marks live activity, amber marks focus, and red marks
 * failed/lost sessions. Narrow layouts keep controls terse and ellipsized.
 */

const EMPTY_STATE: TerminalPanelState = {
  activeTabId: null,
  tabs: [],
  detachedCount: 0,
  error: null,
};

export function TerminalPanel({
  variant = "manager",
  thread,
  focusCommandRequest,
  focusPanelRequestToken,
  onOpenTerminalTabInWorkspace,
  onWorkspaceTerminalTabBound,
  activeTerminalTabId,
  focusTerminalTabRequest,
  detachedTerminalTabIds = [],
}: {
  variant?: "manager" | "workspace";
  thread: Thread | null;
  focusCommandRequest?: TerminalCommandFocusRequest | null;
  focusPanelRequestToken?: number;
  onOpenTerminalTabInWorkspace?: (
    tab: Extract<WorkspaceObjectDragPayload, { kind: "terminal" }>,
  ) => void;
  onWorkspaceTerminalTabBound?: (
    tab: Extract<WorkspaceObjectDragPayload, { kind: "terminal" }>,
  ) => void;
  activeTerminalTabId?: string | null;
  focusTerminalTabRequest?: { tabId: string; token: number } | null;
  detachedTerminalTabIds?: string[];
}) {
  const viewportRef = useRef<HTMLDivElement | null>(null);
  const terminalRef = useRef<XTermTerminal | null>(null);
  const fitAddonRef = useRef<XTermFitAddon | null>(null);
  const syncTerminalSizeRef = useRef<(() => void) | null>(null);
  const activeTabIdRef = useRef<string | null>(null);
  const activeTabRuntimeRef = useRef<{
    id: string;
    status: TerminalPanelTabState["status"];
    canResize: boolean;
    canWrite: boolean;
  } | null>(null);
  const latestActiveTabRef = useRef<TerminalPanelTabState | null>(null);
  const terminalStatusMarkerRef = useRef<{
    tabId: string;
    generation: string;
    status: "exited" | "lost";
    exitCode: number | null;
  } | null>(null);
  const renderedReplayRef = useRef<RenderedTerminalReplay | null>(null);
  const pendingReplayRef = useRef(
    createPendingTerminalReplay<Omit<TerminalPanelTabState, "replayBase64">>(),
  );
  const replayInputGateRef = useRef<TerminalReplayInputGate | null>(null);
  const terminalFocusRequestTokenRef = useRef(0);
  const pendingTerminalFocusRequestRef =
    useRef<PendingTerminalViewportFocusRequest | null>(null);
  const lastAppliedTerminalFocusTokenRef = useRef(0);
  const lastTerminalTabFocusRequestTokenRef = useRef(0);
  const workspaceTerminalCreatePendingRef = useRef(false);
  const lastSizeRef = useRef<{ rows: number; cols: number } | null>(null);
  const lastPreferredSizeRef = useRef<{
    threadId: string;
    rows: number;
    cols: number;
  } | null>(null);
  const terminalStateRequestSeqRef = useRef(
    createTerminalStateRequestSequencer(),
  );
  const { t } = useI18n("terminal");
  const currentThreadId = thread?.id ?? null;
  const resolvedTheme = useResolvedTheme();
  const resolvedThemeRef = useRef(resolvedTheme);
  resolvedThemeRef.current = resolvedTheme;
  const [state, setState] = useState<TerminalPanelState>(EMPTY_STATE);
  const [localError, setLocalError] = useState<string | null>(null);
  const [terminalStateLoaded, setTerminalStateLoaded] = useState(false);
  const [displayPreferences, setDisplayPreferences] = useState(
    currentTerminalDisplayPreferences,
  );
  useEffect(() => subscribeTerminalDisplayPreferences(setDisplayPreferences), []);
  const [terminalFocusRequestToken, setTerminalFocusRequestToken] = useState(0);
  const isManagerVariant = variant === "manager";
  const detachedTerminalTabIdSet = useMemo(
    () => new Set(detachedTerminalTabIds),
    [detachedTerminalTabIds],
  );
  const visibleTabs = useMemo(
    () =>
      isManagerVariant && detachedTerminalTabIdSet.size > 0
        ? state.tabs.filter((tab) => !detachedTerminalTabIdSet.has(tab.id))
        : state.tabs,
    [detachedTerminalTabIdSet, isManagerVariant, state.tabs],
  );
  const managerHasDetachedTabs =
    isManagerVariant && detachedTerminalTabIdSet.size > 0;
  const selectedTerminalTabId = isManagerVariant
    ? state.activeTabId
    : activeTerminalTabId;
  const activeTab = useMemo(
    () =>
      visibleTabs.find((tab) => tab.id === selectedTerminalTabId) ??
      (isManagerVariant ? (visibleTabs[0] ?? null) : null),
    [isManagerVariant, selectedTerminalTabId, visibleTabs],
  );
  const userTabLabels = useMemo(
    () => terminalUserTabIndexes(visibleTabs),
    [visibleTabs],
  );
  const tabTitle = (tab: TerminalPanelTabState) =>
    terminalTabTitle(tab, {
      terminal: t("terminal"),
      indexed: (index) => t("terminalIndexed", { index }),
      userIndex: userTabLabels.indexes.get(tab.id) ?? 1,
      userCount: userTabLabels.count,
    });
  activeTabIdRef.current = activeTab?.id ?? null;
  activeTabRuntimeRef.current = activeTab
    ? {
        id: activeTab.id,
        status: activeTab.status,
        canResize: activeTab.canResize,
        canWrite: activeTab.canWrite,
      }
    : null;
  latestActiveTabRef.current = activeTab;
  terminalFocusRequestTokenRef.current = terminalFocusRequestToken;

  const requestTerminalViewportFocus = useCallback(
    (tabId: string | null = null) => {
      const token = terminalFocusRequestTokenRef.current + 1;
      terminalFocusRequestTokenRef.current = token;
      pendingTerminalFocusRequestRef.current = { token, tabId };
      setTerminalFocusRequestToken(token);
    },
    [],
  );

  const applyPendingTerminalFocus = useCallback(() => {
    const request = pendingTerminalFocusRequestRef.current;
    const terminal = terminalRef.current;
    if (
      !request ||
      !shouldApplyTerminalViewportFocusRequest({
        request,
        lastAppliedToken: lastAppliedTerminalFocusTokenRef.current,
        activeTabId: activeTabIdRef.current,
        terminalAvailable: Boolean(terminal),
      }) ||
      !terminal
    ) {
      return;
    }
    pendingTerminalFocusRequestRef.current = null;
    lastAppliedTerminalFocusTokenRef.current = request.token;
    terminal.focus();
  }, []);

  const publishPreferredTerminalSize = useCallback(
    (next: TerminalSize) => {
      const threadId = thread?.id ?? null;
      const previousPreferred = lastPreferredSizeRef.current;
      if (
        threadId &&
        (previousPreferred?.threadId !== threadId ||
          previousPreferred.rows !== next.rows ||
          previousPreferred.cols !== next.cols)
      ) {
        lastPreferredSizeRef.current = { threadId, ...next };
        void window.codexDesktop
          .updateTerminalPreferredSize({ threadId, size: next })
          .catch(() => {
            if (lastPreferredSizeRef.current?.threadId === threadId) {
              lastPreferredSizeRef.current = previousPreferred;
            }
          });
      }
    },
    [thread?.id],
  );

  useEffect(() => {
    let disposed = false;
    setTerminalStateLoaded(false);
    // Switching threads must never show the previous thread's tabs or accept
    // its terminal events while the new bucket's snapshot is loading.
    setState(EMPTY_STATE);
    setLocalError(null);
    clearPendingTerminalReplay(pendingReplayRef.current);
    renderedReplayRef.current = null;
    const unsubscribe = window.codexDesktop.subscribeTerminalState((event) => {
      if (disposed) {
        return;
      }
      if (!terminalEventMatchesThread(event, currentThreadId)) {
        return;
      }
      if (event.type === "snapshot") {
        clearPendingTerminalReplay(
          pendingReplayRef.current,
          activeTabIdRef.current,
        );
        latestActiveTabRef.current =
          event.state.tabs.find((tab) => tab.id === activeTabIdRef.current) ??
          latestActiveTabRef.current;
        setState(event.state);
        return;
      }
      setState((current) => ({
        ...current,
        tabs: current.tabs.map((tab) =>
          tab.id === event.tabId ? { ...tab, ...event.tab } : tab,
        ),
      }));
      const terminal = terminalRef.current;
      if (!terminal && event.tabId === activeTabIdRef.current) {
        appendPendingTerminalDelta(
          pendingReplayRef.current,
          event.tabId,
          decodeBase64(event.deltaBase64),
          event.tab,
        );
      }
      if (
        terminal &&
        event.tabId === activeTabIdRef.current &&
        shouldWriteTerminalDelta(renderedReplayRef.current, event.tab)
      ) {
        terminal.write(decodeBase64(event.deltaBase64));
        renderedReplayRef.current = renderedTerminalReplay(event.tab);
      }
    });
    const requestSeq = terminalStateRequestSeqRef.current.begin();
    void window.codexDesktop
      .getTerminalState(currentThreadId)
      .then((nextState) => {
        if (
          !disposed &&
          terminalStateRequestSeqRef.current.isCurrent(requestSeq)
        ) {
          setState(nextState);
          setLocalError(null);
          setTerminalStateLoaded(true);
        }
      })
      .catch((error) => {
        if (
          !disposed &&
          terminalStateRequestSeqRef.current.isCurrent(requestSeq)
        ) {
          setLocalError(toErrorMessage(error));
        }
      });
    return () => {
      disposed = true;
      unsubscribe();
    };
  }, [currentThreadId]);

  useEffect(() => {
    if (
      !focusCommandRequest ||
      !isTerminalCommandFocusRequestForThread(focusCommandRequest, thread?.id)
    ) {
      return;
    }
    const requestSeq = terminalStateRequestSeqRef.current.begin();
    void window.codexDesktop
      .focusTerminalCommand({
        threadId: focusCommandRequest.threadId,
        commandItemId: focusCommandRequest.commandItemId,
        processId: focusCommandRequest.processId,
        command: focusCommandRequest.command,
        cwd: focusCommandRequest.cwd,
        status: focusCommandRequest.status,
      })
      .then(({ state: nextState }) => {
        if (terminalStateRequestSeqRef.current.isCurrent(requestSeq)) {
          setState(nextState);
          requestTerminalViewportFocus(nextState.activeTabId);
          setLocalError(null);
        }
      })
      .catch((error) => {
        if (terminalStateRequestSeqRef.current.isCurrent(requestSeq)) {
          setLocalError(toErrorMessage(error));
        }
      });
  }, [
    focusCommandRequest?.commandItemId,
    focusCommandRequest?.command,
    focusCommandRequest?.cwd,
    focusCommandRequest?.processId,
    focusCommandRequest?.status,
    focusCommandRequest?.threadId,
    focusCommandRequest?.token,
    requestTerminalViewportFocus,
    thread?.id,
  ]);

  useEffect(() => {
    if (focusPanelRequestToken == null || focusPanelRequestToken <= 0) {
      return;
    }
    requestTerminalViewportFocus();
  }, [focusPanelRequestToken, requestTerminalViewportFocus]);

  useEffect(() => {
    if (
      !isManagerVariant ||
      !activeTerminalTabId ||
      activeTerminalTabId === state.activeTabId ||
      !state.tabs.some((tab) => tab.id === activeTerminalTabId)
    ) {
      return;
    }
    void window.codexDesktop
      .selectTerminalTab(activeTerminalTabId, currentThreadId)
      .then((nextState) => {
        setState(nextState);
        requestTerminalViewportFocus(activeTerminalTabId);
        setLocalError(null);
      })
      .catch((error) => setLocalError(toErrorMessage(error)));
  }, [
    activeTerminalTabId,
    isManagerVariant,
    requestTerminalViewportFocus,
    state.activeTabId,
    state.tabs,
  ]);

  useEffect(() => {
    if (
      !isManagerVariant ||
      !focusTerminalTabRequest ||
      focusTerminalTabRequest.token <=
        lastTerminalTabFocusRequestTokenRef.current
    ) {
      return;
    }
    if (!visibleTabs.some((tab) => tab.id === focusTerminalTabRequest.tabId)) {
      return;
    }
    if (focusTerminalTabRequest.tabId === state.activeTabId) {
      lastTerminalTabFocusRequestTokenRef.current =
        focusTerminalTabRequest.token;
      return;
    }
    lastTerminalTabFocusRequestTokenRef.current = focusTerminalTabRequest.token;
    void window.codexDesktop
      .selectTerminalTab(focusTerminalTabRequest.tabId, currentThreadId)
      .then((nextState) => {
        setState(nextState);
        requestTerminalViewportFocus(focusTerminalTabRequest.tabId);
        setLocalError(null);
      })
      .catch((error) => setLocalError(toErrorMessage(error)));
  }, [
    focusTerminalTabRequest,
    isManagerVariant,
    requestTerminalViewportFocus,
    state.activeTabId,
    state.tabs,
    visibleTabs,
  ]);

  useEffect(() => {
    const viewport = viewportRef.current;
    if (!viewport || !activeTab) {
      terminalRef.current?.dispose();
      terminalRef.current = null;
      return undefined;
    }

    let disposed = false;
    let terminal: XTermTerminal | null = null;
    let sendSize: (() => void) | null = null;
    let resizeObserver: ResizeObserver | null = null;
    let resizeFrameScheduler: ReturnType<typeof createResizeFrameScheduler> | null = null;
    let dataSubscription: { dispose: () => void } | null = null;
    let binarySubscription: { dispose: () => void } | null = null;
    let replayInputGate: TerminalReplayInputGate | null = null;
    const mountedTabId = activeTab.id;

    void Promise.all([import("@xterm/xterm"), import("@xterm/addon-fit")])
      .then(([{ Terminal }, { FitAddon }]) => {
        if (disposed) {
          return;
        }
        const mountedTab = terminalReplayForMount(
          mountedTabId,
          activeTab,
          latestActiveTabRef.current,
        );
        terminal = new Terminal({
          allowProposedApi: false,
          convertEol: shouldConvertTerminalEol(mountedTab),
          cursorBlink: isInteractive(mountedTab.status),
          cursorStyle: "bar",
          fontFamily: terminalFontFamilyValue(displayPreferences.fontFamily),
          fontSize: displayPreferences.fontSize,
          lineHeight: displayPreferences.lineHeight,
          scrollback: 10_000,
          theme: terminalThemeFor(resolvedThemeRef.current),
        });
        const fitAddon = new FitAddon();
        terminal.loadAddon(fitAddon);
        terminal.open(viewport);
        terminalRef.current = terminal;
        fitAddonRef.current = fitAddon;
        // A fresh gate per terminal instance: an interrupted replay on a
        // previous tab can never leave this terminal stuck in "replaying".
        const gate = createTerminalReplayInputGate();
        replayInputGate = gate;
        replayInputGateRef.current = gate;
        const fitTerminal = () => {
          if (!terminal) {
            return null;
          }
          try {
            fitAddon.fit();
          } catch {
            return null;
          }
          const next = { rows: terminal.rows, cols: terminal.cols };
          return next;
        };
        const resizeToRecordedReplaySize = () => {
          const size = normalizedTerminalSize(mountedTab.size);
          if (!terminal || !size) {
            return false;
          }
          terminal.resize(size.cols, size.rows);
          lastSizeRef.current = size;
          return true;
        };
        sendSize = () => {
          const next = fitTerminal();
          if (!next) {
            return;
          }
          const previous = lastSizeRef.current;
          lastSizeRef.current = next;
          publishPreferredTerminalSize(next);
          const currentTab = activeTabRuntimeRef.current;
          if (
            currentTab?.id === mountedTabId &&
            currentTab.canResize &&
            isInteractive(currentTab.status) &&
            (previous?.rows !== next.rows || previous.cols !== next.cols)
          ) {
            void window.codexDesktop
              .resizeTerminal({
                tabId: mountedTabId,
                size: next,
                threadId: currentThreadId,
              })
              .catch((error) => setLocalError(toErrorMessage(error)));
          }
        };
        syncTerminalSizeRef.current = sendSize;
        dataSubscription = terminal.onData((data) => {
          // xterm answers terminal queries (OSC color reports, CPR, DA1, …)
          // through onData while parsing. Answers produced by replaying
          // history are not user input and must never reach the PTY.
          if (gate.isReplaying()) {
            return;
          }
          const currentTab = activeTabRuntimeRef.current;
          if (
            currentTab?.id !== mountedTabId ||
            !currentTab.canWrite ||
            !isInteractive(currentTab.status)
          ) {
            return;
          }
          void window.codexDesktop
            .writeTerminal({
              tabId: mountedTabId,
              deltaBase64: encodeUtf8(data),
              threadId: currentThreadId,
            })
            .catch((error) => setLocalError(toErrorMessage(error)));
        });
        binarySubscription = terminal.onBinary((data) => {
          if (gate.isReplaying()) {
            return;
          }
          const currentTab = activeTabRuntimeRef.current;
          if (
            currentTab?.id !== mountedTabId ||
            !currentTab.canWrite ||
            !isInteractive(currentTab.status)
          ) {
            return;
          }
          void window.codexDesktop
            .writeTerminal({
              tabId: mountedTabId,
              deltaBase64: encodeBinary(data),
              threadId: currentThreadId,
            })
            .catch((error) => setLocalError(toErrorMessage(error)));
        });
        const shouldReplayAtRecordedSize =
          Boolean(mountedTab.replayBase64) && resizeToRecordedReplaySize();
        if (!shouldReplayAtRecordedSize) {
          sendSize();
        }
        const pendingReplay =
          pendingReplayRef.current.tabId === mountedTabId
            ? pendingReplayRef.current
            : null;
        if (
          mountedTab.replayTruncated ||
          mountedTab.hasSequenceGap ||
          pendingReplay?.truncated
        ) {
          terminal.writeln(
            `\r\n\u001b[33m${getTranslator("terminal")("earlierUnavailable")}\u001b[0m`,
          );
        }
        if (!pendingReplay?.truncated && mountedTab.replayBase64) {
          writeTerminalReplay(
            terminal,
            gate,
            decodeBase64(mountedTab.replayBase64),
          );
        }
        let renderedReplay = renderedTerminalReplay(mountedTab);
        for (const pending of pendingReplay?.chunks ?? []) {
          writeTerminalReplay(terminal, gate, pending.bytes);
          renderedReplay = renderedTerminalReplay(pending.tab);
        }
        renderedReplayRef.current = renderedReplay;
        clearPendingTerminalReplay(pendingReplayRef.current, mountedTabId);
        writeTerminalStatusMarker(
          terminal,
          mountedTab,
          terminalStatusMarkerRef,
        );
        if (shouldReplayAtRecordedSize) {
          sendSize();
        }

        resizeFrameScheduler = createResizeFrameScheduler({
          readSize: () => readResizeSize(viewport),
          onResize: sendSize,
          initialSize: readResizeSize(viewport),
        });
        resizeObserver = new ResizeObserver(resizeFrameScheduler.schedule);
        resizeObserver.observe(viewport);
        queueMicrotask(() => {
          if (disposed) {
            return;
          }
          sendSize?.();
          const currentTab = latestActiveTabRef.current;
          if (currentTab?.id === mountedTabId) {
            terminal!.options.cursorBlink = isInteractive(currentTab.status);
            terminal!.options.convertEol = shouldConvertTerminalEol(currentTab);
          }
          if (
            currentTab?.id === mountedTabId &&
            shouldReconcileTerminalSnapshot(
              renderedReplayRef.current,
              currentTab,
            )
          ) {
            replayTerminalSnapshot(terminal!, currentTab, gate);
            renderedReplayRef.current = renderedTerminalReplay(currentTab);
            terminalStatusMarkerRef.current = null;
            writeTerminalStatusMarker(
              terminal!,
              currentTab,
              terminalStatusMarkerRef,
            );
          } else if (currentTab?.id === mountedTabId) {
            writeTerminalStatusMarker(
              terminal!,
              currentTab,
              terminalStatusMarkerRef,
            );
          }
          applyPendingTerminalFocus();
        });
      })
      .catch((error) => {
        if (!disposed) {
          setLocalError(toErrorMessage(error));
        }
      });

    return () => {
      disposed = true;
      // Drop any in-flight replay marks so a cancelled/interrupted replay can
      // never leave the next terminal permanently gated.
      replayInputGate?.reset();
      if (replayInputGateRef.current === replayInputGate) {
        replayInputGateRef.current = null;
      }
      dataSubscription?.dispose();
      binarySubscription?.dispose();
      resizeObserver?.disconnect();
      resizeFrameScheduler?.cancel();
      terminal?.dispose();
      if (terminalRef.current === terminal) {
        terminalRef.current = null;
      }
      fitAddonRef.current = null;
      if (syncTerminalSizeRef.current === sendSize) {
        syncTerminalSizeRef.current = null;
      }
      lastSizeRef.current = null;
      terminalStatusMarkerRef.current = null;
      if (renderedReplayRef.current?.tabId === mountedTabId) {
        renderedReplayRef.current = null;
      }
      clearPendingTerminalReplay(pendingReplayRef.current, mountedTabId);
    };
  }, [
    activeTab?.id,
    activeTab?.generation,
    applyPendingTerminalFocus,
    publishPreferredTerminalSize,
    thread?.id,
  ]);

  useEffect(() => {
    const terminal = terminalRef.current;
    const replayInputGate = replayInputGateRef.current;
    if (
      !terminal ||
      !replayInputGate ||
      !activeTab ||
      !shouldReconcileTerminalSnapshot(renderedReplayRef.current, activeTab)
    ) {
      return;
    }
    replayTerminalSnapshot(terminal, activeTab, replayInputGate);
    renderedReplayRef.current = renderedTerminalReplay(activeTab);
    terminalStatusMarkerRef.current = null;
    writeTerminalStatusMarker(terminal, activeTab, terminalStatusMarkerRef);
  }, [
    activeTab?.hasSequenceGap,
    activeTab?.id,
    activeTab?.lastSequence,
    activeTab?.replayBase64,
    activeTab?.replayThroughSequence,
  ]);

  useEffect(() => {
    const terminal = terminalRef.current;
    if (!terminal || !activeTab) {
      terminalStatusMarkerRef.current = null;
      return;
    }

    terminal.options.cursorBlink = isInteractive(activeTab.status);
    terminal.options.convertEol = shouldConvertTerminalEol(activeTab);
    writeTerminalStatusMarker(terminal, activeTab, terminalStatusMarkerRef);
  }, [
    activeTab?.canResize,
    activeTab?.canWrite,
    activeTab?.exitCode,
    activeTab?.generation,
    activeTab?.id,
    activeTab?.readOnlyOutput,
    activeTab?.status,
  ]);

  useEffect(() => {
    queueMicrotask(applyPendingTerminalFocus);
  }, [applyPendingTerminalFocus, terminalFocusRequestToken]);

  useEffect(() => {
    if (activeTab) {
      return undefined;
    }
    const viewport = viewportRef.current;
    if (!viewport) {
      return undefined;
    }

    const sendPreferredSize = () => {
      const next = measureTerminalViewportSize(viewport, displayPreferences);
      if (!next) {
        return;
      }
      lastSizeRef.current = next;
      publishPreferredTerminalSize(next);
    };
    sendPreferredSize();
    const resizeFrameScheduler = createResizeFrameScheduler({
      readSize: () => readResizeSize(viewport),
      onResize: sendPreferredSize,
      initialSize: readResizeSize(viewport),
    });
    const resizeObserver = new ResizeObserver(resizeFrameScheduler.schedule);
    resizeObserver.observe(viewport);
    queueMicrotask(sendPreferredSize);
    return () => {
      resizeObserver.disconnect();
      resizeFrameScheduler.cancel();
    };
  }, [activeTab, displayPreferences, publishPreferredTerminalSize, thread?.id]);

  useEffect(() => {
    const terminal = terminalRef.current;
    if (!terminal) {
      return;
    }
    terminal.options.fontFamily = terminalFontFamilyValue(
      displayPreferences.fontFamily,
    );
    terminal.options.fontSize = displayPreferences.fontSize;
    terminal.options.lineHeight = displayPreferences.lineHeight;
    try {
      fitAddonRef.current?.fit();
      syncTerminalSizeRef.current?.();
    } catch {
      // A detached viewport cannot be fitted until it is attached again.
    }
  }, [displayPreferences]);

  useEffect(() => {
    const terminal = terminalRef.current;
    if (!terminal) {
      return;
    }
    terminal.options.theme = terminalThemeFor(resolvedTheme);
  }, [resolvedTheme]);

  const applyState = (promise: Promise<TerminalPanelState>) => {
    void promise
      .then((nextState) => {
        setState(nextState);
        setLocalError(null);
      })
      .catch((error) => setLocalError(toErrorMessage(error)));
  };

  const createTerminal = (options: { bindWorkspaceTab?: boolean } = {}) => {
    void window.codexDesktop
      .createTerminal({
        cwd: thread?.cwd ?? null,
        size: lastSizeRef.current ?? { rows: 24, cols: 80 },
        threadId: currentThreadId,
      })
      .then((nextState) => {
        setState(nextState);
        requestTerminalViewportFocus(nextState.activeTabId);
        setLocalError(null);
        if (options.bindWorkspaceTab) {
          const createdTab =
            nextState.tabs.find((tab) => tab.id === nextState.activeTabId) ??
            nextState.tabs.at(-1) ??
            null;
          if (createdTab) {
            onWorkspaceTerminalTabBound?.({
              kind: "terminal",
              terminalTabId: createdTab.id,
              sessionId: createdTab.sessionId,
              threadId: createdTab.threadId,
              title: createdTab.title,
              cwd: createdTab.cwd,
              commandItemId: createdTab.commandItemId,
              command: createdTab.title,
              status: createdTab.status,
            });
          }
        }
      })
      .catch((error) => setLocalError(toErrorMessage(error)))
      .finally(() => {
        if (options.bindWorkspaceTab) {
          workspaceTerminalCreatePendingRef.current = false;
        }
      });
  };

  useEffect(() => {
    if (
      isManagerVariant ||
      !terminalStateLoaded ||
      activeTerminalTabId != null ||
      workspaceTerminalCreatePendingRef.current ||
      localError ||
      state.error
    ) {
      return;
    }
    workspaceTerminalCreatePendingRef.current = true;
    createTerminal({ bindWorkspaceTab: true });
  }, [
    activeTerminalTabId,
    isManagerVariant,
    localError,
    onWorkspaceTerminalTabBound,
    state.error,
    terminalStateLoaded,
  ]);

  const terminalTabDragPayload = (
    tab: TerminalPanelState["tabs"][number],
  ): Extract<WorkspaceObjectDragPayload, { kind: "terminal" }> => ({
    kind: "terminal",
    terminalTabId: tab.id,
    sessionId: tab.sessionId,
    threadId: tab.threadId,
    title: tabTitle(tab),
    cwd: tab.cwd,
    commandItemId: tab.commandItemId,
    command: tabTitle(tab),
    status: tab.status,
  });

  return (
    <div
      className={`preview-panel terminal-panel ${
        isManagerVariant ? "terminal-panel-manager" : "terminal-panel-workspace"
      }`}
    >
      {isManagerVariant ? (
        <>
          <header className="panel-content-header terminal-header">
            <div className="panel-content-copy">
              <h2 title={activeTab ? tabTitle(activeTab) : undefined}>
                {activeTab ? tabTitle(activeTab) : t("terminal")}
              </h2>
            </div>
          </header>

          <div
            className="browser-tab-strip terminal-tab-strip"
            role="tablist"
            aria-label={t("tabs")}
          >
            <div className="browser-tabs">
              {visibleTabs.map((tab) => {
                const isActive = tab.id === activeTab?.id;
                return (
                  <div
                    key={tab.id}
                    className={`browser-tab-shell terminal-tab-shell ${isActive ? "active" : ""} ${tab.status}`}
                  >
                    <button
                      type="button"
                      className="browser-tab"
                      draggable={onOpenTerminalTabInWorkspace != null}
                      role="tab"
                      aria-selected={isActive}
                      title={tabTitle(tab)}
                      onClick={() => {
                        void window.codexDesktop
                          .selectTerminalTab(tab.id, currentThreadId)
                          .then((nextState) => {
                            setState(nextState);
                            requestTerminalViewportFocus(tab.id);
                            setLocalError(null);
                          })
                          .catch((error) =>
                            setLocalError(toErrorMessage(error)),
                          );
                      }}
                      onDoubleClick={() =>
                        onOpenTerminalTabInWorkspace?.(
                          terminalTabDragPayload(tab),
                        )
                      }
                      onDragStart={(event) =>
                        writeWorkspaceObjectDragData(
                          event.dataTransfer,
                          terminalTabDragPayload(tab),
                        )
                      }
                    >
                      <span
                        className={`browser-tab-dot terminal-tab-dot ${tab.status} ${tab.backgroundActivity ? "activity" : ""}`}
                      />
                      <span className="browser-tab-title">{tabTitle(tab)}</span>
                    </button>
                    <button
                      type="button"
                      className="browser-tab-close"
                      aria-label={t("detach", { title: tabTitle(tab) })}
                      title={t("closeTab")}
                      onClick={(event) => {
                        event.stopPropagation();
                        applyState(
                          window.codexDesktop.closeTerminalTab(
                            tab.id,
                            currentThreadId,
                          ),
                        );
                      }}
                    >
                      <XIcon />
                    </button>
                  </div>
                );
              })}
              <button
                type="button"
                className="browser-icon-button browser-new-tab-button workspace-tab-add-button"
                aria-label={t("newShellTerminal")}
                title={t("newShell")}
                onClick={() => createTerminal()}
              >
                <PlusIcon />
              </button>
            </div>
          </div>
        </>
      ) : null}

      {localError || state.error ? (
        <div className="terminal-status-row" role="status">
          <span className="terminal-status-dot lost" />
          <span>{localError ?? state.error}</span>
        </div>
      ) : null}

      <div className="terminal-viewport-shell">
        <div
          ref={viewportRef}
          className={`terminal-viewport ${activeTab ? "" : "idle"}`}
        />
        {!activeTab ? (
          <div className="terminal-empty">
            <span>$</span>
            <p>
              {managerHasDetachedTabs
                ? t("inWorkspace")
                : isManagerVariant
                  ? t("empty")
                  : t("unavailable")}
            </p>
            {isManagerVariant ? (
              <button type="button" onClick={() => createTerminal()}>
                {t("newShell")}
              </button>
            ) : null}
          </div>
        ) : null}
      </div>
    </div>
  );
}

function measureTerminalViewportSize(
  viewport: HTMLElement,
  displayPreferences: ReturnType<typeof readTerminalDisplayPreferences>,
): TerminalSize | null {
  const style = window.getComputedStyle(viewport);
  const contentWidth =
    viewport.clientWidth -
    numericCssPixels(style.paddingLeft) -
    numericCssPixels(style.paddingRight);
  const contentHeight =
    viewport.clientHeight -
    numericCssPixels(style.paddingTop) -
    numericCssPixels(style.paddingBottom);
  if (contentWidth <= 0 || contentHeight <= 0) {
    return null;
  }

  const measure = document.createElement("span");
  measure.textContent = "W".repeat(32);
  measure.style.position = "absolute";
  measure.style.visibility = "hidden";
  measure.style.pointerEvents = "none";
  measure.style.whiteSpace = "pre";
  measure.style.fontFamily = terminalFontFamilyValue(
    displayPreferences.fontFamily,
  );
  measure.style.fontSize = `${displayPreferences.fontSize}px`;
  measure.style.lineHeight = `${displayPreferences.lineHeight}`;
  viewport.appendChild(measure);
  const bounds = measure.getBoundingClientRect();
  measure.remove();

  const cellWidth = bounds.width / 32;
  const cellHeight =
    displayPreferences.fontSize * displayPreferences.lineHeight;
  if (cellWidth <= 0 || cellHeight <= 0) {
    return null;
  }
  return {
    rows: Math.max(1, Math.floor(contentHeight / cellHeight)),
    cols: Math.max(1, Math.floor(contentWidth / cellWidth)),
  };
}

function normalizedTerminalSize(size: TerminalSize | null | undefined) {
  if (!size) {
    return null;
  }
  const rows = Math.round(Number(size.rows));
  const cols = Math.round(Number(size.cols));
  if (
    !Number.isSafeInteger(rows) ||
    !Number.isSafeInteger(cols) ||
    rows <= 0 ||
    cols <= 0
  ) {
    return null;
  }
  return { rows, cols };
}

function shouldConvertTerminalEol(tab: TerminalPanelTabState) {
  return tab.readOnlyOutput === true || (!tab.canWrite && !tab.canResize);
}

function replayTerminalSnapshot(
  terminal: XTermTerminal,
  tab: TerminalPanelTabState,
  replayInputGate: TerminalReplayInputGate,
) {
  terminal.reset();
  if (tab.replayTruncated || tab.hasSequenceGap) {
    terminal.writeln(
      `\r\n\u001b[33m${getTranslator("terminal")("earlierUnavailable")}\u001b[0m`,
    );
  }
  if (tab.replayBase64) {
    writeTerminalReplay(terminal, replayInputGate, decodeBase64(tab.replayBase64));
  }
}

/**
 * Writes replayed history while holding the replay input gate closed.
 *
 * xterm parses asynchronously, so the gate is released only from the `write`
 * completion callback — never on a timer. Queries answered during parsing
 * (OSC/CPR/DA1) are therefore swallowed instead of forwarded to the PTY, and
 * real input is re-enabled exactly when the last byte has been parsed.
 */
function writeTerminalReplay(
  terminal: Pick<XTermTerminal, "write">,
  replayInputGate: TerminalReplayInputGate,
  data: string | Uint8Array,
) {
  const release = replayInputGate.beginReplay();
  terminal.write(data, release);
}

function writeTerminalStatusMarker(
  terminal: Pick<XTermTerminal, "writeln">,
  tab: TerminalPanelTabState,
  markerRef: {
    current: {
      tabId: string;
      generation: string;
      status: "exited" | "lost";
      exitCode: number | null;
    } | null;
  },
) {
  if (tab.status !== "lost" && tab.status !== "exited") {
    markerRef.current = null;
    return;
  }

  const previous = markerRef.current;
  if (
    previous &&
    previous.tabId === tab.id &&
    previous.generation === tab.generation &&
    previous.status === tab.status &&
    previous.exitCode === tab.exitCode
  ) {
    return;
  }

  markerRef.current = {
    tabId: tab.id,
    generation: tab.generation,
    status: tab.status,
    exitCode: tab.exitCode,
  };

  if (tab.status === "lost") {
    terminal.writeln(
      `\r\n\u001b[31m${getTranslator("terminal")("disconnected")}\u001b[0m`,
    );
    return;
  }

  terminal.writeln(
    `\r\n\u001b[90m${tab.exitCode == null ? getTranslator("terminal")("exited") : getTranslator("terminal")("exitedCode", { code: tab.exitCode })}\u001b[0m`,
  );
}

function numericCssPixels(value: string): number {
  const parsed = Number.parseFloat(value);
  return Number.isFinite(parsed) ? parsed : 0;
}

function decodeBase64(value: string): Uint8Array {
  const binary = window.atob(value);
  const bytes = new Uint8Array(binary.length);
  for (let index = 0; index < binary.length; index += 1) {
    bytes[index] = binary.charCodeAt(index);
  }
  return bytes;
}

function encodeUtf8(value: string): string {
  const bytes = new TextEncoder().encode(value);
  let binary = "";
  for (const byte of bytes) {
    binary += String.fromCharCode(byte);
  }
  return window.btoa(binary);
}

function encodeBinary(value: string): string {
  let binary = "";
  for (let index = 0; index < value.length; index += 1) {
    binary += String.fromCharCode(value.charCodeAt(index) & 0xff);
  }
  return window.btoa(binary);
}

function isInteractive(
  status: "starting" | "running" | "exited" | "lost",
): boolean {
  return status === "running";
}
