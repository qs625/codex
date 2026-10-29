import {
  type CSSProperties,
  type KeyboardEvent,
  type ReactNode,
  useEffect,
  useRef,
  useState,
} from "react";

import {
  APP_ANNOTATION_OWNER_ATTRIBUTE,
  appAnnotationTargetFromEvent,
  describeAppAnnotationElement,
  type AppDomAnnotationDescriptor,
} from "../lib/appDomAnnotation";
import { PencilIcon, XIcon } from "./icons";

type Phase =
  | "closed"
  | "selecting"
  | "commenting"
  | "review"
  | "sending"
  | "reconciling"
  | "blocked"
  | "success"
  | "error";

type Annotation = AppDomAnnotationDescriptor & {
  id: string;
  comment: string;
};

type LiveTarget = {
  id: string;
  element: HTMLElement;
  descriptor: AppDomAnnotationDescriptor;
};

type Bounds = { x: number; y: number; width: number; height: number };
type AnnotationError = { code: string; message: string; retryable: boolean };
type AnnotationAcknowledgement = AppAnnotationAcknowledgement;
type PendingDelivery = PendingAppAnnotationDelivery;

const DISMISSED_ACKS_KEY = "morpheus.appAnnotation.dismissedAcks";

export function AppAnnotation() {
  const [phase, setPhase] = useState<Phase>("closed");
  const [requestId, setRequestId] = useState("");
  const [generation, setGeneration] = useState(0);
  const [annotations, setAnnotations] = useState<Annotation[]>([]);
  const [liveTargets, setLiveTargets] = useState<LiveTarget[]>([]);
  const [hovered, setHovered] = useState<HTMLElement | null>(null);
  const [editing, setEditing] = useState<LiveTarget | null>(null);
  const [comment, setComment] = useState("");
  const [overlayVersion, setOverlayVersion] = useState(0);
  const [error, setError] = useState<AnnotationError | null>(null);
  const [acknowledgement, setAcknowledgement] =
    useState<AnnotationAcknowledgement | null>(null);
  const [pendingDelivery, setPendingDelivery] =
    useState<PendingDelivery | null>(null);
  const [showRetainedPayload, setShowRetainedPayload] = useState(false);
  const triggerRef = useRef<HTMLButtonElement | null>(null);
  const dialogRef = useRef<HTMLDivElement | null>(null);
  const generationRef = useRef(0);
  const requestIdRef = useRef("");
  const reconciliationEpochRef = useRef(0);
  const isOpen = phase !== "closed";
  const isSelecting = phase === "selecting" || phase === "commenting";
  const tracksLiveTargets = isSelecting || phase === "review";

  useEffect(() => {
    void reconcileRetainedDelivery(false);
  }, []);

  useEffect(() => {
    if (!tracksLiveTargets) {
      return;
    }
    let frame = 0;
    const schedule = () => {
      if (!frame) {
        frame = window.requestAnimationFrame(() => {
          frame = 0;
          setOverlayVersion((value) => value + 1);
          setLiveTargets((targets) => {
            const retained = targets.filter(
              (target) => target.element.isConnected,
            );
            if (retained.length !== targets.length) {
              const retainedIds = new Set(retained.map((target) => target.id));
              setAnnotations((values) =>
                values.filter((value) => retainedIds.has(value.id)),
              );
              setError({
                code: "TARGET_STALE",
                message:
                  "A selected element changed or disappeared. Select it again.",
                retryable: false,
              });
              setPhase("selecting");
            }
            return retained;
          });
          setHovered((target) => (target?.isConnected ? target : null));
          setEditing((target) => (target?.element.isConnected ? target : null));
        });
      }
    };
    const observer = new MutationObserver(schedule);
    observer.observe(document.documentElement, { childList: true, subtree: true });
    window.addEventListener("resize", schedule);
    window.addEventListener("scroll", schedule, true);
    return () => {
      observer.disconnect();
      window.removeEventListener("resize", schedule);
      window.removeEventListener("scroll", schedule, true);
      if (frame) {
        window.cancelAnimationFrame(frame);
      }
    };
  }, [tracksLiveTargets]);

  useEffect(() => {
    if (phase !== "selecting") {
      return;
    }
    const onPointerMove = (event: PointerEvent) => {
      setHovered(appAnnotationTargetFromEvent(event));
    };
    const suppressBusinessPointer = (event: Event) => {
      if (!appAnnotationTargetFromEvent(event)) {
        return;
      }
      event.preventDefault();
      event.stopPropagation();
      event.stopImmediatePropagation();
    };
    const onClick = (event: MouseEvent) => {
      const target = appAnnotationTargetFromEvent(event);
      if (!target) {
        return;
      }
      event.preventDefault();
      event.stopPropagation();
      event.stopImmediatePropagation();
      const next: LiveTarget = {
        id: `dom-${generationRef.current}-${Date.now()}`,
        element: target,
        descriptor: describeAppAnnotationElement(target),
      };
      setHovered(null);
      setEditing(next);
      setComment("");
      setPhase("commenting");
    };
    document.addEventListener("pointermove", onPointerMove, true);
    document.addEventListener("pointerdown", suppressBusinessPointer, true);
    document.addEventListener("mousedown", suppressBusinessPointer, true);
    document.addEventListener("click", onClick, true);
    return () => {
      document.removeEventListener("pointermove", onPointerMove, true);
      document.removeEventListener("pointerdown", suppressBusinessPointer, true);
      document.removeEventListener("mousedown", suppressBusinessPointer, true);
      document.removeEventListener("click", onClick, true);
    };
  }, [phase]);

  useEffect(() => {
    if (!isOpen) {
      return;
    }
    const onKeyDown = (event: globalThis.KeyboardEvent) => {
      if (event.key !== "Escape") {
        return;
      }
      event.preventDefault();
      event.stopPropagation();
      closeAnnotation();
    };
    window.addEventListener("keydown", onKeyDown, true);
    return () => window.removeEventListener("keydown", onKeyDown, true);
  });

  function openAnnotation() {
    const nextGeneration = generationRef.current + 1;
    const nextRequestId = createAnnotationRequestId();
    generationRef.current = nextGeneration;
    requestIdRef.current = nextRequestId;
    setGeneration(nextGeneration);
    setRequestId(nextRequestId);
    setAnnotations([]);
    setLiveTargets([]);
    setHovered(null);
    setEditing(null);
    setComment("");
    setError(null);
    setAcknowledgement(null);
    setPendingDelivery(null);
    setShowRetainedPayload(false);
    setPhase("selecting");
    void window.codexDesktop
      .probeAppAnnotation()
      .then((result) => {
        if (
          generationRef.current !== nextGeneration ||
          requestIdRef.current !== nextRequestId ||
          result.ok
        ) {
          return;
        }
        setError(result.error);
        setPhase("error");
      })
      .catch(() => {
        if (
          generationRef.current === nextGeneration &&
          requestIdRef.current === nextRequestId
        ) {
          setError({
            code: "SELF_THREAD_UNAVAILABLE",
            message: "The exact /self project could not be checked.",
            retryable: false,
          });
          setPhase("error");
        }
      });
  }

  function closeAnnotation() {
    generationRef.current += 1;
    requestIdRef.current = "";
    reconciliationEpochRef.current += 1;
    setGeneration(generationRef.current);
    setRequestId("");
    setPhase("closed");
    setAnnotations([]);
    setLiveTargets([]);
    setHovered(null);
    setEditing(null);
    setComment("");
    setError(null);
    setAcknowledgement(null);
    setPendingDelivery(null);
    setShowRetainedPayload(false);
    window.setTimeout(() => triggerRef.current?.focus(), 0);
  }

  function saveComment() {
    if (!editing || !editing.element.isConnected || !comment.trim()) {
      if (editing && !editing.element.isConnected) {
        setError({
          code: "TARGET_STALE",
          message: "The selected element changed or disappeared. Select it again.",
          retryable: false,
        });
      }
      setEditing(null);
      setComment("");
      setPhase("selecting");
      return;
    }
    setAnnotations((current) => [
      ...current,
      { id: editing.id, ...editing.descriptor, comment: comment.trim() },
    ]);
    setLiveTargets((current) => [...current, editing]);
    setEditing(null);
    setComment("");
    setPhase("selecting");
  }

  async function sendAnnotation() {
    if (!annotations.length) {
      return;
    }
    const liveIds = new Set(
      liveTargets
        .filter((target) => target.element.isConnected)
        .map((target) => target.id),
    );
    if (
      liveIds.size !== annotations.length ||
      annotations.some((annotation) => !liveIds.has(annotation.id))
    ) {
      setAnnotations((values) =>
        values.filter((annotation) => liveIds.has(annotation.id)),
      );
      setLiveTargets((targets) =>
        targets.filter((target) => target.element.isConnected),
      );
      setError({
        code: "TARGET_STALE",
        message: "A selected element changed or disappeared. Select it again.",
        retryable: false,
      });
      setPhase("selecting");
      return;
    }
    const activeGeneration = generation;
    const activeRequestId = requestId;
    setError(null);
    setHovered(null);
    setEditing(null);
    setPhase("sending");
    const result = await window.codexDesktop.submitAppAnnotation({
      requestId: activeRequestId,
      generation: activeGeneration,
      annotations,
    });
    if (
      generationRef.current !== activeGeneration ||
      requestIdRef.current !== activeRequestId
    ) {
      return;
    }
    if (!result.ok) {
      if (result.error.code === "DELIVERY_UNCERTAIN") {
        await reconcileRetainedDelivery(true, activeRequestId);
        return;
      }
      setError(result.error);
      setPhase("error");
      return;
    }
    setAcknowledgement(result.acknowledgement);
    setAnnotations([]);
    setLiveTargets([]);
    setPhase("success");
  }

  async function reconcileRetainedDelivery(
    showProgress: boolean,
    preferredRequestId?: string,
  ) {
    const epoch = reconciliationEpochRef.current + 1;
    reconciliationEpochRef.current = epoch;
    if (showProgress) {
      setPhase("reconciling");
    }
    try {
      const result = await window.codexDesktop.reconcileAppAnnotation();
      if (reconciliationEpochRef.current !== epoch) {
        return;
      }
      const acknowledgement =
        result.acknowledgements.find(
          (candidate) =>
            candidate.requestId === preferredRequestId &&
            !dismissedAcknowledgements().has(candidate.ackId),
        ) ??
        (!preferredRequestId
          ? result.acknowledgements.find(
              (candidate) =>
                !dismissedAcknowledgements().has(candidate.ackId),
            )
          : undefined);
      if (acknowledgement) {
        requestIdRef.current = acknowledgement.requestId;
        setRequestId(acknowledgement.requestId);
        setAcknowledgement(acknowledgement);
        setPendingDelivery(null);
        setPhase("success");
        return;
      }
      const delivery =
        result.deliveries.find(
          (candidate) => candidate.requestId === preferredRequestId,
        ) ?? result.deliveries[0];
      if (delivery) {
        requestIdRef.current = delivery.requestId;
        setRequestId(delivery.requestId);
        setPendingDelivery(delivery);
        setAnnotations(delivery.payload.annotations);
        setPhase("blocked");
        return;
      }
      if (showProgress) {
        setError({
          code: "DELIVERY_NOT_FOUND",
          message: "No retained annotation delivery is available.",
          retryable: false,
        });
        setPhase("error");
      }
    } catch {
      if (reconciliationEpochRef.current !== epoch) {
        return;
      }
      setError({
        code: "RECONCILIATION_UNAVAILABLE",
        message: "The retained structured annotation could not be checked.",
        retryable: false,
      });
      setPhase("error");
    }
  }

  async function destroyRetainedDelivery() {
    if (!pendingDelivery) {
      return;
    }
    const result = await window.codexDesktop.destroyAppAnnotationDelivery({
      requestId: pendingDelivery.requestId,
    });
    if (!result.ok) {
      setError(result.error);
      setPhase("error");
      return;
    }
    closeAnnotation();
  }

  function exportRetainedDelivery() {
    if (!pendingDelivery) {
      return;
    }
    const blob = new Blob([JSON.stringify(pendingDelivery, null, 2)], {
      type: "application/json",
    });
    const url = URL.createObjectURL(blob);
    const link = document.createElement("a");
    link.href = url;
    link.download = `app-dom-annotation-${pendingDelivery.requestId}.json`;
    link.click();
    URL.revokeObjectURL(url);
  }

  const hoveredBounds = liveBounds(hovered);
  const editingBounds = liveBounds(editing?.element ?? null);

  return (
    <>
      <button
        {...{ [APP_ANNOTATION_OWNER_ATTRIBUTE]: "true" }}
        aria-pressed={isOpen}
        className={`app-annotate-trigger ${isOpen ? "active" : ""}`}
        onClick={() => (isOpen ? closeAnnotation() : openAnnotation())}
        ref={triggerRef}
        type="button"
      >
        <PencilIcon />
        <span>Annotate</span>
      </button>
      {isOpen ? (
        <div
          {...{ [APP_ANNOTATION_OWNER_ATTRIBUTE]: "true" }}
          className={`app-annotation-layer phase-${phase}`}
          onKeyDown={handleFocusTrap}
          ref={dialogRef}
        >
          {hoveredBounds ? (
            <div
              className="app-annotation-element-outline hovered"
              style={boundsStyle(hoveredBounds)}
            />
          ) : null}
          {liveTargets.map((target, index) => {
            const bounds = liveBounds(target.element);
            return bounds ? (
              <div
                className="app-annotation-element-outline selected"
                key={`${target.id}-${overlayVersion}`}
                style={boundsStyle(bounds)}
              >
                <span>{index + 1}</span>
              </div>
            ) : null;
          })}
          {editingBounds ? (
            <div
              className="app-annotation-element-outline editing"
              style={boundsStyle(editingBounds)}
            />
          ) : null}

          {phase === "selecting" || phase === "commenting" ? (
            <section className="app-annotation-modebar" role="status">
              <div>
                <strong>
                  {phase === "commenting"
                    ? "Comment on element"
                    : "Selecting element"}
                </strong>
                <span>{annotations.length} saved · Esc to exit</span>
                {error?.code === "TARGET_STALE" ? (
                  <span className="app-annotation-stale" role="alert">
                    {error.message}
                  </span>
                ) : null}
              </div>
              <SecondaryButton
                disabled={!annotations.length}
                onClick={() => {
                  if (
                    liveTargets.length === annotations.length &&
                    liveTargets.every((target) => target.element.isConnected)
                  ) {
                    setPhase("review");
                  } else {
                    setError({
                      code: "TARGET_STALE",
                      message:
                        "A selected element changed or disappeared. Select it again.",
                      retryable: false,
                    });
                  }
                }}
              >
                Complete annotations
              </SecondaryButton>
              <button
                aria-label="Cancel App annotation"
                className="app-annotation-icon-button"
                onClick={closeAnnotation}
                type="button"
              >
                <XIcon />
              </button>
            </section>
          ) : null}

          {phase === "commenting" && editingBounds ? (
            <section
              className="app-annotation-comment-card"
              style={editorStyle(editingBounds)}
            >
              <label htmlFor="app-annotation-comment">
                Comment for {descriptorSummary(editing!.descriptor)}
              </label>
              <textarea
                autoFocus
                id="app-annotation-comment"
                maxLength={1_200}
                onChange={(event) => setComment(event.target.value)}
                placeholder="What should /self review or change?"
                rows={3}
                value={comment}
              />
              <div className="app-annotation-actions">
                <SecondaryButton
                  onClick={() => {
                    setEditing(null);
                    setComment("");
                    setPhase("selecting");
                  }}
                >
                  Discard
                </SecondaryButton>
                <PrimaryButton disabled={!comment.trim()} onClick={saveComment}>
                  Save note
                </PrimaryButton>
              </div>
            </section>
          ) : null}

          {phase !== "selecting" && phase !== "commenting" ? (
            <section
              aria-labelledby="app-annotation-title"
              aria-modal="true"
              className="app-annotation-shell"
              role="dialog"
            >
              <header className="app-annotation-header">
                <div>
                  <span className="app-annotation-eyebrow">
                    Morpheus DOM → exact /self
                  </span>
                  <h2 id="app-annotation-title">{phaseTitle(phase)}</h2>
                </div>
                <button
                  aria-label="Close App annotation"
                  className="app-annotation-icon-button"
                  onClick={closeAnnotation}
                  type="button"
                >
                  <XIcon />
                </button>
              </header>
              {phase === "review" ? (
                <>
                  <p>
                    Review the structured element notes before sending. No image
                    or screen coordinates are included.
                  </p>
                  <AnnotationList annotations={annotations} />
                  <footer className="app-annotation-actions">
                    <SecondaryButton onClick={() => setPhase("selecting")}>
                      Back to edit
                    </SecondaryButton>
                    <SecondaryButton onClick={closeAnnotation}>
                      Cancel
                    </SecondaryButton>
                    <PrimaryButton onClick={() => void sendAnnotation()}>
                      Send to /self
                    </PrimaryButton>
                  </footer>
                </>
              ) : null}
              {phase === "sending" || phase === "reconciling" ? (
                <>
                  <StatusBlock
                    text={
                      phase === "sending"
                        ? `Sending ${annotations.length} structured annotations to exact /self…`
                        : "Checking /self for an exact typed completion acknowledgement…"
                    }
                  />
                  <footer className="app-annotation-actions">
                    <SecondaryButton onClick={closeAnnotation}>
                      Stop waiting
                    </SecondaryButton>
                  </footer>
                </>
              ) : null}
              {phase === "blocked" && pendingDelivery ? (
                <>
                  <div className="app-annotation-blocked" role="alert">
                    <strong>Delivery outcome is not confirmed</strong>
                    <span>
                      The structured payload may already have been sent to
                      /self. Morpheus will not resend it automatically.
                    </span>
                    <small>{pendingDelivery.requestId}</small>
                  </div>
                  {showRetainedPayload ? (
                    <AnnotationList
                      annotations={pendingDelivery.payload.annotations}
                    />
                  ) : null}
                  <footer className="app-annotation-actions">
                    <SecondaryButton
                      onClick={() =>
                        setShowRetainedPayload((current) => !current)
                      }
                    >
                      {showRetainedPayload ? "Hide payload" : "View payload"}
                    </SecondaryButton>
                    <SecondaryButton onClick={exportRetainedDelivery}>
                      Export JSON
                    </SecondaryButton>
                    <SecondaryButton
                      onClick={() => void destroyRetainedDelivery()}
                    >
                      Destroy local record
                    </SecondaryButton>
                    <PrimaryButton
                      onClick={() =>
                        void reconcileRetainedDelivery(
                          true,
                          pendingDelivery.requestId,
                        )
                      }
                    >
                      Continue waiting
                    </PrimaryButton>
                  </footer>
                </>
              ) : null}
              {phase === "success" && acknowledgement ? (
                <>
                  <div className="app-annotation-success" role="status">
                    <strong>{acknowledgement.type}</strong>
                    <dl>
                      <dt>Path</dt>
                      <dd>{acknowledgement.destinationPath}</dd>
                      <dt>Ack</dt>
                      <dd>{acknowledgement.ackId}</dd>
                      <dt>Count</dt>
                      <dd>{acknowledgement.annotationCount}</dd>
                      <dt>Time</dt>
                      <dd>{acknowledgement.acknowledgedAt}</dd>
                    </dl>
                  </div>
                  <footer className="app-annotation-actions">
                    <PrimaryButton
                      onClick={() => {
                        rememberDismissedAcknowledgement(acknowledgement.ackId);
                        closeAnnotation();
                      }}
                    >
                      Done
                    </PrimaryButton>
                  </footer>
                </>
              ) : null}
              {phase === "error" && error ? (
                <>
                  <div className="app-annotation-error" role="alert">
                    <strong>{error.code}</strong>
                    <span>{error.message}</span>
                  </div>
                  <footer className="app-annotation-actions">
                    {error.retryable && annotations.length ? (
                      <PrimaryButton onClick={() => setPhase("review")}>
                        Back to review
                      </PrimaryButton>
                    ) : null}
                    <SecondaryButton onClick={closeAnnotation}>
                      Close
                    </SecondaryButton>
                  </footer>
                </>
              ) : null}
            </section>
          ) : null}
        </div>
      ) : null}
    </>
  );
}

