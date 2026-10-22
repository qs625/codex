import React, { memo, useEffect, useMemo, useRef, useState } from "react";
import { createPortal } from "react-dom";

import {
  MarkdownContent,
  userLinkDispositionForActivation,
  userLinkDispositionForTarget,
  type OpenUserLink,
} from "../lib/markdown";
import type {
  ApprovalDecision,
  ApprovalRequest,
  ConversationEntry,
} from "../types";
import {
  BranchIcon,
  CodeIcon,
  DocumentIcon,
  GearIcon,
  OpenIcon,
  RobotIcon,
  ShareIcon,
  TerminalIcon,
  UserIcon,
} from "./icons";

type MessageRowProps = {
  entries: ConversationEntry[];
  onOpenLocalFile?: (target: string) => void;
  onOpenUserLink?: OpenUserLink;
};

type EventRowProps = {
  entry: ConversationEntry;
};

type ToolRowProps = {
  entries: ConversationEntry[];
  isOpen?: boolean;
  onToggleOpen?: (open: boolean) => void;
  selectedEntryId?: string | null;
  onSelectEntry?: (entryId: string | null) => void;
  onOpenUserLink?: OpenUserLink;
};

type ArtifactRowProps = {
  entry: ConversationEntry;
  onOpenUserLink?: OpenUserLink;
};

type CompactRowProps = {
  entry: ConversationEntry;
};

type ApprovalRequestsPanelProps = {
  requests: ApprovalRequest[];
  onRespond: (request: ApprovalRequest, decision: ApprovalDecision) => void;
};

type LocalImageCacheEntry = {
  objectUrl: string;
  byteSize: number;
  lastAccessedAt: number;
};

const localImageCache = new Map<string, LocalImageCacheEntry>();
const LOCAL_IMAGE_CACHE_MAX_ITEMS = 24;
const LOCAL_IMAGE_CACHE_MAX_BYTES = 64 * 1024 * 1024;

const ZOOM_MIN = 0.25;
const ZOOM_MAX = 8;
const TOOL_DONE_STATUSES = new Set(["completed", "success", "succeeded"]);
const TOOL_DOING_STATUSES = new Set([
  "running",
  "in_progress",
  "inprogress",
  "pending",
  "queued",
  "started",
]);
const TOOL_BLOCKED_STATUSES = new Set([
  "failed",
  "error",
  "errored",
  "aborted",
  "cancelled",
  "canceled",
  "timed_out",
]);
const ARTIFACT_PREVIEW_MIME_TYPES = new Set(["image/svg+xml", "text/html"]);
const MARKDOWN_ARTIFACT_MIME_TYPES = new Set(["text/markdown", "text/md"]);
const UNSUPPORTED_ARTIFACT_MIME_TYPES = new Set([
  "application/vnd.ant.mermaid",
  "text/mermaid",
]);
const ARTIFACT_DISPLAY_SOURCE_MAX_CHARS = 20_000;

function clampScale(value: number) {
  return Math.max(ZOOM_MIN, Math.min(ZOOM_MAX, value));
}

function toolStatusClass(status?: string) {
  const normalized = status?.trim().toLowerCase();
  if (!normalized) {
    return "todo";
  }
  if (TOOL_DONE_STATUSES.has(normalized)) {
    return "done";
  }
  if (TOOL_DOING_STATUSES.has(normalized)) {
    return "doing";
  }
  if (TOOL_BLOCKED_STATUSES.has(normalized)) {
    return "blocked";
  }
  return "todo";
}

function summarizeToolStatuses(entries: ConversationEntry[]) {
  let doneCount = 0;
  let hasDoing = false;
  let hasBlocked = false;
  for (const entry of entries) {
    const statusClass = toolStatusClass(entry.toolStatus);
    if (statusClass === "done") {
      doneCount += 1;
    } else if (statusClass === "doing") {
      hasDoing = true;
    } else if (statusClass === "blocked") {
      hasBlocked = true;
    }
  }
  const statusClass =
    doneCount === entries.length
      ? "done"
      : hasBlocked
        ? "blocked"
        : hasDoing || doneCount > 0
          ? "doing"
          : "todo";
  return { doneCount, statusClass };
}

function isCommandTimelineEntry(entry: ConversationEntry) {
  return (
    entry.kind === "tool" &&
    (entry.toolCategory === "command" ||
      entry.toolCategory === "commandNotification")
  );
}

function currentLocalImageCacheBytes() {
  let total = 0;
  for (const entry of localImageCache.values()) {
    total += entry.byteSize;
  }
  return total;
}

function touchLocalImageCache(path: string) {
  const entry = localImageCache.get(path);
  if (!entry) {
    return null;
  }
  entry.lastAccessedAt = Date.now();
  return entry.objectUrl;
}

function pruneLocalImageCache() {
  while (
    localImageCache.size > LOCAL_IMAGE_CACHE_MAX_ITEMS ||
    currentLocalImageCacheBytes() > LOCAL_IMAGE_CACHE_MAX_BYTES
  ) {
    let oldestPath: string | null = null;
    let oldestTimestamp = Number.POSITIVE_INFINITY;
    for (const [path, entry] of localImageCache.entries()) {
      if (entry.lastAccessedAt < oldestTimestamp) {
        oldestPath = path;
        oldestTimestamp = entry.lastAccessedAt;
      }
    }
    if (!oldestPath) {
      break;
    }
    const removed = localImageCache.get(oldestPath);
    if (removed) {
      URL.revokeObjectURL(removed.objectUrl);
    }
    localImageCache.delete(oldestPath);
  }
}

function cacheLocalImage(
  path: string,
  payload: { bytes: ArrayBuffer; mimeType: string; byteSize: number },
) {
  const existing = localImageCache.get(path);
  if (existing) {
    existing.lastAccessedAt = Date.now();
    return existing.objectUrl;
  }
  const objectUrl = URL.createObjectURL(
    new Blob([payload.bytes], { type: payload.mimeType }),
  );
  localImageCache.set(path, {
    objectUrl,
    byteSize: payload.byteSize,
    lastAccessedAt: Date.now(),
  });
  pruneLocalImageCache();
  return objectUrl;
}

async function convertBlobToPng(blob: Blob): Promise<Blob> {
  const objectUrl = URL.createObjectURL(blob);
  try {
    const image = await new Promise<HTMLImageElement>((resolve, reject) => {
      const next = new Image();
      next.onload = () => resolve(next);
      next.onerror = () =>
        reject(new Error("Failed to decode image for clipboard"));
      next.src = objectUrl;
    });
    const canvas = document.createElement("canvas");
    canvas.width = image.naturalWidth || image.width;
    canvas.height = image.naturalHeight || image.height;
    const context = canvas.getContext("2d");
    if (!context) {
      throw new Error("Canvas 2D context unavailable");
    }
    context.drawImage(image, 0, 0);
    return await new Promise<Blob>((resolve, reject) => {
      canvas.toBlob(
        (result) =>
          result ? resolve(result) : reject(new Error("Failed to encode PNG")),
        "image/png",
      );
    });
  } finally {
    URL.revokeObjectURL(objectUrl);
  }
}

