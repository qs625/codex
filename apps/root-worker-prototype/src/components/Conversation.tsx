import "../i18n/catalogs/conversation";
import { formatToolStatusLabel } from "../lib/conversationFormatting";
import { createClockTimeFormatter } from "../lib/thread";
import { useI18n } from "../i18n/react";
import { getTranslator } from "../i18n";
import {
  memo,
  useCallback,
  useContext,
  useEffect,
  useId,
  useLayoutEffect,
  useMemo,
  useRef,
  useState,
} from "react";
import { canTraceClientOutput, traceClientOutput, OutputWitnessContext, outputSummary, outputWitness, type OutputWitness } from "../lib/clientPerformance";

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
  LarkQuotedMessage,
  PendingUserInputRequest,
} from "../types";
import { emptyDraft, type UserInputDraft } from "../lib/userInputRequests";
import { contextSectionsCapturedBytes } from "../lib/contextInspector";
import { annotationDisplayContent } from "../lib/conversationUserInput";
import { isExternalHttpUrl } from "../lib/approvalRequests";
import { usePatchCompletionAnnouncement } from "../lib/usePatchCompletionAnnouncement";
import { ZoomableImage } from "./ZoomableImage";
import { IconButton } from "./ui";
import {
  Counts,
  PatchFileRows,
  patchStatus,
  patchStatusClass,
  patchStatusLabel,
  patchTotals,
  type OpenRecordedPatch,
} from "./FileChangeRow";
import {
  BellIcon,
  ChatBubbleIcon,
  ChevronDownIcon,
  CodeIcon,
  DocumentIcon,
  GearIcon,
  OpenIcon,
  RobotIcon,
  SearchIcon,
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
  onInspectEntry?: (entryId: string, trigger: HTMLElement) => void;
  onNavigateToAgent?: (threadId: string, agentPath: string) => void;
  onOpenUserLink?: OpenUserLink;
  onOpenRecordedPatch?: OpenRecordedPatch;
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

type McpInputRowProps = {
  entries: ConversationEntry[];
};

type ActivityFoldRowProps = {
  entries: ConversationEntry[];
  cells: import("../types").ConversationCell[];
  inProgress: boolean;
  isOpen: boolean;
  onToggleOpen: (open: boolean) => void;
  selectedToolEntryId: string | null;
  inspectableToolTransactionIds: ReadonlySet<string> | undefined;
  isToolInspectorOpen: boolean;
  onSelectToolTransaction:
    | ((itemId: string, trigger: HTMLElement) => void)
    | undefined;
  onNavigateToAgent:
    | ((threadId: string, agentPath: string) => void)
    | undefined;
  onOpenLocalFile?: (target: string) => void;
  onOpenUserLink: OpenUserLink;
  onInspectAnnotation?: (entryId: string, trigger: HTMLElement) => void;
  onOpenRecordedPatch?: OpenRecordedPatch;
};

type ApprovalRequestsPanelProps = {
  requests: ApprovalRequest[];
  onRespond: (request: ApprovalRequest, decision: ApprovalDecision) => void;
};

type UserInputRequestsPanelProps = {
  requests: PendingUserInputRequest[];
  onRespond: (
    request: PendingUserInputRequest,
    drafts: Record<string, UserInputDraft>,
  ) => void;
  onCancel: (request: PendingUserInputRequest) => void;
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
  let runningCount = 0;
  let errorCount = 0;
  for (const entry of entries) {
    const statusClass = toolStatusClass(entry.fileChange?.status ?? entry.toolStatus);
    if (statusClass === "done") {
      doneCount += 1;
    } else if (statusClass === "doing") {
      runningCount += 1;
    } else if (statusClass === "blocked") {
      errorCount += 1;
    }
  }
  return { doneCount, runningCount, errorCount };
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
        request.kind === "urlElicitation" ? (
          <UrlElicitationCard
            key={String(request.requestId)}
            request={request}
            onRespond={onRespond}
          />
        ) : (
        <article
          key={String(request.requestId)}
          className={`approval-request-card approval-request-${request.kind}`}
        >
          <div className="approval-request-icon">
            {approvalRequestIcon(request.kind)}
          </div>
          <div className="approval-request-main">
            <ApprovalRequestHeading request={request} />
            <p>{request.detail}</p>
            {request.reason ? (
              <p className="approval-request-reason">{request.reason}</p>
            ) : null}
            <ApprovalRequestMetadata metadata={request.metadata} />
            <ApprovalRequestError error={request.error} />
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
        )
      ))}
    </section>
  );
}