function AnnotationList({ annotations }: { annotations: Annotation[] }) {
  return (
    <ol className="app-annotation-review-list">
      {annotations.map((annotation) => (
        <li key={annotation.id}>
          <strong>{descriptorSummary(annotation)}</strong>
          <span>{annotation.comment}</span>
        </li>
      ))}
    </ol>
  );
}

function descriptorSummary(descriptor: AppDomAnnotationDescriptor): string {
  return (
    descriptor.label ||
    descriptor.textExcerpt ||
    `${descriptor.region} ${descriptor.tag}`
  );
}

function liveBounds(element: HTMLElement | null): Bounds | null {
  if (!element?.isConnected) {
    return null;
  }
  const rect = element.getBoundingClientRect();
  return rect.width > 0 && rect.height > 0
    ? { x: rect.x, y: rect.y, width: rect.width, height: rect.height }
    : null;
}

function boundsStyle(bounds: Bounds): CSSProperties {
  return {
    left: bounds.x,
    top: bounds.y,
    width: bounds.width,
    height: bounds.height,
  };
}

function editorStyle(bounds: Bounds): CSSProperties {
  return {
    left: Math.max(12, Math.min(bounds.x, window.innerWidth - 332)),
    top: Math.min(bounds.y + bounds.height + 8, window.innerHeight - 220),
  };
}