function ImageLightbox({
  src,
  alt,
  onClose,
}: {
  src: string;
  alt: string;
  onClose: () => void;
}) {
  const [scale, setScale] = useState(1);
  const [pan, setPan] = useState({ x: 0, y: 0 });
  const [dragging, setDragging] = useState(false);
  const [copyStatus, setCopyStatus] = useState<
    "idle" | "copying" | "copied" | "error"
  >("idle");
  const copyResetRef = useRef<number | null>(null);
  const dragStateRef = useRef<{
    pointerId: number;
    startX: number;
    startY: number;
    startPan: { x: number; y: number };
  } | null>(null);

  function resetView() {
    setScale(1);
    setPan({ x: 0, y: 0 });
  }

  function adjustScale(delta: number) {
    setScale((current) => {
      const next = clampScale(current + delta);
      if (next === 1) {
        setPan({ x: 0, y: 0 });
      }
      return next;
    });
  }

  useEffect(() => {
    function handleKeyDown(event: KeyboardEvent) {
      if (event.key === "Escape") {
        event.preventDefault();
        onClose();
      } else if (event.key === "+" || event.key === "=") {
        event.preventDefault();
        adjustScale(0.25);
      } else if (event.key === "-" || event.key === "_") {
        event.preventDefault();
        adjustScale(-0.25);
      } else if (event.key === "0") {
        event.preventDefault();
        resetView();
      }
    }
    window.addEventListener("keydown", handleKeyDown);
    document.body.classList.add("is-image-lightbox-open");
    return () => {
      window.removeEventListener("keydown", handleKeyDown);
      document.body.classList.remove("is-image-lightbox-open");
    };
  }, [onClose]);

  useEffect(() => {
    return () => {
      if (copyResetRef.current != null) {
        window.clearTimeout(copyResetRef.current);
      }
    };
  }, []);

  function handleWheel(event: React.WheelEvent<HTMLDivElement>) {
    if (event.deltaY === 0) {
      return;
    }
    const factor = event.ctrlKey || event.metaKey ? -0.02 : -0.0035;
    setScale((current) => {
      const next = clampScale(current + event.deltaY * factor);
      if (next === 1) {
        setPan({ x: 0, y: 0 });
      }
      return next;
    });
  }

  function handlePointerDown(event: React.PointerEvent<HTMLImageElement>) {
    if (event.button !== 0 || scale <= 1) {
      return;
    }
    event.preventDefault();
    const target = event.currentTarget;
    target.setPointerCapture?.(event.pointerId);
    dragStateRef.current = {
      pointerId: event.pointerId,
      startX: event.clientX,
      startY: event.clientY,
      startPan: { ...pan },
    };
    setDragging(true);
  }

  function handlePointerMove(event: React.PointerEvent<HTMLImageElement>) {
    const drag = dragStateRef.current;
    if (!drag || drag.pointerId !== event.pointerId) {
      return;
    }
    setPan({
      x: drag.startPan.x + (event.clientX - drag.startX),
      y: drag.startPan.y + (event.clientY - drag.startY),
    });
  }

  function endDrag(event: React.PointerEvent<HTMLImageElement>) {
    if (dragStateRef.current?.pointerId === event.pointerId) {
      dragStateRef.current = null;
      setDragging(false);
    }
  }

  function handleDoubleClick() {
    if (scale === 1) {
      setScale(2);
    } else {
      resetView();
    }
  }

  async function handleCopy() {
    if (copyStatus === "copying") {
      return;
    }
    setCopyStatus("copying");
    try {
      const response = await fetch(src);
      const blob = await response.blob();
      const pngBlob =
        blob.type === "image/png" ? blob : await convertBlobToPng(blob);
      if (typeof ClipboardItem === "undefined" || !navigator.clipboard?.write) {
        throw new Error("Clipboard image API unavailable");
      }
      await navigator.clipboard.write([
        new ClipboardItem({ "image/png": pngBlob }),
      ]);
      setCopyStatus("copied");
    } catch {
      setCopyStatus("error");
    } finally {
      if (copyResetRef.current != null) {
        window.clearTimeout(copyResetRef.current);
      }
      copyResetRef.current = window.setTimeout(() => {
        setCopyStatus("idle");
        copyResetRef.current = null;
      }, 1600);
    }
  }

  const imageCursor = scale > 1 ? (dragging ? "grabbing" : "grab") : "zoom-in";
  const copyLabel =
    copyStatus === "copied"
      ? "Copied"
      : copyStatus === "error"
        ? "Copy failed"
        : copyStatus === "copying"
          ? "Copying…"
          : "Copy";

  return createPortal(
    <div
      className="image-lightbox"
      role="dialog"
      aria-modal="true"
      aria-label={alt}
      onClick={onClose}
      onWheel={handleWheel}
    >
      <div
        className="image-lightbox-toolbar"
        onClick={(event) => event.stopPropagation()}
        onWheel={(event) => event.stopPropagation()}
      >
        <button
          type="button"
          className="image-lightbox-tool"
          aria-label="Zoom out"
          disabled={scale <= ZOOM_MIN}
          onClick={() => adjustScale(-0.25)}
        >
          −
        </button>
        <span className="image-lightbox-scale">{Math.round(scale * 100)}%</span>
        <button
          type="button"
          className="image-lightbox-tool"
          aria-label="Zoom in"
          disabled={scale >= ZOOM_MAX}
          onClick={() => adjustScale(0.25)}
        >
          +
        </button>
        <span className="image-lightbox-separator" />
        <button
          type="button"
          className="image-lightbox-tool"
          aria-label="Reset zoom"
          onClick={resetView}
        >
          Reset
        </button>
        <button
          type="button"
          className={`image-lightbox-tool image-lightbox-copy is-${copyStatus}`}
          aria-label="Copy image to clipboard"
          onClick={() => void handleCopy()}
        >
          {copyLabel}
        </button>
      </div>
      <button
        type="button"
        className="image-lightbox-close"
        aria-label="Close image preview"
        onClick={(event) => {
          event.stopPropagation();
          onClose();
        }}
      >
        ×
      </button>
      <div
        className="image-lightbox-stage"
        onClick={(event) => event.stopPropagation()}
        onDoubleClick={handleDoubleClick}
      >
        <img
          src={src}
          alt={alt}
          className="image-lightbox-image"
          draggable={false}
          style={{
            transform: `translate(${pan.x}px, ${pan.y}px) scale(${scale})`,
            cursor: imageCursor,
            transition: dragging ? "none" : "transform 90ms ease-out",
          }}
          onPointerDown={handlePointerDown}
          onPointerMove={handlePointerMove}
          onPointerUp={endDrag}
          onPointerCancel={endDrag}
        />
      </div>
    </div>,
    document.body,
  );
}

export function ZoomableImage({
  src,
  alt,
  className,
  onError,
  tabIndex = 0,
}: {
  src: string;
  alt: string;
  className?: string;
  onError?: React.ReactEventHandler<HTMLImageElement>;
  tabIndex?: number;
}) {
  const [zoomed, setZoomed] = useState(false);

  return (
    <>
      <img
        src={src}
        alt={alt}
        className={`${className ?? ""} image-zoom-trigger`.trim()}
        onError={onError}
        onClick={() => setZoomed(true)}
        role="button"
        tabIndex={tabIndex}
        onKeyDown={(event) => {
          if (event.key === "Enter" || event.key === " ") {
            event.preventDefault();
            setZoomed(true);
          }
        }}
      />
      {zoomed ? (
        <ImageLightbox src={src} alt={alt} onClose={() => setZoomed(false)} />
      ) : null}
    </>
  );
}

export function LocalImagePreview({
  path,
  label,
  className,
}: {
  path: string;
  label: string;
  className: string;
}) {
  const cached = touchLocalImageCache(path);
  const [objectUrl, setObjectUrl] = useState<string | null>(cached);
  const [error, setError] = useState<string | null>(null);

  useEffect(() => {
    const nextCached = touchLocalImageCache(path);
    if (nextCached) {
      setObjectUrl(nextCached);
      setError(null);
      return;
    }

    let cancelled = false;
    setObjectUrl(null);
    setError(null);

    void window.codexDesktop
      .readLocalImage(path)
      .then((result) => {
        if (cancelled) {
          return;
        }
        setObjectUrl(cacheLocalImage(path, result));
      })
      .catch((loadError: unknown) => {
        if (cancelled) {
          return;
        }
        setError(
          loadError instanceof Error ? loadError.message : String(loadError),
        );
      });

    return () => {
      cancelled = true;
    };
  }, [path]);

  if (error) {
    return (
      <div
        className={`${className} attachment-image-loading`}
        role="img"
        aria-label={error}
      />
    );
  }

  return objectUrl ? (
    <ZoomableImage src={objectUrl} alt={label} className={className} />
  ) : (
    <div
      className={`${className} attachment-image-loading`}
      role="img"
      aria-label={`Loading ${label}`}
    />
  );
}

function LocalImage({ path, label }: { path: string; label: string }) {
  return (
    <figure className="attachment-image-card">
      <LocalImagePreview
        path={path}
        label={label}
        className="attachment-image"
      />
      <figcaption>{label}</figcaption>
    </figure>
  );
}

export function ThinkingIndicator() {
  return (
    <div className="thinking-row" role="status" aria-live="polite">
      <div className="message-avatar agent thinking-avatar">
        <RobotIcon />
      </div>
      <div className="thinking-bubble">
        <span className="thinking-dot" />
        <span className="thinking-dot" />
        <span className="thinking-dot" />
        <span className="thinking-label">Thinking</span>
      </div>
    </div>
  );
}

export function ApprovalRequestsPanel({
  requests,
  onRespond,
}: ApprovalRequestsPanelProps) {
  if (requests.length === 0) {
    return null;
  }

  return (
    <section className="approval-request-strip" aria-label="Pending approvals">
      {requests.map((request) => (
        <article
          key={String(request.requestId)}
          className={`approval-request-card approval-request-${request.kind}`}
        >
          <div className="approval-request-icon">
            {approvalRequestIcon(request.kind)}
          </div>
          <div className="approval-request-main">
            <div className="approval-request-heading">
              <strong>{request.title}</strong>
              <span>{approvalRequestStatusLabel(request)}</span>
            </div>
            <p>{request.detail}</p>
            {request.reason ? (
              <p className="approval-request-reason">{request.reason}</p>
            ) : null}
            {request.metadata.length > 0 ? (
              <dl className="approval-request-metadata">
                {request.metadata.map((item) => (
                  <div key={`${item.label}:${item.value}`}>
                    <dt>{item.label}</dt>
                    <dd title={item.value}>{item.value}</dd>
                  </div>
                ))}
              </dl>
            ) : null}
            {request.error ? (
              <div className="approval-request-error" role="status">
                {request.error}
              </div>
            ) : null}
          </div>
          <div className="approval-request-actions">
            {request.availableDecisions.includes("accept") ? (
              <button
                type="button"
                className="approval-request-action primary"
                disabled={request.status === "submitting"}
                onClick={() => onRespond(request, "accept")}
              >
                {request.kind === "permissions" ? "Grant" : "Approve"}
              </button>
            ) : null}
            {request.availableDecisions.includes("acceptForSession") ? (
              <button
                type="button"
                className="approval-request-action"
                disabled={request.status === "submitting"}
                onClick={() => onRespond(request, "acceptForSession")}
              >
                Session
              </button>
            ) : null}
            {request.availableDecisions.includes("decline") ? (
              <button
                type="button"
                className="approval-request-action danger"
                disabled={request.status === "submitting"}
                onClick={() => onRespond(request, "decline")}
              >
                Deny
              </button>
            ) : null}
            {request.availableDecisions.includes("cancel") ? (
              <button
                type="button"
                className="approval-request-action"
                disabled={request.status === "submitting"}
                onClick={() => onRespond(request, "cancel")}
              >
                Cancel
              </button>
            ) : null}
          </div>
        </article>
      ))}
    </section>
  );
}

