import "../i18n/catalogs/composer";
import { useI18n } from "../i18n/react";
import {
  useCallback,
  useEffect,
  useLayoutEffect,
  useMemo,
  useRef,
  useState,
  type CSSProperties,
  type ReactNode,
} from "react";

import { positionAnnotationEditor } from "../lib/annotationGeometry";
import { createResizeFrameCoalescer } from "./usePanelResizeController";
import {
  APP_ANNOTATION_OWNER_ATTRIBUTE,
  appAnnotationBatchComment,
  appAnnotationSnapshotKey,
  appAnnotationTargetFromEvent,
  describeAppAnnotationElement,
  normalizeAppAnnotationComment,
  normalizeLegacyAppDomSelectionIdentity,
  resolveAppAnnotationConfirmedConsumption,
  resolveAppAnnotationElement,
} from "../lib/appDomAnnotation";
import type {
  AppDomAnnotationDraft,
  AppDomAnnotationSelection,
  ConversationAnnotationDraft,
} from "../lib/browserAnnotation";
import {
  isAppDomAnnotationDraft,
  latestAppDomAnnotationDraft,
} from "../lib/browserAnnotation";
import { displayUiError } from "../lib/shared";
import { PencilIcon } from "./icons";

type AppAnnotationRecord = {
  selection: AppDomAnnotationSelection;
  element: HTMLElement | null;
};

type AppAnnotationController = {
  action: ReactNode;
  overlayActive: boolean;
  overlays: ReactNode;
};

