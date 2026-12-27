import type {
  InitContextStructured,
  InitContextMcpServersFact,
  Thread,
  ThreadItem,
} from "../types";
import { initText } from "../i18n/catalogs/initContext";
import { assertNever, isRecord, readBrowserLocalStorage } from "./shared";

type ContextSectionPresentation = {
  kind: InitContextStructured["type"] | "exact";
  eyebrow: string;
  summaryLabel: string;
  structured: InitContextStructured | null;
  availability: "structured" | "missing" | "malformed" | "unknown";
};

export type InjectedContextItem = Extract<
  ThreadItem,
  { type: "injectedContext" }
>;

type InitContextSnapshot = {
  item: InjectedContextItem;
  ordinal: number;
  timestampMs: number | null;
  turnId: string;
};

type InitContextThreadPreference = {
  sectionId: string | null;
  modes: Record<string, ContextInspectorMode>;
};

type InitContextPreferencesByThread = Record<
  string,
  InitContextThreadPreference
>;

const INIT_CONTEXT_PREFERENCES_STORAGE_KEY =
  "root-worker-prototype:init-context-preferences";

type InitContextPreferenceStorage = Pick<Storage, "getItem" | "setItem">;

export function collectInitContextSnapshots(
  thread: Thread | null,
): InitContextSnapshot[] {
  if (!thread) {
    return [];
  }
  const snapshots: InitContextSnapshot[] = [];
  for (const turn of thread.turns) {
    for (const item of turn.items) {
      if (item.type !== "injectedContext") {
        continue;
      }
      snapshots.push({
        item: withVisibleInitContextSections(item),
        ordinal: snapshots.length + 1,
        timestampMs:
          item.startedAtMs ??
          item.completedAtMs ??
          (turn.startedAt != null ? turn.startedAt * 1000 : null) ??
          (turn.completedAt != null ? turn.completedAt * 1000 : null) ??
          null,
        turnId: turn.id,
      });
    }
  }
  return snapshots;
}

/**
 * Effective Init Context item for a thread. The right-panel route resolves only
 * the exact effective snapshot; a missing snapshot stays unavailable so the
 * panel can offer its retry action instead of showing an invented empty item.
 */
export function resolveSelectedInitContextItem(
  snapshots: readonly InitContextSnapshot[],
  effectiveId: string | null,
): InjectedContextItem | null {
  if (effectiveId === null) {
    return null;
  }
  return (
    snapshots.find((candidate) => candidate.item.id === effectiveId)?.item ??
    null
  );
}

/**
 * Blank-thread Init Context item. A freshly started thread can receive its
 * initialization context as a live item before `effectiveInitContext` is
 * known, so use the latest initialization snapshot as the blank-state fallback
 * while leaving the right-panel route tied to the effective identity.
 */
export function resolveBlankThreadInitContextItem(
  snapshots: readonly InitContextSnapshot[],
  effectiveId: string | null,
): InjectedContextItem | null {
  if (effectiveId !== null) {
    return resolveSelectedInitContextItem(snapshots, effectiveId);
  }
  for (let index = snapshots.length - 1; index >= 0; index -= 1) {
    const item = snapshots[index]!.item;
    if (
      item.kind === "initialization" ||
      item.injectionReason === "initialization" ||
      item.title === "Initialization Context" ||
      item.title === "Init Context"
    ) {
      return item;
    }
  }
  return null;
}

export function contextSectionPreferenceId(
  item: InjectedContextItem,
  sectionIndex: number,
): string {
  const section = item.sections[sectionIndex];
  return section?.id?.trim() || `index:${sectionIndex}`;
}

export function resolveContextSectionIndex(
  item: InjectedContextItem,
  sectionId: string | null,
): number | null {
  if (sectionId === null) {
    return null;
  }
  const index = item.sections.findIndex(
    (_section, sectionIndex) =>
      contextSectionPreferenceId(item, sectionIndex) === sectionId,
  );
  return index >= 0 ? index : null;
}