function approvalRequestIcon(kind: ApprovalRequest["kind"]) {
  switch (kind) {
    case "commandExecution":
      return <TerminalIcon />;
    case "fileChange":
      return <DocumentIcon />;
    case "permissions":
      return <GearIcon />;
  }
}

function approvalRequestStatusLabel(request: ApprovalRequest) {
  if (request.status === "submitting") {
    return "Submitting";
  }
  if (request.status === "failed") {
    return "Failed";
  }
  return "Awaiting approval";
}

export const MessageRow = memo(function MessageRow({
  entries,
  onOpenLocalFile,
  onOpenUserLink,
}: MessageRowProps) {
  const firstEntry = entries[0];
  const shouldUseSingleBubble =
    entries.length > 1 &&
    entries.every(
      (entry) => entry.kind === "message" && entry.role === "agent",
    );

  return (
    <article
      className={`message-row message-row-${firstEntry.role}`}
      data-conversation-row="message"
      data-conversation-role={firstEntry.role}
      data-conversation-entry-ids={entries.map((entry) => entry.id).join(" ")}
    >
      <div className={`message-avatar ${firstEntry.role}`}>
        {firstEntry.role === "user" ? <UserIcon /> : <RobotIcon />}
      </div>
      <div className="message-main">
        <div className="message-head">
          {firstEntry.author ? <strong>{firstEntry.author}</strong> : null}
          <span>{entries.at(-1)?.timestamp ?? firstEntry.timestamp}</span>
        </div>
        <div className="message-stack">
          {shouldUseSingleBubble ? (
            <div className="message-bubble message-bubble-combined">
              {entries.map((entry) => (
                <section key={entry.id} className="message-segment">
                  {renderMessageEntryContent(
                    entry,
                    onOpenLocalFile,
                    onOpenUserLink,
                  )}
                </section>
              ))}
            </div>
          ) : (
            entries.map((entry) => (
              <div
                key={entry.id}
                className={
                  entry.browserAnnotation
                    ? "browser-annotation-entry"
                    : "message-bubble"
                }
              >
                {renderMessageEntryContent(
                  entry,
                  onOpenLocalFile,
                  onOpenUserLink,
                )}
              </div>
            ))
          )}
        </div>
      </div>
    </article>
  );
}, areMessageRowPropsEqual);

function renderMessageEntryContent(
  entry: ConversationEntry,
  onOpenLocalFile?: (path: string) => void,
  onOpenUserLink?: OpenUserLink,
) {
  if (entry.browserAnnotation) {
    const annotation = entry.browserAnnotation;
    return (
      <section className="browser-annotation-audit">
        <div className="browser-annotation-audit-head">
          <div>
            <strong>Browser Annotation</strong>
            <span>{annotation.pageTitle || annotation.pageUrl}</span>
          </div>
          <button
            type="button"
            onClick={() => onOpenUserLink?.(annotation.pageUrl, "internal")}
          >
            Open in browser
          </button>
        </div>
        <a
          href={annotation.pageUrl}
          onClick={(event) => {
            event.preventDefault();
            onOpenUserLink?.(
              annotation.pageUrl,
              userLinkDispositionForActivation(event),
            );
          }}
        >
          {annotation.pageUrl}
        </a>
        <div className="browser-annotation-audit-selections">
          {annotation.selections.map((selection) => (
            <span key={selection.id} title={selection.selectorHint}>
              {selection.summary}
              {selection.role ? ` · ${selection.role}` : ""}
            </span>
          ))}
        </div>
        {annotation.comment ? <p>{annotation.comment}</p> : null}
        <footer>
          <span>Tab {annotation.browserTabId}</span>
          <span>Sent to {annotation.destinationThreadId}</span>
          <span className="success">Delivered</span>
        </footer>
      </section>
    );
  }
  return (
    <>
      <MarkdownContent
        text={entry.text}
        {...(onOpenLocalFile ? { onOpenLocalFile } : {})}
        {...(onOpenUserLink ? { onOpenUserLink } : {})}
      />
      <ConversationAttachments entry={entry} />
    </>
  );
}

export const EventRow = memo(function EventRow({ entry }: EventRowProps) {
  return (
    <article className="event-row">
      <div className="event-icon">
        <ShareIcon />
      </div>
      <div className="event-pill">
        <span>{entry.text}</span>
        <time>{entry.timestamp}</time>
      </div>
    </article>
  );
}, areEventRowPropsEqual);

export const ToolRow = memo(function ToolRow({
  entries,
  isOpen,
  onToggleOpen,
  selectedEntryId,
  onSelectEntry,
  onOpenUserLink,
}: ToolRowProps) {
  const firstEntry = entries[0];
  const isCommandTimeline = entries.every((entry) =>
    isCommandTimelineEntry(entry),
  );
  const hasSingleEntry = entries.length === 1;
  const statusSummary = summarizeToolStatuses(entries);
  const doneCount = statusSummary.doneCount;
  const summaryStatusClass = hasSingleEntry
    ? toolStatusClass(firstEntry.toolStatus)
    : statusSummary.statusClass;
  const toolCategory = firstEntry.toolCategory ?? "external";
  const icon = getToolIcon(toolCategory);

  if (entries.every((entry) => entry.interAgent)) {
    return (
      <InterAgentToolRow
        entries={entries}
        isOpen={isOpen}
        onToggleOpen={onToggleOpen}
        selectedEntryId={selectedEntryId}
        onSelectEntry={onSelectEntry}
        onOpenUserLink={onOpenUserLink}
        toolCategory={toolCategory}
        icon={icon}
        summaryStatusClass={summaryStatusClass}
        doneCount={doneCount}
      />
    );
  }

  return (
    <article
      className={`tool-row tool-row-${toolCategory}${isCommandTimeline ? " command-timeline-row" : ""}`}
      data-conversation-row="tool"
      data-tool-category={toolCategory}
      data-conversation-entry-ids={boundedToolEntryIds(entries, isOpen)}
      data-conversation-entry-count={entries.length}
    >
      <div className={`event-icon tool-icon tool-icon-${toolCategory}`}>
        {icon}
      </div>
      <details
        className={`tool-card tool-card-${toolCategory}${isCommandTimeline ? " command-timeline-card" : ""}`}
        open={isOpen}
        onToggle={(event) => {
          onToggleOpen?.(event.currentTarget.open);
        }}
      >
        <summary
          className={`tool-card-summary${isCommandTimeline ? " command-timeline-summary" : ""}`}
        >
          <div className="tool-card-copy">
            <strong>
              {hasSingleEntry
                ? (firstEntry.toolName ?? firstEntry.author)
                : `${entries.length} tool calls`}
            </strong>
            <span>
              {hasSingleEntry
                ? firstEntry.text
                : `${firstEntry.toolName ?? firstEntry.author} and ${entries.length - 1} more`}
              {hasSingleEntry && firstEntry.toolDetailsDeferred
                ? " • expand for full audit"
                : ""}
            </span>
          </div>
          <div className="tool-card-meta">
            <span className={`tool-status-badge ${summaryStatusClass}`}>
              {hasSingleEntry
                ? (firstEntry.toolStatus ?? "unknown")
                : `${doneCount}/${entries.length} done`}
            </span>
            <time>{entries.at(-1)?.timestamp ?? firstEntry.timestamp}</time>
          </div>
        </summary>
        {hasSingleEntry ? (
          isOpen && hasToolBody(firstEntry) ? (
            <div className="tool-card-body tool-card-item-body">
              <ToolEntryBody entry={firstEntry} />
            </div>
          ) : null
        ) : (
          <div className="tool-card-list">
            {entries.map((entry) => {
              const isSelected = selectedEntryId === entry.id;
              return (
                <section key={entry.id} className="tool-card-item">
                  <button
                    type="button"
                    className={`tool-card-item-head ${isSelected ? "selected" : ""}`}
                    onClick={() =>
                      onSelectEntry?.(isSelected ? null : entry.id)
                    }
                  >
                    <div className="tool-card-copy">
                      <strong>{entry.toolName ?? entry.author}</strong>
                      <span>{entry.text}</span>
                      {entry.toolDetailsDeferred ? (
                        <span className="tool-detail-hint">
                          Expand for full audit
                        </span>
                      ) : null}
                    </div>
                    <div className="tool-card-meta">
                      <span
                        className={`tool-status-badge ${toolStatusClass(entry.toolStatus)}`}
                      >
                        {entry.toolStatus ?? "unknown"}
                      </span>
                      <time>{entry.timestamp}</time>
                    </div>
                  </button>
                  {isSelected && hasToolBody(entry) ? (
                    <div className="tool-card-body tool-card-item-body">
                      <ToolEntryBody entry={entry} />
                    </div>
                  ) : null}
                </section>
              );
            })}
          </div>
        )}
      </details>
    </article>
  );
}, areToolRowPropsEqual);