function UrlElicitationCard({
  request,
  onRespond,
}: {
  request: ApprovalRequest;
  onRespond: (request: ApprovalRequest, decision: ApprovalDecision) => void;
}) {
  const { t: tConversation } = useI18n("conversation");
  const isSubmitting = request.status === "submitting";
  const url = request.url ?? "";
  return (
    <article className="approval-request-card approval-request-urlElicitation">
      <div className="approval-request-icon">
        <OpenIcon />
      </div>
      <div className="approval-request-main">
        <ApprovalRequestHeading request={request} />
        <p>{request.detail}</p>
        {url && isExternalHttpUrl(url) ? (
          <p>
            <button
              type="button"
              className="approval-request-link"
              title={url}
              onClick={() => {
                void window.codexDesktop.openLink(url);
              }}
            >
              {tConversation("urlElicitationOpen")}
            </button>
          </p>
        ) : null}
        <ApprovalRequestMetadata metadata={request.metadata} />
        <ApprovalRequestError error={request.error} />
      </div>
      <div className="approval-request-actions">
        <button
          type="button"
          className="approval-request-action primary"
          disabled={isSubmitting}
          onClick={() => onRespond(request, "accept")}
        >
          {tConversation("urlElicitationAuthorized")}
        </button>
        <button
          type="button"
          className="approval-request-action danger"
          disabled={isSubmitting}
          onClick={() => onRespond(request, "decline")}
        >
          {tConversation("cancel")}
        </button>
      </div>
    </article>
  );
}

function ApprovalRequestHeading({ request }: { request: ApprovalRequest }) {
  return (
    <div className="approval-request-heading">
      <strong>{request.title}</strong>
      <span>{approvalRequestStatusLabel(request)}</span>
    </div>
  );
}

function ApprovalRequestMetadata({
  metadata,
}: {
  metadata: ApprovalRequest["metadata"];
}) {
  if (metadata.length === 0) {
    return null;
  }
  return (
    <dl className="approval-request-metadata">
      {metadata.map((item, index) => (
        <div key={index}>
          <dt>{item.label}</dt>
          <dd title={item.value}>{item.value}</dd>
        </div>
      ))}
    </dl>
  );
}

function ApprovalRequestError({ error }: { error: string | null }) {
  if (!error) {
    return null;
  }
  return (
    <div className="approval-request-error" role="status">
      {error}
    </div>
  );
}

function ToolDisclosure({ isOpen }: { isOpen: boolean }) {
  return (
    <span
      className={`tool-v3-disclosure${isOpen ? " is-open" : ""}`}
      data-disclosure-state={isOpen ? "expanded" : "collapsed"}
      aria-hidden="true"
    >
      <ChevronDownIcon />
    </span>
  );
}

export function UserInputRequestsPanel({
  requests,
  onRespond,
  onCancel,
}: UserInputRequestsPanelProps) {
  const { t: tConversation } = useI18n("conversation");
  if (requests.length === 0) {
    return null;
  }
  return (
    <section
      className="approval-request-strip user-input-strip"
      aria-label={tConversation("userInputPending")}
    >
      {requests.map((request) => (
        <UserInputRequestCard
          key={request.requestId}
          request={request}
          onRespond={onRespond}
          onCancel={onCancel}
        />
      ))}
    </section>
  );
}