export function readInitContextPreferences(
  storage: InitContextPreferenceStorage | null | undefined = readBrowserLocalStorage(),
): InitContextPreferencesByThread {
  if (!storage) {
    return {};
  }
  try {
    const value = storage.getItem(INIT_CONTEXT_PREFERENCES_STORAGE_KEY);
    if (!value) {
      return {};
    }
    const parsed: unknown = JSON.parse(value);
    if (!isRecord(parsed)) {
      return {};
    }
    return Object.fromEntries(
      Object.entries(parsed).flatMap(([threadId, preference]) => {
        if (!isInitContextThreadPreference(preference)) {
          return [];
        }
        return [[threadId, preference]];
      }),
    );
  } catch {
    return {};
  }
}

export function storeInitContextPreferences(
  preferences: InitContextPreferencesByThread,
  storage: InitContextPreferenceStorage | null | undefined = readBrowserLocalStorage(),
) {
  if (!storage) {
    return;
  }
  try {
    storage.setItem(
      INIT_CONTEXT_PREFERENCES_STORAGE_KEY,
      JSON.stringify(preferences),
    );
  } catch {
    // Persistence is best-effort; live panel state remains authoritative.
  }
}

export function buildContextSectionPresentation(
  structured: InitContextStructured | undefined,
  exactText?: string,
  sectionKind?: string,
): ContextSectionPresentation {
  const parsedMcp = parseMcpServersExactText(exactText, sectionKind);
  const result = validateStructuredContext(structured ?? parsedMcp ?? undefined);
  if (result.availability !== "structured") {
    return {
      kind: "exact",
      eyebrow: initText()("context"),
      summaryLabel: initText()("exactSummary"),
      structured: null,
      availability: result.availability,
    };
  }
  return {
    kind: result.structured.type,
    eyebrow: presentationCopy(result.structured.type).eyebrow,
    summaryLabel: presentationCopy(result.structured.type).summaryLabel,
    structured: result.structured,
    availability: "structured",
  };
}

const MCP_SERVERS_HEADING = "## MCP Servers";
const MCP_SERVERS_DESCRIPTION =
  "The following instructions were provided by MCP servers during initialization.";
const MCP_SERVERS_OPEN_TAG = "<mcp_servers_instructions>";
const MCP_SERVERS_CLOSE_TAG = "</mcp_servers_instructions>";

/// Older rollouts emit the MCP Servers section as exact model-visible text with
/// no structured payload. Parse that canonical render on the client so the
/// structured presentation works without changing the app-server protocol.
export function parseMcpServersExactText(
  text: string | undefined,
  sectionKind?: string,
): InitContextMcpServersFact | null {
  if (sectionKind !== "mcpServers" || !isString(text)) {
    return null;
  }
  let body = text.replace(/\r\n?/g, "\n").trim();
  if (body.startsWith(MCP_SERVERS_OPEN_TAG)) {
    body = body.slice(MCP_SERVERS_OPEN_TAG.length);
  }
  if (body.endsWith(MCP_SERVERS_CLOSE_TAG)) {
    body = body.slice(0, -MCP_SERVERS_CLOSE_TAG.length);
  }
  const lines = body.trim().split("\n");
  if (lines[0]?.trim() !== MCP_SERVERS_HEADING) {
    return null;
  }
  const descriptionIndex =
    lines[1]?.trim() === MCP_SERVERS_DESCRIPTION ? 1 : 0;
  if (
    descriptionIndex === 0 &&
    lines[1]?.trim() &&
    !lines[1]!.startsWith("### ")
  ) {
    return null;
  }
  const servers: InitContextMcpServersFact["servers"] = [];
  let current: InitContextMcpServersFact["servers"][number] | null = null;
  for (const line of lines.slice(descriptionIndex + 1)) {
    if (line.startsWith("### ")) {
      const name = line.slice(4).trim();
      if (!name) return null;
      current = { name, instructions: "" };
      servers.push(current);
    } else if (current) {
      current.instructions = current.instructions
        ? `${current.instructions}\n${line}`
        : line;
    } else if (line.trim()) {
      return null;
    }
  }
  for (const server of servers) {
    server.instructions = server.instructions.trim();
    if (!server.instructions) return null;
  }
  return servers.length > 0 ? { type: "mcpServers", servers } : null;
}