function InterAgentToolRow({
  entries,
  isOpen,
  onToggleOpen,
  selectedEntryId,
  onSelectEntry,
  onOpenUserLink,
  toolCategory,
  icon,
  summaryStatusClass,
  doneCount,
}: ToolRowProps & {
  toolCategory: NonNullable<ConversationEntry["toolCategory"]>;
  icon: React.ReactNode;
  summaryStatusClass: string;
  doneCount: number;
}) {
  const firstEntry = entries[0];
  const hasSingleEntry = entries.length === 1;
  const firstPresentation = firstEntry.interAgent;
  const direction = firstPresentation?.direction ?? "event";
  const cardClassName = `tool-card tool-card-${toolCategory} inter-agent-card inter-agent-card-${direction}`;
  const rowClassName = `tool-row tool-row-${toolCategory} inter-agent-row inter-agent-row-${direction}`;
  const entryIds = boundedToolEntryIds(entries, isOpen);

  if (!hasSingleEntry) {
    const visibleEntries = isOpen
      ? entries
      : entries.slice(0, COLLAPSED_INTER_AGENT_MAX_ENTRIES);
    const collapsedContentBudgets = isOpen
      ? []
      : allocateCollapsedInterAgentBudgets(visibleEntries);
    return (
      <article
        className={rowClassName}
        data-conversation-row="tool"
        data-tool-category={toolCategory}
        data-conversation-entry-ids={entryIds}
        data-conversation-entry-count={entries.length}
      >
        <div className={`event-icon tool-icon tool-icon-${toolCategory}`}>
          {icon}
        </div>
        <div className={cardClassName} data-open={isOpen}>
          <button
            type="button"
            className="tool-card-summary inter-agent-summary inter-agent-disclosure"
            aria-expanded={isOpen}
            aria-label={`${entries.length} inter-agent updates`}
            onClick={() => onToggleOpen?.(!isOpen)}
          >
            <div className="inter-agent-main">
              <strong>{entries.length} inter-agent updates</strong>
              <span>
                {boundedInterAgentMetadata(
                  firstPresentation?.title ??
                    firstEntry.toolName ??
                    firstEntry.author,
                  isOpen,
                )}{" "}
                and {entries.length - 1} more
              </span>
            </div>
            <div className="tool-card-meta inter-agent-meta">
              <span className={`tool-status-badge ${summaryStatusClass}`}>
                {doneCount}/{entries.length} done
              </span>
              <time>{entries.at(-1)?.timestamp ?? firstEntry.timestamp}</time>
            </div>
          </button>
          <div
            className="tool-card-list inter-agent-list"
            onClick={(event) => {
              const target = event.target;
              if (
                !isOpen &&
                (!(target instanceof Element) ||
                  !target.closest(
                    "a, button, details, summary, input, select, textarea, [role='button']",
                  ))
              ) {
                onToggleOpen?.(true);
              }
            }}
          >
            {visibleEntries.map((entry, index) => {
              const isSelected = selectedEntryId === entry.id;
              const collapsedContentBudget =
                collapsedContentBudgets[index] ??
                COLLAPSED_INTER_AGENT_CONTENT_MAX_CHARS;
              return (
                <section key={entry.id} className="tool-card-item">
                  <button
                    type="button"
                    className={`tool-card-item-head inter-agent-list-item ${isSelected ? "selected" : ""}`}
                    tabIndex={isOpen ? 0 : -1}
                    onClick={() => {
                      if (!isOpen) {
                        onToggleOpen?.(true);
                        return;
                      }
                      onSelectEntry?.(isSelected ? null : entry.id);
                    }}
                  >
                    <InterAgentSummaryContent
                      entry={entry}
                      compact
                      isExpanded={isOpen}
                      maxCollapsedChars={collapsedContentBudget}
                    />
                    <div className="tool-card-meta inter-agent-meta">
                      <span
                        className={`tool-status-badge ${toolStatusClass(entry.toolStatus)}`}
                      >
                        {entry.interAgent?.status ??
                          entry.toolStatus ??
                          "unknown"}
                      </span>
                      <time>{entry.timestamp}</time>
                    </div>
                  </button>
                  <InterAgentOrderedContent
                    entry={entry}
                    className="inter-agent-list-content"
                    isExpanded={isOpen}
                    maxCollapsedChars={collapsedContentBudget}
                    onOpenUserLink={onOpenUserLink}
                  />
                  {isOpen && isSelected && hasToolBody(entry) ? (
                    <div className="tool-card-body tool-card-item-body inter-agent-audit">
                      <ToolEntryBody entry={entry} />
                    </div>
                  ) : null}
                </section>
              );
            })}
          </div>
        </div>
      </article>
    );
  }

  return (
    <article
      className={rowClassName}
      data-conversation-row="tool"
      data-tool-category={toolCategory}
      data-conversation-entry-ids={entryIds}
      data-conversation-entry-count={entries.length}
    >
      <div className={`event-icon tool-icon tool-icon-${toolCategory}`}>
        {icon}
      </div>
      <div className={cardClassName} data-open={isOpen}>
        <button
          type="button"
          className="tool-card-summary inter-agent-summary inter-agent-disclosure"
          aria-expanded={isOpen}
          aria-label={
            firstPresentation
              ? boundedInterAgentMetadata(firstPresentation.title, isOpen)
              : undefined
          }
          onClick={() => onToggleOpen?.(!isOpen)}
        >
          <InterAgentSummaryContent
            entry={firstEntry}
            isExpanded={isOpen}
            maxCollapsedChars={COLLAPSED_INTER_AGENT_CONTENT_MAX_CHARS}
          />
          <div className="tool-card-meta inter-agent-meta">
            <span className={`tool-status-badge ${summaryStatusClass}`}>
              {firstPresentation?.status ?? firstEntry.toolStatus ?? "unknown"}
            </span>
            <time>{entries.at(-1)?.timestamp ?? firstEntry.timestamp}</time>
          </div>
        </button>
        <div
          onClick={(event) => {
            const target = event.target;
            if (
              !isOpen &&
              (!(target instanceof Element) ||
                !target.closest(
                  "a, button, details, summary, input, select, textarea, [role='button']",
                ))
            ) {
              onToggleOpen?.(true);
            }
          }}
        >
          <InterAgentOrderedContent
            entry={firstEntry}
            className="inter-agent-single-content"
            isExpanded={isOpen}
            maxCollapsedChars={COLLAPSED_INTER_AGENT_CONTENT_MAX_CHARS}
            onOpenUserLink={onOpenUserLink}
          />
        </div>
        {isOpen && hasToolBody(firstEntry) ? (
          <div className="tool-card-body tool-card-item-body inter-agent-audit">
            <ToolEntryBody entry={firstEntry} />
          </div>
        ) : null}
      </div>
    </article>
  );
}

function InterAgentSummaryContent({
  entry,
  compact = false,
  isExpanded = false,
  maxCollapsedChars = COLLAPSED_INTER_AGENT_CONTENT_MAX_CHARS,
}: {
  entry: ConversationEntry;
  compact?: boolean;
  isExpanded?: boolean;
  maxCollapsedChars?: number;
}) {
  const presentation = entry.interAgent;
  if (!presentation) {
    return (
      <div className="inter-agent-main">
        <strong>
          {boundedInterAgentMetadata(
            entry.toolName ?? entry.author,
            isExpanded,
          )}
        </strong>
        <span>
          {interAgentContentText(entry.text, isExpanded, maxCollapsedChars)}
        </span>
      </div>
    );
  }
  const hasTypedContent = (presentation.contentParts?.length ?? 0) > 0;
  const body = hasTypedContent ? "" : (presentation.body ?? entry.text);
  const visibleBody = interAgentContentText(
    body,
    isExpanded,
    maxCollapsedChars,
  ).trim();
  return (
    <div className={`inter-agent-main${compact ? " compact" : ""}`}>
      <div className="inter-agent-route">
        {renderInterAgentRoute(presentation, isExpanded)}
      </div>
      <strong>
        {boundedInterAgentMetadata(presentation.title, isExpanded)}
      </strong>
      {visibleBody ? (
        <span className="inter-agent-body">{visibleBody}</span>
      ) : null}
      {entry.toolDetailsDeferred ? (
        <span className="tool-detail-hint">Expand for full audit</span>
      ) : null}
      {presentation.chips && presentation.chips.length > 0 ? (
        <div className="inter-agent-chips">
          {(isExpanded
            ? presentation.chips
            : presentation.chips.slice(0, COLLAPSED_INTER_AGENT_MAX_CHIPS)
          ).map((chip, index) => (
            <span key={`${chip}:${index}`} className="inter-agent-chip">
              {boundedInterAgentMetadata(chip, isExpanded)}
            </span>
          ))}
        </div>
      ) : null}
    </div>
  );
}