function UserInputRequestCard({
  request,
  onRespond,
  onCancel,
}: {
  request: PendingUserInputRequest;
  onRespond: (
    request: PendingUserInputRequest,
    drafts: Record<string, UserInputDraft>,
  ) => void;
  onCancel: (request: PendingUserInputRequest) => void;
}) {
  const { t: tConversation } = useI18n("conversation");
  const [drafts, setDrafts] = useState<Record<string, UserInputDraft>>(() =>
    Object.fromEntries(request.questions.map((question) => [question.id, emptyDraft()])),
  );
  const isSubmitting = request.status === "submitting";
  const updateDraft = (questionId: string, update: Partial<UserInputDraft>) => {
    setDrafts((current) => ({
      ...current,
      [questionId]: { ...(current[questionId] ?? emptyDraft()), ...update },
    }));
  };
  return (
    <article className="approval-request-card approval-request-userInput">
      <div className="approval-request-icon">
        <GearIcon />
      </div>
      <div className="approval-request-main">
        <div className="approval-request-heading">
          <strong>{tConversation("userInputPending")}</strong>
          {request.status === "failed" ? (
            <span>{tConversation("failed")}</span>
          ) : isSubmitting ? (
            <span>{tConversation("submitting")}</span>
          ) : null}
        </div>
        {request.questions.map((question) => {
          const draft = drafts[question.id] ?? emptyDraft();
          const hasOptions = question.options.length > 0;
          const choices = hasOptions
            ? [
                ...question.options.map((option) => ({
                  label: option.label,
                  description: option.description,
                })),
                ...(question.isOther
                  ? [
                      {
                        label: tConversation("userInputOtherOption"),
                        description: tConversation("userInputNotesPlaceholder"),
                      },
                    ]
                  : []),
              ]
            : [];
          return (
            <fieldset
              key={question.id}
              className="user-input-question"
              disabled={isSubmitting}
            >
              <legend>
                <span className="user-input-header">{question.header}</span>
                <span>{question.question}</span>
              </legend>
              {hasOptions ? (
                <div className="user-input-options" role="radiogroup">
                  {choices.map((choice, index) => (
                    <label key={choice.label} className="user-input-option">
                      <input
                        type="radio"
                        name={`${request.requestId}:${question.id}`}
                        checked={draft.selectedIndex === index}
                        onChange={() =>
                          updateDraft(question.id, { selectedIndex: index })
                        }
                      />
                      <span>
                        <strong>{choice.label}</strong>
                        {choice.description ? <small>{choice.description}</small> : null}
                      </span>
                    </label>
                  ))}
                </div>
              ) : null}
              <input
                type={question.isSecret ? "password" : "text"}
                className="user-input-notes"
                value={draft.notes}
                autoComplete={question.isSecret ? "off" : undefined}
                placeholder={
                  question.isSecret
                    ? tConversation("userInputSecretPlaceholder")
                    : hasOptions
                      ? tConversation("userInputNotesPlaceholder")
                      : tConversation("userInputFreeformPlaceholder")
                }
                onChange={(event) =>
                  updateDraft(question.id, { notes: event.target.value })
                }
                onKeyDown={(event) => {
                  if (event.key === "Enter" && !event.nativeEvent.isComposing) {
                    event.preventDefault();
                    if (!isSubmitting) onRespond(request, drafts);
                  }
                }}
              />
            </fieldset>
          );
        })}
        <ApprovalRequestError error={request.error} />
      </div>
      <div className="approval-request-actions">
        <button
          type="button"
          className="approval-request-action primary"
          disabled={isSubmitting}
          onClick={() => onRespond(request, drafts)}
        >
          {tConversation("userInputSubmit")}
        </button>
        <button
          type="button"
          className="approval-request-action"
          disabled={isSubmitting}
          onClick={() => onCancel(request)}
        >
          {tConversation("cancel")}
        </button>
      </div>
    </article>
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
    case "urlElicitation":
      return <OpenIcon />;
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
          <span
            className={
              firstEntry.role === "user" ? "message-time message-user-time" : "message-time"
            }
          >
            {entries.at(-1)?.timestamp ?? firstEntry.timestamp}
          </span>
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
  const witness = (entry as typeof entry & { [outputWitness]?: OutputWitness })[outputWitness];
  return (
    <>
      <MarkdownContent
        text={entry.text}
        {...(onOpenLocalFile ? { onOpenLocalFile } : {})}
        {...(onOpenUserLink ? { onOpenUserLink } : {})}
      />
      {entry.role === "agent" && (witness || canTraceClientOutput(entry.id)) && (
        <OutputCommitMarker itemId={entry.id} textLength={entry.text.length} witness={witness} />
      )}
      <ConversationAttachments entry={entry} />
    </>
  );
}

function OutputCommitMarker({ itemId, textLength, witness }: { itemId: string; textLength: number; witness?: OutputWitness | undefined }) {
  const summary = useContext(OutputWitnessContext) ?? outputSummary;
  const marker = useRef<HTMLSpanElement>(null);
  const lastLength = useRef<number | null>(null);
  const lastRevision = useRef<number | null>(null);
  useLayoutEffect(() => {
    const observed = witness?.identity.itemId === itemId ? witness : null;
    if (observed ? lastRevision.current === observed.revision :
      !canTraceClientOutput(itemId) || lastLength.current === textLength) return;
    const markdown = marker.current?.previousElementSibling;
    if (document.visibilityState !== "visible" || !markdown?.isConnected ||
      !markdown.matches(".markdown-content")) return;
    if (markdown.checkVisibility) {
      if (!markdown.checkVisibility({ visibilityProperty: true, opacityProperty: true })) return;
    } else {
      for (let element: Element | null = markdown; element; element = element.parentElement) {
        const style = getComputedStyle(element);
        if (style.visibility !== "visible" || Number(style.opacity) === 0 ||
          style.display === "none" || style.contentVisibility === "hidden") return;
      }
    }
    const walker = document.createTreeWalker(markdown, NodeFilter.SHOW_TEXT);
    const range = document.createRange();
    for (let node = walker.nextNode(); node; node = walker.nextNode()) {
      if (!node.textContent?.trim()) continue;
      range.selectNodeContents(node);
      for (const rect of range.getClientRects()) {
        const x = (Math.max(0, rect.left) + Math.min(window.innerWidth, rect.right)) / 2;
        const y = (Math.max(0, rect.top) + Math.min(window.innerHeight, rect.bottom)) / 2;
        if (rect.width > 0 && rect.height > 0 && rect.right > 0 && rect.bottom > 0 &&
          rect.left < window.innerWidth && rect.top < window.innerHeight &&
          markdown.contains(document.elementFromPoint(x, y))) {
          lastLength.current = textLength;
          if (observed) {
            lastRevision.current = observed.revision;
            summary?.observe(observed, textLength);
          } else traceClientOutput("visible_layout_commit", itemId, textLength);
          return;
        }
      }
    }
  });
  return <span ref={marker} hidden />;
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
    // The header (status dot + title + time + inspect affordance) is the only
    // interactive target. Full output (text and images) lives in the inspector
    // drawer, so the row stays a single line and never nests links in the button.
    const header = (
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
        <div className="input-fact-body">
          {inspectable && inspectItemId ? (
            <button
              type="button"
              className="input-fact-content"
              aria-pressed={selected}
              data-tool-transaction-id={inspectItemId}
              onClick={(event) =>
                onInspectEntry?.(inspectItemId, event.currentTarget)
              }
            >
              {header}
            </button>
          ) : (
            <div className="input-fact-content">{header}</div>
          )}
        </div>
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
      </div>
    </article>
  );
}, areEventRowPropsEqual);

