import "../i18n/catalogs/conversation";
import { formatToolStatusLabel } from "../lib/conversationFormatting";
import { useI18n } from "../i18n/react";
import { getTranslator } from "../i18n";
import React, {
  memo,
  useEffect,
  useId,
  useMemo,
  useRef,
  useState,
} from "react";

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
  InterAgentDisplayContentPart,
} from "../types";
import { contextSectionsCapturedBytes } from "../lib/contextInspector";
import { annotationDisplayContent } from "../lib/conversationUserInput";
import { ZoomableImage } from "./ZoomableImage";
import { TerminalOutputView } from "./TerminalOutputView";
export {
  TERMINAL_OUTPUT_PREVIEW_RESET_SEQUENCE,
  planTerminalOutputPreviewWrite,
} from "./TerminalOutputView";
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
  onInspectAnnotation?: (entryId: string, trigger: HTMLElement) => void;
};

type EventRowProps = {
  entry: ConversationEntry;
  selectedEntryId?: string | null;
  inspectableEntryIds?: ReadonlySet<string>;
  isInspectorOpen?: boolean;
  onInspectEntry?: (entryId: string, trigger: HTMLElement) => void;
};

type ToolRowProps = {
  entries: ConversationEntry[];
  isOpen?: boolean;
  onToggleOpen?: (open: boolean) => void;
  selectedEntryId?: string | null;
  inspectableEntryIds?: ReadonlySet<string>;
  isInspectorOpen?: boolean;
  onSelectEntry?: (entryId: string | null) => void;
  onInspectEntry?: (entryId: string, trigger: HTMLElement) => void;
  onNavigateToAgent?: (threadId: string, agentPath: string) => void;
  onOpenUserLink?: OpenUserLink;
};

type ArtifactRowProps = {
  entry: ConversationEntry;
  onOpenUserLink?: OpenUserLink;
};

type CompactRowProps = {
  entry: ConversationEntry;
};

