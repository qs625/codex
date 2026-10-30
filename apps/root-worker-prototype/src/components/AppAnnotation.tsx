import { useEffect, useRef, useState, type ReactNode } from "react";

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

export type AppAnnotationController = {
  action: ReactNode;
  draftCard: ReactNode;
  overlays: ReactNode;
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

export function useAppAnnotationController({
  threadId,
  onAddToPrompt,
  onSendNow,
  reopenRequest,
}: {
  threadId: string | null;
  onAddToPrompt: (draft: AppDomAnnotationDraft) => void;
  onSendNow: (draft: AppDomAnnotationDraft) => Promise<void>;
  reopenRequest: { annotation: ConversationAnnotationDraft; token: number } | null;
}): AppAnnotationController {
  const [active, setActive] = useState(false);
  const [records, setRecords] = useState<AppAnnotationRecord[]>([]);
  const [currentSelectionId, setCurrentSelectionId] = useState<string | null>(
    null,
  );
  const [candidate, setCandidate] = useState<HTMLElement | null>(null);
  const [, setLayoutRevision] = useState(0);
  const [editingDraft, setEditingDraft] =
    useState<AppDomAnnotationDraft | null>(null);
  const [sessionThreadId, setSessionThreadId] = useState<string | null>(null);
  const [submissionError, setSubmissionError] = useState<string | null>(null);
  const [isSending, setIsSending] = useState(false);
  const triggerRef = useRef<HTMLButtonElement | null>(null);
  const commentRef = useRef<HTMLTextAreaElement | null>(null);
  const sendRef = useRef<HTMLButtonElement | null>(null);
  const nextOrdinalRef = useRef(1);
  const sessionIdRef = useRef("");
  const sendingRef = useRef(false);
  const sendFailureFocusPendingRef = useRef(false);

  const sortedRecords = [...records].sort(
    (left, right) => left.selection.ordinal - right.selection.ordinal,
  );
  const currentRecord =
    records.find((record) => record.selection.id === currentSelectionId) ?? null;
  const allCommentsPresent =
    sortedRecords.length > 0 &&
    sortedRecords.every((record) => record.selection.comment.trim());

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
    setEditingDraft({ ...annotation, selections });
    setSessionThreadId(annotation.threadId);
    setRecords(
      selections.map((selection) => ({
        selection,
        element: resolveAppAnnotationElement(selection.descriptor),
      })),
    );
    setCurrentSelectionId(selections[0]?.id ?? null);
    setCandidate(null);
    setSubmissionError(null);
    nextOrdinalRef.current =
      Math.max(0, ...selections.map((selection) => selection.ordinal)) + 1;
    sessionIdRef.current = annotation.id;
    setActive(true);
  }, [reopenRequest?.token]);

  useEffect(() => {
    if (!active) return;
    const onMove = (event: PointerEvent) => {
      if (sendingRef.current) return;
      const element = appAnnotationTargetFromEvent(event);
      setCandidate(
        element &&
          !records.some((record) => record.element === element)
          ? element
          : null,
      );
    };
    const onLeave = () => {
      if (!sendingRef.current) setCandidate(null);
    };
    const onClick = (event: MouseEvent) => {
      if (sendingRef.current) return;
      const element = appAnnotationTargetFromEvent(event);
      if (!element) return;
      event.preventDefault();
      event.stopPropagation();
      event.stopImmediatePropagation();
      setCandidate(null);
      setSubmissionError(null);
      const existing = records.find((record) => record.element === element);
      if (existing) {
        setCurrentSelectionId(existing.selection.id);
        window.setTimeout(() => commentRef.current?.focus(), 0);
        return;
      }

      const ordinal = nextOrdinalRef.current;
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
  }, [active, records]);

  useEffect(() => {
    if (!active) return;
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
      setCandidate((current) => (current?.isConnected ? current : null));
      setLayoutRevision((value) => value + 1);
    };
    const resizeObserver = new ResizeObserver(refresh);
    for (const record of records) {
      if (record.element?.isConnected) resizeObserver.observe(record.element);
    }
    if (candidate?.isConnected) resizeObserver.observe(candidate);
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
  }, [active, candidate, records]);

  useEffect(() => {
    if (!active) return;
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
  });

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

  useEffect(() => {
    if (
      !active ||
      sessionThreadId === threadId ||
      sendingRef.current
    ) {
      return;
    }
    close();
  }, [active, isSending, sessionThreadId, threadId]);

  function open() {
    if (!threadId || sendingRef.current) return;
    const sessionId = `app-dom-draft-${Date.now()}`;
    sessionIdRef.current = sessionId;
    nextOrdinalRef.current = 1;
    setEditingDraft(null);
    setSessionThreadId(threadId);
    setRecords([]);
    setCurrentSelectionId(null);
    setCandidate(null);
    setSubmissionError(null);
    setIsSending(false);
    setActive(true);
  }

  function close(force = false) {
    if (sendingRef.current && !force) return;
    sendingRef.current = false;
    setActive(false);
    setRecords([]);
    setCurrentSelectionId(null);
    setCandidate(null);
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
      setSubmissionError(error instanceof Error ? error.message : String(error));
    }
  }

  const actionLabel =
    active && sessionThreadId === threadId
    ? "Stop annotating Morpheus UI (Esc)"
    : "Annotate Morpheus UI";
  const sessionIsVisible = active && sessionThreadId === threadId;
  const action = (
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
        disabled={!threadId || isSending || (active && !sessionIsVisible)}
        onClick={sessionIsVisible ? () => close() : open}
      >
        <PencilIcon />
      </button>
    </div>
  );

  const overlays = sessionIsVisible ? (
    <div
      className="app-annotation-overlays"
      aria-hidden="true"
      {...{ [APP_ANNOTATION_OWNER_ATTRIBUTE]: "overlays" }}
    >
      {candidate?.isConnected ? (
        <div
          className="app-annotation-outline prospective"
          style={rectStyle(candidate.getBoundingClientRect())}
        >
          <span className="app-annotation-badge prospective">
            {nextOrdinalRef.current}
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
            style={rectStyle(record.element.getBoundingClientRect())}
          >
            <span className="app-annotation-badge committed">
              {record.selection.ordinal}
            </span>
          </div>
        );
      })}
    </div>
  ) : null;

  const draftCard =
    sessionIsVisible && sortedRecords.length > 0 ? (
      <section
        className="app-annotation-draft-card"
        aria-label="Annotation draft"
        {...{ [APP_ANNOTATION_OWNER_ATTRIBUTE]: "draft-card" }}
      >
        <div className="app-annotation-draft-heading">
          <div>
            <strong>Annotation draft</strong>
            <span>
              {sortedRecords.length}{" "}
              {sortedRecords.length === 1 ? "selection" : "selections"}
            </span>
          </div>
        </div>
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
                window.setTimeout(() => commentRef.current?.focus(), 0);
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
            <span>Comment for selection #{currentRecord.selection.ordinal}</span>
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
        {submissionError ? (
          <div className="app-annotation-error" role="alert">
            {submissionError}
          </div>
        ) : null}
        <div className="app-annotation-draft-actions">
          <button type="button" disabled={isSending} onClick={() => close()}>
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
      </section>
    ) : null;

  return { action, draftCard, overlays };
}

function rectStyle(rect: DOMRect) {
  return {
    left: rect.left,
    top: rect.top,
    width: rect.width,
    height: rect.height,
  };
}