/**
 * Reply result card for delivered external-app replies. Shows the delivery
 * state, source, and quoted content. No ref / target chip / message id is
 * shown; ownership stays with the input cluster on the right.
 */
export const ReplyCardRow = memo(function ReplyCardRow({
  entry,
}: {
  entry: ConversationEntry;
}) {
  const { t } = useI18n("conversation");
  const card = entry.replyCard;
  if (!card) {
    return null;
  }
  const { status, sourceLabel, quotedText, reason } = card;
  const title =
    status === "delivered"
      ? t("replyDelivered")
      : status === "unsupported_content"
        ? t("replyUnsupportedContent")
        : status === "unavailable"
          ? t("replyUnavailable")
          : status === "not_found"
            ? t("replyInputInvalid")
            : t("replyInvalid");
  const tone =
    status === "delivered"
      ? "done"
      : status === "unavailable" || status === "invalid" || status === "not_found"
        ? "blocked"
        : "warning";
  return (
    <article
      className={`event-row reply-card-row reply-card-${tone}`}
      data-conversation-row="reply-card"
      data-reply-status={status}
      data-conversation-entry-ids={entry.id}
    >
      <div className="event-icon">
        <ChatBubbleIcon />
      </div>
      <div className="reply-card">
        <div className="reply-card-head">
          <span className="reply-card-tool">reply</span>
          <strong>{title}</strong>
          <span className="reply-card-source">{sourceLabel}</span>
          <time>{entry.timestamp}</time>
        </div>
        {quotedText ? (
          <blockquote className="reply-card-quote">{quotedText}</blockquote>
        ) : null}
        {reason ? <p className="reply-card-reason">{reason}</p> : null}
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
  onInspectEntry,
  onNavigateToAgent,
  onOpenUserLink,
  onOpenRecordedPatch,
}: ToolRowProps) {
  const { t: tConversation } = useI18n("conversation");
  const groupBodyId = `tool-group-${useId()}`;
  const groupHeaderRef = useRef<HTMLButtonElement>(null);
  const statusSummary = summarizeToolStatuses(entries);

  if (entries.every((entry) => entry.interAgent)) {
    return (
      <InterAgentMessageRow
        entries={entries}
        isOpen={isOpen}
        onToggleOpen={onToggleOpen}
        selectedEntryId={selectedEntryId}
        onInspectEntry={onInspectEntry}
        onNavigateToAgent={onNavigateToAgent}
        onOpenUserLink={onOpenUserLink}
      />
    );
  }

  const { runningCount, errorCount } = statusSummary;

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
          ref={groupHeaderRef}
          type="button"
          className="tool-v3-header"
          aria-controls={groupBodyId}
          aria-expanded={Boolean(isOpen)}
          data-tool-group-entry-ids={entries.map((entry) => entry.id).join(" ")}
          onClick={() => onToggleOpen?.(!isOpen)}
          onKeyDown={(event) => {
            if (event.key !== "Escape" || !isOpen) return;
            event.preventDefault();
            onToggleOpen?.(false);
            groupHeaderRef.current?.focus();
          }}
        >
          <strong>{tConversation("tools")}</strong>
          <ToolDisclosure isOpen={Boolean(isOpen)} />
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
            if (entry.fileChange) {
              return (
                <GroupedPatchRow
                  key={entry.id}
                  item={entry.fileChange}
                  timestamp={entry.timestamp}
                  onOpenRecordedPatch={onOpenRecordedPatch}
                />
              );
            }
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

/**
 * A patch inside a tool group is one row, peer to the other tool rows, not a
 * second collapsible group. It keeps its own disclosure and file list.
 */
function GroupedPatchRow({
  item,
  timestamp,
  onOpenRecordedPatch,
}: {
  item: NonNullable<ConversationEntry["fileChange"]>;
  timestamp?: string;
  onOpenRecordedPatch?: OpenRecordedPatch;
}) {
  const { t } = useI18n("conversation");
  const listId = `grouped-patch-${useId()}`;
  const rowRef = useRef<HTMLButtonElement>(null);
  const listRef = useRef<HTMLDivElement>(null);
  const [isOpen, setIsOpen] = useState(false);
  const status = patchStatus(item);
  const statusClass = patchStatusClass(status);
  const label = patchStatusLabel(t, status);
  const { total } = patchTotals(item);
  const hasFiles = item.changes.length > 0;
  const announcement = usePatchCompletionAnnouncement(item.status, label);
  return (
    <div
      className="tool-v3-patch"
      data-conversation-entry-ids={item.id}
      onKeyDown={(event) => {
        // Escape closes only this patch row and returns focus to it, never the
        // enclosing group.
        if (event.key !== "Escape" || !isOpen) return;
        event.preventDefault();
        event.stopPropagation();
        setIsOpen(false);
        rowRef.current?.focus();
      }}
    >
      <button
        ref={rowRef}
        type="button"
        className={`tool-v3-row tool-v3-row-ordinary tool-v3-patch-row ${statusClass}`}
        aria-expanded={hasFiles ? isOpen : undefined}
        aria-controls={hasFiles ? listId : undefined}
        onClick={() => {
          if (!hasFiles) return;
          if (isOpen && listRef.current?.contains(document.activeElement)) {
            rowRef.current?.focus();
          }
          setIsOpen(!isOpen);
        }}
      >
        <span
          className={`tool-v3-status-dot ${statusClass}`}
          aria-hidden="true"
        />
        <span className="tool-v3-row-main">
          <strong>apply_patch</strong>
          {hasFiles ? <ToolDisclosure isOpen={isOpen} /> : null}
          <span>
            {hasFiles ? t("patchFiles", { count: item.changes.length }) : t("patchNoFiles")}
          </span>
        </span>
        <span className="tool-v3-row-meta">
          <span>
            {label}
            {status !== "completed" ? ` · ${t("patchProposal")}` : ""}
          </span>
          {hasFiles ? (
            total ? (
              <Counts value={total} />
            ) : (
              <span className="patch-state">{t("patchIncomplete")}</span>
            )
          ) : null}
          {timestamp ? <time>{timestamp}</time> : null}
        </span>
      </button>
      {hasFiles ? (
        <div
          ref={listRef}
          id={listId}
          className="tool-v3-list"
          role="group"
          aria-label={t("patchFilesLabel")}
          hidden={!isOpen}
        >
          <PatchFileRows item={item} onOpenRecordedPatch={onOpenRecordedPatch} />
        </div>
      ) : null}
      <span className="sr-only" role="status" aria-live="polite">
        {announcement}
      </span>
    </div>
  );
}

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
  const renderMentionButton = () => (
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
  );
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
            {renderMentionButton()}
            {!lifecycle ? (
              <time className="inter-agent-time">{entry.timestamp}</time>
            ) : null}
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
              renderMentionButton()
            ) : null}
            {presentation.chips && presentation.chips.length > 0 ? (
              <div className="inter-agent-chips">
                {presentation.chips.map((chip) => (
                  <span key={chip} className="inter-agent-chip">
                    {chip}
                  </span>
                ))}
              </div>
            ) : null}
            {lifecycle && presentation.status ? (
              <div className="inter-agent-lifecycle-status" role="status">
                <span aria-hidden="true">●</span>
                <strong>{presentation.status}</strong>
                <time className="inter-agent-time">{entry.timestamp}</time>
              </div>
            ) : null}
            <div
              id={contentId}
              className={`inter-agent-message-content ${
                selectedEntryId === entry.id ? "selected" : ""
              }`}
              data-tool-transaction-id={entry.id}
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
            <div
              className={`inter-agent-message-controls ${
                incoming || neutral ? "incoming" : ""
              }`}
            >
              <IconButton
                className="inter-agent-inspect"
                label={tConversation("inspectMessage")}
                title={tConversation("inspectMessage")}
                data-tool-transaction-id={entry.id}
                onClick={(event) =>
                  onInspectEntry?.(entry.id, event.currentTarget)
                }
              >
                <SearchIcon />
              </IconButton>
              {hasLongContent ? (
                <IconButton
                  className={`inter-agent-expand${isExpanded ? " is-open" : ""}`}
                  label={
                    isExpanded
                      ? tConversation("showLess")
                      : tConversation("showFull")
                  }
                  title={
                    isExpanded
                      ? tConversation("showLess")
                      : tConversation("showFull")
                  }
                  aria-expanded={isExpanded}
                  aria-controls={contentId}
                  onClick={() => onToggleOpen?.(!isExpanded)}
                >
                  <ChevronDownIcon />
                </IconButton>
              ) : null}
            </div>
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
  // Object URLs handed to a new tab are revoked after a bounded window; the
  // timers are tracked so unmounting clears them instead of leaking.
  const pendingObjectUrlTimersRef = useRef<Set<number>>(new Set());
  useEffect(() => {
    const timers = pendingObjectUrlTimersRef.current;
    return () => {
      for (const timer of timers) clearTimeout(timer);
      timers.clear();
    };
  }, []);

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
    // The new tab may still be loading the blob; keep it alive for a bounded
    // window and release it on unmount too (the timer used to leak).
    const timer = window.setTimeout(() => {
      pendingObjectUrlTimersRef.current.delete(timer);
      URL.revokeObjectURL(objectUrl);
    }, 30_000);
    pendingObjectUrlTimersRef.current.add(timer);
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