export function useAppAnnotationController({
  threadId,
  threadPath,
  onAddToPrompt,
  onSendNow,
  draftAnnotations,
  reopenRequest,
  confirmedConsumption,
}: {
  threadId: string | null;
  threadPath: string;
  onAddToPrompt: (
    draft: AppDomAnnotationDraft,
  ) => void | Promise<void>;
  onSendNow: (draft: AppDomAnnotationDraft) => Promise<void>;
  draftAnnotations: ConversationAnnotationDraft[];
  reopenRequest: { annotation: ConversationAnnotationDraft; token: number } | null;
  confirmedConsumption: {
    annotations: AppDomAnnotationDraft[];
    token: number;
  } | null;
}): AppAnnotationController {
  const { t: tComposer } = useI18n("composer");
  const [active, setActive] = useState(false);
  const [records, setRecords] = useState<AppAnnotationRecord[]>([]);
  const [currentSelectionId, setCurrentSelectionId] = useState<string | null>(
    null,
  );
  const [candidate, setCandidate] = useState<HTMLElement | null>(null);
  const [, setLayoutRevision] = useState(0);
  const [editingDraft, setEditingDraft] =
    useState<AppDomAnnotationDraft | null>(null);
  const [snapshotPresent, setSnapshotPresent] = useState(false);
  const [sessionThreadId, setSessionThreadId] = useState<string | null>(null);
  const [submissionError, setSubmissionError] = useState<unknown>(null);
  const submissionErrorText =
    submissionError == null ? null : displayUiError(submissionError);
  const [isSending, setIsSending] = useState(false);
  const [isAdding, setIsAdding] = useState(false);
  const [switchHint, setSwitchHint] = useState(false);
  const triggerRef = useRef<HTMLButtonElement | null>(null);
  const commentRef = useRef<HTMLTextAreaElement | null>(null);
  const editorRef = useRef<HTMLFormElement | null>(null);
  const sendRef = useRef<HTMLButtonElement | null>(null);
  const nextOrdinalRef = useRef(1);
  const sessionIdRef = useRef("");
  const sendingRef = useRef(false);
  const sendFailureFocusPendingRef = useRef(false);
  // Only DOM bindings are cached here. Composer annotations own retained data.
  const retainedElementsRef = useRef(new Map<string, { element: HTMLElement; descriptor: string; threadId: string }>());
  const retainedBindingVersionRef = useRef(0);
  const retainedRecordsRef = useRef<Array<AppAnnotationRecord & { draft: AppDomAnnotationDraft }>>([]);
  // Stable open/close wrappers so the memoized `action` element keeps a fixed
  // onClick identity across streaming renders of the surrounding app. The ref
  // always holds the latest closure, so behavior is identical.
  const openRef = useRef<() => void>(() => {});
  const closeRef = useRef<(force?: boolean) => void>(() => {});

  const sortedRecords = [...records].sort(
    (left, right) => left.selection.ordinal - right.selection.ordinal,
  );
  const currentRecord =
    records.find((record) => record.selection.id === currentSelectionId) ?? null;
  const hasSelections = sortedRecords.length > 0;
  const normalizedSelections = sortedRecords.map((record) => ({
    ...record.selection,
    comment: normalizeAppAnnotationComment(record.selection.comment),
  }));
  const liveSnapshotKey = appAnnotationSnapshotKey(normalizedSelections);
  const syncedSnapshotKey = editingDraft
    ? appAnnotationSnapshotKey(editingDraft.selections)
    : null;
  const snapshotSynced =
    snapshotPresent &&
    syncedSnapshotKey !== null &&
    syncedSnapshotKey === liveSnapshotKey;
  const sessionIsVisible = active && sessionThreadId === threadId;
  const submissionPending = isSending || isAdding;
  const sourceMaxOrdinal = draftAnnotations.reduce((max, annotation) =>
    isAppDomAnnotationDraft(annotation) && annotation.threadId === threadId
      ? annotation.selections.reduce((value, selection) =>
        Math.max(value, selection.ordinal || 0), max)
      : max, 0);
  const nextOrdinal = Math.max(nextOrdinalRef.current, sourceMaxOrdinal + 1);
  const retainedRecords: Array<AppAnnotationRecord & { key: string; draft: AppDomAnnotationDraft }> = [];
  const retainedKeys = new Set<string>();
  for (const annotation of draftAnnotations) {
    if (!isAppDomAnnotationDraft(annotation) || annotation.threadId !== threadId) continue;
    for (const selection of annotation.selections) {
      const key = `${annotation.threadId}:${annotation.id}:${selection.id}`;
      retainedKeys.add(key);
      const descriptor = JSON.stringify(selection.descriptor);
      const cached = retainedElementsRef.current.get(key);
      let element = cached?.descriptor === descriptor ? cached.element : null;
      if (!element?.isConnected) {
        const resolved = resolveAppAnnotationElement(selection.descriptor);
        if (resolved !== element) retainedBindingVersionRef.current += 1;
        element = resolved;
        if (element) retainedElementsRef.current.set(key, { element, descriptor, threadId: annotation.threadId });
        else retainedElementsRef.current.delete(key);
      }
      if (annotation.id !== editingDraft?.id &&
        !records.some((record) => record.selection.id === selection.id)) {
        retainedRecords.push({ key, selection, element, draft: annotation });
      }
    }
  }
  for (const [key, cached] of retainedElementsRef.current) {
    if (cached.threadId === threadId && !retainedKeys.has(key)) retainedElementsRef.current.delete(key);
  }
  retainedRecordsRef.current = retainedRecords;
  const retainedIdentity = retainedRecords.map((record) => record.key).join("\n");
  useEffect(() => {
    setSwitchHint(false);
  }, [currentSelectionId, liveSnapshotKey]);

  function openDraft(annotation: AppDomAnnotationDraft) {
    if (sendingRef.current) return;
    const selections = annotation.selections
      .map((selection, index) => ({
        ...selection,
        ...normalizeLegacyAppDomSelectionIdentity(
          selection,
          index,
          annotation.comment,
        ),
      }))
      .sort((left, right) => left.ordinal - right.ordinal);
    setEditingDraft({ ...annotation, selections });
    setSnapshotPresent(true);
    setSessionThreadId(annotation.threadId);
    setRecords(
      selections.map((selection) => {
        const cached = retainedElementsRef.current.get(
          `${annotation.threadId}:${annotation.id}:${selection.id}`,
        );
        return {
          selection,
          element: cached?.element.isConnected && cached.descriptor === JSON.stringify(selection.descriptor)
            ? cached.element
            : resolveAppAnnotationElement(selection.descriptor),
        };
      }),
    );
    setCurrentSelectionId(selections[0]?.id ?? null);
    setCandidate(null);
    setSubmissionError(null);
    nextOrdinalRef.current =
      Math.max(0, ...selections.map((selection) => selection.ordinal)) + 1;
    sessionIdRef.current = annotation.id;
    setActive(true);
  }

  useEffect(() => {
    const annotation = reopenRequest?.annotation;
    if (!annotation || !isAppDomAnnotationDraft(annotation)) {
      return;
    }
    openDraft(annotation);
  }, [reopenRequest?.token]);

  useEffect(() => {
    if (!confirmedConsumption) {
      return;
    }
    if (!editingDraft) {
      if (sessionIsVisible && records.length === 0 &&
        confirmedConsumption.annotations.some((annotation) => annotation.threadId === sessionThreadId)) {
        close(true);
      }
      return;
    }
    const resolution = resolveAppAnnotationConfirmedConsumption({
      editingDraft,
      liveSnapshotKey,
      snapshotPresent,
      consumedAnnotations: confirmedConsumption.annotations,
    });
    if (resolution === "ignore") {
      return;
    }
    if (resolution === "close") {
      close(true);
      return;
    }
    setSnapshotPresent(false);
  }, [confirmedConsumption?.token]);

  useEffect(() => {
    if (!editingDraft || threadId !== editingDraft.threadId || !snapshotPresent || submissionPending ||
      draftAnnotations.some((annotation) => annotation.id === editingDraft.id &&
        annotation.threadId === editingDraft.threadId)) return;
    setSnapshotPresent(false);
    if (snapshotSynced) {
      setRecords([]);
      setCurrentSelectionId(null);
      setEditingDraft(null);
      sessionIdRef.current = `app-dom-draft-${crypto.randomUUID()}`;
      nextOrdinalRef.current = 1;
    }
  }, [draftAnnotations, editingDraft, snapshotPresent, snapshotSynced, submissionPending, threadId]);

  useEffect(() => {
    if (!sessionIsVisible) return;
    const onMove = (event: PointerEvent) => {
      if (sendingRef.current) return;
      if (editorRef.current) return;
      if (annotationOwnerFromEvent(event) === "visual") return;
      const element = appAnnotationTargetFromEvent(event);
      setCandidate(
        element &&
          !records.some((record) => record.element === element) &&
          !retainedRecordsRef.current.some((record) => record.element === element)
          ? element
          : null,
      );
    };
    const onLeave = (event: PointerEvent) => {
      if (!sendingRef.current && event.relatedTarget === null) {
        setCandidate(null);
      }
    };
    const onClick = (event: MouseEvent) => {
      if (sendingRef.current) return;
      const element = appAnnotationTargetFromEvent(event);
      const clickedEditor =
        event.target instanceof Node &&
        editorRef.current?.contains(event.target);
      const owner = annotationOwnerFromEvent(event);
      if (editorRef.current && !clickedEditor) {
        if (owner !== null) return;
        const activeElement = records.find(
          (record) => record.selection.id === currentSelectionId,
        )?.element;
        if (element !== activeElement) {
          event.preventDefault();
          event.stopPropagation();
          event.stopImmediatePropagation();
          close();
          return;
        }
      }
      if (!element) return;
      event.preventDefault();
      event.stopPropagation();
      event.stopImmediatePropagation();
      setCandidate(null);
      setSubmissionError(null);
      const existing = records.find((record) => record.element === element);
      if (existing) {
        setSwitchHint(false);
        setCurrentSelectionId(existing.selection.id);
        window.setTimeout(() => commentRef.current?.focus(), 0);
        return;
      }
      const retained = retainedRecordsRef.current.find((record) => record.element === element);
      if (retained) {
        if ((records.length > 0 || editingDraft !== null) && !snapshotSynced) {
          setSwitchHint(true);
          window.setTimeout(() => (commentRef.current ?? triggerRef.current)?.focus(), 0);
          return;
        }
        setSwitchHint(false);
        openDraft(retained.draft);
        setCurrentSelectionId(retained.selection.id);
        return;
      }

      const ordinal = Math.max(nextOrdinalRef.current, sourceMaxOrdinal + 1);
      const descriptor = describeAppAnnotationElement(element);
      const id = `${sessionIdRef.current}:selection:${ordinal}`;
      const selection: AppDomAnnotationSelection = {
        id,
        ordinal,
        summary:
          descriptor.label ??
          descriptor.textExcerpt ??
          `<${element.tagName.toLowerCase()}>`,
        comment: "",
        descriptor,
      };
      setRecords((current) => [...current, { selection, element }]);
      setCurrentSelectionId(id);
      nextOrdinalRef.current = ordinal + 1;
      window.setTimeout(() => commentRef.current?.focus(), 0);
    };
    const suppress = (event: Event) => {
      if (sendingRef.current) return;
      if (!appAnnotationTargetFromEvent(event)) return;
      event.preventDefault();
      event.stopPropagation();
      event.stopImmediatePropagation();
    };
    document.addEventListener("pointermove", onMove, true);
    document.addEventListener("pointerleave", onLeave, true);
    document.addEventListener("pointerdown", suppress, true);
    document.addEventListener("click", onClick, true);
    return () => {
      document.removeEventListener("pointermove", onMove, true);
      document.removeEventListener("pointerleave", onLeave, true);
      document.removeEventListener("pointerdown", suppress, true);
      document.removeEventListener("click", onClick, true);
    };
  }, [records, currentSelectionId, sessionIsVisible, sourceMaxOrdinal, snapshotSynced, editingDraft]);

  useEffect(() => {
    if (!sessionIsVisible) return;
    const refresh = () => {
      setRecords((current) => {
        let changed = false;
        const next = current.map((record) => {
          if (!record.element?.isConnected) {
            const element = resolveAppAnnotationElement(
              record.selection.descriptor,
            );
            if (element !== record.element) {
              changed = true;
              return { ...record, element };
            }
          }
          return record;
        });
        return changed ? next : current;
      });
      setCandidate((current) => (current?.isConnected ? current : null));
      setLayoutRevision((value) => value + 1);
    };
    // Coalesce resize/scroll/mutation bursts into one refresh per animation
    // frame; each refresh re-measures every annotated element.
    const coalescer = createResizeFrameCoalescer({
      requestFrame: (callback) => window.requestAnimationFrame(callback),
      cancelFrame: (frameId) => window.cancelAnimationFrame(frameId),
      apply: refresh,
    });
    const scheduleRefresh = coalescer.schedule;
    const resizeObserver = new ResizeObserver(scheduleRefresh);
    for (const record of records) {
      if (record.element?.isConnected) resizeObserver.observe(record.element);
    }
    for (const record of retainedRecordsRef.current) {
      if (record.element?.isConnected) resizeObserver.observe(record.element);
    }
    if (candidate?.isConnected) resizeObserver.observe(candidate);
    if (editorRef.current) resizeObserver.observe(editorRef.current);
    const mutationObserver = new MutationObserver((mutations) => {
      const onlyAnnotationUiChanged = mutations.every((mutation) => {
        const target =
          mutation.target instanceof Element
            ? mutation.target
            : mutation.target.parentElement;
        return Boolean(
          target?.closest(`[${APP_ANNOTATION_OWNER_ATTRIBUTE}]`),
        );
      });
      if (!onlyAnnotationUiChanged) scheduleRefresh();
    });
    mutationObserver.observe(document.body, { childList: true, subtree: true });
    window.addEventListener("resize", scheduleRefresh);
    document.addEventListener("scroll", scheduleRefresh, true);
    return () => {
      resizeObserver.disconnect();
      mutationObserver.disconnect();
      window.removeEventListener("resize", scheduleRefresh);
      document.removeEventListener("scroll", scheduleRefresh, true);
      coalescer.cancel();
    };
  }, [candidate, records, sessionIsVisible, retainedIdentity, retainedBindingVersionRef.current]);

  useLayoutEffect(() => {
    if (!sessionIsVisible) {
      return;
    }
    setRecords((current) => {
      let changed = false;
      const next = current.map((record) => {
        if (record.element?.isConnected) {
          return record;
        }
        const element = resolveAppAnnotationElement(record.selection.descriptor);
        if (element === record.element) {
          return record;
        }
        changed = true;
        return { ...record, element };
      });
      return changed ? next : current;
    });
    setLayoutRevision((value) => value + 1);
  }, [
    sessionIsVisible,
  ]);

  useEffect(() => {
    if (sessionIsVisible && currentSelectionId) {
      commentRef.current?.focus();
    }
  }, [currentSelectionId, sessionIsVisible]);

  useEffect(() => {
    if (!sessionIsVisible) return;
    const onKey = (event: KeyboardEvent) => {
      if (event.key === "Escape") {
        event.preventDefault();
        if (!sendingRef.current) close();
        return;
      }
      if (
        sendingRef.current ||
        event.target instanceof HTMLTextAreaElement ||
        records.length === 0
      ) {
        return;
      }
      const currentIndex = Math.max(
        0,
        records.findIndex(
          (record) => record.selection.id === currentSelectionId,
        ),
      );
      if (event.key === "ArrowUp" || event.key === "ArrowDown") {
        event.preventDefault();
        const offset = event.key === "ArrowUp" ? -1 : 1;
        const nextIndex =
          (currentIndex + offset + records.length) % records.length;
        setCurrentSelectionId(records[nextIndex].selection.id);
        window.setTimeout(() => commentRef.current?.focus(), 0);
      } else if (event.key === "Delete" && currentSelectionId) {
        event.preventDefault();
        removeSelection(currentSelectionId);
      }
    };
    window.addEventListener("keydown", onKey, true);
    return () => window.removeEventListener("keydown", onKey, true);
  }, [currentSelectionId, records, sessionIsVisible]);

  useEffect(() => {
    if (
      sessionIsVisible &&
      !isSending &&
      submissionError &&
      sendFailureFocusPendingRef.current &&
      sendRef.current
    ) {
      sendFailureFocusPendingRef.current = false;
      sendRef.current?.focus();
    }
  }, [
    currentRecord?.element,
    isSending,
    sessionIsVisible,
    submissionError,
  ]);

  function open() {
    if (!threadId || sendingRef.current) return;
    const draft = latestAppDomAnnotationDraft(draftAnnotations, threadId);
    if (draft) {
      openDraft(draft);
      return;
    }
    const sessionId = `app-dom-draft-${Date.now()}`;
    sessionIdRef.current = sessionId;
    nextOrdinalRef.current = 1;
    setEditingDraft(null);
    setSnapshotPresent(false);
    setSessionThreadId(threadId);
    setRecords([]);
    setCurrentSelectionId(null);
    setCandidate(null);
    setSubmissionError(null);
    setIsSending(false);
    setIsAdding(false);
    setActive(true);
  }

  function close(force = false) {
    if (sendingRef.current && !force) return;
    sendingRef.current = false;
    setActive(false);
    setSwitchHint(false);
    setRecords([]);
    setCurrentSelectionId(null);
    setCandidate(null);
    setEditingDraft(null);
    setSnapshotPresent(false);
    setSessionThreadId(null);
    setSubmissionError(null);
    setIsSending(false);
    setIsAdding(false);
    window.setTimeout(() => triggerRef.current?.focus(), 0);
  }

  function removeSelection(selectionId: string) {
    if (sendingRef.current) return;
    setRecords((current) => {
      const next = current.filter(
        (record) => record.selection.id !== selectionId,
      );
      if (selectionId === currentSelectionId) {
        setCurrentSelectionId(next[0]?.selection.id ?? null);
      }
      return next;
    });
  }

  function updateCurrentComment(comment: string) {
    if (sendingRef.current || !currentSelectionId) return;
    setRecords((current) =>
      current.map((record) =>
        record.selection.id === currentSelectionId
          ? {
              ...record,
              selection: {
                ...record.selection,
                comment: comment.slice(0, 1_200),
              },
            }
          : record,
      ),
    );
  }

  function buildDraft(): AppDomAnnotationDraft | null {
    if (!sessionThreadId || records.length === 0) return null;
    const selections = normalizedSelections;
    if (
      editingDraft &&
      appAnnotationSnapshotKey(editingDraft.selections) === liveSnapshotKey
    ) {
      return editingDraft;
    }
    const now = Date.now();
    return {
      version: 1,
      revision: (editingDraft?.revision ?? 0) + 1,
      id: editingDraft?.id ?? sessionIdRef.current,
      threadId: sessionThreadId,
      source: { type: "app_dom", surface: "morpheus_app" },
      selections,
      comment: appAnnotationBatchComment(selections),
      createdAtMs: editingDraft?.createdAtMs ?? now,
    };
  }

  async function addToPrompt() {
    if (sendingRef.current) return;
    const draft = buildDraft();
    if (!draft) return;
    sendingRef.current = true;
    setCandidate(null);
    setIsAdding(true);
    setSwitchHint(false);
    setSubmissionError(null);
    try {
      await onAddToPrompt(draft);
      for (const record of records) {
        if (record.element?.isConnected) {
          retainedElementsRef.current.set(
            `${draft.threadId}:${draft.id}:${record.selection.id}`,
            { element: record.element, descriptor: JSON.stringify(record.selection.descriptor), threadId: draft.threadId },
          );
        }
      }
      // The composer owns the completed batch. Stay in picking mode with a
      // fresh identity so the next Add cannot overwrite that stored batch.
      sendingRef.current = false;
      sessionIdRef.current = `app-dom-draft-${crypto.randomUUID()}`;
      nextOrdinalRef.current = Math.max(nextOrdinalRef.current, sourceMaxOrdinal + 1);
      setRecords([]);
      setCurrentSelectionId(null);
      setEditingDraft(null);
      setSnapshotPresent(false);
      setIsAdding(false);
    } catch (error) {
      sendingRef.current = false;
      setIsAdding(false);
      setSubmissionError(() => error);
      window.setTimeout(() => commentRef.current?.focus(), 0);
    }
  }

  async function sendNow() {
    if (sendingRef.current) return;
    const draft = buildDraft();
    if (!draft) return;
    const recordsBeforeSend = records;
    const currentSelectionIdBeforeSend = currentSelectionId;
    const nextOrdinalBeforeSend = nextOrdinalRef.current;
    sendingRef.current = true;
    setCandidate(null);
    setIsSending(true);
    setSubmissionError(null);
    try {
      await onSendNow(draft);
      close(true);
    } catch (error) {
      sendingRef.current = false;
      sendFailureFocusPendingRef.current = true;
      nextOrdinalRef.current = nextOrdinalBeforeSend;
      setRecords(recordsBeforeSend);
      setCurrentSelectionId(currentSelectionIdBeforeSend);
      setIsSending(false);
      setSubmissionError(() => error);
    }
  }

  openRef.current = open;
  closeRef.current = close;
  const actionLabel =
    sessionIsVisible
      ? tComposer("stopAnnotatingApp")
      : tComposer("annotateApp");
  // Precompute translated text so the memoized element below depends only on
  // stable values, not on the per-render `tComposer` closure.
  const switchHintLabel = tComposer("annotationFinishBeforeSwitch");
  // Stable click identity: dispatch to the latest open/close via refs so the
  // memoized action element survives streaming renders without a stale handler.
  const handleActionClick = useCallback(() => {
    if (sessionIsVisible) {
      closeRef.current();
    } else {
      openRef.current();
    }
  }, [sessionIsVisible]);
  // Memoized so the sidebar's globalAction prop stays referentially stable
  // across streaming renders (its props depend only on annotation session
  // state + locale, none of which change on a token). Dependencies are the
  // real inputs to the rendered output below.
  const action = useMemo(
    () => (
      <div
        className="app-annotation-action"
        {...{ [APP_ANNOTATION_OWNER_ATTRIBUTE]: "action" }}
      >
        <button
          ref={triggerRef}
          type="button"
          className={`sidebar-action-button app-annotation-trigger ${
            sessionIsVisible ? "active" : ""
          }`}
          aria-label={actionLabel}
          aria-pressed={sessionIsVisible}
          title={actionLabel}
          disabled={
            !threadId || submissionPending || (active && !sessionIsVisible)
          }
          onClick={handleActionClick}
        >
          <PencilIcon />
        </button>
        {switchHint && sessionIsVisible && !currentRecord?.element?.isConnected ? (
          <span
            className="app-annotation-editor-status app-annotation-switch-status"
            role="status"
          >
            {switchHintLabel}
          </span>
        ) : null}
      </div>
    ),
    [
      actionLabel,
      switchHintLabel,
      sessionIsVisible,
      threadId,
      submissionPending,
      active,
      switchHint,
      currentRecord,
      handleActionClick,
    ],
  );

  const overlays = sessionIsVisible ? (
    <div
      className="app-annotation-overlays"
      {...{ [APP_ANNOTATION_OWNER_ATTRIBUTE]: "overlays" }}
    >
      {candidate?.isConnected ? (
        <div
          className="app-annotation-outline prospective"
          aria-hidden="true"
          style={rectStyle(candidate.getBoundingClientRect())}
          {...{ [APP_ANNOTATION_OWNER_ATTRIBUTE]: "visual" }}
        >
          <OutlineHitTargets />
          <span className="app-annotation-badge prospective">
            {nextOrdinal}
          </span>
        </div>
      ) : null}
      {sortedRecords.map((record) => {
        if (!record.element?.isConnected) return null;
        return (
          <div
            key={`${record.selection.id}:${record.selection.ordinal}`}
            className={`app-annotation-outline committed ${
              record.selection.id === currentSelectionId ? "current" : ""
            }`}
            aria-hidden="true"
            style={rectStyle(record.element.getBoundingClientRect())}
            {...{ [APP_ANNOTATION_OWNER_ATTRIBUTE]: "visual" }}
          >
            <OutlineHitTargets />
            <span className="app-annotation-badge committed">
              {record.selection.ordinal}
            </span>
          </div>
        );
      })}
      {retainedRecords.map((record) => record.element?.isConnected ? (
        <div
          key={record.key}
          className="app-annotation-outline committed"
          data-annotation-origin="composer"
          aria-hidden="true"
          style={rectStyle(record.element.getBoundingClientRect())}
          {...{ [APP_ANNOTATION_OWNER_ATTRIBUTE]: "visual" }}
        >
          <span className="app-annotation-badge committed" style={{ pointerEvents: "none" }}>{record.selection.ordinal}</span>
        </div>
      ) : null)}
      {currentRecord?.element?.isConnected ? (
        <form
          ref={editorRef}
          className={`app-annotation-editor ${
            editorPosition(
              currentRecord.element.getBoundingClientRect(),
              editorRef.current?.getBoundingClientRect(),
            ).placement
          }`}
          aria-label={tComposer("annotationComment")}
          data-placement={
            editorPosition(
              currentRecord.element.getBoundingClientRect(),
              editorRef.current?.getBoundingClientRect(),
            ).placement
          }
          style={editorStyle(
            currentRecord.element.getBoundingClientRect(),
            editorRef.current?.getBoundingClientRect(),
          )}
          onSubmit={(event) => {
            event.preventDefault();
            void sendNow();
          }}
          {...{ [APP_ANNOTATION_OWNER_ATTRIBUTE]: "editor" }}
        >
          <span className="app-annotation-editor-arrow" aria-hidden="true" />
          <div className="app-annotation-editor-content">
            <div className="app-annotation-editor-thread">
              {tComposer("threadBinding", { path: threadPath ?? "" })}
            </div>
            <div className="app-annotation-editor-summary">
              #{currentRecord.selection.ordinal} ·{" "}
              {currentRecord.selection.summary}
            </div>
            <label className="app-annotation-editor-field">
              <textarea
                ref={commentRef}
                aria-label={tComposer("commentFor", { ordinal: currentRecord.selection.ordinal })}
                value={currentRecord.selection.comment}
                disabled={submissionPending}
                maxLength={1_200}
                placeholder={tComposer("describeChange")}
                onChange={(event) => updateCurrentComment(event.target.value)}
              />
            </label>
            {submissionErrorText ? (
              <div className="app-annotation-editor-error" role="alert">
                {submissionErrorText}
              </div>
            ) : null}
            {switchHint ? (
              <div className="app-annotation-editor-status" role="status">
                {tComposer("annotationFinishBeforeSwitch")}
              </div>
            ) : null}
            <div className="app-annotation-editor-actions">
              <button
                type="button"
                disabled={submissionPending}
                onClick={() => close()}
              >
                {tComposer("cancel")}
              </button>
              <button
                type="button"
                disabled={submissionPending || !hasSelections || snapshotSynced}
                onClick={() => {
                  void addToPrompt();
                }}
              >
                {isAdding
                  ? tComposer("adding")
                  : snapshotSynced
                  ? tComposer("addedToPrompt")
                  : snapshotPresent
                    ? tComposer("updatePrompt")
                    : tComposer("addToPrompt")}
              </button>
              <button
                ref={sendRef}
                type="submit"
                disabled={submissionPending || !hasSelections}
              >
                {isSending ? tComposer("sending") : tComposer("sendNow")}
              </button>
            </div>
          </div>
        </form>
      ) : null}
    </div>
  ) : null;

  return { action, overlayActive: sessionIsVisible, overlays };
}

