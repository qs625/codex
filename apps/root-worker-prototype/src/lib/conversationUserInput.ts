import { normalizeLegacyAppDomSelectionIdentity } from "./appDomAnnotation";
import "../i18n/catalogs/conversation";
import { getTranslator } from "../i18n";
import type { AppDomAnnotationDescriptor } from "../../../../codex-rs/app-server-protocol/schema/typescript/AppDomAnnotationDescriptor";
import type { UserInput } from "../../../../codex-rs/app-server-protocol/schema/typescript/UserInput";

type RawConversationAnnotationSelection = {
  type?: "browser_dom" | "app_dom";
  id?: string;
  summary?: string;
  ordinal?: number;
  comment?: string;
  selectorHint?: string;
  role?: string | null;
  descriptor?: AppDomAnnotationDescriptor;
};

type ConversationUserInputContent = Array<{
  type: string;
  text?: string;
  image_url?: string;
  imageUrl?: string;
  name?: string;
  path?: string;
  id?: string;
  destinationThreadId?: string;
  source?: ConversationAnnotationUserInput["source"];
  comment?: string;
  selections?: RawConversationAnnotationSelection[];
}>;

export type ConversationAnnotationUserInput = Extract<
  UserInput,
  { type: "conversationAnnotation" }
>;

export function annotationDisplayContent(
  annotation: ConversationAnnotationUserInput,
) {
  return {
    selections: annotation.selections.map((selection) => selection.summary),
    comment: annotation.comment.trim(),
    sourceLabel:
      annotation.source.type === "browser_dom" ? "Browser" : "App",
  };
}

export function formatUserInputContent(
  content: ConversationUserInputContent,
): string {
  const text = content
    .filter((item) => item.type === "text")
    .map((item) => item.text ?? "")
    .join("\n")
    .trim();
  const skillCount = content.filter((item) => item.type === "skill").length;
  const imageCount = content.filter((item) => item.type === "image").length;
  return (
    text ||
    (skillCount > 0
      ? getTranslator("conversation")("activatedSkills", { count: skillCount })
      : "") ||
    (imageCount > 0
      ? getTranslator("conversation")("attachedImages", { count: imageCount })
      : "")
  );
}

// Mirror of the backend's contextual-user markers
// (`codex-rs/context-manager/src/contextual_user_message.rs`). Contextual user
// messages (e.g. `<goal_context>…</goal_context>` produced by
// `record_goal_context`) are model-only context, not something the user typed.
// They must keep rendering as a read-only historical user row, never as a
// client input owned by the user.
const CONTEXTUAL_USER_MARKERS: ReadonlyArray<readonly [string, string]> = [
  ["<agents_instructions>", "</agents_instructions>"],
  ["<environment_context>", "</environment_context>"],
  ["<multiagent_context>", "</multiagent_context>"],
  ["<runtime_activity>", "</runtime_activity>"],
  ["<skill>", "</skill>"],
  ["<user_shell_command>", "</user_shell_command>"],
  ["<turn_aborted>", "</turn_aborted>"],
  ["<subagent_notification>", "</subagent_notification>"],
  ["<goal_context>", "</goal_context>"],
  ["<async_event>", "</async_event>"],
];

function isWrappedMarker(text: string, start: string, end: string): boolean {
  if (!start || !end) {
    return false;
  }
  const trimmedStart = text.trimStart();
  const trimmedEnd = trimmedStart.trimEnd();
  return (
    trimmedStart.slice(0, start.length).toLowerCase() === start.toLowerCase() &&
    trimmedEnd.slice(trimmedEnd.length - end.length).toLowerCase() ===
      end.toLowerCase()
  );
}

/**
 * True when a `userMessage` is actually model-only context (goal continuation,
 * environment context, etc.) rather than a message the user authored. Such
 * items must not be projected into a client input row.
 */
export function isContextualUserMessageContent(
  content: ConversationUserInputContent,
): boolean {
  return content.some(
    (item) =>
      item.type === "text" &&
      CONTEXTUAL_USER_MARKERS.some(([start, end]) =>
        isWrappedMarker(item.text ?? "", start, end),
      ),
  );
}

export function annotationFromUserInput(
  annotation: ConversationUserInputContent[number],
): ConversationAnnotationUserInput | null {
  if (
    annotation.type !== "conversationAnnotation" ||
    typeof annotation.id !== "string" ||
    typeof annotation.destinationThreadId !== "string" ||
    typeof annotation.comment !== "string" ||
    !annotation.source ||
    !Array.isArray(annotation.selections)
  ) {
    return null;
  }
  if (annotation.source.type === "app_dom") {
    const selections: Extract<
      ConversationAnnotationUserInput["selections"][number],
      { type: "app_dom" }
    >[] = [];
    for (const [index, selection] of annotation.selections.entries()) {
      const { descriptor, id, summary } = selection;
      if (
        typeof id !== "string" ||
        typeof summary !== "string" ||
        !descriptor
      ) {
        continue;
      }
      const identity = normalizeLegacyAppDomSelectionIdentity(
        selection,
        index,
        annotation.comment,
      );
      selections.push({
        type: "app_dom",
        id,
        ...identity,
        summary: `#${identity.ordinal} ${summary}${
          identity.comment ? ` — ${identity.comment}` : ""
        }`,
        descriptor,
      });
    }
    return {
      type: "conversationAnnotation",
      id: annotation.id,
      destinationThreadId: annotation.destinationThreadId,
      source: annotation.source,
      comment: annotation.comment,
      selections,
    };
  }
  const selections: Extract<
    ConversationAnnotationUserInput["selections"][number],
    { type: "browser_dom" }
  >[] = [];
  for (const selection of annotation.selections) {
    const { id, selectorHint, summary } = selection;
    if (
      typeof id !== "string" ||
      typeof summary !== "string" ||
      typeof selectorHint !== "string"
    ) {
      continue;
    }
    selections.push({
      type: "browser_dom",
      id,
      summary,
      selectorHint,
      role: selection.role ?? null,
    });
  }
  return {
    type: "conversationAnnotation",
    id: annotation.id,
    destinationThreadId: annotation.destinationThreadId,
    source: annotation.source,
    comment: annotation.comment,
    selections,
  };
}

export function attachmentsFromUserInput(content: ConversationUserInputContent) {
  const skillAttachments = content
    .filter((item) => item.type === "skill")
    .map((item) => ({
      kind: "file" as const,
      label: `/${item.name ?? "skill"}`,
      path: item.path,
    }));
  const imageAttachments = content
    .filter((item) => item.type === "image")
    .map((item, index) => ({
      kind: "image" as const,
      label: item.name ?? getTranslator("conversation")("image", { index: index + 1 }),
      url: item.image_url ?? item.imageUrl,
    }));
  return [...skillAttachments, ...imageAttachments];
}