/// Sections the server no longer emits but old rollouts may still carry. The
/// "agents" (Agent types) section is removed: the client neither renders nor
/// validates it, and drops it from the Init Context view so historical threads
/// look the same as new ones.
function isRemovedInitContextSection(section: {
  kind?: string;
  structured?: unknown;
}): boolean {
  if (section.kind === "agents") {
    return true;
  }
  return (
    isRecord(section.structured) && section.structured.type === "agents"
  );
}

/// Drops removed sections from an injected-context item while keeping the item
/// identity. Returns the same item object when nothing needs filtering.
export function withVisibleInitContextSections<
  T extends { sections: Array<{ kind?: string; structured?: unknown }> },
>(item: T): T {
  const sections = item.sections.filter(
    (section) => !isRemovedInitContextSection(section),
  );
  if (sections.length === item.sections.length) {
    return item;
  }
  return { ...item, sections };
}

/// Persisted agent-role facts (`InitContextAgentRoleFact`). `name`,
/// `description`, and `roleFilePath` are optional; legacy rollouts also carry
/// `source`, which is ignored on purpose.
type InitContextAgentRoleFields = {
  name: string | null;
  description: string | null;
  roleFilePath: string | null;
};

export function initContextAgentRoleFields(
  structured: unknown,
): InitContextAgentRoleFields {
  if (!isRecord(structured)) {
    return { name: null, description: null, roleFilePath: null };
  }
  return {
    name: isString(structured.name) ? structured.name : null,
    description: isString(structured.description)
      ? structured.description
      : null,
    roleFilePath: isString(structured.roleFilePath)
      ? structured.roleFilePath
      : null,
  };
}

type StructuredValidation =
  | {
      availability: "structured";
      structured: InitContextStructured;
    }
  | {
      availability: "missing" | "malformed" | "unknown";
      structured: null;
    };

function validateStructuredContext(
  structured: InitContextStructured | undefined,
): StructuredValidation {
  if (structured === undefined) {
    return { availability: "missing", structured: null };
  }
  if (!isRecord(structured) || typeof structured.type !== "string") {
    return { availability: "malformed", structured: null };
  }
  const valid = (() => {
    switch (structured.type) {
    case "tools":
      return (
        isArrayOf(structured.tools, isToolFact) &&
        structured.tools.every((tool) => isJsonValue(tool.auditJson))
      );
    case "permissions":
      return (
        isString(structured.approvalPolicy) &&
        isString(structured.sandboxPolicy) &&
        isBoolean(structured.networkAccess) &&
        isArrayOf(structured.writableRoots, isString) &&
        isOptionalNullable(structured.approvalsReviewer, isString) &&
        isBoolean(structured.execPermissionApprovals) &&
        isBoolean(structured.requestPermissionsTool)
      );
    case "apps":
      return isBoolean(structured.available);
    case "skills":
      return (
        isArrayOf(structured.skills, isSkillFact) &&
        isArrayOf(structured.rootAliases, isString) &&
        isFiniteNumber(structured.totalCount) &&
        isFiniteNumber(structured.omittedCount) &&
        isFiniteNumber(structured.truncatedDescriptionChars) &&
        isFiniteNumber(structured.truncatedDescriptionCount)
      );
    case "workflows":
      return (
        isArrayOf(structured.workflows, isWorkflowFact) &&
        isFiniteNumber(structured.omittedCount)
      );
    case "agentRole":
      // `name`, `description`, and `roleFilePath` are optional; a legacy
      // rollout may also carry `source`, which is ignored rather than rejected.
      return (
        isOptionalNullable(structured.name, isString) &&
        isOptionalNullable(
          (structured as { description?: unknown }).description,
          isString,
        ) &&
        isOptionalNullable(
          (structured as { roleFilePath?: unknown }).roleFilePath,
          isString,
        )
      );
    case "environment":
      return (
        isArrayOf(structured.environments, isEnvironmentFact) &&
        isOptionalNullable(structured.currentDate, isString) &&
        isOptionalNullable(structured.timezone, isString) &&
        isOptionalNullable(structured.network, isNetworkFact)
      );
    case "runtimeActivity":
      return (
        isArrayOf(structured.runningCommands, isRunningCommandFact) &&
        isFiniteNumber(structured.activeSubscriptionCount) &&
        isFiniteNumber(structured.pendingPollEventSourceCount) &&
        isFiniteNumber(structured.pendingPollEventItemCount)
      );
    case "mcpServers":
      return (
        isArrayOf(structured.servers, isMcpServerFact) &&
        structured.servers.every((server) => server.instructions.trim().length > 0)
      );
    default:
      return null;
    }
  })();
  if (valid === null) {
    return { availability: "unknown", structured: null };
  }
  return valid
    ? {
        availability: "structured",
        structured: structured as InitContextStructured,
      }
    : { availability: "malformed", structured: null };
}

