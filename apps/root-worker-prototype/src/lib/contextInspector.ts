import type {
  ConversationCell,
  InitContextStructured,
  InjectedContextSelection,
  ThreadItem,
} from "../types";

export type ContextSectionPresentation = {
  kind: InitContextStructured["type"] | "exact";
  eyebrow: string;
  summaryLabel: string;
  structured: InitContextStructured | null;
};

export type InjectedContextItem = Extract<
  ThreadItem,
  { type: "injectedContext" }
>;

export function buildContextSectionPresentation(
  structured: InitContextStructured | undefined,
): ContextSectionPresentation {
  const known = knownStructuredContext(structured);
  if (!known) {
    return {
      kind: "exact",
      eyebrow: "Context",
      summaryLabel: "Exact text",
      structured: null,
    };
  }
  return {
    kind: known.type,
    eyebrow: presentationCopy(known.type).eyebrow,
    summaryLabel: presentationCopy(known.type).summaryLabel,
    structured: known,
  };
}

function knownStructuredContext(
  structured: InitContextStructured | undefined,
): InitContextStructured | null {
  switch (structured?.type) {
    case "tools":
    case "permissions":
    case "apps":
    case "skills":
    case "workflows":
    case "agents":
    case "plugins":
    case "agentRole":
    case "environment":
    case "multiAgentContext":
    case "runtimeActivity":
      return structured;
    default:
      return null;
  }
}

export function contextCapturedBytes(item: InjectedContextItem): number {
  return contextSectionsCapturedBytes(item.sections);
}

export function contextSectionsCapturedBytes(
  sections: ReadonlyArray<{ text: string }>,
): number {
  return sections.reduce(
    (total, section) => total + utf8ByteLength(section.text),
    0,
  );
}

export function findInjectedContextItem(
  threadItems: Iterable<ThreadItem>,
  itemId: string,
): InjectedContextItem | null {
  for (const item of threadItems) {
    if (item.type === "injectedContext" && item.id === itemId) {
      return item;
    }
  }
  return null;
}

export function findVisibleInjectedContextItem(
  cells: Iterable<ConversationCell>,
  selection: InjectedContextSelection,
): InjectedContextItem | null {
  for (const cell of cells) {
    for (const entry of cell.entries) {
      if (
        entry.kind === "context" &&
        entry.id === selection.itemId &&
        entry.injectedContext
      ) {
        return {
          type: "injectedContext",
          id: entry.id,
          kind: entry.injectedContext.kind,
          injectionReason: entry.injectedContext.injectionReason,
          title: entry.injectedContext.title,
          preview: entry.injectedContext.preview,
          sections: entry.injectedContext.sections,
        };
      }
    }
  }
  return null;
}

function presentationCopy(
  kind: InitContextStructured["type"],
): Pick<ContextSectionPresentation, "eyebrow" | "summaryLabel"> {
  switch (kind) {
    case "tools":
      return { eyebrow: "Tools", summaryLabel: "Tool schemas" };
    case "skills":
      return { eyebrow: "Skills", summaryLabel: "Skill context UI summary" };
    case "plugins":
      return { eyebrow: "Plugins", summaryLabel: "Plugin context UI summary" };
    case "apps":
      return { eyebrow: "Apps", summaryLabel: "App context UI summary" };
    case "agents":
      return { eyebrow: "Agents", summaryLabel: "Agent context UI summary" };
    case "workflows":
      return {
        eyebrow: "Workflows",
        summaryLabel: "Workflow context UI summary",
      };
    case "permissions":
      return {
        eyebrow: "Permissions",
        summaryLabel: "Permission context UI summary",
      };
    case "agentRole":
      return {
        eyebrow: "Agent Role",
        summaryLabel: "Agent role UI summary",
      };
    case "environment":
      return { eyebrow: "Environment", summaryLabel: "Runtime environment" };
    case "multiAgentContext":
      return { eyebrow: "Multi-agent", summaryLabel: "Agent topology" };
    case "runtimeActivity":
      return { eyebrow: "Runtime", summaryLabel: "Active runtime work" };
  }
}

function utf8ByteLength(value: string): number {
  return new TextEncoder().encode(value).byteLength;
}
