import { useEffect, useRef, useState } from "react";

import {
  APP_ANNOTATION_OWNER_ATTRIBUTE,
  appAnnotationTargetFromEvent,
  describeAppAnnotationElement,
  resolveAppAnnotationElement,
} from "../lib/appDomAnnotation";
import type {
  AppDomAnnotationDraft,
  AppDomAnnotationSelection,
  ConversationAnnotationDraft,
} from "../lib/browserAnnotation";
import { PencilIcon, XIcon } from "./icons";

type AppAnnotationRecord = {
  selection: AppDomAnnotationSelection;
  element: HTMLElement | null;
};

function legacyAppSelection(
  selection: AppDomAnnotationSelection,
  index: number,
  batchComment: string,
): AppDomAnnotationSelection {
  return {
    ...selection,
    ordinal: selection.ordinal > 0 ? selection.ordinal : index + 1,
    comment: selection.comment || batchComment,
  };
}

export function AppAnnotation({
  threadId,
  onAddToPrompt,
  onSendNow,
  reopenRequest,
}: {
  threadId: string | null;
  onAddToPrompt: (draft: AppDomAnnotationDraft) => void;
  onSendNow: (draft: AppDomAnnotationDraft) => Promise<void>;
  reopenRequest: { annotation: ConversationAnnotationDraft; token: number } | null;
}) {
  const [phase, setPhase] = useState<"closed" | "selecting" | "commenting">(
    "closed",
  );
  const [records, setRecords] = useState<AppAnnotationRecord[]>([]);
  const [currentSelectionId, setCurrentSelectionId] = useState<string | null>(
    null,
  );
  const [hoverTarget, setHoverTarget] = useState<HTMLElement | null>(null);
  const [, setLayoutRevision] = useState(0);
  const [editingDraft, setEditingDraft] =
    useState<AppDomAnnotationDraft | null>(null);
  const [sessionThreadId, setSessionThreadId] = useState<string | null>(null);
  const [submissionError, setSubmissionError] = useState<string | null>(null);
  const [isSending, setIsSending] = useState(false);
  const triggerRef = useRef<HTMLButtonElement | null>(null);
  const modeCancelRef = useRef<HTMLButtonElement | null>(null);
  const commentRef = useRef<HTMLTextAreaElement | null>(null);
  const sendRef = useRef<HTMLButtonElement | null>(null);
  const nextOrdinalRef = useRef(1);
  const sessionIdRef = useRef("");
  const sendingRef = useRef(false);
  const sendFailureFocusPendingRef = useRef(false);

  const currentRecord =
    records.find((record) => record.selection.id === currentSelectionId) ?? null;

  useEffect(() => {
    const annotation = reopenRequest?.annotation;
    if (
      sendingRef.current ||
      !annotation ||
      annotation.source.type !== "app_dom"
    ) {
      return;
    }
    const selections = annotation.selections
      .map((selection, index) =>
        legacyAppSelection(selection, index, annotation.comment),
      )
      .sort((left, right) => left.ordinal - right.ordinal);
    const restoredRecords = selections.map((selection) => ({
      selection,
      element: resolveAppAnnotationElement(selection.descriptor),
    }));
    setEditingDraft({ ...annotation, selections });
    setSessionThreadId(annotation.threadId);
    setRecords(restoredRecords);
    setCurrentSelectionId(selections[0]?.id ?? null);
    setHoverTarget(null);
    setSubmissionError(null);
    nextOrdinalRef.current =
      Math.max(0, ...selections.map((selection) => selection.ordinal)) + 1;
    sessionIdRef.current = annotation.id;
    setPhase(selections.length > 0 ? "commenting" : "selecting");
  }, [reopenRequest?.token]);

  useEffect(() => {
    if (phase !== "selecting") return;
    const onMove = (event: PointerEvent) => {
      if (sendingRef.current) return;
      setHoverTarget(appAnnotationTargetFromEvent(event));
    };
    const onClick = (event: MouseEvent) => {
      if (sendingRef.current) return;
      const element = appAnnotationTargetFromEvent(event);
      if (!element) return;
      event.preventDefault();
      event.stopPropagation();
      event.stopImmediatePropagation();
      setHoverTarget(null);
      setSubmissionError(null);
      const existing = records.find((record) => record.element === element);
      if (existing) {
        setCurrentSelectionId(existing.selection.id);
        setPhase("commenting");
        return;
      }
      const ordinal = nextOrdinalRef.current;
      nextOrdinalRef.current += 1;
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
      setPhase("commenting");
    };
    const suppress = (event: Event) => {
      if (sendingRef.current) return;
      if (!appAnnotationTargetFromEvent(event)) return;
      event.preventDefault();
      event.stopPropagation();
      event.stopImmediatePropagation();
    };
    document.addEventListener("pointermove", onMove, true);
    document.addEventListener("pointerdown", suppress, true);
    document.addEventListener("click", onClick, true);
    return () => {
      document.removeEventListener("pointermove", onMove, true);
      document.removeEventListener("pointerdown", suppress, true);
      document.removeEventListener("click", onClick, true);
    };
  }, [phase, records]);

  useEffect(() => {
    if (phase === "closed") return;
    const refresh = () => {
      setRecords((current) => {
        let changed = false;
        const next = current.map((record) => {
          if (record.element && !record.element.isConnected) {
            changed = true;
            return { ...record, element: null };
          }
          return record;
        });
        return changed ? next : current;
      });
      setHoverTarget((current) =>
        current?.isConnected ? current : null,
      );
      setLayoutRevision((value) => value + 1);
    };
    const resizeObserver = new ResizeObserver(refresh);
    for (const record of records) {
      if (record.element?.isConnected) resizeObserver.observe(record.element);
    }
    if (hoverTarget?.isConnected) resizeObserver.observe(hoverTarget);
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
      if (!onlyAnnotationUiChanged) refresh();
    });
    mutationObserver.observe(document.body, { childList: true, subtree: true });
    window.addEventListener("resize", refresh);
    document.addEventListener("scroll", refresh, true);
    return () => {
      resizeObserver.disconnect();
      mutationObserver.disconnect();
      window.removeEventListener("resize", refresh);
      document.removeEventListener("scroll", refresh, true);
    };
  }, [phase, records, hoverTarget]);

  useEffect(() => {
    if (phase === "closed") return;
    const onKey = (event: KeyboardEvent) => {
      if (event.key === "Escape") {
        event.preventDefault();
        if (!sendingRef.current) close();
        return;
      }
      if (sendingRef.current) return;
      if (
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
        setPhase("commenting");
      } else if (event.key === "Delete" && currentSelectionId) {
        event.preventDefault();
        removeSelection(currentSelectionId);
      }
    };
    window.addEventListener("keydown", onKey, true);
    return () => window.removeEventListener("keydown", onKey, true);
  });

  useEffect(() => {
    if (phase === "selecting" && records.length === 0) {
      modeCancelRef.current?.focus();
    } else if (phase === "commenting") {
      commentRef.current?.focus();
    }
  }, [phase, currentSelectionId, records.length]);

  useEffect(() => {
    if (
      !isSending &&
      submissionError &&
      sendFailureFocusPendingRef.current
    ) {
      sendFailureFocusPendingRef.current = false;
      sendRef.current?.focus();
    }
  }, [isSending, submissionError]);

  function open() {
    if (!threadId || sendingRef.current) return;
    const sessionId = `app-dom-draft-${Date.now()}`;
    sessionIdRef.current = sessionId;
    nextOrdinalRef.current = 1;
    setEditingDraft(null);
    setSessionThreadId(threadId);
    setRecords([]);
    setCurrentSelectionId(null);
    setHoverTarget(null);
    setSubmissionError(null);
    setIsSending(false);
    setPhase("selecting");
  }

  function close(force = false) {
    if (sendingRef.current && !force) return;
    sendingRef.current = false;
    setPhase("closed");
    setRecords([]);
    setCurrentSelectionId(null);
    setHoverTarget(null);
    setEditingDraft(null);
    setSessionThreadId(null);
    setSubmissionError(null);
    setIsSending(false);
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
        setPhase(next.length > 0 ? "commenting" : "selecting");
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
    const selections = records
      .map((record) => record.selection)
      .sort((left, right) => left.ordinal - right.ordinal);
    const now = Date.now();
    return {
      version: 1,
      revision: (editingDraft?.revision ?? 0) + 1,
      id: editingDraft?.id ?? sessionIdRef.current,
      threadId: sessionThreadId,
      source: { type: "app_dom", surface: "morpheus_app" },
      selections,
      comment: selections
        .map((selection) => `#${selection.ordinal} ${selection.comment}`)
        .join("\n")
        .slice(0, 1_200),
      createdAtMs: editingDraft?.createdAtMs ?? now,
    };
  }

  function addToPrompt() {
    if (sendingRef.current) return;
    const draft = buildDraft();
    if (!draft) return;
    try {
      onAddToPrompt(draft);
      close();
    } catch (error) {
      setSubmissionError(error instanceof Error ? error.message : String(error));
    }
  }

  async function sendNow() {
    if (sendingRef.current) return;
    const draft = buildDraft();
    if (!draft) return;
    const recordsBeforeSend = records;
    const currentSelectionIdBeforeSend = currentSelectionId;
    const phaseBeforeSend = phase;
    sendingRef.current = true;
    setIsSending(true);
    setSubmissionError(null);
    try {
      await onSendNow(draft);
      close(true);
    } catch (error) {
      sendingRef.current = false;
      sendFailureFocusPendingRef.current = true;
      setRecords(recordsBeforeSend);
      setCurrentSelectionId(currentSelectionIdBeforeSend);
      setPhase(phaseBeforeSend);
      setIsSending(false);
      setSubmissionError(error instanceof Error ? error.message : String(error));
    }
  }

  const sortedRecords = [...records].sort(
    (left, right) => left.selection.ordinal - right.selection.ordinal,
  );
  const allCommentsPresent =
    sortedRecords.length > 0 &&
    sortedRecords.every((record) => record.selection.comment.trim());
  const currentRect = currentRecord?.element?.isConnected
    ? currentRecord.element.getBoundingClientRect()
    : null;
  const editorWidth = currentRect
    ? Math.min(360, Math.max(0, innerWidth - 24))
    : 0;

  return (
    <div
      className="app-annotation-root"
      {...{ [APP_ANNOTATION_OWNER_ATTRIBUTE]: "app" }}
    >
      <button
        ref={triggerRef}
        type="button"
        className={`sidebar-action-button app-annotation-trigger ${
          phase === "closed" ? "" : "active"
        }`}
        aria-label="Annotate Morpheus UI"
        aria-pressed={phase !== "closed"}
        title="Annotate Morpheus UI"
        disabled={!threadId || isSending}
        onClick={phase === "closed" ? open : close}
      >
        <PencilIcon />
      </button>

      {phase !== "closed" ? (
        <div className="app-annotation-mode-bar">
          <button
            ref={modeCancelRef}
            type="button"
            aria-label="Cancel annotation"
            disabled={isSending}
            onClick={close}
          >
            <XIcon />
          </button>
          <span>
            {phase === "selecting"
              ? "Selecting element"
              : `Selection ${
                  sortedRecords.findIndex(
                    (record) =>
                      record.selection.id === currentSelectionId,
                  ) + 1
                } of ${sortedRecords.length}`}
          </span>
          <span>
            {phase === "selecting"
              ? "Click an element · Esc to cancel"
              : "Comments map to immutable selection numbers"}
          </span>
        </div>
      ) : null}

      {hoverTarget?.isConnected &&
      !records.some((record) => record.element === hoverTarget) ? (
        <div
          className="app-annotation-highlight preview"
          style={rectStyle(hoverTarget.getBoundingClientRect())}
        >
          <span>Preview</span>
        </div>
      ) : null}

      {sortedRecords.map((record) => {
        if (!record.element?.isConnected) return null;
        const rect = record.element.getBoundingClientRect();
        return (
          <div
            key={`${record.selection.id}:${record.selection.ordinal}`}
            className={`app-annotation-highlight committed ${
              record.selection.id === currentSelectionId ? "current" : ""
            }`}
            style={rectStyle(rect)}
            aria-hidden="true"
          >
            <span className="app-annotation-ordinal">
              {record.selection.ordinal}
            </span>
          </div>
        );
      })}

      {sortedRecords.length > 0 ? (
        <div
          className="app-annotation-comment-editor"
          style={{
            left: Math.min(
              Math.max(12, currentRect?.left ?? 12),
              Math.max(12, innerWidth - editorWidth - 12),
            ),
            top: Math.max(
              12,
              Math.min(innerHeight - 360, (currentRect?.bottom ?? 40) + 8),
            ),
          }}
        >
          <div
            className="app-annotation-selection-list"
            role="listbox"
            aria-label="Selected app elements"
          >
            {sortedRecords.map((record, index) => (
              <div
                key={`${record.selection.id}:${record.selection.ordinal}`}
                className={`app-annotation-selection-row ${
                  record.selection.id === currentSelectionId ? "current" : ""
                }`}
                role="option"
                aria-selected={record.selection.id === currentSelectionId}
                aria-disabled={isSending}
                aria-posinset={index + 1}
                aria-setsize={sortedRecords.length}
                tabIndex={record.selection.id === currentSelectionId ? 0 : -1}
                onClick={() => {
                  if (sendingRef.current) return;
                  setCurrentSelectionId(record.selection.id);
                  setPhase("commenting");
                }}
              >
                <strong>#{record.selection.ordinal}</strong>
                <span>
                  {record.selection.summary}
                  {!record.element ? " · Target changed" : ""}
                </span>
                <button
                  type="button"
                  aria-label={`Remove selection ${record.selection.ordinal}`}
                  disabled={isSending}
                  onClick={(event) => {
                    event.stopPropagation();
                    removeSelection(record.selection.id);
                  }}
                >
                  <XIcon />
                </button>
              </div>
            ))}
          </div>

          {currentRecord ? (
            <label className="app-annotation-comment-field">
              <span>
                Comment for selection #{currentRecord.selection.ordinal}
              </span>
              <textarea
                ref={commentRef}
                value={currentRecord.selection.comment}
                disabled={isSending}
                maxLength={1_200}
                placeholder="Describe what should change…"
                onChange={(event) => updateCurrentComment(event.target.value)}
              />
            </label>
          ) : null}

          <button
            type="button"
            className="app-annotation-select-another"
            disabled={isSending}
            onClick={() => {
              setHoverTarget(null);
              setPhase("selecting");
            }}
          >
            Select another element
          </button>

          {submissionError ? (
            <div className="app-annotation-error" role="alert">
              {submissionError}
            </div>
          ) : null}

          <div className="app-annotation-comment-actions">
            <button type="button" disabled={isSending} onClick={close}>
              Cancel
            </button>
            <button
              type="button"
              disabled={isSending || !allCommentsPresent}
              onClick={addToPrompt}
            >
              Add to prompt
            </button>
            <button
              ref={sendRef}
              type="button"
              disabled={isSending || !allCommentsPresent}
              onClick={() => void sendNow()}
            >
              {isSending ? "Sending…" : "Send now"}
            </button>
          </div>
        </div>
      ) : null}
    </div>
  );
}

function rectStyle(rect: DOMRect) {
  return {
    left: rect.left,
    top: rect.top,
    width: rect.width,
    height: rect.height,
  };
}