export type ContextInspectorMode = "structured" | "exact";

type ContextInspectorUiState = {
  itemId: string;
  modes: Record<string, ContextInspectorMode>;
  expandedKeys: ReadonlySet<string>;
};

type ContextInspectorUiAction =
  | { type: "resetItem"; itemId: string }
  | { type: "setMode"; sectionKey: string; mode: ContextInspectorMode }
  | { type: "toggleDisclosure"; disclosureKey: string }
  | { type: "collapseSection"; sectionKey: string };

export function initialContextInspectorUiState(
  itemId: string,
): ContextInspectorUiState {
  return { itemId, modes: {}, expandedKeys: new Set() };
}

export function reduceContextInspectorUiState(
  state: ContextInspectorUiState,
  action: ContextInspectorUiAction,
): ContextInspectorUiState {
  switch (action.type) {
    case "resetItem":
      return action.itemId === state.itemId
        ? state
        : initialContextInspectorUiState(action.itemId);
    case "setMode":
      return {
        ...state,
        modes: { ...state.modes, [action.sectionKey]: action.mode },
      };
    case "toggleDisclosure": {
      const expandedKeys = new Set(state.expandedKeys);
      if (expandedKeys.has(action.disclosureKey)) {
        expandedKeys.delete(action.disclosureKey);
      } else {
        expandedKeys.add(action.disclosureKey);
      }
      return { ...state, expandedKeys };
    }
    case "collapseSection": {
      const prefix = `${action.sectionKey}:`;
      return {
        ...state,
        expandedKeys: new Set(
          [...state.expandedKeys].filter((key) => !key.startsWith(prefix)),
        ),
      };
    }
    default:
      return assertNever(action, "context inspector action");
  }
}

export function contextSectionsCapturedBytes(
  sections: ReadonlyArray<{ text: string }>,
): number {
  return sections.reduce(
    (total, section) => total + utf8ByteLength(section.text),
    0,
  );
}

type ValueGuard = (value: unknown) => boolean;

function isInitContextThreadPreference(
  value: unknown,
): value is InitContextThreadPreference {
  return (
    isRecord(value) &&
    (value.sectionId === null || isString(value.sectionId)) &&
    isRecord(value.modes) &&
    Object.values(value.modes).every(
      (mode) => mode === "structured" || mode === "exact",
    )
  );
}

function isString(value: unknown): value is string {
  return typeof value === "string";
}

function isBoolean(value: unknown): value is boolean {
  return typeof value === "boolean";
}

function isFiniteNumber(value: unknown): value is number {
  return typeof value === "number" && Number.isFinite(value);
}

function isArrayOf(value: unknown, guard: ValueGuard): value is unknown[] {
  return Array.isArray(value) && value.every(guard);
}

function isOptionalNullable(value: unknown, guard: ValueGuard): boolean {
  return value === undefined || value === null || guard(value);
}

function isSkillFact(value: unknown): boolean {
  return (
    isRecord(value) &&
    isString(value.name) &&
    isString(value.description) &&
    isString(value.path) &&
    isString(value.scope)
  );
}