/**
 * All inbound inputs render on the right. Client inputs mirror ordinary user
 * messages (visible 42px avatar, flex:1 main column) while external/unknown
 * sources keep the narrower 62% column without an avatar. Consecutive
 * same-source inputs are merged upstream into one cell, so this row shows a
 * single source header followed by the stack of bubbles. `input_id` is never
 * shown inline; it stays as `data-mcp-input-id` for provenance and
 * accessibility.
 */
export const McpInputClusterRow = memo(function McpInputClusterRow({
  entries,
}: McpInputRowProps) {
  const first = entries[0];
  const source = first?.mcpInput?.source;
  const kind = source?.kind;
  const label = source?.label?.trim();
  const lark = first?.mcpInput?.lark;
  const heading = mcpInputClusterHeading(kind, label, lark);
  const icon = mcpInputClusterIcon(kind);
  const firstTimestamp = first?.timestamp ?? "";
  const isClient = kind === "client";

  return (
    <article
      className={`mcp-input-row mcp-input-row-user message-row-user${isClient ? " mcp-input-row-client" : ""}`}
      data-conversation-row="mcp-input"
      data-conversation-entry-ids={entries.map((entry) => entry.id).join(" ")}
      data-mcp-input-kind={kind ?? "unknown"}
      data-lark-chat-type={lark?.chatType ?? undefined}
      data-lark-chat-id={lark?.chatId ?? undefined}
      data-lark-thread-id={lark?.threadId ?? undefined}
      data-lark-sender-type={lark?.senderType ?? undefined}
    >
      {isClient ? (
        <div className="message-avatar user">
          <UserIcon />
        </div>
      ) : null}
      <div className="message-main mcp-input-main">
        <div className="message-head mcp-input-head">
          <strong className="mcp-input-source">
            {icon}
            <span>{heading}</span>
          </strong>
          <time className="mcp-input-time">{firstTimestamp}</time>
        </div>
        <div className="message-stack mcp-input-stack">
          {entries.map((entry) => (
            <div
              key={entry.id}
              className="message-bubble mcp-input-bubble"
            >
              {entry.mcpInput?.lark?.quoted ? (
                <LarkQuotedMessageBlock quoted={entry.mcpInput.lark.quoted} />
              ) : null}
              <div className="mcp-input-body">
                <MarkdownContent text={entry.text} />
              </div>
              <ConversationAttachments entry={entry} />
            </div>
          ))}
        </div>
      </div>
    </article>
  );
});

