import type { Thread, ThreadItem, ThreadLifecycleStatus } from "../types";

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
      "Related thread",
    lifecycleLabel: relatedThreadLifecycleLabel(thread.lifecycleStatus),
    recentActivity,
  };
}

export function relatedThreadLifecycleLabel(
  lifecycleStatus: ThreadLifecycleStatus,
): string {
  switch (lifecycleStatus.type) {
    case "initializing":
      return "Initializing";
    case "active":
      if (lifecycleStatus.activeFlags.includes("waitingOnApproval")) {
        return "Waiting for approval";
      }
      if (lifecycleStatus.activeFlags.includes("waitingOnUserInput")) {
        return "Waiting for input";
      }
      return "Running";
    case "waiting":
      switch (lifecycleStatus.reason) {
        case "child":
          return "Waiting for subagent";
        case "command":
          return "Waiting for command";
        case "eventSubscription":
          return "Waiting for event";
      }
    case "systemError":
      return "System error";
    case "final":
      switch (lifecycleStatus.result.type) {
        case "completed":
          return "Completed";
        case "errored":
          return "Failed";
        case "interrupted":
        case "runtimeRestartInterrupted":
          return "Interrupted";
        case "shutdown":
          return "Shut down";
      }
  }
}

function recentMessageFromItem(item: ThreadItem): string | null {
  if (item.type === "agentMessage") {
    const text = boundedMessageText(item.text);
    return text ? `Agent: ${text}` : null;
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
      `You: Sent annotation “${singleLine(
        annotation.selections[0].summary,
      )}”`,
      RELATED_THREAD_ACTIVITY_TEXT_LIMIT + "You: ".length,
    );
  }

  const text = boundedMessageText(
    item.content
      .map((part) => (typeof part.text === "string" ? part.text : ""))
      .filter(Boolean)
      .join("\n"),
  );
  return text ? `You: ${text}` : null;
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