function OutlineHitTargets() {
  return (
    <>
      <span className="app-annotation-outline-hit top" />
      <span className="app-annotation-outline-hit right" />
      <span className="app-annotation-outline-hit bottom" />
      <span className="app-annotation-outline-hit left" />
    </>
  );
}

function annotationOwnerFromEvent(event: Pick<Event, "composedPath">) {
  for (const value of event.composedPath()) {
    if (!(value instanceof Element)) continue;
    const owner = value.closest(`[${APP_ANNOTATION_OWNER_ATTRIBUTE}]`);
    if (owner) {
      return owner.getAttribute(APP_ANNOTATION_OWNER_ATTRIBUTE);
    }
  }
  return null;
}

function rectStyle(rect: DOMRect) {
  return {
    left: rect.left,
    top: rect.top,
    width: rect.width,
    height: rect.height,
  };
}

function editorPosition(target: DOMRect, editor?: DOMRect) {
  return positionAnnotationEditor({
    target,
    editorWidth: editor?.width ?? Math.min(340, Math.max(0, innerWidth - 24)),
    editorHeight: editor?.height ?? 168,
    viewportWidth: innerWidth,
    viewportHeight: innerHeight,
  });
}

function editorStyle(target: DOMRect, editor?: DOMRect) {
  const position = editorPosition(target, editor);
  return {
    left: position.left,
    top: position.top,
    "--app-annotation-arrow-left": `${position.arrowLeft}px`,
  } as CSSProperties;
}
