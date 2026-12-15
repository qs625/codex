import type { Thread, ThreadItem, ThreadLifecycleStatus } from "../types";
import { getTranslator } from "../i18n";
import "../i18n/catalogs/conversation";

export const RELATED_THREAD_ACTIVITY_TEXT_LIMIT = 160;

export type RelatedThreadContext = {
  threadId: string;
  title: string;
  lifecycleLabel: string;
  recentActivity: string | null;
};

export function deriveRelatedThreadContext(
  thread: Thread,
): RelatedThreadContext {
  let recentActivity: string | null = null;

  for (const turn of thread.turns) {
    for (const item of turn.items) {
      const message = recentMessageFromItem(item);
      if (message) {
        recentActivity = message;
      }
    }
  }

  return {
    threadId: thread.threadId ?? thread.id,
    title:
      thread.agentPath?.trim() ||
      thread.path?.trim() ||
      thread.name?.trim() ||
      thread.agentNickname?.trim() ||
      getTranslator("conversation")("relatedThread"),
    lifecycleLabel: relatedThreadLifecycleLabel(thread.lifecycleStatus),
    recentActivity,
  };
}

export function relatedThreadLifecycleLabel(
  lifecycleStatus: ThreadLifecycleStatus,
): string {
  const t = getTranslator("conversation");
  switch (lifecycleStatus.type) {
    case "initializing":
      return t("initializing");
    case "active":
      if (lifecycleStatus.activeFlags.includes("waitingOnApproval")) {
        return t("waitingApproval");
      }
      if (lifecycleStatus.activeFlags.includes("waitingOnUserInput")) {
        return t("waitingInput");
      }
      return t("running");
    case "waiting":
      switch (lifecycleStatus.reason) {
        case "child":
          return t("waitingAgent");
        case "command":
          return t("waitingCommand");
        case "eventSubscription":
          return t("waitingEvent");
        case "retrying":
          return t("waitingRetrying");
      }
    case "systemError":
      return t("systemError");
    case "final":
      switch (lifecycleStatus.result.type) {
        case "completed":
          return t("completed");
        case "errored":
          return t("failed");
        case "cancelled":
        case "interrupted":
          return t("interrupted");
        case "shutdown":
          return t("shutdown");
      }
  }
}

function recentMessageFromItem(item: ThreadItem): string | null {
  const t = getTranslator("conversation");
  if (item.type === "agentMessage") {
    const text = boundedMessageText(item.text);
    return text ? t("agentMessage", { text }) : null;
  }
  if (item.type !== "userMessage") {
    return null;
  }

  const annotation = item.content.find(
    (part) =>
      part.type === "conversationAnnotation" &&
      Array.isArray(part.selections) &&
      part.selections.length > 0,
  );
  if (annotation?.selections?.[0]?.summary) {
    return truncateText(
      t("sentAnnotation", { summary: singleLine(annotation.selections[0].summary) }),
      RELATED_THREAD_ACTIVITY_TEXT_LIMIT + "You: ".length,
    );
  }

  const text = boundedMessageText(
    item.content
      .map((part) => (typeof part.text === "string" ? part.text : ""))
      .filter(Boolean)
      .join("\n"),
  );
  return text ? t("userMessage", { text }) : null;
}

function boundedMessageText(text: string): string {
  return truncateText(singleLine(text), RELATED_THREAD_ACTIVITY_TEXT_LIMIT);
}

function singleLine(text: string): string {
  return text.replace(/\s+/g, " ").trim();
}

function truncateText(text: string, limit: number): string {
  if (text.length <= limit) {
    return text;
  }
  if (limit <= 1) {
    return text.slice(0, limit);
  }
  return `${text.slice(0, limit - 1).trimEnd()}…`;
}