function InterAgentOrderedContent({
  entry,
  className,
  isExpanded,
  maxCollapsedChars = COLLAPSED_INTER_AGENT_CONTENT_MAX_CHARS,
  onOpenUserLink,
}: {
  entry: ConversationEntry;
  className?: string;
  isExpanded: boolean;
  maxCollapsedChars?: number;
  onOpenUserLink?: OpenUserLink;
}) {
  const parts = visibleInterAgentContentParts(
    entry.interAgent?.contentParts ?? [],
    isExpanded,
    maxCollapsedChars,
  );
  if (parts.length === 0) {
    return null;
  }
  const isSending =
    entry.interAgent?.status === "sending" || entry.toolStatus === "inProgress";
  return (
    <div
      className={`inter-agent-content${className ? ` ${className}` : ""}`}
      aria-label="Follow-up content"
    >
      {parts.map((part, index) =>
        part.type === "text" ? (
          <div
            key={`${entry.id}:text:${index}`}
            className="inter-agent-content-text"
          >
            <MarkdownContent
              text={part.text}
              linkTabIndex={isExpanded ? 0 : -1}
              onOpenUserLink={onOpenUserLink}
            />
          </div>
        ) : (
          <InterAgentImagePart
            key={`${entry.id}:image:${index}`}
            imageUrl={part.imageUrl}
            isSending={isSending}
            tabIndex={isExpanded ? 0 : -1}
            deferred={!isExpanded}
          />
        ),
      )}
    </div>
  );
}

const COLLAPSED_INTER_AGENT_CONTENT_MAX_CHARS = 4_000;
const COLLAPSED_INTER_AGENT_MAX_PARTS = 32;
const COLLAPSED_INTER_AGENT_MAX_ENTRIES = 8;
const COLLAPSED_INTER_AGENT_MAX_CHIPS = 8;
const COLLAPSED_INTER_AGENT_IMAGE_BUDGET = 128;
const COLLAPSED_INTER_AGENT_METADATA_MAX_CHARS = 240;

function interAgentContentText(
  text: string,
  isExpanded: boolean,
  maxCollapsedChars: number,
) {
  if (isExpanded || text.length <= maxCollapsedChars) {
    return text;
  }
  return `${text.slice(0, maxCollapsedChars)}\n\n[Expand to view full content]`;
}

function boundedInterAgentMetadata(text: string, isExpanded: boolean) {
  return isExpanded
    ? text
    : text.slice(0, COLLAPSED_INTER_AGENT_METADATA_MAX_CHARS);
}

function boundedToolEntryIds(
  entries: ConversationEntry[],
  isExpanded: boolean,
) {
  const visibleEntries = isExpanded
    ? entries
    : entries.slice(0, COLLAPSED_INTER_AGENT_MAX_ENTRIES);
  return visibleEntries
    .map((entry) => boundedInterAgentMetadata(entry.id, isExpanded))
    .join(" ");
}

function allocateCollapsedInterAgentBudgets(entries: ConversationEntry[]) {
  if (entries.length === 0) {
    return [];
  }
  const baseBudget = Math.floor(
    COLLAPSED_INTER_AGENT_CONTENT_MAX_CHARS / entries.length,
  );
  let remainder =
    COLLAPSED_INTER_AGENT_CONTENT_MAX_CHARS - baseBudget * entries.length;
  return entries.map(() => {
    const budget = baseBudget + (remainder > 0 ? 1 : 0);
    remainder = Math.max(0, remainder - 1);
    return budget;
  });
}

function visibleInterAgentContentParts(
  parts: NonNullable<ConversationEntry["interAgent"]>["contentParts"],
  isExpanded: boolean,
  maxCollapsedChars: number,
) {
  if (isExpanded) {
    return parts ?? [];
  }
  const visibleParts: NonNullable<typeof parts> = [];
  let remaining = maxCollapsedChars;
  for (
    let index = 0;
    index < (parts?.length ?? 0) &&
    index < COLLAPSED_INTER_AGENT_MAX_PARTS &&
    remaining > 0;
    index += 1
  ) {
    const part = parts![index];
    if (part.type === "text") {
      const text = part.text.slice(0, remaining);
      visibleParts.push({ ...part, text });
      remaining -= text.length;
      continue;
    }
    visibleParts.push(part);
    remaining -= COLLAPSED_INTER_AGENT_IMAGE_BUDGET;
  }
  return visibleParts;
}

function InterAgentImagePart({
  imageUrl,
  isSending,
  tabIndex,
  deferred = false,
}: {
  imageUrl: string | null;
  isSending: boolean;
  tabIndex: number;
  deferred?: boolean;
}) {
  const [unavailable, setUnavailable] = useState(false);
  if (deferred) {
    return (
      <div className="inter-agent-image-placeholder" role="status">
        Image attachment · expand to view
      </div>
    );
  }
  const supportedImageUrl =
    imageUrl && /^data:image\/[^;,]+;base64,/i.test(imageUrl) ? imageUrl : null;
  if (!supportedImageUrl || unavailable) {
    return (
      <div className="inter-agent-image-placeholder" role="status">
        {isSending && !imageUrl ? "Sending image" : "Image unavailable"}
      </div>
    );
  }
  return (
    <figure
      className="inter-agent-image-card"
      onClick={(event) => {
        event.preventDefault();
        event.stopPropagation();
      }}
      onKeyDown={(event) => event.stopPropagation()}
    >
      <ZoomableImage
        src={supportedImageUrl}
        alt="Follow-up image"
        className="inter-agent-image"
        onError={() => setUnavailable(true)}
        tabIndex={tabIndex}
      />
    </figure>
  );
}

function renderInterAgentRoute(
  presentation: NonNullable<ConversationEntry["interAgent"]>,
  isExpanded: boolean,
) {
  const targetPathSource =
    presentation.targetPaths.length > 0
      ? presentation.targetPaths
      : [presentation.primaryPath];
  const targetPaths = isExpanded
    ? targetPathSource
    : targetPathSource.slice(0, COLLAPSED_INTER_AGENT_MAX_CHIPS);
  if (presentation.direction === "outgoing") {
    return (
      <>
        <span className="inter-agent-self">You</span>
        <span className="inter-agent-route-arrow">-&gt;</span>
        {targetPaths.map((path) => (
          <InterAgentPathChip key={path} path={path} isExpanded={isExpanded} />
        ))}
      </>
    );
  }
  if (presentation.direction === "incoming") {
    return (
      <>
        <InterAgentPathChip
          path={presentation.primaryPath}
          isExpanded={isExpanded}
        />
        <span className="inter-agent-route-arrow">-&gt;</span>
        <span className="inter-agent-self">You</span>
      </>
    );
  }
  return (
    <>
      <InterAgentPathChip
        path={presentation.primaryPath}
        isExpanded={isExpanded}
      />
      <span className="inter-agent-route-arrow">-&gt;</span>
      {targetPaths.map((path) => (
        <InterAgentPathChip key={path} path={path} isExpanded={isExpanded} />
      ))}
    </>
  );
}

function InterAgentPathChip({
  path,
  isExpanded,
}: {
  path: string;
  isExpanded: boolean;
}) {
  const visiblePath = boundedInterAgentMetadata(path, isExpanded);
  const label = formatAgentMention(visiblePath);
  return (
    <span className="inter-agent-path-chip" title={visiblePath}>
      {label}
    </span>
  );
}

function formatAgentMention(path: string) {
  const value = path.trim() || "unknown";
  return value.startsWith("@") ? value : `@${value}`;
}