function handleFocusTrap(event: KeyboardEvent<HTMLDivElement>) {
  if (event.key !== "Tab") {
    return;
  }
  const focusable = focusableElements(event.currentTarget);
  if (!focusable.length) {
    return;
  }
  const currentIndex = focusable.indexOf(document.activeElement as HTMLElement);
  const nextIndex = event.shiftKey
    ? currentIndex <= 0
      ? focusable.length - 1
      : currentIndex - 1
    : currentIndex >= focusable.length - 1
      ? 0
      : currentIndex + 1;
  event.preventDefault();
  focusable[nextIndex]?.focus();
}

function StatusBlock({ text }: { text: string }) {
  return (
    <div className="app-annotation-status" role="status">
      <span className="app-annotation-spinner" />
      <span>{text}</span>
    </div>
  );
}

function PrimaryButton({
  children,
  disabled,
  onClick,
}: {
  children: ReactNode;
  disabled?: boolean;
  onClick: () => void;
}) {
  return (
    <button
      className="app-annotation-primary"
      disabled={disabled}
      onClick={onClick}
      type="button"
    >
      {children}
    </button>
  );
}

function SecondaryButton({
  children,
  disabled,
  onClick,
}: {
  children: ReactNode;
  disabled?: boolean;
  onClick: () => void;
}) {
  return (
    <button
      className="app-annotation-secondary"
      disabled={disabled}
      onClick={onClick}
      type="button"
    >
      {children}
    </button>
  );
}

