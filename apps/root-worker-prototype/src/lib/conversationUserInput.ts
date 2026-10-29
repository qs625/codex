export type ConversationUserInputContent = Array<{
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
  selections?: Array<{
    id: string;
    summary: string;
    ordinal?: number;
    comment?: string;
    selectorHint?: string;
    role?: string | null;
  }>;
}>;

export type ConversationAnnotationUserInput = {
  type: "conversationAnnotation";
  id: string;
  destinationThreadId: string;
  source:
    | {
        type: "browser_dom";
        annotationSessionId: string;
        browserTabId: string;
        pageUrl: string;
        pageTitle: string;
      }
    | { type: "app_dom"; surface: "morpheus_app" };
  comment: string;
  selections: Array<{
    type: "browser_dom" | "app_dom";
    id: string;
    summary: string;
    ordinal?: number;
    comment?: string;
    selectorHint?: string;
    role?: string | null;
  }>;
};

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
  return content
    .filter(
      (item): item is ConversationAnnotationUserInput =>
      item.type === "conversationAnnotation" &&
      typeof item.id === "string" &&
      (item.source?.type === "browser_dom" ||
        item.source?.type === "app_dom") &&
      typeof item.destinationThreadId === "string" &&
      typeof item.comment === "string" &&
      Array.isArray(item.selections),
    )
    .map((annotation) =>
      annotation.source.type === "app_dom"
        ? {
            ...annotation,
            selections: annotation.selections.map((selection, index) => {
              const ordinal =
                typeof selection.ordinal === "number" &&
                selection.ordinal > 0
                  ? selection.ordinal
                  : index + 1;
              const comment = selection.comment || annotation.comment;
              return {
                ...selection,
                ordinal,
                comment,
                summary: `#${ordinal} ${selection.summary}${
                  comment ? ` — ${comment}` : ""
                }`,
              };
            }),
          }
        : annotation,
    );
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