/**
 * Compact quote of the message a Lark inbound message replied to. Mirrors the
 * reply card's quote style: a left rule, the quoted sender/time line, and the
 * content clamped to three lines with a title tooltip. Long quotes expand in
 * place via the existing Show full / Show less copy. Renders nothing when the
 * envelope carried no usable quoted facts.
 */
function LarkQuotedMessageBlock({ quoted }: { quoted: LarkQuotedMessage }) {
  const { t: tConversation, locale } = useI18n("conversation");
  const [expanded, setExpanded] = useState(false);
  const content = quoted.content ?? "";
  const isLong =
    content.length > LARK_QUOTED_PREVIEW_CHARS ||
    content.split("\n").length > LARK_QUOTED_PREVIEW_LINES;
  const senderLabel = quoted.senderName ?? tConversation("larkQuotedUnknownSender");
  const time = useMemo(
    () => formatLarkQuotedTime(quoted.createTime, locale),
    [quoted.createTime, locale],
  );
  return (
    <blockquote
      className="lark-quoted"
      data-conversation-quoted="lark"
      data-expanded={isLong ? expanded : undefined}
      aria-label={tConversation("larkQuotedMessage")}
    >
      <div className="lark-quoted-meta">
        <strong>{senderLabel}</strong>
        {time ? <time>{time}</time> : null}
      </div>
      {content ? (
        <>
          <div
            className={`lark-quoted-content${isLong && !expanded ? " is-clamped" : ""}`}
            title={content}
          >
            {content}
          </div>
          {isLong ? (
            <IconButton
              className={`lark-quoted-toggle${expanded ? " is-open" : ""}`}
              label={
                expanded
                  ? tConversation("showLess")
                  : tConversation("showFull")
              }
              title={
                expanded
                  ? tConversation("showLess")
                  : tConversation("showFull")
              }
              aria-expanded={expanded}
              onClick={() => setExpanded((current) => !current)}
            >
              <ChevronDownIcon />
            </IconButton>
          ) : null}
        </>
      ) : null}
    </blockquote>
  );
}