type ContextRowProps = {
  entry: ConversationEntry;
  isSelected: boolean;
  onSelect?: (sectionIndex?: number) => void;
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

export function LocalImagePreview({
  path,
  label,
  className,
}: {
  path: string;
  label: string;
  className: string;
}) {
  const { t: tConversation } = useI18n("conversation");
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
      aria-label={tConversation("loading", { name: label })}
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
  const { t: tConversation } = useI18n("conversation");
  return (
    <div className="thinking-row" role="status" aria-live="polite">
      <div className="message-avatar agent thinking-avatar">
        <RobotIcon />
      </div>
      <div className="thinking-bubble">
        <span className="thinking-dot" />
        <span className="thinking-dot" />
        <span className="thinking-dot" />
        <span className="thinking-label">{tConversation("thinking")}</span>
      </div>
    </div>
  );
}

export function ApprovalRequestsPanel({
  requests,
  onRespond,
}: ApprovalRequestsPanelProps) {
  const { t: tConversation } = useI18n("conversation");
  if (requests.length === 0) {
    return null;
  }

  return (
    <section className="approval-request-strip" aria-label={tConversation("pendingApprovals")}>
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
                {request.metadata.map((item, index) => (
                  <div key={index}>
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
                {request.kind === "permissions" ? getTranslator("conversation")("grant") : getTranslator("conversation")("approve")}
              </button>
            ) : null}
            {request.availableDecisions.includes("acceptForSession") ? (
              <button
                type="button"
                className="approval-request-action"
                disabled={request.status === "submitting"}
                onClick={() => onRespond(request, "acceptForSession")}
              >
                {getTranslator("conversation")("session")}
              </button>
            ) : null}
            {request.availableDecisions.includes("decline") ? (
              <button
                type="button"
                className="approval-request-action danger"
                disabled={request.status === "submitting"}
                onClick={() => onRespond(request, "decline")}
              >
                {getTranslator("conversation")("deny")}
              </button>
            ) : null}
            {request.availableDecisions.includes("cancel") ? (
              <button
                type="button"
                className="approval-request-action"
                disabled={request.status === "submitting"}
                onClick={() => onRespond(request, "cancel")}
              >
                {getTranslator("conversation")("cancel")}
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
    return getTranslator("conversation")("submitting");
  }
  if (request.status === "failed") {
    return getTranslator("conversation")("failed");
  }
  return getTranslator("conversation")("awaitingApproval");
}

export const MessageRow = memo(function MessageRow({
  entries,
  onOpenLocalFile,
  onOpenUserLink,
  onInspectAnnotation,
}: MessageRowProps) {
  const { t: tConversation } = useI18n("conversation");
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
          {firstEntry.role === "user" ? (
            <strong>{tConversation("you")}</strong>
          ) : firstEntry.author ? (
            <strong>{firstEntry.author}</strong>
          ) : null}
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
                    onInspectAnnotation,
                  )}
                </section>
              ))}
            </div>
          ) : (
            entries.map((entry) => (
              <div
                key={entry.id}
                className={
                  entry.annotation
                    ? "browser-annotation-entry"
                    : "message-bubble"
                }
              >
                {renderMessageEntryContent(
                  entry,
                  onOpenLocalFile,
                  onOpenUserLink,
                  onInspectAnnotation,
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
  onInspectAnnotation?: (entryId: string, trigger: HTMLElement) => void,
) {
  if (entry.annotation) {
    const annotation = entry.annotation;
    const display = annotationDisplayContent(annotation);
    return (
      <section className="conversation-annotation-audit">
        {display.selections.map((selection, index) => (
          <blockquote key={`${annotation.id}:selection:${index}`}>
            {selection}
          </blockquote>
        ))}
        {display.comment ? <p>{display.comment}</p> : null}
        <footer>
          <span>{display.sourceLabel}</span>
          <button
            type="button"
            className="annotation-inspect-trigger"
            aria-label={getTranslator("conversation")("inspectAnnotation")}
            aria-controls="tool-inspector-panel"
            onClick={(event) =>
              onInspectAnnotation?.(entry.id, event.currentTarget)
            }
          >
            {getTranslator("conversation")("inspectAnnotation")}
          </button>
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

export const EventRow = memo(function EventRow({
  entry,
  selectedEntryId,
  inspectableEntryIds,
  isInspectorOpen = false,
  onInspectEntry,
}: EventRowProps) {
  const { t: tConversation } = useI18n("conversation");
  if (entry.inputFact) {
    const inspectItemId = entry.inputFact.inspectItemId ?? null;
    const inspectable = Boolean(
      inspectItemId &&
        (inspectableEntryIds === undefined ||
          inspectableEntryIds.has(inspectItemId)),
    );
    const selected = inspectItemId === selectedEntryId;
    const content = (
      <>
        <span
          className={`input-fact-status input-fact-status-${entry.inputFact.status}`}
          aria-hidden="true"
        />
        <span className="input-fact-copy">
          <strong>{entry.inputFact.title}</strong>
          {entry.inputFact.detail ? <span>{entry.inputFact.detail}</span> : null}
        </span>
        <time>{entry.timestamp}</time>
        {inspectable ? <span className="input-fact-inspect">{tConversation("inspect")}</span> : null}
      </>
    );
    return (
      <article
        className={`event-row input-fact-row${selected ? " selected" : ""}${selected && isInspectorOpen ? " active" : ""}`}
        data-conversation-row="input-fact"
        data-input-fact-kind={entry.inputFact.kind}
        data-conversation-entry-ids={entry.id}
      >
        {inspectable && inspectItemId ? (
          <button
            type="button"
            className="input-fact-content"
            aria-pressed={selected}
            onClick={(event) =>
              onInspectEntry?.(inspectItemId, event.currentTarget)
            }
          >
            {content}
          </button>
        ) : (
          <div className="input-fact-content">{content}</div>
        )}
      </article>
    );
  }
  return (
    <article className="event-row">
      <div className="event-icon">
        <ShareIcon />
      </div>
      <div className="event-pill">
        <span>{entry.text}</span>
        <time>{entry.timestamp}</time>
        {entry.orderedContent?.length ? (
          <InterAgentOrderedContent
            entry={entry}
            isExpanded={true}
            contentParts={entry.orderedContent}
          />
        ) : null}
      </div>
    </article>
  );
}, areEventRowPropsEqual);

export const ToolRow = memo(function ToolRow({
  entries,
  isOpen,
  onToggleOpen,
  selectedEntryId,
  inspectableEntryIds,
  isInspectorOpen = false,
  onSelectEntry,
  onInspectEntry,
  onNavigateToAgent,
  onOpenUserLink,
}: ToolRowProps) {
  const { t: tConversation } = useI18n("conversation");
  const firstEntry = entries[0];
  const groupBodyId = `tool-group-${useId()}`;
  const statusSummary = summarizeToolStatuses(entries);
  const summaryStatusClass = statusSummary.statusClass;
  const toolCategory = firstEntry.toolCategory ?? "external";
  const icon = getToolIcon(toolCategory);

  if (entries.every((entry) => entry.interAgent)) {
    return (
      <InterAgentMessageRow
        entries={entries}
        isOpen={isOpen}
        onToggleOpen={onToggleOpen}
        selectedEntryId={selectedEntryId}
        onSelectEntry={onSelectEntry}
        onInspectEntry={onInspectEntry}
        onNavigateToAgent={onNavigateToAgent}
        onOpenUserLink={onOpenUserLink}
      />
    );
  }

  const runningCount = entries.filter(
    (entry) => toolStatusClass(entry.toolStatus) === "doing",
  ).length;
  const errorCount = entries.filter(
    (entry) => toolStatusClass(entry.toolStatus) === "blocked",
  ).length;

  return (
    <article
      className="tool-row tool-v3-group"
      data-conversation-row="tool"
      data-tool-category="group"
      data-conversation-entry-ids={boundedToolEntryIds(
        entries,
        Boolean(isOpen),
      )}
      data-conversation-entry-count={entries.length}
    >
      <div className="conversation-leading-column" aria-hidden="true" />
      <div className="message-main tool-v3-cluster">
        <button
          type="button"
          className="tool-v3-header"
          aria-controls={groupBodyId}
          aria-expanded={Boolean(isOpen)}
          data-tool-group-entry-ids={entries.map((entry) => entry.id).join(" ")}
          onClick={() => onToggleOpen?.(!isOpen)}
        >
          <span className="tool-v3-disclosure" aria-hidden="true">
            {isOpen ? "⌄" : "›"}
          </span>
          <strong>{tConversation("tools")}</strong>
          <span className="tool-v3-header-copy">
            {tConversation(isOpen ? "continuous" : "rowsHidden")}
          </span>
          <span className="tool-v3-summary">
            {runningCount > 0 ? (
              <span className="tool-v3-summary-badge doing">
                {tConversation("runningCount", { count: runningCount })}
              </span>
            ) : null}
            {errorCount > 0 ? (
              <span className="tool-v3-summary-badge blocked">
                {tConversation("errorCount", { count: errorCount })}
              </span>
            ) : null}
            {statusSummary.doneCount > 0 ? (
              <span className="tool-v3-summary-badge done">
                {tConversation("completedCount", { count: statusSummary.doneCount })}
              </span>
            ) : null}
            <span>{tConversation("toolCount", { count: entries.length })}</span>
          </span>
        </button>
        <div
          id={groupBodyId}
          className="tool-v3-list"
          role="group"
          aria-label={tConversation("transactions")}
          hidden={!isOpen}
        >
          {entries.map((entry) => {
            const isSelected = selectedEntryId === entry.id;
            const statusClass = toolStatusClass(entry.toolStatus);
            const isCommand = isCommandTimelineEntry(entry);
            const isInspectable =
              inspectableEntryIds === undefined ||
              inspectableEntryIds.has(entry.id);
            const rowClassName = `tool-v3-row tool-v3-row-${isCommand ? "command" : "ordinary"} ${statusClass}${isSelected ? " selected" : ""}${isSelected && isInspectorOpen ? " active" : ""}`;
            const rowContent = (
              <>
                <span
                  className={`tool-v3-status-dot ${statusClass}`}
                  aria-hidden="true"
                />
                <span className="tool-v3-row-main">
                  <strong>{entry.toolName ?? entry.author}</strong>
                  <span>{entry.text}</span>
                </span>
                <span className="tool-v3-row-meta">
                  <span>{formatToolStatusLabel(entry.toolStatus)}</span>
                  <ToolRowTiming entry={entry} />
                  <time>{entry.timestamp}</time>
                </span>
              </>
            );
            if (!isInspectable) {
              return (
                <div
                  key={entry.id}
                  className={`${rowClassName} unavailable`}
                  data-tool-transaction-id={entry.id}
                  data-tool-inspectable="false"
                >
                  {rowContent}
                </div>
              );
            }
            return (
              <button
                key={entry.id}
                type="button"
                className={rowClassName}
                data-tool-transaction-id={entry.id}
                data-tool-inspectable="true"
                aria-pressed={isSelected}
                onClick={(event) =>
                  onInspectEntry?.(entry.id, event.currentTarget)
                }
              >
                {rowContent}
              </button>
            );
          })}
        </div>
      </div>
    </article>
  );
}, areToolRowPropsEqual);

function ToolRowTiming({ entry }: { entry: ConversationEntry }) {
  const { t: tConversation } = useI18n("conversation");
  const [nowMs, setNowMs] = useState(() => Date.now());
  useEffect(() => {
    if (!entry.pollEventProgress) {
      return;
    }
    const timer = window.setInterval(() => setNowMs(Date.now()), 1000);
    return () => window.clearInterval(timer);
  }, [entry.pollEventProgress]);

  if (entry.toolDurationMs != null) {
    return <span>{formatProgressDuration(entry.toolDurationMs)}</span>;
  }
  if (entry.pollEventProgress) {
    return (
      <span>
        {tConversation("elapsed")}{" "}
        {formatProgressDuration(
          Math.max(0, nowMs - entry.pollEventProgress.startedAtMs),
        )}
      </span>
    );
  }
  return null;
}

function InterAgentMessageRow({
  entries,
  isOpen = false,
  onToggleOpen,
  selectedEntryId,
  onInspectEntry,
  onNavigateToAgent,
  onOpenUserLink,
}: ToolRowProps) {
  const { t: tConversation } = useI18n("conversation");
  const entry = entries[0];
  const presentation = entry?.interAgent;
  if (!entry || !presentation) {
    return null;
  }
  const hasLongContent = isLongInterAgentContent(entry);
  const isExpanded = hasLongContent && isOpen;
  const displaysFullContent = !hasLongContent || isExpanded;
  const contentId = `inter-agent-content-${entry.id}`;
  const incoming = presentation.direction === "incoming";
  const neutral = presentation.direction === "event";
  const lifecycle =
    presentation.kind === "status" || presentation.kind === "completion";
  return (
    <article
      className={`message-row message-row-agent inter-agent-message inter-agent-message-${presentation.direction}`}
      data-expanded={displaysFullContent}
      data-conversation-row="tool"
      data-tool-category="multiAgent"
      data-conversation-entry-ids={entry.id}
      data-conversation-entry-count="1"
      aria-label={
        incoming
          ? tConversation("fromAgent", { path: presentation.primaryPath })
          : neutral
            ? tConversation("unknownDirection", { path: presentation.primaryPath })
          : tConversation("toAgent", { path: presentation.targetPaths.join(", ") })
      }
    >
      <div
        className="message-avatar agent"
        role="img"
        aria-label={tConversation("agentAvatar")}
      >
        <RobotIcon />
      </div>
      <div className="message-main inter-agent-message-main">
        {incoming || neutral ? (
          <div className="inter-agent-byline">
            <button
              type="button"
              className="inter-agent-mention"
              data-agent-path={presentation.primaryPath}
              title={tConversation("openAgent", { path: presentation.primaryPath })}
              disabled={!presentation.agentThreadId || !onNavigateToAgent}
              onClick={() => {
                if (presentation.agentThreadId) {
                  onNavigateToAgent?.(
                    presentation.agentThreadId,
                    presentation.primaryPath,
                  );
                }
              }}
            >
              {presentation.title}
            </button>
            {!lifecycle ? <time>{entry.timestamp}</time> : null}
          </div>
        ) : null}
        <div className="message-stack">
          <div
            className={
              lifecycle
                ? "message-bubble inter-agent-lifecycle"
                : "message-bubble"
            }
          >
            {!incoming && !neutral ? (
              <button
                type="button"
                className="inter-agent-mention"
                data-agent-path={presentation.primaryPath}
                title={tConversation("openAgent", { path: presentation.primaryPath })}
                disabled={!presentation.agentThreadId || !onNavigateToAgent}
                onClick={() => {
                  if (presentation.agentThreadId) {
                    onNavigateToAgent?.(
                      presentation.agentThreadId,
                      presentation.primaryPath,
                    );
                  }
                }}
              >
                {presentation.title}
              </button>
            ) : null}
            {lifecycle && presentation.status ? (
              <div className="inter-agent-lifecycle-status" role="status">
                <span aria-hidden="true">●</span>
                <strong>{presentation.status}</strong>
                <time>{entry.timestamp}</time>
              </div>
            ) : null}
            <div
              id={contentId}
              className={`inter-agent-message-content ${
                selectedEntryId === entry.id ? "selected" : ""
              }`}
              onClick={(event) => {
                if (
                  event.target instanceof Element &&
                  event.target.closest("a, button")
                ) {
                  return;
                }
                onInspectEntry?.(entry.id, event.currentTarget);
              }}
            >
              {presentation.contentParts?.length ? (
                <InterAgentOrderedContent
                  entry={entry}
                  isExpanded={displaysFullContent}
                  maxCollapsedChars={1_200}
                  onOpenUserLink={onOpenUserLink}
                />
              ) : (
                <div className="inter-agent-content-text">
                  {presentation.body ? (
                    <MarkdownContent
                      text={interAgentContentText(
                        presentation.body,
                        displaysFullContent,
                        1_200,
                      )}
                      linkTabIndex={0}
                      onOpenUserLink={onOpenUserLink}
                    />
                  ) : null}
                </div>
              )}
            </div>
            {!incoming && !lifecycle && presentation.status ? (
              <div
                className={`inter-agent-delivery inter-agent-delivery-${toolStatusClass(
                  entry.toolStatus,
                )}`}
                role="status"
              >
                {toolStatusClass(entry.toolStatus) === "blocked"
                  ? tConversation("deliveryFailed")
                  : toolStatusClass(entry.toolStatus) === "doing"
                    ? tConversation("delivering")
                    : tConversation("delivered")}
              </div>
            ) : null}
          </div>
          <div
            className={`inter-agent-message-controls ${
              incoming || neutral ? "incoming" : ""
            }`}
          >
            <button
              type="button"
              className="inter-agent-inspect"
              onClick={(event) =>
                onInspectEntry?.(entry.id, event.currentTarget)
              }
            >
              {tConversation("inspectMessage")}
            </button>
            {hasLongContent ? (
              <button
                type="button"
                className="inter-agent-expand"
                aria-expanded={isExpanded}
                aria-controls={contentId}
                onClick={() => onToggleOpen?.(!isExpanded)}
              >
                {isExpanded ? tConversation("showLess") : tConversation("showFull")}
              </button>
            ) : null}
          </div>
        </div>
      </div>
    </article>
  );
}

function isLongInterAgentContent(entry: ConversationEntry) {
  const presentation = entry.interAgent;
  if (!presentation) {
    return false;
  }
  const text =
    presentation.contentParts
      ?.map((part) => (part.type === "text" ? part.text : ""))
      .join("\n") ??
    presentation.body ??
    "";
  return text.length >= 1_200 || text.split("\n").length >= 8;
}

function InterAgentOrderedContent({
  entry,
  contentParts,
  className,
  isExpanded,
  maxCollapsedChars = COLLAPSED_INTER_AGENT_CONTENT_MAX_CHARS,
  onOpenUserLink,
}: {
  entry: ConversationEntry;
  contentParts?: InterAgentDisplayContentPart[];
  className?: string;
  isExpanded: boolean;
  maxCollapsedChars?: number;
  onOpenUserLink?: OpenUserLink;
}) {
  const { t: tConversation } = useI18n("conversation");
  const parts = visibleInterAgentContentParts(
    contentParts ?? entry.interAgent?.contentParts ?? [],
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
      aria-label={contentParts ? tConversation("execOutput") : tConversation("interAgentContent")}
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
  return `${text.slice(0, maxCollapsedChars)}\n\n${getTranslator("conversation")("expandContent")}`;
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
  const { t: tConversation } = useI18n("conversation");
  const [unavailable, setUnavailable] = useState(false);
  if (deferred) {
    return (
      <div className="inter-agent-image-placeholder" role="status">
        {tConversation("expandImage")}
      </div>
    );
  }
  const supportedImageUrl =
    imageUrl && /^data:image\/[^;,]+;base64,/i.test(imageUrl) ? imageUrl : null;
  if (!supportedImageUrl || unavailable) {
    return (
      <div className="inter-agent-image-placeholder" role="status">
        {isSending && !imageUrl ? tConversation("sendingImage") : tConversation("imageUnavailable")}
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
        alt={tConversation("interAgentImage")}
        className="inter-agent-image"
        onError={() => setUnavailable(true)}
        tabIndex={tabIndex}
      />
    </figure>
  );
}

export const ArtifactRow = memo(function ArtifactRow({
  entry,
  onOpenUserLink,
}: ArtifactRowProps) {
  const { t: tConversation } = useI18n("conversation");
  const artifact = entry.artifact;
  const source = artifact?.source;
  const mimeType = normalizeArtifactMimeType(
    source?.mimeType ?? artifact?.mimeType,
  );
  const title = artifact?.title?.trim() || tConversation("artifact");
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
                aria-label={tConversation("artifactView")}
              >
                <button
                  type="button"
                  className={mode === "preview" ? "selected" : ""}
                  onClick={() => setMode("preview")}
                  disabled={!isRenderable && !isMarkdown}
                  aria-selected={mode === "preview"}
                >
                  {tConversation("preview")}
                </button>
                <button
                  type="button"
                  className={mode === "source" ? "selected" : ""}
                  onClick={() => setMode("source")}
                  aria-selected={mode === "source"}
                >
                  {tConversation("source")}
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
                {tConversation("open")}
              </button>
            ) : null}
            <button
              type="button"
              className="artifact-action"
              onClick={() => void copySource()}
            >
              {tConversation("copy")}
            </button>
            <button
              type="button"
              className="artifact-action icon-only"
              onClick={openSource}
              title={tConversation("openSource")}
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
                ? tConversation("previewUnavailable")
                : tConversation("artifactUnsupported")}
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
  const { t: tConversation } = useI18n("conversation");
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
      title={tConversation("artifactPreview")}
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
  const { t: tConversation } = useI18n("conversation");
  return (
    <div className="artifact-source">
      <pre>
        <code>{content}</code>
      </pre>
      {truncated ? <span>{mimeType} {tConversation("sourceTruncated")}</span> : null}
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
  const { t: tConversation } = useI18n("conversation");
  return (
    <div className="artifact-source artifact-url-source">
      <pre>
        <code>{url}</code>
      </pre>
      {fallbackContent && fallbackContent !== url ? (
        <>
          <span>{mimeType} {tConversation("fallbackContent")}</span>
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
    ? `${content.slice(0, ARTIFACT_DISPLAY_SOURCE_MAX_CHARS)}\n\n${getTranslator("conversation")("truncated")}`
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
  const { t: tConversation, locale } = useI18n("conversation");
  const tools = useMemo(() => parseInitializationTools(json), [json, locale]);
  const [expandedTools, setExpandedTools] = useState(
    () => new Set(defaultExpandedTools),
  );

  if (!tools) {
    return <pre>{fallbackText}</pre>;
  }

  return (
    <div
      className="initialization-tools"
      aria-label={tConversation("initializationTools", { count: tools.length })}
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
                  <summary>{getTranslator("conversation")("exactJson")}</summary>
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
      name: getTranslator("conversation")("toolFallback", { index: index + 1 }),
      type: jsonValueType(tool),
      description: null,
    };
  }
  const functionSpec = isJsonObject(tool.function) ? tool.function : undefined;
  return {
    name:
      stringJsonValue(functionSpec?.name) ??
      stringJsonValue(tool.name) ??
      getTranslator("conversation")("toolNumber", { index: index + 1 }),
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
  return normalized.length > 120 ? `${normalized.slice(0, 117)}…` : normalized;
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
    return (
      <span className="json-token json-string">{JSON.stringify(value)}</span>
    );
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
  const { t } = useI18n("conversation");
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
            {t("jsonItems", { count: entries.length })}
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

function TerminalOutputPreview({ text }: { text: string }) {
  return (
    <div className="tool-terminal-output-preview">
      <TerminalOutputView text={text} />
    </div>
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
  const { t: tConversation } = useI18n("conversation");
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
        <span>{tConversation("elapsed")} {formatProgressDuration(elapsedMs)}</span>
        <span>{tConversation("remaining")} {formatProgressDuration(remainingMs)}</span>
      </div>
      <div
        className="poll-event-progress-track"
        role="progressbar"
        aria-label={tConversation("pollProgress")}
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
  const t = getTranslator("conversation");
  if (!Number.isFinite(totalMilliseconds) || totalMilliseconds <= 0) {
    return t("durationSeconds", { value: 0 });
  }
  if (totalMilliseconds < 1000) {
    return t("durationMs", { value: Math.round(totalMilliseconds) });
  }
  const roundedSeconds = Math.round(totalMilliseconds / 1000);
  if (roundedSeconds >= 60) {
    const minutes = Math.floor(roundedSeconds / 60);
    const remainingSeconds = roundedSeconds % 60;
    return remainingSeconds === 0
      ? t("durationMinutes", { value: minutes })
      : t("durationMinutesSeconds", { minutes, seconds: remainingSeconds });
  }
  return t("durationSeconds", { value: roundedSeconds });
}

export const CompactRow = memo(function CompactRow({ entry }: CompactRowProps) {
  const { t: tConversation } = useI18n("conversation");
  return (
    <section
      className="compact-row"
      aria-label={tConversation("contextCompacted")}
      data-conversation-entry-ids={entry.id}
    >
      <div className="event-icon compact-icon">
        <ShareIcon />
      </div>
      <div className="compact-card">
        <div className="compact-summary compact-marker" role="note">
          <div className="compact-copy">
            <strong>{tConversation("contextCompacted")}</strong>
          </div>
          <div className="compact-meta">
            <time>{entry.timestamp}</time>
          </div>
        </div>
      </div>
    </section>
  );
}, areCompactRowPropsEqual);

export const ContextRow = memo(function ContextRow({
  entry,
  isSelected,
  onSelect,
}: ContextRowProps) {
  const { t: tConversation } = useI18n("conversation");
  const context = entry.injectedContext;
  const sections = context?.sections ?? [];
  const labels = sections
    .map((section, index) => section.label.trim() || getTranslator("conversation")("section", { index: index + 1 }))
    .slice(0, 4);
  const remainingLabelCount = Math.max(0, sections.length - labels.length);
  const byteCount = contextSectionsCapturedBytes(sections);

  return (
    <article
      className={`context-row${isSelected ? " selected" : ""}`}
      data-conversation-row="context"
      data-conversation-entry-ids={entry.id}
    >
      <div className="event-icon context-icon">
        <ShareIcon />
      </div>
      <div className="context-card-stack">
        <button
          type="button"
          className="context-card"
          data-context-item-id={entry.id}
          aria-controls="context-inspector-panel"
          aria-expanded={isSelected}
          aria-pressed={isSelected}
          onClick={() => onSelect?.()}
        >
          <div className="context-card-copy">
            <strong>{context?.title || tConversation("contextRestored")}</strong>
            <span>{context?.preview || tConversation("modelContextRestored")}</span>
          </div>
          <div className="context-card-meta">
            <span>
              {tConversation("sectionCount", { count: sections.length })}
            </span>
            <span>{tConversation("captured", { size: formatCapturedBytes(byteCount) })}</span>
            <time>{entry.timestamp}</time>
          </div>
        </button>
        <div className="context-card-labels" aria-label={tConversation("contextSections")}>
          {labels.map((label, index) => (
            <button
              key={index}
              type="button"
              onClick={() => onSelect?.(index)}
            >
              {label}
            </button>
          ))}
          {remainingLabelCount > 0 ? (
            <span>{tConversation("more", { count: remainingLabelCount })}</span>
          ) : null}
          {sections.length === 0 ? <span>{tConversation("noSections")}</span> : null}
        </div>
      </div>
    </article>
  );
}, areContextRowPropsEqual);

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
  return (
    previous.entry === next.entry &&
    previous.selectedEntryId === next.selectedEntryId &&
    previous.inspectableEntryIds === next.inspectableEntryIds &&
    previous.isInspectorOpen === next.isInspectorOpen &&
    previous.onInspectEntry === next.onInspectEntry
  );
}

function areToolRowPropsEqual(
  previous: Readonly<ToolRowProps>,
  next: Readonly<ToolRowProps>,
) {
  return (
    previous.entries === next.entries &&
    previous.isOpen === next.isOpen &&
    previous.selectedEntryId === next.selectedEntryId &&
    previous.inspectableEntryIds === next.inspectableEntryIds &&
    previous.isInspectorOpen === next.isInspectorOpen &&
    previous.onToggleOpen === next.onToggleOpen &&
    previous.onSelectEntry === next.onSelectEntry &&
    previous.onInspectEntry === next.onInspectEntry &&
    previous.onNavigateToAgent === next.onNavigateToAgent &&
    previous.onOpenUserLink === next.onOpenUserLink
  );
}

function areCompactRowPropsEqual(
  previous: Readonly<CompactRowProps>,
  next: Readonly<CompactRowProps>,
) {
  return previous.entry === next.entry;
}

function areContextRowPropsEqual(
  previous: Readonly<ContextRowProps>,
  next: Readonly<ContextRowProps>,
) {
  return (
    previous.entry === next.entry &&
    previous.isSelected === next.isSelected &&
    previous.onSelect === next.onSelect
  );
}

function formatCapturedBytes(bytes: number) {
  if (bytes < 1024) {
    return `${bytes} B`;
  }
  const kibibytes = bytes / 1024;
  return `${kibibytes < 10 ? kibibytes.toFixed(1) : Math.round(kibibytes)} KB`;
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
    case "system":
    case "external":
    default:
      return <CodeIcon />;
  }
}