export const ArtifactRow = memo(function ArtifactRow({
  entry,
  onOpenUserLink,
}: ArtifactRowProps) {
  const artifact = entry.artifact;
  const source = artifact?.source;
  const mimeType = normalizeArtifactMimeType(
    source?.mimeType ?? artifact?.mimeType,
  );
  const title = artifact?.title?.trim() || "Artifact";
  const content =
    source?.type === "inline"
      ? source.content
      : (source?.fallbackContent ?? artifact?.content ?? "");
  const artifactUrl = source?.type === "url" ? source.url : null;
  const isRenderable = isRenderableArtifactMimeType(mimeType);
  const isMarkdown = isMarkdownArtifactMimeType(mimeType);
  const [mode, setMode] = useState<"preview" | "source">(() =>
    artifactUrl ? "source" : isRenderable || isMarkdown ? "preview" : "source",
  );
  const displaySource = truncateArtifactSource(content);
  const sourceIsTruncated =
    content.length > ARTIFACT_DISPLAY_SOURCE_MAX_CHARS ||
    artifact?.truncated === true;

  const copySource = async () => {
    if (!navigator.clipboard) {
      return;
    }
    await navigator.clipboard.writeText(content);
  };

  const openSource = () => {
    const blob = new Blob([content], { type: "text/plain;charset=utf-8" });
    const objectUrl = URL.createObjectURL(blob);
    window.open(objectUrl, "_blank", "noopener,noreferrer");
    window.setTimeout(() => URL.revokeObjectURL(objectUrl), 30_000);
  };

  return (
    <article className="artifact-row">
      <div className="event-icon artifact-icon">
        <CodeIcon />
      </div>
      <section className="artifact-card" aria-label={title}>
        <div className="artifact-card-head">
          <div className="artifact-card-copy">
            <strong>{title}</strong>
            <span>{mimeType}</span>
            {artifactUrl ? (
              <a
                href={artifactUrl}
                onClick={(event) => {
                  event.preventDefault();
                  onOpenUserLink?.(
                    artifactUrl,
                    userLinkDispositionForTarget(
                      artifactUrl,
                      userLinkDispositionForActivation(event),
                    ),
                  );
                }}
                onAuxClick={(event) => {
                  if (event.button !== 1) {
                    return;
                  }
                  event.preventDefault();
                  onOpenUserLink?.(artifactUrl, "external");
                }}
              >
                {artifactUrl}
              </a>
            ) : null}
          </div>
          <div className="artifact-actions">
            {artifactUrl ? null : (
              <div
                className="artifact-mode-control"
                role="tablist"
                aria-label="Artifact view"
              >
                <button
                  type="button"
                  className={mode === "preview" ? "selected" : ""}
                  onClick={() => setMode("preview")}
                  disabled={!isRenderable && !isMarkdown}
                  aria-selected={mode === "preview"}
                >
                  Preview
                </button>
                <button
                  type="button"
                  className={mode === "source" ? "selected" : ""}
                  onClick={() => setMode("source")}
                  aria-selected={mode === "source"}
                >
                  Source
                </button>
              </div>
            )}
            {artifactUrl ? (
              <button
                type="button"
                className="artifact-action"
                onClick={() =>
                  onOpenUserLink?.(
                    artifactUrl,
                    userLinkDispositionForTarget(artifactUrl, "internal"),
                  )
                }
              >
                Open
              </button>
            ) : null}
            <button
              type="button"
              className="artifact-action"
              onClick={() => void copySource()}
            >
              Copy
            </button>
            <button
              type="button"
              className="artifact-action icon-only"
              onClick={openSource}
              title="Open source"
            >
              <OpenIcon />
            </button>
          </div>
        </div>
        <div className="artifact-card-body">
          {artifactUrl ? (
            <ArtifactUrlSource
              url={artifactUrl}
              fallbackContent={content}
              mimeType={mimeType}
            />
          ) : mode === "preview" ? (
            <ArtifactPreview
              content={displaySource}
              mimeType={mimeType}
              isMarkdown={isMarkdown}
              onOpenUserLink={onOpenUserLink}
            />
          ) : (
            <ArtifactSource
              content={displaySource}
              mimeType={mimeType}
              truncated={sourceIsTruncated}
            />
          )}
        </div>
        {!artifactUrl && !isRenderable && !isMarkdown ? (
          <div className="artifact-fallback">
            <DocumentIcon />
            <span>
              {UNSUPPORTED_ARTIFACT_MIME_TYPES.has(mimeType)
                ? "Preview unavailable for this artifact type."
                : "Unsupported artifact type."}
            </span>
          </div>
        ) : null}
      </section>
    </article>
  );
}, areArtifactRowPropsEqual);

function ArtifactPreview({
  content,
  mimeType,
  isMarkdown,
  onOpenUserLink,
}: {
  content: string;
  mimeType: string;
  isMarkdown: boolean;
  onOpenUserLink?: OpenUserLink;
}) {
  if (isMarkdown) {
    return (
      <div className="artifact-markdown-preview">
        <MarkdownContent text={content} onOpenUserLink={onOpenUserLink} />
      </div>
    );
  }

  if (!isRenderableArtifactMimeType(mimeType)) {
    return (
      <ArtifactSource content={content} mimeType={mimeType} truncated={false} />
    );
  }

  return (
    <iframe
      className="artifact-preview-frame"
      sandbox="allow-scripts"
      referrerPolicy="no-referrer"
      srcDoc={buildArtifactSrcDoc(content, mimeType)}
      title="Artifact preview"
    />
  );
}

function ArtifactSource({
  content,
  mimeType,
  truncated,
}: {
  content: string;
  mimeType: string;
  truncated: boolean;
}) {
  return (
    <div className="artifact-source">
      <pre>
        <code>{content}</code>
      </pre>
      {truncated ? <span>{mimeType} source preview truncated.</span> : null}
    </div>
  );
}

function ArtifactUrlSource({
  url,
  fallbackContent,
  mimeType,
}: {
  url: string;
  fallbackContent: string;
  mimeType: string;
}) {
  return (
    <div className="artifact-source artifact-url-source">
      <pre>
        <code>{url}</code>
      </pre>
      {fallbackContent && fallbackContent !== url ? (
        <>
          <span>{mimeType} fallback content</span>
          <pre>
            <code>{fallbackContent}</code>
          </pre>
        </>
      ) : null}
    </div>
  );
}

function isRenderableArtifactMimeType(mimeType: string) {
  return ARTIFACT_PREVIEW_MIME_TYPES.has(normalizeArtifactMimeType(mimeType));
}

function isMarkdownArtifactMimeType(mimeType: string) {
  return MARKDOWN_ARTIFACT_MIME_TYPES.has(normalizeArtifactMimeType(mimeType));
}

function normalizeArtifactMimeType(mimeType: string | null | undefined) {
  return (
    mimeType?.split(";")[0]?.trim().toLowerCase() || "application/octet-stream"
  );
}

function truncateArtifactSource(content: string) {
  return content.length > ARTIFACT_DISPLAY_SOURCE_MAX_CHARS
    ? `${content.slice(0, ARTIFACT_DISPLAY_SOURCE_MAX_CHARS)}\n\n[truncated]`
    : content;
}

function buildArtifactSrcDoc(content: string, mimeType: string) {
  const normalizedMimeType = normalizeArtifactMimeType(mimeType);
  const scriptSrc =
    normalizedMimeType === "text/html" ? "'unsafe-inline'" : "'none'";
  const csp = `default-src 'none'; img-src data:; media-src data:; font-src data:; style-src 'unsafe-inline'; script-src ${scriptSrc}; base-uri 'none'; form-action 'none'`;
  const body =
    normalizedMimeType === "image/svg+xml"
      ? `<main class="artifact-svg-host">${content}</main>`
      : content;
  return `<!doctype html><html><head><meta charset="utf-8"><meta http-equiv="Content-Security-Policy" content="${escapeHtmlAttribute(csp)}"><style>html,body{margin:0;min-height:100%;background:#fff;color:#1c1917;font-family:-apple-system,BlinkMacSystemFont,"Segoe UI",sans-serif}body{padding:16px;box-sizing:border-box}.artifact-svg-host{display:grid;place-items:center;min-height:220px}.artifact-svg-host svg{max-width:100%;height:auto}</style></head><body>${body}</body></html>`;
}