function phaseTitle(phase: Phase): string {
  switch (phase) {
    case "review":
      return "Review annotations";
    case "sending":
      return "Sending to /self";
    case "reconciling":
      return "Checking completion";
    case "blocked":
      return "Delivery unresolved";
    case "success":
      return "Annotation delivered";
    case "error":
      return "Annotation unavailable";
    default:
      return "App annotation";
  }
}

function createAnnotationRequestId(): string {
  return typeof crypto.randomUUID === "function"
    ? crypto.randomUUID()
    : `annotation-${Date.now()}-${Math.random().toString(16).slice(2)}`;
}

function focusableElements(root: HTMLElement | null): HTMLElement[] {
  if (!root) {
    return [];
  }
  return Array.from(
    root.querySelectorAll<HTMLElement>(
      'button:not(:disabled), textarea:not(:disabled), [tabindex]:not([tabindex="-1"])',
    ),
  );
}

function dismissedAcknowledgements(): Set<string> {
  try {
    const value = JSON.parse(localStorage.getItem(DISMISSED_ACKS_KEY) ?? "[]");
    return new Set(Array.isArray(value) ? value.filter(String) : []);
  } catch {
    return new Set();
  }
}

function rememberDismissedAcknowledgement(ackId: string) {
  const dismissed = dismissedAcknowledgements();
  dismissed.add(ackId);
  localStorage.setItem(
    DISMISSED_ACKS_KEY,
    JSON.stringify([...dismissed].slice(-32)),
  );
}
