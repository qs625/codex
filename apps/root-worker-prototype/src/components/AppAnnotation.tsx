import { useEffect, useRef, useState } from "react";

import {
  APP_ANNOTATION_OWNER_ATTRIBUTE,
  appAnnotationTargetFromEvent,
  describeAppAnnotationElement,
  resolveAppAnnotationElement,
} from "../lib/appDomAnnotation";
import type {
  AppDomAnnotationSelection,
  ConversationAnnotationDraft,
} from "../lib/browserAnnotation";
import { PencilIcon, XIcon } from "./icons";

export function AppAnnotation({
  threadId,
  onSave,
  reopenRequest,
}: {
  threadId: string | null;
  onSave: (draft: ConversationAnnotationDraft) => void;
  reopenRequest: { annotation: ConversationAnnotationDraft; token: number } | null;
}) {
  const [phase, setPhase] = useState<"closed" | "selecting" | "commenting">(
    "closed",
  );
  const [target, setTarget] = useState<HTMLElement | null>(null);
  const [selection, setSelection] = useState<AppDomAnnotationSelection | null>(
    null,
  );
  const [comment, setComment] = useState("");
  const [stale, setStale] = useState(false);
  const [, setLayoutRevision] = useState(0);
  const [editingDraft, setEditingDraft] =
    useState<ConversationAnnotationDraft | null>(null);
  const [sessionThreadId, setSessionThreadId] = useState<string | null>(null);
  const triggerRef = useRef<HTMLButtonElement | null>(null);

  useEffect(() => {
    const annotation = reopenRequest?.annotation;
    if (!annotation || annotation.source.type !== "app_dom") return;
    setEditingDraft(annotation);
    setSessionThreadId(annotation.threadId);
    setSelection(
      (annotation.selections[0] as AppDomAnnotationSelection | undefined) ?? null,
    );
    setComment(annotation.comment);
    const appSelection =
      (annotation.selections[0] as AppDomAnnotationSelection | undefined) ??
      null;
    const resolvedTarget = appSelection
      ? resolveAppAnnotationElement(appSelection.descriptor)
      : null;
    setTarget(resolvedTarget);
    setStale(!resolvedTarget);
    setPhase(resolvedTarget ? "commenting" : "selecting");
  }, [reopenRequest?.token]);

  useEffect(() => {
    if (phase !== "selecting") return;
    const onMove = (event: PointerEvent) =>
      setTarget(appAnnotationTargetFromEvent(event));
    const onClick = (event: MouseEvent) => {
      const element = appAnnotationTargetFromEvent(event);
      if (!element) return;
      event.preventDefault();
      event.stopPropagation();
      event.stopImmediatePropagation();
      setTarget(element);
      setSelection({
        id: `app-dom-${Date.now()}`,
        summary:
          describeAppAnnotationElement(element).label ??
          describeAppAnnotationElement(element).textExcerpt ??
          `<${element.tagName.toLowerCase()}>`,
        descriptor: describeAppAnnotationElement(element),
      });
      setStale(false);
      setPhase("commenting");
    };
    const suppress = (event: Event) => {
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
  }, [phase]);

  useEffect(() => {
    if (phase === "closed" || !target) return;
    const refresh = () => {
      if (!target.isConnected) {
        setTarget(null);
        setStale(true);
        setPhase("selecting");
        return;
      }
      setLayoutRevision((value) => value + 1);
    };
    const resizeObserver = new ResizeObserver(refresh);
    resizeObserver.observe(target);
    const mutationObserver = new MutationObserver((records) => {
      const onlyAnnotationOverlayChanged = records.every((record) => {
        const mutationTarget =
          record.target instanceof Element
            ? record.target
            : record.target.parentElement;
        return Boolean(
          mutationTarget?.closest(`[${APP_ANNOTATION_OWNER_ATTRIBUTE}]`),
        );
      });
      if (!onlyAnnotationOverlayChanged) refresh();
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
  }, [phase, target]);

  useEffect(() => {
    if (phase === "closed") return;
    const onKey = (event: KeyboardEvent) => {
      if (event.key !== "Escape") return;
      event.preventDefault();
      close();
    };
    window.addEventListener("keydown", onKey, true);
    return () => window.removeEventListener("keydown", onKey, true);
  });

  function open() {
    if (!threadId) return;
    setEditingDraft(null);
    setSessionThreadId(threadId);
    setSelection(null);
    setComment("");
    setTarget(null);
    setStale(false);
    setPhase("selecting");
  }

  function close() {
    setPhase("closed");
    setTarget(null);
    setSelection(null);
    setComment("");
    setEditingDraft(null);
    setSessionThreadId(null);
    setStale(false);
    window.setTimeout(() => triggerRef.current?.focus(), 0);
  }

  function save() {
    if (!sessionThreadId || !selection || !comment.trim()) return;
    const now = Date.now();
    onSave({
      version: 1,
      revision: (editingDraft?.revision ?? 0) + 1,
      id: editingDraft?.id ?? `app-dom-draft-${now}`,
      threadId: sessionThreadId,
      source: { type: "app_dom", surface: "morpheus_app" },
      selections: [selection],
      comment: comment.trim().slice(0, 1_200),
      createdAtMs: editingDraft?.createdAtMs ?? now,
    });
    close();
  }

  const rect = target?.isConnected ? target.getBoundingClientRect() : null;
  const editorWidth = rect
    ? Math.min(320, Math.max(0, innerWidth - 24))
    : 0;
  return (
    <div {...{ [APP_ANNOTATION_OWNER_ATTRIBUTE]: "app" }}>
      <button
        ref={triggerRef}
        type="button"
        className={phase === "closed" ? "app-annotation-trigger" : "app-annotation-trigger active"}
        aria-label="Annotate Morpheus UI"
        disabled={!threadId}
        onClick={phase === "closed" ? open : close}
      >
        <PencilIcon />
        <span>Annotate</span>
      </button>
      {phase !== "closed" ? (
        <div className="app-annotation-mode-bar">
          <span>
            {stale
              ? "Target changed — select again"
              : phase === "selecting"
                ? "Selecting element"
                : "Add comment"}
          </span>
          <span>
            {phase === "selecting"
              ? "Click an element · Esc to cancel"
              : "Save to conversation · Esc to cancel"}
          </span>
          <button type="button" aria-label="Cancel annotation" onClick={close}>
            <XIcon />
          </button>
        </div>
      ) : null}
      {rect ? (
        <div
          className="app-annotation-highlight"
          style={{ left: rect.left, top: rect.top, width: rect.width, height: rect.height }}
        />
      ) : null}
      {phase === "commenting" && rect ? (
        <div
          className="app-annotation-comment-editor"
          style={{
            left: Math.min(
              Math.max(12, rect.left),
              Math.max(12, innerWidth - editorWidth - 12),
            ),
            top: Math.max(12, Math.min(innerHeight - 180, rect.bottom + 8)),
          }}
        >
          <textarea
            autoFocus
            value={comment}
            maxLength={1_200}
            placeholder="Describe what should change…"
            onChange={(event) => setComment(event.target.value)}
          />
          <div className="app-annotation-comment-actions">
            <button type="button" onClick={() => setPhase("selecting")}>Back</button>
            <button type="button" disabled={!comment.trim()} onClick={save}>Save</button>
          </div>
        </div>
      ) : null}
    </div>
  );
}
