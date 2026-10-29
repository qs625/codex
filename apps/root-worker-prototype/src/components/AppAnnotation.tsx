import {
  type KeyboardEvent,
  type PointerEvent,
  type ReactNode,
  useEffect,
  useRef,
  useState,
} from "react";

import { PencilIcon, XIcon } from "./icons";

type AnnotationPhase =
  | "closed"
  | "probing"
  | "ready"
  | "starting"
  | "annotating"
  | "review"
  | "sending"
  | "success"
  | "error";

type AnnotationRect = {
  x: number;
  y: number;
  width: number;
  height: number;
};

type AnnotationSelection = {
  id: string;
  comment: string;
  rect: AnnotationRect;
};

type AnnotationError = {
  code: string;
  message: string;
  retryable: boolean;
};

type AnnotationAcknowledgement = {
  type: "SEND_ACKNOWLEDGED";
  requestId: string;
  destinationPath: "/self";
  threadId: string;
  ackId: string;
  selectionCount: number;
  acknowledgedAt: string;
};

type PendingRegion = {
  id: string;
  rect: AnnotationRect;
  comment: string;
};

type DrawOrigin = { x: number; y: number; pointerId: number };

export function AppAnnotation() {
  const [phase, setPhase] = useState<AnnotationPhase>("closed");
  const [requestId, setRequestId] = useState("");
  const [generation, setGeneration] = useState(0);
  const [workspace, setWorkspace] = useState<string | null>(null);
  const [selections, setSelections] = useState<AnnotationSelection[]>([]);
  const [pendingRegion, setPendingRegion] = useState<PendingRegion | null>(null);
  const [drawOrigin, setDrawOrigin] = useState<DrawOrigin | null>(null);
  const [drawRect, setDrawRect] = useState<AnnotationRect | null>(null);
  const [error, setError] = useState<AnnotationError | null>(null);
  const [acknowledgement, setAcknowledgement] =
    useState<AnnotationAcknowledgement | null>(null);
  const triggerRef = useRef<HTMLButtonElement | null>(null);
  const dialogRef = useRef<HTMLDivElement | null>(null);
  const generationRef = useRef(0);
  const requestIdRef = useRef("");

  const isOpen = phase !== "closed";
  const sessionPayload = { requestId, generation };

  useEffect(() => {
    if (!isOpen) {
      return;
    }
    const focusable = focusableElements(dialogRef.current);
    focusable[0]?.focus();
  }, [isOpen, phase]);

  useEffect(() => {
    if (phase !== "annotating" && phase !== "review") {
      return;
    }
    function handleGeometryChange() {
      const activeRequestId = requestId;
      const activeGeneration = generation;
      generationRef.current += 1;
      setGeneration(generationRef.current);
      setSelections([]);
      setPendingRegion(null);
      setDrawOrigin(null);
      setDrawRect(null);
      setError({
        code: "CAPTURE_STALE",
        message:
          "The Morpheus window geometry changed. Start a new annotation session.",
        retryable: false,
      });
      setPhase("error");
      void window.codexDesktop.cancelAppAnnotation({
        requestId: activeRequestId,
        generation: activeGeneration,
      });
    }
    window.addEventListener("resize", handleGeometryChange);
    return () => window.removeEventListener("resize", handleGeometryChange);
  }, [generation, phase, requestId]);

  async function openAnnotation() {
    const nextGeneration = generationRef.current + 1;
    const nextRequestId = createAnnotationRequestId();
    generationRef.current = nextGeneration;
    requestIdRef.current = nextRequestId;
    setGeneration(nextGeneration);
    setRequestId(nextRequestId);
    setWorkspace(null);
    setSelections([]);
    setPendingRegion(null);
    setDrawRect(null);
    setError(null);
    setAcknowledgement(null);
    setPhase("probing");
    const result = await window.codexDesktop.probeAppAnnotation();
    if (
      generationRef.current !== nextGeneration ||
      requestIdRef.current !== nextRequestId
    ) {
      return;
    }
    if (!result.ok) {
      setError(result.error);
      setPhase("error");
      return;
    }
    setWorkspace(result.workspace);
    setPhase("ready");
  }

  async function startAnnotation() {
    const activeGeneration = generation;
    const activeRequestId = requestId;
    setError(null);
    setPhase("starting");
    const result = await window.codexDesktop.startAppAnnotation({
      requestId: activeRequestId,
      generation: activeGeneration,
    });
    if (
      generationRef.current !== activeGeneration ||
      requestIdRef.current !== activeRequestId
    ) {
      return;
    }
    if (!result.ok) {
      setError(result.error);
      setPhase("error");
      return;
    }
    setPhase("annotating");
  }

  function closeAnnotation() {
    const activeRequestId = requestId;
    const activeGeneration = generation;
    generationRef.current += 1;
    requestIdRef.current = "";
    setGeneration(generationRef.current);
    setPhase("closed");
    setRequestId("");
    setSelections([]);
    setPendingRegion(null);
    setDrawOrigin(null);
    setDrawRect(null);
    setError(null);
    setAcknowledgement(null);
    if (activeRequestId && activeGeneration > 0) {
      void window.codexDesktop.cancelAppAnnotation({
        requestId: activeRequestId,
        generation: activeGeneration,
      });
    }
    window.setTimeout(() => triggerRef.current?.focus(), 0);
  }

  function restartAnnotation() {
    void openAnnotation();
  }

  async function sendAnnotation(retry = false) {
    if (!selections.length) {
      return;
    }
    const activeGeneration = generation;
    const activeRequestId = requestId;
    setError(null);
    setPhase("sending");
    const payload = {
      requestId: activeRequestId,
      generation: activeGeneration,
      selections,
    };
    const result = retry
      ? await window.codexDesktop.retryAppAnnotation(payload)
      : await window.codexDesktop.submitAppAnnotation(payload);
    if (
      generationRef.current !== activeGeneration ||
      requestIdRef.current !== activeRequestId
    ) {
      return;
    }
    if (!result.ok) {
      setError(result.error);
      setPhase("error");
      return;
    }
    setAcknowledgement(result.acknowledgement);
    setSelections([]);
    setPhase("success");
  }

  function handleOverlayKeyDown(event: KeyboardEvent<HTMLDivElement>) {
    if (event.key === "Escape") {
      event.preventDefault();
      event.stopPropagation();
      if (pendingRegion) {
        setPendingRegion(null);
        return;
      }
      if (phase === "review") {
        setPhase("annotating");
        return;
      }
      closeAnnotation();
      return;
    }
    if (event.key !== "Tab") {
      return;
    }
    const focusable = focusableElements(dialogRef.current);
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

  function beginRegion(event: PointerEvent<HTMLDivElement>) {
    if (event.button !== 0 || pendingRegion) {
      return;
    }
    const origin = pointForEvent(event);
    setDrawOrigin({ ...origin, pointerId: event.pointerId });
    setDrawRect({ ...origin, width: 0, height: 0 });
    event.currentTarget.setPointerCapture(event.pointerId);
  }

  function updateRegion(event: PointerEvent<HTMLDivElement>) {
    if (!drawOrigin || event.pointerId !== drawOrigin.pointerId) {
      return;
    }
    setDrawRect(rectFromPoints(drawOrigin, pointForEvent(event)));
  }

  function finishRegion(event: PointerEvent<HTMLDivElement>) {
    if (!drawOrigin || event.pointerId !== drawOrigin.pointerId) {
      return;
    }
    const rect = rectFromPoints(drawOrigin, pointForEvent(event));
    setDrawOrigin(null);
    setDrawRect(null);
    if (rect.width < 0.02 || rect.height < 0.02) {
      return;
    }
    setPendingRegion({
      id: `annotation-${selections.length + 1}-${Date.now()}`,
      rect,
      comment: "",
    });
  }

  function savePendingRegion() {
    if (!pendingRegion?.comment.trim()) {
      return;
    }
    setSelections((current) => [
      ...current,
      { ...pendingRegion, comment: pendingRegion.comment.trim() },
    ]);
    setPendingRegion(null);
  }

  return (
    <>
      <button
        aria-haspopup="dialog"
        className={`app-annotate-trigger ${isOpen ? "active" : ""}`}
        onClick={() => {
          if (!isOpen) {
            void openAnnotation();
          }
        }}
        ref={triggerRef}
        type="button"
      >
        <PencilIcon />
        <span>Annotate</span>
      </button>
      {isOpen ? (
        <div
          aria-labelledby="app-annotation-title"
          aria-modal="true"
          className={`app-annotation-layer phase-${phase}`}
          onKeyDown={handleOverlayKeyDown}
          ref={dialogRef}
          role="dialog"
        >
          {phase === "annotating" ? (
            <div
              aria-label="Draw a region to annotate"
              className="app-annotation-canvas"
              onPointerDown={beginRegion}
              onPointerMove={updateRegion}
              onPointerUp={finishRegion}
            >
              {selections.map((selection, index) => (
                <div
                  className="app-annotation-region saved"
                  key={selection.id}
                  style={rectStyle(selection.rect)}
                >
                  <span>{index + 1}</span>
                </div>
              ))}
              {drawRect ? (
                <div
                  className="app-annotation-region drawing"
                  style={rectStyle(drawRect)}
                />
              ) : null}
              {pendingRegion ? (
                <div
                  className="app-annotation-region editing"
                  style={rectStyle(pendingRegion.rect)}
                >
                  <span>{selections.length + 1}</span>
                </div>
              ) : null}
            </div>
          ) : null}
          <section
            className={`app-annotation-shell ${
              phase === "annotating" ? "compact" : ""
            }`}
          >
            <header className="app-annotation-header">
              <div>
                <span className="app-annotation-eyebrow">
                  Current Morpheus window → /self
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

            {phase === "probing" ? (
              <StatusBlock text="Checking exact window capture and /self…" />
            ) : null}
            {phase === "ready" ? (
              <>
                <p>
                  Annotate this exact Morpheus window. Completed notes are sent
                  only to <strong>/self</strong>.
                </p>
                <div className="app-annotation-target">
                  <span>Destination</span>
                  <strong>/self</strong>
                  <small>{workspace}</small>
                </div>
                <footer className="app-annotation-actions">
                  <SecondaryButton onClick={closeAnnotation}>
                    Cancel
                  </SecondaryButton>
                  <PrimaryButton onClick={() => void startAnnotation()}>
                    Start annotation
                  </PrimaryButton>
                </footer>
              </>
            ) : null}
            {phase === "starting" ? (
              <>
                <StatusBlock text="Binding the current Morpheus window…" />
                <footer className="app-annotation-actions">
                  <SecondaryButton onClick={closeAnnotation}>
                    Cancel start
                  </SecondaryButton>
                </footer>
              </>
            ) : null}
            {phase === "annotating" ? (
              <>
                <div className="app-annotation-live-status" role="status">
                  Draw a region, then add a comment. {selections.length} saved.
                </div>
                {pendingRegion ? (
                  <div className="app-annotation-comment-card">
                    <label htmlFor="app-annotation-comment">
                      Comment for region {selections.length + 1}
                    </label>
                    <textarea
                      autoFocus
                      id="app-annotation-comment"
                      maxLength={1_200}
                      onChange={(event) =>
                        setPendingRegion((current) =>
                          current
                            ? { ...current, comment: event.target.value }
                            : current,
                        )
                      }
                      placeholder="What should /self review or change?"
                      rows={3}
                      value={pendingRegion.comment}
                    />
                    <div className="app-annotation-actions">
                      <SecondaryButton
                        onClick={() => setPendingRegion(null)}
                      >
                        Discard
                      </SecondaryButton>
                      <PrimaryButton
                        disabled={!pendingRegion.comment.trim()}
                        onClick={savePendingRegion}
                      >
                        Save note
                      </PrimaryButton>
                    </div>
                  </div>
                ) : (
                  <div className="app-annotation-actions">
                    <SecondaryButton onClick={closeAnnotation}>
                      Cancel
                    </SecondaryButton>
                    <PrimaryButton
                      disabled={!selections.length}
                      onClick={() => setPhase("review")}
                    >
                      Review {selections.length || ""}{" "}
                      {selections.length === 1 ? "note" : "notes"}
                    </PrimaryButton>
                  </div>
                )}
              </>
            ) : null}
            {phase === "review" ? (
              <>
                <p>
                  Review {selections.length}{" "}
                  {selections.length === 1 ? "annotation" : "annotations"} before
                  sending. The current project and thread will not change.
                </p>
                <ol className="app-annotation-review-list">
                  {selections.map((selection) => (
                    <li key={selection.id}>{selection.comment}</li>
                  ))}
                </ol>
                <footer className="app-annotation-actions">
                  <SecondaryButton onClick={() => setPhase("annotating")}>
                    Back to edit
                  </SecondaryButton>
                  <PrimaryButton onClick={() => void sendAnnotation()}>
                    Send to /self
                  </PrimaryButton>
                </footer>
              </>
            ) : null}
            {phase === "sending" ? (
              <>
                <StatusBlock
                  text={`Sending ${selections.length} ${
                    selections.length === 1 ? "annotation" : "annotations"
                  } to exact /self…`}
                />
                <footer className="app-annotation-actions">
                  <SecondaryButton onClick={closeAnnotation}>
                    Cancel
                  </SecondaryButton>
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
                    <dt>Thread</dt>
                    <dd>{acknowledgement.threadId}</dd>
                    <dt>Count</dt>
                    <dd>{acknowledgement.selectionCount}</dd>
                    <dt>Time</dt>
                    <dd>{acknowledgement.acknowledgedAt}</dd>
                  </dl>
                </div>
                <footer className="app-annotation-actions">
                  <PrimaryButton onClick={closeAnnotation}>Done</PrimaryButton>
                </footer>
              </>
            ) : null}
            {phase === "error" && error ? (
              <>
                <div className="app-annotation-error" role="alert">
                  <strong>{error.code}</strong>
                  <span>{error.message}</span>
                  {selections.length ? (
                    <small>
                      {selections.length} draft{" "}
                      {selections.length === 1 ? "annotation is" : "annotations are"}{" "}
                      still available in this session.
                    </small>
                  ) : null}
                </div>
                <footer className="app-annotation-actions">
                  {error.retryable && selections.length ? (
                    <>
                      <SecondaryButton onClick={() => setPhase("review")}>
                        Back to review
                      </SecondaryButton>
                      <PrimaryButton onClick={() => void sendAnnotation(true)}>
                        Retry send to /self
                      </PrimaryButton>
                    </>
                  ) : (
                    <>
                      <SecondaryButton onClick={closeAnnotation}>
                        Close
                      </SecondaryButton>
                      <PrimaryButton onClick={restartAnnotation}>
                        Check again
                      </PrimaryButton>
                    </>
                  )}
                </footer>
              </>
            ) : null}
          </section>
        </div>
      ) : null}
    </>
  );
}

function StatusBlock({ text }: { text: string }) {
  return (
    <div className="app-annotation-status" role="status">
      <span aria-hidden="true" className="app-annotation-spinner" />
      <span>{text}</span>
    </div>
  );
}

function PrimaryButton({
  children,
  disabled = false,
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
  onClick,
}: {
  children: ReactNode;
  onClick: () => void;
}) {
  return (
    <button
      className="app-annotation-secondary"
      onClick={onClick}
      type="button"
    >
      {children}
    </button>
  );
}

function phaseTitle(phase: AnnotationPhase) {
  switch (phase) {
    case "probing":
      return "Checking availability";
    case "ready":
      return "Annotate Morpheus";
    case "starting":
      return "Starting annotation";
    case "annotating":
      return "Annotating";
    case "review":
      return "Review annotations";
    case "sending":
      return "Sending to /self";
    case "success":
      return "Annotation sent";
    case "error":
      return "Annotation unavailable";
    default:
      return "Annotate Morpheus";
  }
}

function createAnnotationRequestId() {
  if (typeof crypto?.randomUUID === "function") {
    return crypto.randomUUID();
  }
  return `app-annotation-${Date.now()}-${Math.random().toString(16).slice(2)}`;
}

function pointForEvent(event: PointerEvent<HTMLDivElement>) {
  const bounds = event.currentTarget.getBoundingClientRect();
  return {
    x: clamp((event.clientX - bounds.left) / bounds.width, 0, 1),
    y: clamp((event.clientY - bounds.top) / bounds.height, 0, 1),
  };
}

function rectFromPoints(
  start: { x: number; y: number },
  end: { x: number; y: number },
): AnnotationRect {
  return {
    x: Math.min(start.x, end.x),
    y: Math.min(start.y, end.y),
    width: Math.abs(end.x - start.x),
    height: Math.abs(end.y - start.y),
  };
}

function rectStyle(rect: AnnotationRect) {
  return {
    left: `${rect.x * 100}%`,
    top: `${rect.y * 100}%`,
    width: `${rect.width * 100}%`,
    height: `${rect.height * 100}%`,
  };
}

function clamp(value: number, min: number, max: number) {
  return Math.min(max, Math.max(min, value));
}

function focusableElements(root: HTMLElement | null) {
  if (!root) {
    return [];
  }
  return Array.from(
    root.querySelectorAll<HTMLElement>(
      'button:not([disabled]), textarea:not([disabled]), [tabindex]:not([tabindex="-1"])',
    ),
  ).filter((element) => !element.hasAttribute("hidden"));
}