const LARK_QUOTED_PREVIEW_CHARS = 140;
const LARK_QUOTED_PREVIEW_LINES = 3;

/// Lark's `create_time` is a millisecond epoch string; render it as a local
/// clock time in the active locale. Unparseable values are omitted instead of
/// showing raw epoch digits.
function formatLarkQuotedTime(
  createTime: string | null,
  locale: ReturnType<typeof useI18n>["locale"],
): string | null {
  if (!createTime) {
    return null;
  }
  const value = Number(createTime);
  if (!Number.isFinite(value) || value <= 0) {
    return null;
  }
  // Feishu emits milliseconds; tolerate a seconds-precision value too.
  const seconds = value >= 1e11 ? value / 1000 : value;
  return createClockTimeFormatter(locale)(seconds);
}

function mcpInputClusterHeading(
  kind: "client" | "agent" | "event" | "external_app" | undefined,
  label: string | undefined,
  lark:
    | {
        chatId: string | null;
        chatType: "p2p" | "group" | null;
        threadId: string | null;
        senderType: string | null;
      }
    | undefined,
) {
  const t = getTranslator("conversation");
  switch (kind) {
    case "client":
      return t("you");
    case "agent":
      return label ? `${t("agentSource")} · ${label}` : t("agentSource");
    case "event":
      return label ? `${t("eventSource")} · ${label}` : t("eventSource");
    case "external_app":
      if (lark) {
        const chatLabel = lark.chatType
          ? t(lark.chatType === "p2p" ? "larkChatP2p" : "larkChatGroup")
          : null;
        const threadLabel = lark.threadId ? t("larkChatThread") : null;
        const base = label || t("externalSource");
        const parts = [base, chatLabel, threadLabel].filter(
          (part): part is string => Boolean(part),
        );
        return parts.join(" · ");
      }
      return label ? `${t("externalSource")} · ${label}` : t("externalSource");
    default:
      return label ? `${t("externalSource")} · ${label}` : t("externalSource");
  }
}

function mcpInputClusterIcon(
  kind: "client" | "agent" | "event" | "external_app" | undefined,
) {
  switch (kind) {
    case "client":
      return null;
    case "agent":
      return <span className="mcp-input-source-icon"><RobotIcon /></span>;
    case "event":
      return <span className="mcp-input-source-icon"><BellIcon /></span>;
    case "external_app":
    default:
      return <span className="mcp-input-source-icon"><ChatBubbleIcon /></span>;
  }
}

/**
 * Outer "N activities" fold that collapses a run of left-side activity cells
 * between messages. Collapsed by default. Expanded, it mounts the child cells
 * unchanged (existing `ToolRow`/`MessageRow`/`EventRow`), so the inner tool-v3
 * group keeps its own second-level collapse.
 */