function escapeHtmlAttribute(value: string) {
  return value.replace(/&/g, "&amp;").replace(/"/g, "&quot;");
}

function hasToolBody(entry: ConversationEntry) {
  return Boolean(
    entry.toolDetails ||
      entry.toolDetailsFactory ||
      entry.toolOutput ||
      entry.pollEventProgress ||
      entry.attachments.length > 0,
  );
}

function ToolEntryBody({ entry }: { entry: ConversationEntry }) {
  const details = useMemo(
    () => entry.toolDetailsFactory?.() ?? entry.toolDetails,
    [entry],
  );
  if (entry.initializationToolsJson) {
    return (
      <InitializationToolsJson
        json={entry.initializationToolsJson}
        fallbackText={details ?? entry.initializationToolsJson}
      />
    );
  }
  return (
    <>
      {entry.pollEventProgress ? (
        <PollEventProgress progress={entry.pollEventProgress} />
      ) : null}
      {details ? <pre>{details}</pre> : null}
      <ConversationAttachments entry={entry} />
      {entry.toolOutput ? (
        <details
          className={toolOutputClassName(entry.toolOutput)}
          open={entry.toolOutput.terminalEmulated ? true : undefined}
        >
          <summary>{entry.toolOutput.label}</summary>
          {entry.toolOutput.terminalEmulated && !entry.toolOutput.isEmpty ? (
            <TerminalOutputPreview text={entry.toolOutput.text} />
          ) : (
            <pre>{entry.toolOutput.text}</pre>
          )}
        </details>
      ) : null}
    </>
  );
}

function ConversationAttachments({ entry }: { entry: ConversationEntry }) {
  if (entry.attachments.length === 0) {
    return null;
  }
  return (
    <div className="message-attachments">
      {entry.attachments.map((attachment) => {
        const key = `${entry.id}:${attachment.kind}:${attachment.label}`;
        if (attachment.kind === "image" && attachment.url) {
          return (
            <figure key={key} className="attachment-image-card">
              <ZoomableImage
                src={attachment.url}
                alt={attachment.label}
                className="attachment-image"
              />
              <figcaption>{attachment.label}</figcaption>
            </figure>
          );
        }
        if (attachment.kind === "image" && attachment.path) {
          return (
            <LocalImage
              key={key}
              path={attachment.path}
              label={attachment.label}
            />
          );
        }
        return (
          <span key={key} className="attachment-chip">
            <DocumentIcon />
            <span>{attachment.label}</span>
          </span>
        );
      })}
    </div>
  );
}

type JsonValue =
  | null
  | boolean
  | number
  | string
  | JsonValue[]
  | { [key: string]: JsonValue };

type InitializationToolsJsonProps = {
  json: string;
  fallbackText: string;
  defaultExpandedTools?: number[];
  defaultCollapsedNodes?: string[];
};

export function InitializationToolsJson({
  json,
  fallbackText,
  defaultExpandedTools = [],
  defaultCollapsedNodes = [],
}: InitializationToolsJsonProps) {
  const tools = useMemo(() => parseInitializationTools(json), [json]);
  const [expandedTools, setExpandedTools] = useState(
    () => new Set(defaultExpandedTools),
  );

  if (!tools) {
    return <pre>{fallbackText}</pre>;
  }

  return (
    <div
      className="initialization-tools"
      aria-label={`${tools.length} initialization tools`}
    >
      {tools.map(({ value: tool, raw }, index) => {
        const expanded = expandedTools.has(index);
        const summary = summarizeInitializationTool(tool, index);
        return (
          <section className="initialization-tool" key={index}>
            <button
              type="button"
              className="initialization-tool-summary"
              aria-expanded={expanded}
              onClick={() => {
                setExpandedTools((current) => {
                  const next = new Set(current);
                  if (next.has(index)) {
                    next.delete(index);
                  } else {
                    next.add(index);
                  }
                  return next;
                });
              }}
            >
              <span className="initialization-tool-chevron" aria-hidden="true">
                ›
              </span>
              <span className="initialization-tool-title">
                <strong>{summary.name}</strong>
                <span>{summary.type}</span>
              </span>
              {summary.description ? (
                <span className="initialization-tool-description">
                  {summary.description}
                </span>
              ) : null}
            </button>
            {expanded ? (
              <div className="initialization-tool-json">
                <JsonTree
                  value={tool}
                  path={`tool-${index}`}
                  defaultCollapsedNodes={defaultCollapsedNodes}
                />
                <details className="initialization-tool-raw">
                  <summary>Exact raw JSON</summary>
                  <pre>{raw}</pre>
                </details>
              </div>
            ) : null}
          </section>
        );
      })}
    </div>
  );
}

function parseInitializationTools(
  json: string,
): Array<{ value: JsonValue; raw: string }> | null {
  try {
    const value: unknown = JSON.parse(json);
    if (!Array.isArray(value)) {
      return null;
    }
    const rawElements = scanTopLevelJsonArrayElements(json);
    if (!rawElements || rawElements.length !== value.length) {
      return null;
    }
    return (value as JsonValue[]).map((element, index) => ({
      value: element,
      raw: rawElements[index]!,
    }));
  } catch {
    return null;
  }
}

export function scanTopLevelJsonArrayElements(json: string): string[] | null {
  let cursor = 0;
  const skipWhitespace = () => {
    while (cursor < json.length && /\s/.test(json[cursor]!)) {
      cursor += 1;
    }
  };

  skipWhitespace();
  if (json[cursor] !== "[") {
    return null;
  }
  cursor += 1;
  skipWhitespace();
  if (json[cursor] === "]") {
    cursor += 1;
    skipWhitespace();
    return cursor === json.length ? [] : null;
  }

  const elements: string[] = [];
  while (cursor < json.length) {
    skipWhitespace();
    const start = cursor;
    let inString = false;
    let escaped = false;
    const stack: string[] = [];

    for (; cursor < json.length; cursor += 1) {
      const character = json[cursor]!;
      if (inString) {
        if (escaped) {
          escaped = false;
        } else if (character === "\\") {
          escaped = true;
        } else if (character === '"') {
          inString = false;
        }
        continue;
      }
      if (character === '"') {
        inString = true;
        continue;
      }
      if (character === "{" || character === "[") {
        stack.push(character);
        continue;
      }
      if (character === "}" || character === "]") {
        if (stack.length > 0) {
          const opener = stack.pop();
          if (
            (character === "}" && opener !== "{") ||
            (character === "]" && opener !== "[")
          ) {
            return null;
          }
          continue;
        }
        if (character !== "]") {
          return null;
        }
      }
      if (stack.length === 0 && (character === "," || character === "]")) {
        const raw = json.slice(start, cursor).trimEnd();
        if (!raw) {
          return null;
        }
        elements.push(raw);
        if (character === ",") {
          cursor += 1;
          break;
        }
        cursor += 1;
        skipWhitespace();
        return cursor === json.length ? elements : null;
      }
    }
    if (inString || stack.length > 0 || cursor >= json.length) {
      return null;
    }
  }
  return null;
}

function summarizeInitializationTool(tool: JsonValue, index: number) {
  if (!tool || Array.isArray(tool) || typeof tool !== "object") {
    return {
      name: `Tool ${index + 1}`,
      type: jsonValueType(tool),
      description: null,
    };
  }
  const functionSpec =
    isJsonObject(tool.function) ? tool.function : undefined;
  return {
    name:
      stringJsonValue(functionSpec?.name) ??
      stringJsonValue(tool.name) ??
      `Tool ${index + 1}`,
    type: stringJsonValue(tool.type) ?? "tool",
    description: shortenDescription(
      stringJsonValue(functionSpec?.description) ??
        stringJsonValue(tool.description),
    ),
  };
}

function isJsonObject(
  value: JsonValue | undefined,
): value is { [key: string]: JsonValue } {
  return Boolean(value) && typeof value === "object" && !Array.isArray(value);
}

function stringJsonValue(value: JsonValue | undefined) {
  return typeof value === "string" ? value : null;
}

function shortenDescription(value: string | null) {
  if (!value) {
    return null;
  }
  const normalized = value.replace(/\s+/g, " ").trim();
  return normalized.length > 120
    ? `${normalized.slice(0, 117)}…`
    : normalized;
}

function jsonValueType(value: JsonValue) {
  if (value === null) return "null";
  if (Array.isArray(value)) return "array";
  return typeof value;
}

function JsonTree({
  value,
  path,
  defaultCollapsedNodes,
}: {
  value: JsonValue;
  path: string;
  defaultCollapsedNodes: string[];
}) {
  if (value === null) {
    return <span className="json-token json-null">null</span>;
  }
  if (typeof value === "string") {
    return <span className="json-token json-string">{JSON.stringify(value)}</span>;
  }
  if (typeof value === "number") {
    return <span className="json-token json-number">{String(value)}</span>;
  }
  if (typeof value === "boolean") {
    return <span className="json-token json-boolean">{String(value)}</span>;
  }
  return (
    <JsonCollection
      value={value}
      path={path}
      defaultCollapsed={defaultCollapsedNodes.includes(path)}
      defaultCollapsedNodes={defaultCollapsedNodes}
    />
  );
}

function JsonCollection({
  value,
  path,
  defaultCollapsed,
  defaultCollapsedNodes,
}: {
  value: JsonValue[] | { [key: string]: JsonValue };
  path: string;
  defaultCollapsed: boolean;
  defaultCollapsedNodes: string[];
}) {
  const [expanded, setExpanded] = useState(!defaultCollapsed);
  const entries = Array.isArray(value)
    ? value.map((child, index) => [String(index), child] as const)
    : Object.entries(value);
  const open = Array.isArray(value) ? "[" : "{";
  const close = Array.isArray(value) ? "]" : "}";

  return (
    <span className="json-collection">
      <button
        type="button"
        className="json-disclosure"
        aria-expanded={expanded}
        onClick={() => setExpanded((current) => !current)}
      >
        <span aria-hidden="true">{expanded ? "▾" : "▸"}</span>
        <span>{open}</span>
        {!expanded ? (
          <span className="json-collapsed-count">
            {entries.length} {entries.length === 1 ? "item" : "items"}
          </span>
        ) : null}
      </button>
      {expanded ? (
        <>
          <span className="json-children">
            {entries.map(([key, child], index) => {
              const childPath = `${path}.${key}`;
              return (
                <span className="json-line" key={key}>
                  {!Array.isArray(value) ? (
                    <>
                      <span className="json-token json-key">
                        {JSON.stringify(key)}
                      </span>
                      <span>: </span>
                    </>
                  ) : null}
                  <JsonTree
                    value={child}
                    path={childPath}
                    defaultCollapsedNodes={defaultCollapsedNodes}
                  />
                  {index < entries.length - 1 ? <span>,</span> : null}
                </span>
              );
            })}
          </span>
          <span>{close}</span>
        </>
      ) : (
        <span>{close}</span>
      )}
    </span>
  );
}

type TerminalOutputPreviewWritePlan =
  | { kind: "append"; text: string }
  | { kind: "reset"; text: string }
  | { kind: "noop" };

export const TERMINAL_OUTPUT_PREVIEW_RESET_SEQUENCE = "\x1b[3J\x1b[H\x1b[2J";

export function planTerminalOutputPreviewWrite(
  previousText: string,
  nextText: string,
): TerminalOutputPreviewWritePlan {
  if (nextText === previousText) {
    return { kind: "noop" };
  }
  if (nextText.startsWith(previousText)) {
    return { kind: "append", text: nextText.slice(previousText.length) };
  }
  return { kind: "reset", text: nextText };
}

function TerminalOutputPreview({ text }: { text: string }) {
  const containerRef = useRef<HTMLDivElement | null>(null);
  const terminalRef = useRef<{
    dispose: () => void;
    write: (value: string) => void;
  } | null>(null);
  const fitAddonRef = useRef<{ fit: () => void } | null>(null);
  const latestTextRef = useRef(text);
  const writtenTextRef = useRef("");
  const plainTextFallbackRef = useRef(false);

  useEffect(() => {
    latestTextRef.current = text;

    if (plainTextFallbackRef.current) {
      const container = containerRef.current;
      if (container) {
        container.textContent = text;
      }
      writtenTextRef.current = text;
      return;
    }

    const terminal = terminalRef.current;
    if (!terminal) {
      return;
    }

    const plan = planTerminalOutputPreviewWrite(writtenTextRef.current, text);
    if (plan.kind === "noop") {
      return;
    }

    if (plan.kind === "reset") {
      terminal.write(`${TERMINAL_OUTPUT_PREVIEW_RESET_SEQUENCE}${plan.text}`);
    } else {
      terminal.write(plan.text);
    }
    writtenTextRef.current = text;
  }, [text]);

  useEffect(() => {
    const container = containerRef.current;
    if (!container) {
      return undefined;
    }

    let disposed = false;
    let resizeObserver: ResizeObserver | null = null;

    void Promise.all([import("@xterm/xterm"), import("@xterm/addon-fit")])
      .then(([{ Terminal }, { FitAddon }]) => {
        if (disposed) {
          return;
        }
        const nextTerminal = new Terminal({
          allowProposedApi: false,
          convertEol: false,
          cursorBlink: false,
          cursorStyle: "block",
          disableStdin: true,
          fontFamily:
            '"SFMono-Regular", "Consolas", "Liberation Mono", monospace',
          fontSize: 12,
          lineHeight: 1.45,
          scrollback: 10_000,
          theme: {
            background: "#111827",
            foreground: "#e7e5e4",
            cursor: "#111827",
            cursorAccent: "#111827",
            selectionBackground: "#0f766e66",
          },
        });
        const nextFitAddon = new FitAddon();
        nextTerminal.loadAddon(nextFitAddon);
        nextTerminal.open(container);
        terminalRef.current = nextTerminal;
        fitAddonRef.current = nextFitAddon;
        const fit = () => {
          try {
            fitAddonRef.current?.fit();
          } catch {
            // Hidden or not-yet-laid-out details cannot be fitted until visible.
          }
        };
        fit();
        const initialText = latestTextRef.current;
        nextTerminal.write(initialText);
        writtenTextRef.current = initialText;
        resizeObserver = new ResizeObserver(fit);
        resizeObserver.observe(container);
        queueMicrotask(fit);
      })
      .catch(() => {
        if (!disposed) {
          plainTextFallbackRef.current = true;
          const latestText = latestTextRef.current;
          container.textContent = latestText;
          writtenTextRef.current = latestText;
        }
      });

    return () => {
      disposed = true;
      resizeObserver?.disconnect();
      terminalRef.current?.dispose();
      terminalRef.current = null;
      fitAddonRef.current = null;
      plainTextFallbackRef.current = false;
      writtenTextRef.current = "";
    };
  }, []);

  return (
    <div
      ref={containerRef}
      className="tool-terminal-output-preview"
      aria-label="Terminal-rendered command output"
    />
  );
}

function toolOutputClassName(
  toolOutput: NonNullable<ConversationEntry["toolOutput"]>,
) {
  return toolOutput.isEmpty
    ? "tool-output-block tool-output-block-empty"
    : "tool-output-block";
}

function PollEventProgress({
  progress,
}: {
  progress: NonNullable<ConversationEntry["pollEventProgress"]>;
}) {
  const [nowMs, setNowMs] = useState(() => Date.now());

  useEffect(() => {
    setNowMs(Date.now());
    const timer = window.setInterval(() => {
      setNowMs(Date.now());
    }, 1000);
    return () => window.clearInterval(timer);
  }, []);

  const elapsedMs = Math.max(0, nowMs - progress.startedAtMs);
  const remainingMs = Math.max(0, progress.currentTimeoutMs - elapsedMs);
  const percent =
    progress.currentTimeoutMs > 0
      ? Math.min(
          100,
          Math.max(0, (elapsedMs / progress.currentTimeoutMs) * 100),
        )
      : 0;

  return (
    <div className="poll-event-progress">
      <div className="poll-event-progress-labels">
        <span>Elapsed {formatProgressDuration(elapsedMs)}</span>
        <span>Remaining {formatProgressDuration(remainingMs)}</span>
      </div>
      <div
        className="poll-event-progress-track"
        role="progressbar"
        aria-label="poll_event wait progress"
        aria-valuemin={0}
        aria-valuemax={100}
        aria-valuenow={Math.round(percent)}
      >
        <span style={{ width: `${percent}%` }} />
      </div>
    </div>
  );
}

function formatProgressDuration(totalMilliseconds: number) {
  if (!Number.isFinite(totalMilliseconds) || totalMilliseconds <= 0) {
    return "0s";
  }
  if (totalMilliseconds < 1000) {
    return `${Math.round(totalMilliseconds)}ms`;
  }
  const roundedSeconds = Math.round(totalMilliseconds / 1000);
  if (roundedSeconds >= 60) {
    const minutes = Math.floor(roundedSeconds / 60);
    const remainingSeconds = roundedSeconds % 60;
    return remainingSeconds === 0
      ? `${minutes}m`
      : `${minutes}m ${remainingSeconds}s`;
  }
  return `${roundedSeconds}s`;
}

export const CompactRow = memo(function CompactRow({ entry }: CompactRowProps) {
  return (
    <section
      className="compact-row"
      aria-label="Context compacted"
      data-conversation-entry-ids={entry.id}
    >
      <div className="event-icon compact-icon">
        <ShareIcon />
      </div>
      <div className="compact-card">
        <div className="compact-summary compact-marker" role="note">
          <div className="compact-copy">
            <strong>Context compacted</strong>
          </div>
          <div className="compact-meta">
            <time>{entry.timestamp}</time>
          </div>
        </div>
      </div>
    </section>
  );
}, areCompactRowPropsEqual);

function areMessageRowPropsEqual(
  previous: Readonly<MessageRowProps>,
  next: Readonly<MessageRowProps>,
) {
  return (
    previous.entries === next.entries &&
    previous.onOpenLocalFile === next.onOpenLocalFile &&
    previous.onOpenUserLink === next.onOpenUserLink
  );
}

function areEventRowPropsEqual(
  previous: Readonly<EventRowProps>,
  next: Readonly<EventRowProps>,
) {
  return previous.entry === next.entry;
}

function areToolRowPropsEqual(
  previous: Readonly<ToolRowProps>,
  next: Readonly<ToolRowProps>,
) {
  return (
    previous.entries === next.entries &&
    previous.isOpen === next.isOpen &&
    previous.selectedEntryId === next.selectedEntryId &&
    previous.onOpenUserLink === next.onOpenUserLink
  );
}

function areCompactRowPropsEqual(
  previous: Readonly<CompactRowProps>,
  next: Readonly<CompactRowProps>,
) {
  return previous.entry === next.entry;
}

function areArtifactRowPropsEqual(
  previous: Readonly<ArtifactRowProps>,
  next: Readonly<ArtifactRowProps>,
) {
  return (
    previous.entry === next.entry &&
    previous.onOpenUserLink === next.onOpenUserLink
  );
}

function getToolIcon(category: NonNullable<ConversationEntry["toolCategory"]>) {
  switch (category) {
    case "command":
    case "commandNotification":
      return <TerminalIcon />;
    case "eventDrivenSubscription":
    case "eventDrivenEvent":
      return <GearIcon />;
    case "multiAgent":
    case "childCompletion":
    case "subagentNotification":
      return <BranchIcon />;
    case "context":
      return <ShareIcon />;
    case "workflow":
      return <BranchIcon />;
    case "external":
    default:
      return <CodeIcon />;
  }
}
