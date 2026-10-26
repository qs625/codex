import type {
  ConversationCell,
  InjectedContextSelection,
  ThreadItem,
} from "../types";

export type ContextSectionKind =
  | "skills"
  | "plugins"
  | "apps"
  | "agents"
  | "workflows"
  | "permissions"
  | "agentRole"
  | "generic";

export type ContextSectionPresentation = {
  kind: ContextSectionKind;
  eyebrow: string;
  summaryLabel: string;
  scanLines: string[];
  isEmpty: boolean;
};

export type InjectedContextItem = Extract<
  ThreadItem,
  { type: "injectedContext" }
>;

const MAX_SCAN_LINES = 6;
const MAX_SCAN_LINE_CHARS = 120;

export function contextSectionKind(label: string): ContextSectionKind {
  const normalized = label.trim().toLowerCase().replaceAll(/[\s_-]+/g, " ");
  if (normalized === "skills" || normalized === "skill") {
    return "skills";
  }
  if (normalized === "plugins" || normalized === "plugin") {
    return "plugins";
  }
  if (normalized === "apps" || normalized === "app") {
    return "apps";
  }
  if (
    normalized === "agents" ||
    normalized === "agent types" ||
    normalized === "agent definitions"
  ) {
    return "agents";
  }
  if (normalized === "workflows" || normalized === "workflow") {
    return "workflows";
  }
  if (
    normalized === "permissions" ||
    normalized === "permission instructions"
  ) {
    return "permissions";
  }
  if (normalized === "agent role" || normalized === "role") {
    return "agentRole";
  }
  return "generic";
}

export function buildContextSectionPresentation(
  label: string,
  text: string,
): ContextSectionPresentation {
  const kind = contextSectionKind(label);
  const copy = presentationCopy(kind);
  return {
    kind,
    ...copy,
    scanLines: contextScanLines(text),
    isEmpty: text.length === 0,
  };
}

export function contextScanLines(text: string): string[] {
  const lines: string[] = [];
  const seen = new Set<string>();
  for (const rawLine of text.split(/\r?\n/)) {
    const normalized = rawLine
      .trim()
      .replace(/^#{1,6}\s+/, "")
      .replace(/^[-*+]\s+/, "")
      .replace(/^\d+[.)]\s+/, "")
      .trim();
    if (!normalized || seen.has(normalized)) {
      continue;
    }
    seen.add(normalized);
    lines.push(
      normalized.length > MAX_SCAN_LINE_CHARS
        ? `${normalized.slice(0, MAX_SCAN_LINE_CHARS - 1)}…`
        : normalized,
    );
    if (lines.length === MAX_SCAN_LINES) {
      break;
    }
  }
  return lines;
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
  kind: ContextSectionKind,
): Pick<ContextSectionPresentation, "eyebrow" | "summaryLabel"> {
  switch (kind) {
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
    case "generic":
      return { eyebrow: "Context", summaryLabel: "Context UI summary" };
  }
}

function utf8ByteLength(value: string): number {
  return new TextEncoder().encode(value).byteLength;
}