export const ActivityFoldRow = memo(function ActivityFoldRow({
  entries,
  cells,
  inProgress,
  isOpen,
  onToggleOpen,
  selectedToolEntryId,
  inspectableToolTransactionIds,
  isToolInspectorOpen,
  onSelectToolTransaction,
  onNavigateToAgent,
  onOpenLocalFile,
  onOpenUserLink,
  onInspectAnnotation,
  onOpenRecordedPatch,
}: ActivityFoldRowProps) {
  const { t: tConversation } = useI18n("conversation");
  const headerRef = useRef<HTMLButtonElement>(null);
  const bodyId = `activity-fold-${useId()}`;
  const [toolOpenOverrides, setToolOpenOverrides] = useState<
    ReadonlyMap<string, boolean>
  >(() => new Map());
  const handleToolToggleOpen = useCallback((cellId: string, open: boolean) => {
    setToolOpenOverrides((current) => {
      if (current.get(cellId) === open) {
        return current;
      }
      const next = new Map(current);
      next.set(cellId, open);
      return next;
    });
  }, []);
  // One stable callback per child cell id: an inline arrow here would change
  // on every render and defeat ToolRow's memo comparator.
  const toolToggleCallbacksRef = useRef<
    Map<string, (open: boolean) => void>
  >(new Map());
  const toolToggleCallback = (cellId: string) => {
    let callback = toolToggleCallbacksRef.current.get(cellId);
    if (!callback) {
      callback = (open) => handleToolToggleOpen(cellId, open);
      toolToggleCallbacksRef.current.set(cellId, callback);
    }
    return callback;
  };
  useEffect(() => {
    const live = new Set(cells.map((cell) => cell.id));
    for (const cellId of toolToggleCallbacksRef.current.keys()) {
      if (!live.has(cellId)) {
        toolToggleCallbacksRef.current.delete(cellId);
      }
    }
  }, [cells]);
  const count = entries.length;
  const firstTimestamp = entries[0]?.timestamp ?? "";
  const title = inProgress
    ? `${tConversation("activityCount", { count })} · ${tConversation("activityInProgress")}`
    : tConversation("activityCount", { count });

  return (
    <div className="activity-fold" data-conversation-row="activity-fold">
      <button
        ref={headerRef}
        type="button"
        className="fold-head"
        aria-expanded={isOpen}
        aria-controls={bodyId}
        onClick={() => onToggleOpen(!isOpen)}
        onKeyDown={(event) => {
          if (event.key !== "Escape" || !isOpen) return;
          event.preventDefault();
          onToggleOpen(false);
          headerRef.current?.focus();
        }}
      >
        <span className="fold-title">{title}</span>
        <span
          className={`fold-chevron${isOpen ? " is-open" : ""}`}
          data-fold-state={isOpen ? "expanded" : "collapsed"}
          aria-hidden="true"
        >
          <ChevronDownIcon />
        </span>
        <time className="fold-time">{firstTimestamp}</time>
      </button>
      <div id={bodyId} className="fold-body" hidden={!isOpen}>
        {cells.map((cell) => {
          if (cell.kind === "tool") {
            return (
              <ToolRow
                key={cell.id}
                entries={cell.entries}
                isOpen={toolOpenOverrides.get(cell.id) ?? false}
                onToggleOpen={toolToggleCallback(cell.id)}
                selectedEntryId={selectedToolEntryId}
                inspectableEntryIds={inspectableToolTransactionIds}
                isInspectorOpen={isToolInspectorOpen}
                onInspectEntry={onSelectToolTransaction}
                onNavigateToAgent={onNavigateToAgent}
                onOpenUserLink={onOpenUserLink}
                onOpenRecordedPatch={onOpenRecordedPatch}
              />
            );
          }
          if (cell.kind === "message") {
            return (
              <MessageRow
                key={cell.id}
                entries={cell.entries}
                onOpenLocalFile={onOpenLocalFile}
                onOpenUserLink={onOpenUserLink}
                onInspectAnnotation={onInspectAnnotation}
              />
            );
          }
          return (
            <EventRow
              key={cell.id}
              entry={cell.entries[0]}
              selectedEntryId={selectedToolEntryId}
              inspectableEntryIds={inspectableToolTransactionIds}
              isInspectorOpen={isToolInspectorOpen}
              onInspectEntry={onSelectToolTransaction}
            />
          );
        })}
      </div>
    </div>
  );
});

function areMessageRowPropsEqual(
  previous: Readonly<MessageRowProps>,
  next: Readonly<MessageRowProps>,
) {
  return (
    previous.entries === next.entries &&
    previous.onOpenLocalFile === next.onOpenLocalFile &&
    previous.onOpenUserLink === next.onOpenUserLink &&
    previous.onInspectAnnotation === next.onInspectAnnotation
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
    previous.onInspectEntry === next.onInspectEntry &&
    previous.onNavigateToAgent === next.onNavigateToAgent &&
    previous.onOpenUserLink === next.onOpenUserLink &&
    previous.onOpenRecordedPatch === next.onOpenRecordedPatch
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