function isWorkflowFact(value: unknown): boolean {
  return (
    isRecord(value) &&
    isString(value.id) &&
    isString(value.name) &&
    isString(value.description) &&
    isString(value.source) &&
    isArrayOf(value.whenToUse, isString)
  );
}

function isEnvironmentFact(value: unknown): boolean {
  return (
    isRecord(value) &&
    isOptionalNullable(value.id, isString) &&
    isString(value.cwd) &&
    isString(value.shell)
  );
}

function isNetworkFact(value: unknown): boolean {
  return (
    isRecord(value) &&
    isArrayOf(value.allowedDomains, isString) &&
    isArrayOf(value.deniedDomains, isString)
  );
}

function isRunningCommandFact(value: unknown): boolean {
  return (
    isRecord(value) &&
    isFiniteNumber(value.commandId) &&
    isString(value.callId) &&
    isString(value.label) &&
    isBoolean(value.tty) &&
    isString(value.notifyOn) &&
    isOptionalNullable(value.latestOutputTail, isString) &&
    isBoolean(value.outputTruncated)
  );
}

function isMcpServerFact(value: unknown): boolean {
  return (
    isRecord(value) &&
    isString(value.name) &&
    value.name.trim().length > 0 &&
    isString(value.instructions)
  );
}

function isToolFact(value: unknown): boolean {
  if (
    !isRecord(value) ||
    !("auditJson" in value) ||
    !isRecord(value.inputSchema) ||
    !isOptionalNullable(value.namespace, isString) ||
    !isOptionalNullable(value.name, isString) ||
    !isOptionalNullable(value.description, isString)
  ) {
    return false;
  }
  switch (value.inputSchema.status) {
    case "complete":
      return (
        "schema" in value.inputSchema &&
        isJsonValue(value.inputSchema.schema) &&
        isFiniteNumber(value.inputSchema.captured_bytes)
      );
    case "omittedDueToSize":
      return (
        isFiniteNumber(value.inputSchema.captured_bytes) &&
        isFiniteNumber(value.inputSchema.max_bytes)
      );
    case "unavailable":
      return true;
    default:
      return false;
  }
}

function isJsonValue(value: unknown): boolean {
  if (
    value === null ||
    typeof value === "string" ||
    typeof value === "boolean"
  ) {
    return true;
  }
  if (isFiniteNumber(value)) {
    return true;
  }
  if (Array.isArray(value)) {
    return value.every(isJsonValue);
  }
  return isRecord(value) && Object.values(value).every(isJsonValue);
}

function presentationCopy(
  kind: InitContextStructured["type"],
): Pick<ContextSectionPresentation, "eyebrow" | "summaryLabel"> {
  const t = initText();
  switch (kind) {
    case "tools":
      return { eyebrow: t("tools"), summaryLabel: t("toolsSummary") };
    case "skills":
      return { eyebrow: t("skills"), summaryLabel: t("skillsSummary") };
    case "apps":
      return { eyebrow: t("apps"), summaryLabel: t("appsSummary") };
    case "workflows":
      return {
        eyebrow: t("workflows"),
        summaryLabel: t("workflowsSummary"),
      };
    case "permissions":
      return {
        eyebrow: t("permissions"),
        summaryLabel: t("permissionsSummary"),
      };
    case "agentRole":
      return {
        eyebrow: t("agentRoleEyebrow"),
        summaryLabel: t("agentRoleSummary"),
      };
    case "environment":
      return { eyebrow: t("environment"), summaryLabel: t("environmentSummary") };
    case "runtimeActivity":
      return { eyebrow: t("runtimeEyebrow"), summaryLabel: t("runtimeSummary") };
    case "mcpServers":
      return { eyebrow: t("mcpServers"), summaryLabel: t("mcpServersSummary") };
    default:
      // Client no longer renders multi-agent context (identity is client-owned
      // and shown in the tree). Any unhandled/removed variant falls back to a
      // neutral label; the section still renders as exact text.
      return { eyebrow: t("context"), summaryLabel: t("exactSummary") };
  }
}

function utf8ByteLength(value: string): number {
  return new TextEncoder().encode(value).byteLength;
}
