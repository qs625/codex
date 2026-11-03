import { normalizeLegacyAppDomSelectionIdentity } from "./appDomAnnotation";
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
      ? `Activated ${skillCount} skill${skillCount === 1 ? "" : "s"}.`
      : "") ||
    (imageCount > 0
      ? `Attached ${imageCount} image${imageCount === 1 ? "" : "s"}.`
      : "")
  );
}

export function annotationsFromUserInput(
  content: ConversationUserInputContent,
): ConversationAnnotationUserInput[] {
  const annotations: ConversationAnnotationUserInput[] = [];
  for (const annotation of content) {
    if (
      annotation.type !== "conversationAnnotation" ||
      typeof annotation.id !== "string" ||
      typeof annotation.destinationThreadId !== "string" ||
      typeof annotation.comment !== "string" ||
      !annotation.source ||
      !Array.isArray(annotation.selections)
    ) {
      continue;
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
      annotations.push({
        type: "conversationAnnotation",
        id: annotation.id,
        destinationThreadId: annotation.destinationThreadId,
        source: annotation.source,
        comment: annotation.comment,
        selections,
      });
      continue;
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
    annotations.push({
      type: "conversationAnnotation",
      id: annotation.id,
      destinationThreadId: annotation.destinationThreadId,
      source: annotation.source,
      comment: annotation.comment,
      selections,
    });
  }
  return annotations;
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
      label: item.name ?? `Image ${index + 1}`,
      url: item.image_url ?? item.imageUrl,
    }));
  return [...skillAttachments, ...imageAttachments];
}
