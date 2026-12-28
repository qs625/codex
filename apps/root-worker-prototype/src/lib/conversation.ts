import "../i18n/catalogs/conversation";
import { outputWitness, type ClientPerformanceOperation, type OutputWitness } from "./clientPerformance";
import { formatNumber, getTranslator } from "../i18n";
import type {
  ConversationCell,
  ConversationEntry,
  InterAgentDisplayContentPart,
  LarkQuotedMessage,
  Thread,
  ThreadItem,
  ThreadLifecycleStatus,
} from "../types";
import { localeStore } from "../i18n";
import {
  buildActiveCommandConversationTail,
  type ConversationFlatItemState,
} from "./conversationActiveCommands";
import { selectRunningActiveCommandItems } from "./activeCommands";
import { buildConversationCells } from "./conversationCompact";
import {
  ARTIFACT_TOOL_NAME,
  MORPHEUS_BROWSER_SERVER_NAME,
  normalizeArtifactArguments,
  normalizeReplyArtifactArguments,
} from "../../electron/artifactTool.cjs";
import {
  createClockTimeFormatter,
  getThreadProviderKind,
  isCommittedContextCompactionItem,
  retainCommittedCompactionHeadAndContinuation,
  timestampMsFromSeconds,
  trimThreadId,
} from "./thread";
import {
  formatMillisecondsDuration,
  formatResponseItemDetails,
  numberOrNull,
  objectOrNull,
  previewInlineText,
  stringOrFallback,
  stringOrNull,
} from "./conversationFormatting";
import {
  attachmentsFromUserInput,
  annotationFromUserInput,
  formatUserInputContent,
  isContextualUserMessageContent,
} from "./conversationUserInput";
import { withVisibleInitContextSections } from "./contextInspector";
import {
  extractEventDrivenSummaryDetails,
  formatCommandExecutionDetails,
  formatEventCommandCallDetails,
  formatStructuredToolDetails,
  summarizeCommandExecution,
  summarizeCommandWait,
  summarizeCommandWriteStdin,
  summarizeEventCommandCall,
  summarizeEventCommandEvent,
  toolCategoryForName,
} from "./conversationToolPresentation";

type ConversationBuildState = {
  presentationLocale: string;
  threadId: string | null;
  author: string | null;
  flatItems: ConversationFlatItemState[];
  entries: ConversationEntry[];
  cells: ConversationCell[];
};

const AGENT_STATUS_PREVIEW_MAX_CHARS = 120;
const MAX_EAGER_TOOL_DETAIL_VALUE_UNITS = 32_000;
const LARK_SERVER_NAME = "lark";
const LARK_SOURCE_LABEL = "飞书";

type InputSourceEntry = {
  kind: "client" | "agent" | "event" | "external_app";
  label?: string;
  /// Raw structured `text` of an MCP input, kept so Lark replies can match
  /// their inbound message by parsing `message.id` from Lark's own body.
  rawText?: string;
  text: string;
  /// Parsed Lark envelope, cached here so projection does not parse twice.
  lark?: ParsedLarkInput;
};


type ConversationCompactionBoundary = {
  id: string;
  orderKeyMs: number;
  sequence: number;
  turnIndex: number;
  itemIndex: number;
  committed: boolean;
};

type ConversationProjectionFacts = {
  eventCommandLookup: Map<string, string>;
  inputSourceById: Map<string, InputSourceEntry>;
  /// First external-app inbound input per Lark `message.id`, for reply cards.
  larkSourceByMessageId: Map<string, InputSourceEntry>;
  historyItemIds: Set<string>;
  canonicalToolsItemId: string | undefined;
  latestCompactBoundary: ConversationCompactionBoundary | null;
  supersededCompactSummaryIds: Set<string>;
};

export function buildConversationState(
  thread: Thread | null,
  previous?: ConversationBuildState | null,
  measurement?: ClientPerformanceOperation | null,
): ConversationBuildState {
  if (measurement && !measurement.finished) {
    measurement.turnCount = thread?.turns.length ?? 0;
    measurement.turnItemCount = 0;
  }
  const presentationLocale = localeStore.getSnapshot().locale;
  if (!thread) {
    return {
      presentationLocale,
      threadId: null,
      author: null,
      flatItems: [],
      entries: [],
      cells: [],
    };
  }

  // A build is synchronous. Sample locale/default zone on its first date,
  // without retaining a formatter across builds or creating one for no dates.
  let clock: ReturnType<typeof createClockTimeFormatter> | undefined;
  const formatClockTime = (seconds: number) =>
    (clock ??= createClockTimeFormatter(presentationLocale))(seconds);
  const author = conversationAgentPath(thread);
  const acpThread = getThreadProviderKind(thread) === "acp";
  const canReusePrevious =
    previous?.threadId === thread.id && previous.author === author
      && previous.presentationLocale === presentationLocale;
  const flatItems: ConversationFlatItemState[] = [];
  const {
    canonicalToolsItemId,
    eventCommandLookup,
    inputSourceById,
    larkSourceByMessageId,
    historyItemIds,
    latestCompactBoundary,
    supersededCompactSummaryIds,
  } = collectConversationProjectionFacts(thread);
  const activeCommandItemsById = new Map(
    selectRunningActiveCommandItems(thread).map((item) => [item.id, item]),
  );
  let flatItemIndex = 0;
  let flatItemSequence = 0;
  let latestCompactOrderKeyMs: number | null = null;
  let provisionalContinuationStarted = latestCompactBoundary?.committed ?? true;
  const latestCompactItemId = latestCompactBoundary?.id ?? null;
  let canonicalToolsIncluded = false;

  for (
    let turnIndex = 0;
    turnIndex < thread.turns.length;
    turnIndex += 1
  ) {
    const turn = thread.turns[turnIndex]!;
    if (measurement && !measurement.finished) {
      measurement.turnItemCount! += turn.items.length;
    }
    const turnTimestampSeconds = turn.startedAt ?? turn.completedAt;
    const fallbackTimestampSeconds = turnTimestampSeconds ?? thread.updatedAt;
    const turnTimestamp = formatClockTime(fallbackTimestampSeconds);
    const turnOrderKeyMs = timestampMsFromSeconds(
      turnTimestampSeconds ?? thread.updatedAt,
    );
    const firstItemIndex =
      latestCompactBoundary && turnIndex === latestCompactBoundary.turnIndex
        ? latestCompactBoundary.itemIndex
        : 0;
    let turnItems: ThreadItem[];
    if (
      latestCompactBoundary &&
      turnIndex < latestCompactBoundary.turnIndex
    ) {
      turnItems = turn.items.filter(
        (item) =>
          item.id === canonicalToolsItemId &&
          item.type === "injectedContext" &&
          (item.kind === "initializationTools" ||
            item.kind === "compactionTools"),
      );
    } else if (
      latestCompactBoundary &&
      turnIndex === latestCompactBoundary.turnIndex
    ) {
      const retainedItems = latestCompactBoundary.committed
        ? retainCommittedCompactionHeadAndContinuation(
            turn.items,
            firstItemIndex,
          )
        : retainProvisionalCompactionHeadAndContinuation(
            turn.items,
            firstItemIndex,
          );
      provisionalContinuationStarted ||= retainedItems.some(
        (item) => item.type === "injectedContext",
      );
      turnItems = retainCanonicalToolsBeforeCompactMarker(
        turn.items,
        retainedItems,
        firstItemIndex,
        canonicalToolsItemId,
      );
    } else if (!provisionalContinuationStarted) {
      const continuationIndex = turn.items.findIndex(
        (item) => item.type === "injectedContext",
      );
      turnItems =
        continuationIndex < 0 ? [] : turn.items.slice(continuationIndex);
      provisionalContinuationStarted = continuationIndex >= 0;
    } else {
      turnItems = turn.items.slice(firstItemIndex);
    }

    for (
      let turnItemIndex = 0;
      turnItemIndex < turnItems.length;
      turnItemIndex += 1
    ) {
      const item = turnItems[turnItemIndex]!;
      if (
        item.type === "injectedContext" &&
        (item.kind !== "compactionBoundary" ||
          item.injectionReason !== "compaction")
      ) {
        continue;
      }
      if (
        item.type === "injectedContext" &&
        (item.kind === "initializationTools" ||
          item.kind === "compactionTools") &&
        item.id !== canonicalToolsItemId
      ) {
        continue;
      }
      if (item.id === canonicalToolsItemId) {
        if (canonicalToolsIncluded) {
          continue;
        }
        canonicalToolsIncluded = true;
      }
      if (
        latestCompactItemId &&
        ((item.type === "contextCompaction" &&
          item.id !== latestCompactItemId) ||
          (item.type === "agentMessage" &&
            supersededCompactSummaryIds.has(item.id)))
      ) {
        continue;
      }
      const displayItem = liveCommandDisplayItem(item, activeCommandItemsById);
      const itemTimestamp = formatItemTimestamp(displayItem, formatClockTime);
      // Every item falls back to the turn clock when it has no own time. Tool
      // rows used to stay blank, which made a tool call look like it had no
      // start time at all; the fallback keeps the row readable without
      // fabricating a per-call clock.
      const timestamp = itemTimestamp ?? turnTimestamp;
      const orderKeyMs =
        itemOrderKeyMs(displayItem) ?? turnOrderKeyMs ?? flatItemSequence;
      const previousFlatItem = canReusePrevious
        ? previous.flatItems[flatItemIndex]
        : undefined;
      const rebuiltEntries =
        displayItem.type !== "contextCompaction" &&
        !(
          displayItem.type === "collabAgentMessage" &&
          displayItem.operation === "childCompletion"
        ) &&
        previousFlatItem &&
        previousFlatItem.id === displayItem.id &&
        previousFlatItem.item === displayItem &&
        previousFlatItem.timestamp === timestamp
          ? previousFlatItem.entries
            : buildConversationItemEntries(displayItem, {
              author,
              timestamp,
              eventCommandLookup,
              inputSourceById,
              larkSourceByMessageId,
              threadId: thread.id,
              acpThread,
              suppressLegacyChildCompletion:
                displayItem.type === "collabAgentMessage" &&
                displayItem.operation === "childCompletion" &&
                hasAdjacentMatchingCollabStatus(turnItems, turnItemIndex),
            }).map((entry) => ({
              ...entry,
              turnId: turn.id,
            }));

      flatItems.push({
        id: displayItem.id,
        item: displayItem,
        timestamp,
        orderKeyMs,
        sequence: flatItemSequence,
        entries: rebuiltEntries,
      });
      if (displayItem.type === "contextCompaction") {
        latestCompactOrderKeyMs =
          latestCompactOrderKeyMs === null
            ? orderKeyMs
            : Math.max(latestCompactOrderKeyMs, orderKeyMs);
      }
      flatItemIndex += 1;
      flatItemSequence += 1;
    }
  }

  const activeTail = buildActiveCommandConversationTail({
    thread,
    author,
    timestamp: (item) =>
      formatItemTimestamp(item, formatClockTime) ?? formatClockTime(thread.updatedAt),
    orderKeyMs: (item) => {
      const itemOrderKey =
        itemOrderKeyMs(item) ??
        timestampMsFromSeconds(thread.updatedAt) ??
        flatItemSequence;
      return latestCompactOrderKeyMs === null
        ? itemOrderKey
        : Math.max(itemOrderKey, latestCompactOrderKeyMs);
    },
    sequenceStart: flatItemSequence,
    historyItemIds,
    includeItem: (item) =>
      !isActiveCommandBeforeCompactBoundary(item, latestCompactOrderKeyMs),
    previous: canReusePrevious ? previous : null,
    buildItemEntries: buildConversationItemEntries,
  });
  flatItems.push(...activeTail.flatItems);
  const mergedFlatItems =
    activeTail.flatItems.length === 0
      ? flatItems
      : mergeActiveTailIntoHistory(flatItems, activeTail.flatItems);
  const orderedFlatItems = anchorCompactionToolsInInitContext(
    keepCompactionFlatItemPairsAdjacent(mergedFlatItems),
    canonicalToolsItemId,
    latestCompactBoundary?.committed ? latestCompactItemId : null,
  );
  const entries = orderedFlatItems.flatMap((item) => item.entries);

  return {
    presentationLocale,
    threadId: thread.id,
    author,
    flatItems: orderedFlatItems,
    entries,
    cells: buildConversationCells(
      entries,
      canReusePrevious ? previous?.cells : null,
    ),
  };
}

function retainCanonicalToolsBeforeCompactMarker(
  sourceItems: ThreadItem[],
  retainedItems: ThreadItem[],
  markerIndex: number,
  canonicalToolsItemId: string | undefined,
): ThreadItem[] {
  if (
    !canonicalToolsItemId ||
    retainedItems.some((item) => item.id === canonicalToolsItemId)
  ) {
    return retainedItems;
  }
  const canonicalTools = sourceItems
    .slice(0, markerIndex)
    .find(
      (item) =>
        item.id === canonicalToolsItemId &&
        item.type === "injectedContext" &&
        (item.kind === "initializationTools" ||
          item.kind === "compactionTools"),
    );
  return canonicalTools ? [canonicalTools, ...retainedItems] : retainedItems;
}

function retainProvisionalCompactionHeadAndContinuation(
  items: ThreadItem[],
  markerIndex: number,
) {
  const marker = items[markerIndex];
  if (!marker || marker.type !== "contextCompaction") {
    return [];
  }
  const followingItems = items.slice(markerIndex + 1);
  const summaryId = `${marker.id}:summary`;
  const summary = followingItems.find(
    (item) => item.type === "agentMessage" && item.id === summaryId,
  );
  const continuationIndex = followingItems.findIndex(
    (item) => item.type === "injectedContext",
  );
  const continuation =
    continuationIndex < 0
      ? []
      : followingItems
          .slice(continuationIndex)
          .filter((item) => item.id !== summaryId);
  return [marker, ...(summary ? [summary] : []), ...continuation];
}

function conversationAgentPath(thread: Thread): string {
  const agentPath = thread.agentPath?.trim() ?? "";
  if (/^\/chat_[0-9a-f]{32}$/i.test(agentPath)) {
    return "";
  }
  if (agentPath) {
    return agentPath;
  }
  return "";
}

function keepCompactionFlatItemPairsAdjacent(
  items: ConversationFlatItemState[],
): ConversationFlatItemState[] {
  const compactionIds = new Set(
    items.flatMap((item) =>
      item.item.type === "contextCompaction" ? [item.id] : [],
    ),
  );
  const summaryItemsByCompactionId = new Map<string, ConversationFlatItemState>(
    items.flatMap((item) => {
      if (item.item.type !== "agentMessage") {
        return [];
      }
      const suffix = ":summary";
      if (!item.id.endsWith(suffix)) {
        return [];
      }
      const compactionId = item.id.slice(0, -suffix.length);
      return compactionIds.has(compactionId)
        ? [[compactionId, item] as const]
        : [];
    }),
  );
  const ordered: ConversationFlatItemState[] = [];

  for (const item of items) {
    if (item.item.type === "contextCompaction") {
      ordered.push(item);
      const summaryItem = summaryItemsByCompactionId.get(item.id);
      if (summaryItem) {
        ordered.push(summaryItem);
      }
      continue;
    }
    const suffix = ":summary";
    if (
      item.item.type === "agentMessage" &&
      item.id.endsWith(suffix) &&
      compactionIds.has(item.id.slice(0, -suffix.length))
    ) {
      continue;
    }
    ordered.push(item);
  }

  return ordered;
}

function anchorCompactionToolsInInitContext(
  items: ConversationFlatItemState[],
  canonicalToolsItemId: string | undefined,
  latestCompactItemId: string | null,
): ConversationFlatItemState[] {
  if (!canonicalToolsItemId || !latestCompactItemId) {
    return items;
  }
  const toolsIndex = items.findIndex(
    (item) =>
      item.id === canonicalToolsItemId &&
      item.item.type === "injectedContext" &&
      (item.item.kind === "initializationTools" ||
        item.item.kind === "compactionTools"),
  );
  const compactIndex = items.findIndex(
    (item) => item.id === latestCompactItemId,
  );
  if (toolsIndex < 0 || compactIndex < 0) {
    return items;
  }
  const initContextIndex = items.findIndex(
    (item, index) =>
      index > compactIndex &&
      item.item.type === "injectedContext" &&
      item.item.kind !== "initializationTools" &&
      item.item.kind !== "compactionTools",
  );
  if (initContextIndex < 0) {
    return items;
  }

  const reordered = [...items];
  const [tools] = reordered.splice(toolsIndex, 1);
  if (!tools) {
    return items;
  }
  const adjustedInitContextIndex =
    toolsIndex < initContextIndex ? initContextIndex - 1 : initContextIndex;
  reordered.splice(adjustedInitContextIndex + 1, 0, tools);
  return reordered;
}

function liveCommandDisplayItem(
  item: ThreadItem,
  activeCommandItemsById: ReadonlyMap<string, ThreadItem>,
): ThreadItem {
  if (item.type !== "commandExecution") {
    return item;
  }
  const activeItem = activeCommandItemsById.get(item.id);
  if (!activeItem || activeItem.type !== "commandExecution") {
    return item;
  }
  return {
    ...item,
    ...activeItem,
    startedAtMs: item.startedAtMs ?? activeItem.startedAtMs,
    completedAtMs: activeItem.completedAtMs ?? item.completedAtMs,
  };
}

function isActiveCommandBeforeCompactBoundary(
  item: ThreadItem,
  latestCompactOrderKeyMs: number | null,
) {
  if (latestCompactOrderKeyMs === null) {
    return false;
  }
  const itemOrderKey = itemOrderKeyMs(item);
  return itemOrderKey === null || itemOrderKey < latestCompactOrderKeyMs;
}

function collectConversationProjectionFacts(
  thread: Thread,
): ConversationProjectionFacts {
  const eventCommandLookup = new Map<string, string>();
  const inputSourceById = new Map<string, InputSourceEntry>();
  const larkSourceByMessageId = new Map<string, InputSourceEntry>();
  const historyItemIds = new Set<string>();
  let canonicalToolsItemId: string | undefined;
  let latestCompactBoundary: ConversationCompactionBoundary | null = null;
  const compactSummaryIds = new Set<string>();
  let sequence = 0;

  for (let turnIndex = 0; turnIndex < thread.turns.length; turnIndex += 1) {
    const turn = thread.turns[turnIndex]!;
    const turnTimestampSeconds = turn.startedAt ?? turn.completedAt;
    const turnOrderKeyMs = timestampMsFromSeconds(
      turnTimestampSeconds ?? thread.updatedAt,
    );

    for (let itemIndex = 0; itemIndex < turn.items.length; itemIndex += 1) {
      const item = turn.items[itemIndex]!;
      historyItemIds.add(item.id);
      if (item.type === "userMessage" && !isContextualUserMessageContent(item.content)) {
        const larkInput = parseLarkUserMessageContent(item.content);
        if (larkInput) {
          const sourceEntry: InputSourceEntry = {
            kind: "external_app" as const,
            label: LARK_SOURCE_LABEL,
            rawText: larkInput.rawText,
            text: larkInput.lark.text,
            lark: larkInput.lark,
          };
          inputSourceById.set(item.id, sourceEntry);
          if (larkInput.lark.messageId) {
            inputSourceById.set(larkInput.lark.messageId, sourceEntry);
            if (!larkSourceByMessageId.has(larkInput.lark.messageId)) {
              larkSourceByMessageId.set(larkInput.lark.messageId, sourceEntry);
            }
          }
        } else {
          inputSourceById.set(item.id, {
            kind: "client",
            text: formatUserInputContent(item.content),
          });
        }
      } else if (item.type === "mcpInput" && item.source?.kind) {
        // Lark inbound text is a structured JSON envelope; keep the plain body
        // so reply cards quote readable text, not raw JSON.
        const rawText = item.text ?? "";
        const lark =
          item.source.kind === "external_app" ? parseLarkInputText(rawText) : null;
        const sourceEntry: InputSourceEntry = {
          kind: item.source.kind,
          ...(item.source.label ? { label: item.source.label } : {}),
          ...(rawText ? { rawText } : {}),
          text: lark ? lark.text : rawText,
          ...(lark ? { lark } : {}),
        };
        inputSourceById.set(item.id, sourceEntry);
        // A pre-refactor lark reply stored the platform message id as its
        // `input_id`; index that too so genuine old replies still replay.
        if (lark?.messageId) {
          inputSourceById.set(lark.messageId, sourceEntry);
          if (!larkSourceByMessageId.has(lark.messageId)) {
            larkSourceByMessageId.set(lark.messageId, sourceEntry);
          }
        }
      }
      if (item.type === "eventCommandCall") {
        eventCommandLookup.set(item.subscriptionId, item.id);
      }
      if (
        canonicalToolsItemId === undefined &&
        item.type === "injectedContext" &&
        (item.kind === "initializationTools" ||
          item.kind === "compactionTools")
      ) {
        canonicalToolsItemId = item.id;
      }
      if (item.type === "contextCompaction") {
        compactSummaryIds.add(`${item.id}:summary`);
        const orderKeyMs = itemOrderKeyMs(item) ?? turnOrderKeyMs ?? sequence;
        if (
          latestCompactBoundary === null ||
          orderKeyMs > latestCompactBoundary.orderKeyMs ||
          (orderKeyMs === latestCompactBoundary.orderKeyMs &&
            sequence > latestCompactBoundary.sequence)
        ) {
          latestCompactBoundary = {
            id: item.id,
            orderKeyMs,
            sequence,
            turnIndex,
            itemIndex,
            committed: isCommittedContextCompactionItem(item),
          };
        }
      }
      sequence += 1;
    }
  }

  if (latestCompactBoundary) {
    if (
      !latestCompactBoundary.committed &&
      hasRecoveryContextAfterCompact(thread, latestCompactBoundary)
    ) {
      latestCompactBoundary = {
        ...latestCompactBoundary,
        committed: true,
      };
    }
    compactSummaryIds.delete(`${latestCompactBoundary.id}:summary`);
  }

  return {
    eventCommandLookup,
    inputSourceById,
    larkSourceByMessageId,
    historyItemIds,
    canonicalToolsItemId,
    latestCompactBoundary,
    supersededCompactSummaryIds: compactSummaryIds,
  };
}

function hasRecoveryContextAfterCompact(
  thread: Thread,
  boundary: ConversationCompactionBoundary,
) {
  const compactTurn = thread.turns[boundary.turnIndex];
  return (
    compactTurn?.items.slice(boundary.itemIndex + 1).some(
      (item) =>
        item.type === "injectedContext" &&
        item.kind !== "initializationTools" &&
        item.kind !== "compactionTools",
    ) ?? false
  );
}

function compareConversationFlatItems(
  left: ConversationFlatItemState,
  right: ConversationFlatItemState,
) {
  const leftOrder = left.orderKeyMs ?? Number.POSITIVE_INFINITY;
  const rightOrder = right.orderKeyMs ?? Number.POSITIVE_INFINITY;
  if (leftOrder !== rightOrder) {
    return leftOrder - rightOrder;
  }
  return (left.sequence ?? 0) - (right.sequence ?? 0);
}

function mergeActiveTailIntoHistory(
  flatItems: ConversationFlatItemState[],
  activeTailItems: ConversationFlatItemState[],
) {
  if (activeTailItems.length === 0) {
    return flatItems;
  }
  const activeTailIds = new Set(activeTailItems.map((item) => item.id));
  const historyItems = flatItems.filter((item) => !activeTailIds.has(item.id));
  const sortedActiveTailItems = [...activeTailItems].sort(
    compareConversationFlatItems,
  );
  const orderedItems = [...historyItems];

  for (const activeItem of sortedActiveTailItems) {
    const insertIndex = orderedItems.findIndex((historyItem) => {
      const activeOrder = activeItem.orderKeyMs ?? Number.POSITIVE_INFINITY;
      const historyOrder = historyItem.orderKeyMs ?? Number.POSITIVE_INFINITY;
      if (historyOrder !== activeOrder) {
        return historyOrder > activeOrder;
      }
      return (historyItem.sequence ?? 0) > (activeItem.sequence ?? 0);
    });
    if (insertIndex === -1) {
      orderedItems.push(activeItem);
    } else {
      orderedItems.splice(insertIndex, 0, activeItem);
    }
  }

  return orderedItems;
}

function buildConversationItemEntries(
  item: ThreadItem,
  {
    author,
    timestamp,
    eventCommandLookup = new Map(),
    inputSourceById = new Map(),
    larkSourceByMessageId = new Map(),
    threadId = "",
    acpThread = false,
    suppressLegacyChildCompletion = false,
  }: {
    author: string;
    timestamp: string;
    eventCommandLookup?: Map<string, string>;
    inputSourceById?: Map<string, InputSourceEntry>;
    larkSourceByMessageId?: Map<string, InputSourceEntry>;
    threadId?: string;
    acpThread?: boolean;
    suppressLegacyChildCompletion?: boolean;
  },
): ConversationEntry[] {
  if (item.type === "userMessage") {
    return buildUserMessageEntries(item, timestamp, author, inputSourceById);
  }

  if (item.type === "agentMessage") {
    // A finished agent message with no visible text (empty or whitespace-only)
    // would otherwise render as a lone "…" bubble; drop it entirely. Streaming
    // and in-progress indicators come from thread status, not from this item.
    // Compaction summary placeholders (`<compaction>:summary`) keep rendering
    // while their text is still streaming in.
    const isCompactionSummary = item.id.endsWith(":summary");
    if (!item.text.trim() && !isCompactionSummary) {
      return [];
    }
    const witness = (item as typeof item & { [outputWitness]?: OutputWitness })[outputWitness];
    return [
      {
        id: item.id,
        kind: "message" as const,
        author,
        role: "agent" as const,
        text: item.text || "…",
        ...(witness ? { [outputWitness]: witness } : {}),
        timestamp,
        attachments: [],
        ...(acpThread ? { replyRow: true } : {}),
      },
    ];
  }

  if (item.type === "injectedContext") {
    return buildInjectedContextEntries(item, { author, timestamp });
  }

  if (item.type === "mcpInput") {
    return [buildMcpInputEntry(item, { author, timestamp })];
  }

  if (item.type === "fileChange") {
    return [
      {
        id: item.id,
        kind: "tool" as const,
        fileChange: item,
        author,
        role: "agent" as const,
        text: `apply_patch · ${item.status} · ${item.changes.map(change => change.path).join(", ")}`,
        timestamp,
        attachments: [],
      },
    ];
  }

  if (item.type === "commandExecution") {
    return [
      {
        id: item.id,
        kind: "tool" as const,
        author,
        role: "system" as const,
        text: summarizeCommandExecution(item),
        timestamp,
        attachments: [],
        toolName: item.command,
        toolStatus: item.status,
        toolDurationMs: item.durationMs,
        toolDetails: formatCommandExecutionDetails(item),
        toolCategory: "command",
      },
    ];
  }

  if (item.type === "codeModeCellNotification") {
    // A completed notification with no content has nothing to show; rendering it
    // would leave an empty row. Output/failed/terminated notifications always
    // carry content (or an explicit terminal status), so they still render.
    if (item.content.length === 0 && item.status === "completed") {
      return [];
    }
    const failed = item.status === "failed" || item.status === "terminated";
    const title =
      item.status === "output"
        ? getTranslator("conversation")("commandOutputAvailable")
        : item.status === "completed"
          ? getTranslator("conversation")("commandCompleted")
          : getTranslator("conversation")("commandFailed");
    const status = item.status === "output" ? "received" : failed ? "failed" : "completed";
    return [{
      id: item.id,
      kind: "event" as const,
      author,
      role: "system" as const,
      text: title,
      timestamp,
      attachments: [],
      inputFact: {
        kind: "command",
        title,
        detail: null,
        status,
        inspectItemId: item.originCallId,
      },
    }];
  }

  if (item.type === "commandExecutionNotification") {
    const completed = item.kind === "exit" && item.exitCode === 0;
    const failed =
      item.kind === "exit" &&
      typeof item.exitCode === "number" &&
      item.exitCode !== 0;
    const title = completed
      ? getTranslator("conversation")("commandCompleted")
      : failed
        ? getTranslator("conversation")("commandFailed")
        : item.kind === "output"
          ? getTranslator("conversation")("commandOutputAvailable")
          : item.kind === "exit"
            ? getTranslator("conversation")("commandExitReceived")
            : getTranslator("conversation")("commandUpdated");
    const status = completed ? "completed" : failed ? "failed" : "received";
    return [
      {
        id: item.id,
        kind: "event" as const,
        author,
        role: "system" as const,
        text: title,
        timestamp,
        attachments: [],
        inputFact: {
          kind: "command",
          title,
          detail: null,
          status,
          inspectItemId: item.commandItemId,
        },
      },
    ];
  }

  if (item.type === "commandWait") {
    return [
      {
        id: item.id,
        kind: "event" as const,
        author,
        role: "system" as const,
        text: summarizeCommandWait(item),
        timestamp,
        attachments: [],
      },
    ];
  }

  if (item.type === "commandWriteStdin") {
    return [
      {
        id: item.id,
        kind: "event" as const,
        author,
        role: "system" as const,
        text: summarizeCommandWriteStdin(item),
        timestamp,
        attachments: [],
      },
    ];
  }

  if (item.type === "builtinToolCall") {
    const pollEventProgress = buildPollEventProgress(item);
    return [
      {
        id: item.id,
        kind: "tool" as const,
        author,
        role: "system" as const,
        text: summarizeBuiltinToolCall(item),
        timestamp,
        attachments: [],
        toolName: item.tool,
        toolStatus: item.status,
        ...toolDetails(
          () => formatStructuredToolDetails(item.arguments, item.output),
          [item.arguments, item.output],
        ),
        pollEventProgress,
        toolCategory: toolCategoryForName(item.tool),
      },
    ];
  }

  if (item.type === "collabAgentToolCall") {
    return [
      {
        id: item.id,
        kind: "tool" as const,
        author,
        role: "system" as const,
        text: summarizeCollabAgentToolCall(item),
        timestamp,
        attachments: [],
        toolName: formatCollabAgentToolName(item.tool),
        toolStatus: item.status,
        ...toolDetails(() => formatCollabAgentToolDetails(item), [item]),
        toolCategory: "multiAgent",
        interAgent: buildCollabAgentToolPresentation(item),
      },
    ];
  }

  if (item.type === "collabAgentMessage") {
    if (
      item.operation === "childCompletion" &&
      suppressLegacyChildCompletion
    ) {
      return [];
    }
    return [
      buildCollabAgentMessageEntry(item, {
        id: item.id,
        author,
        timestamp,
      }),
    ];
  }

  if (item.type === "collabAgentStatusUpdate") {
    return [
      buildCollabAgentStatusEntry(item, {
        id: item.id,
        author,
        timestamp,
      }),
    ];
  }

  if (item.type === "contextCompaction") {
    return [buildContextCompactionEntry(item, { author, timestamp })];
  }

  if (item.type === "plan") {
    return [
      {
        id: item.id,
        kind: "event" as const,
        author,
        role: "system" as const,
        text: item.text,
        timestamp,
        attachments: [],
      },
    ];
  }

  if (item.type === "reasoning") {
    return [];
  }

  if (item.type === "eventCommandCall") {
    return [
      {
        id: item.id,
        kind: "tool" as const,
        author,
        role: "system" as const,
        text: summarizeEventCommandCall(item),
        timestamp,
        attachments: [],
        toolName: item.label?.trim() || item.command,
        toolStatus: item.status,
        ...toolDetails(
          () => formatEventCommandCallDetails(item),
          [item.output],
        ),
        toolCategory: "eventDrivenSubscription",
      },
    ];
  }

  if (item.type === "eventCommandEvent") {
    const inspectItemId = eventCommandLookup.get(item.subscriptionId) ?? null;
    return [
      {
        id: item.id,
        kind: "event" as const,
        author,
        role: "system" as const,
        text: summarizeEventCommandEvent(item),
        timestamp,
        attachments: [],
        inputFact: {
          kind: "subscription",
          title: getTranslator("conversation")("subscriptionEvent"),
          detail: item.label?.trim() || item.kind,
          status: "received",
          inspectItemId,
        },
      },
    ];
  }

  if (
    item.type === "dynamicToolCall" ||
    item.type === "mcpToolCall" ||
    item.type === "eventDrivenToolCall"
  ) {
    // A successful `publish_artifact` MCP call (or a `reply` carrying an
    // artifact) renders as an artifact card. The data comes from the persisted
    // item's own `arguments`, so it survives a restart with no client-side
    // store. Legacy `dynamicToolCall` items keep rendering read-only.
    if (item.type === "dynamicToolCall") {
      const artifactEntry = buildArtifactEntryFromDynamicToolCall(
        item,
        author,
        timestamp,
      );
      if (artifactEntry) {
        return [artifactEntry];
      }
    } else if (item.type === "mcpToolCall") {
      const artifactEntry = buildArtifactEntryFromMcpToolCall(
        item,
        author,
        timestamp,
      );
      if (artifactEntry) {
        return [artifactEntry];
      }
      const replyCardEntry = buildReplyCardEntry(
        item,
        author,
        timestamp,
        inputSourceById,
        larkSourceByMessageId,
        threadId,
      );
      if (replyCardEntry) {
        return [replyCardEntry];
      }
      const larkReplyCardEntry = buildLarkReplyCardEntry(
        item,
        author,
        timestamp,
        larkSourceByMessageId,
        threadId,
      );
      if (larkReplyCardEntry) {
        return [larkReplyCardEntry];
      }
      const cloudLarkReplyCardEntry = buildCloudLarkReplyCardEntry(
        item,
        author,
        timestamp,
        larkSourceByMessageId,
        threadId,
      );
      if (cloudLarkReplyCardEntry) {
        return [cloudLarkReplyCardEntry];
      }
      // Client-owned inter-agent tools that send work to another agent
      // (spawn/followup) render as outgoing inter-agent cards, not generic MCP
      // tool rows; query tools (list/read/close) fall back to generic rows.
      const interAgentEntry = buildInterAgentEntryFromMcpToolCall(
        item,
        author,
        timestamp,
      );
      if (interAgentEntry) {
        return [interAgentEntry];
      }
    }
    const structuredOutput =
      item.type === "dynamicToolCall"
        ? item.contentItems
        : item.type === "eventDrivenToolCall"
          ? item.output
          : (item.result ?? item.error);
    return [
      {
        id: item.id,
        kind: "tool" as const,
        author,
        role: "system" as const,
        text: summarizeToolCall(item),
        timestamp,
        attachments: [],
        toolName: item.tool,
        toolStatus: item.status,
        toolDurationMs:
          item.type === "eventDrivenToolCall" ? null : item.durationMs,
        ...toolDetails(
          () => formatStructuredToolDetails(item.arguments, structuredOutput),
          [item.arguments, structuredOutput],
        ),
        toolCategory:
          item.type === "eventDrivenToolCall"
            ? "eventDrivenSubscription"
            : item.type === "mcpToolCall"
              ? "external"
              : toolCategoryForName(item.tool, item.namespace),
      },
    ];
  }

  if (item.type === "eventDrivenTool") {
    return [
      {
        id: item.id,
        kind: "event" as const,
        author,
        role: "system" as const,
        text: summarizeEventDrivenTool(item),
        timestamp,
        attachments: [],
        inputFact: {
          kind: "subscription",
          title: getTranslator("conversation")("subscriptionEvent"),
          detail: item.title,
          status: "received",
        },
      },
    ];
  }

  if (item.type === "workflowRunProgress") {
    return [
      {
        id: item.id,
        kind: "tool" as const,
        author,
        role: "system" as const,
        text: summarizeWorkflowRunProgress(item),
        timestamp,
        attachments: [],
        toolName: getTranslator("conversation")("workflowName", { id: item.event.workflowId }),
        toolStatus: workflowRunProgressStatus(item),
        ...toolDetails(
          () => formatWorkflowRunProgressDetails(item),
          [item.event],
        ),
        toolCategory: "workflow",
      },
    ];
  }

  if (item.type === "threadGoalUpdate") {
    return [
      {
        id: item.id,
        kind: "event" as const,
        author,
        role: "system" as const,
        text: summarizeThreadGoalUpdate(item),
        timestamp,
        attachments: [],
        toolName: getTranslator("conversation")("goal"),
        toolStatus: item.goal.status,
        ...toolDetails(() => formatThreadGoalUpdateDetails(item), [item.goal]),
        toolCategory: "goal",
      },
    ];
  }

  if (item.type === "clientRecovery") {
    return [
      {
        id: item.id,
        kind: "event" as const,
        author,
        role: "system" as const,
        text: [
          getTranslator("conversation")("capsuleRecovery", { reason: item.reason }),
          getTranslator("conversation")("release", { id: item.releaseId }),
          item.fallbackReleaseId
            ? getTranslator("conversation")("fallbackRelease", { id: item.fallbackReleaseId })
            : null,
          getTranslator("conversation")("activation", { id: item.activationId }),
        ]
          .filter((line): line is string => line !== null)
          .join("\n"),
        timestamp,
        attachments: [],
      },
    ];
  }

  if (item.type === "modelStreamRecovery") {
    // Automatic model-stream recovery stays a backend concern: the client
    // keeps the typed protocol item and its replay facts, but renders no row
    // for it (the recovery is silent to the reader).
    return [];
  }

  if (item.type === "webSearch") {
    return [
      {
        id: item.id,
        kind: "event" as const,
        author,
        role: "system" as const,
        text: getTranslator("conversation")("searchedFor", { query: item.query }),
        timestamp,
        attachments: [],
      },
    ];
  }

  if (item.type === "imageGeneration") {
    const label = item.savedPath ? basename(item.savedPath) : getTranslator("conversation")("generatedImage");
    const completed = item.status === "completed";
    const imageUrl = completed ? supportedGeneratedImageUrl(item.imageUrl) : null;
    const hasCompletedImage = completed && Boolean(imageUrl || item.savedPath);
    const failed = item.status === "failed";
    const output = failed
      ? { error: item.result }
      : {
          revisedPrompt: item.revisedPrompt,
          savedPath: item.savedPath,
          imageAvailable: hasCompletedImage,
        };
    return [
      {
        id: item.id,
        kind: "tool" as const,
        author,
        role: "system" as const,
        text: failed
          ? getTranslator("conversation")("imageGenerationFailed")
          : completed
            ? hasCompletedImage
              ? getTranslator("conversation")("generatedImageDone")
              : getTranslator("conversation")("generatedImageUnavailable")
            : getTranslator("conversation")("generatingImage"),
        timestamp,
        toolName: getTranslator("conversation")("imageGeneration"),
        toolStatus: item.status ?? "inProgress",
        ...toolDetails(
          () => formatStructuredToolDetails(item.arguments, output),
          [item.arguments, output],
        ),
        toolCategory: "external",
        attachments: imageUrl
          ? [
              {
                kind: "image" as const,
                label,
                url: imageUrl,
              },
            ]
          : completed && item.savedPath
          ? [
              {
                kind: "image" as const,
                label,
                path: item.savedPath,
              },
            ]
          : [],
      },
    ];
  }

  if (item.type === "imageView") {
    const label = item.path ? basename(item.path) : getTranslator("conversation")("viewedImage");
    return [
      {
        id: item.id,
        kind: "message" as const,
        author,
        role: "agent" as const,
        text: getTranslator("conversation")("viewed", { label }),
        timestamp,
        attachments: item.path
          ? [
              {
                kind: "image" as const,
                label,
                path: item.path,
              },
            ]
          : [],
      },
    ];
  }

  // Every known `ThreadItem` variant is handled above; keep a runtime fallback
  // for items a newer server may send.
  const unknownItem = item as { id: string; type: string };
  return [
    {
      id: unknownItem.id,
      kind: "event" as const,
      author,
      role: "system" as const,
      text: getTranslator("conversation")("unsupportedItem", { type: unknownItem.type }),
      timestamp,
      attachments: [],
    },
  ];
}

function buildUserMessageEntries(
  item: Extract<ThreadItem, { type: "userMessage" }>,
  timestamp: string,
  author: string,
  inputSourceById: Map<string, InputSourceEntry>,
) {
  const annotations = item.content.map(annotationFromUserInput);
  if (!annotations.some((annotation) => annotation !== null)) {
    // A plain user message is the client's own input: project it as a
    // `source.kind = "client"` input row (right-aligned, headed "You") using
    // the backend-generated stable `item.id`. Contextual model-only messages
    // (goal continuation, environment context, …) are not something the user
    // typed, so they keep rendering as read-only user rows.
    if (!isContextualUserMessageContent(item.content)) {
      const larkInput = inputSourceById.get(item.id)?.lark;
      if (larkInput) {
        return [
          buildCloudLarkInputEntry(
            item,
            larkInput,
            author,
            timestamp,
          ),
        ];
      }
      const clientInput = buildClientInputEntry(item, timestamp);
      if (clientInput) {
        return [clientInput];
      }
    }
    const entry = buildOrdinaryUserMessageEntry(item.id, item.content, timestamp);
    return entry.text ? [entry] : [];
  }

  const entries: ConversationEntry[] = [];
  let ordinaryStartIndex = 0;
  const flushOrdinaryInputs = (endIndex: number) => {
    if (ordinaryStartIndex >= endIndex) {
      return;
    }
    const inputs = item.content.slice(ordinaryStartIndex, endIndex);
    const entry = buildOrdinaryUserMessageEntry(
      `${item.id}:content:${ordinaryStartIndex}`,
      inputs,
      timestamp,
    );
    if (entry.text) {
      entries.push(entry);
    }
  };

  item.content.forEach((input, inputIndex) => {
    if (input.type !== "conversationAnnotation") {
      return;
    }
    flushOrdinaryInputs(inputIndex);
    const annotation = annotations[inputIndex];
    if (annotation) {
      entries.push({
        id: `${item.id}:annotation:${inputIndex}`,
        kind: "message",
        author: getTranslator("conversation")("you"),
        role: "user",
        text: "",
        timestamp,
        attachments: [],
        annotation,
        structuredUserInput: input,
        modelInputContent:
          item.modelInputProvenance?.segments.find(
            (segment) => segment.sourceInputIndex === inputIndex,
          )?.content ?? null,
      });
    }
    ordinaryStartIndex = inputIndex + 1;
  });
  flushOrdinaryInputs(item.content.length);
  return entries;
}

/// The cloud control-plane `send_input` path delivers Feishu/Lark inbound
/// messages as a plain `userMessage` whose text is the same structured Lark
/// envelope the desktop Lark server pushes as an `mcpInput`. Project that
/// envelope into the desktop input row shape so the body, source chips and
/// quote render exactly like desktop inbound Feishu messages.
function buildCloudLarkInputEntry(
  item: Extract<ThreadItem, { type: "userMessage" }>,
  lark: ParsedLarkInput,
  author: string,
  timestamp: string,
): ConversationEntry {
  return {
    id: item.id,
    kind: "mcpInput",
    author,
    role: "system",
    text: lark.text,
    timestamp,
    attachments: attachmentsFromUserInput(item.content),
    mcpInput: {
      serverName: LARK_SERVER_NAME,
      source: { kind: "external_app", label: LARK_SOURCE_LABEL },
      lark: {
        chatId: lark.chatId,
        chatType: lark.chatType,
        threadId: lark.threadId,
        senderType: lark.senderType,
        ...(lark.quoted ? { quoted: lark.quoted } : {}),
      },
    },
  };
}

function parseLarkUserMessageContent(
  content: Extract<ThreadItem, { type: "userMessage" }>["content"],
): { lark: ParsedLarkInput; rawText: string } | null {
  const textParts = content.filter((part) => part.type === "text");
  if (textParts.length !== 1) {
    return null;
  }
  const rawText = textParts[0]?.text ?? "";
  const lark = parseLarkInputText(rawText);
  return lark ? { lark, rawText } : null;
}

/// Projects a client-authored user message into a right-aligned input row.
///
/// This is a display-only projection: the model still sees the original
/// `ResponseItem::Message`, and the durable rollout bytes are unchanged. The
/// row id is the backend-generated `UserMessageItem.id`, which is stable across
/// resume because `thread/read` rebuilds display items from the persisted typed
/// `ItemCompleted` event, not from re-parsed response items.
function buildClientInputEntry(
  item: Extract<ThreadItem, { type: "userMessage" }>,
  timestamp: string,
): ConversationEntry | null {
  const text = formatUserInputContent(item.content);
  const attachments = attachmentsFromUserInput(item.content);
  if (!text && attachments.length === 0) {
    return null;
  }
  return {
    id: item.id,
    kind: "mcpInput",
    author: getTranslator("conversation")("you"),
    role: "system",
    text,
    timestamp,
    attachments,
    mcpInput: {
      serverName: "client",
      source: { kind: "client" },
    },
  };
}

function buildOrdinaryUserMessageEntry(
  id: string,
  content: Extract<ThreadItem, { type: "userMessage" }>["content"],
  timestamp: string,
): ConversationEntry {
  return {
    id,
    kind: "message",
    author: getTranslator("conversation")("you"),
    role: "user",
    text: formatUserInputContent(content),
    timestamp,
    attachments: attachmentsFromUserInput(content),
  };
}

function hasAdjacentMatchingCollabStatus(
  items: ThreadItem[],
  itemIndex: number,
) {
  const message = items[itemIndex];
  if (
    !message ||
    message.type !== "collabAgentMessage" ||
    message.operation !== "childCompletion"
  ) {
    return false;
  }
  const messageIdentity = [
    message.senderThreadId,
    message.senderPath,
    message.recipientThreadId,
    message.recipientPath,
  ];
  if (!messageIdentity.every(isNonEmptyString)) {
    return false;
  }
  return [items[itemIndex - 1], items[itemIndex + 1]].some(
    (candidate) => {
      if (
        candidate?.type !== "collabAgentStatusUpdate" ||
        candidate.lifecycleStatus.lifecycleStatus.type !== "final"
      ) {
        return false;
      }
      const candidateIdentity = [
        candidate.senderThreadId,
        candidate.senderPath,
        candidate.recipientThreadId,
        candidate.recipientPath,
      ];
      return (
        candidateIdentity.every(isNonEmptyString) &&
        candidate.senderThreadId === message.senderThreadId &&
        candidate.senderPath === message.senderPath &&
        candidate.recipientThreadId === message.recipientThreadId &&
        candidate.recipientPath === message.recipientPath
      );
    },
  );
}

function isNonEmptyString(value: unknown): value is string {
  return typeof value === "string" && value.trim().length > 0;
}

/**
 * Project a successful `publish_artifact` dynamic tool call into an artifact
 * card.
 *
 * Returns `null` for any other tool, a failed call, or arguments that do not
 * normalize, so the caller falls back to the ordinary tool row. The artifact
 * is rebuilt from the persisted item's `arguments`; there is no client store.
 */
function buildArtifactEntryFromDynamicToolCall(
  item: Extract<ThreadItem, { type: "dynamicToolCall" }>,
  author: string,
  timestamp: string,
): ConversationEntry | null {
  if (item.namespace != null || item.tool !== ARTIFACT_TOOL_NAME) {
    return null;
  }
  if (item.success !== true) {
    return null;
  }
  const normalized = normalizeArtifactArguments(item.arguments);
  if (!normalized.artifact) {
    return null;
  }
  return artifactConversationEntry(item.id, normalized.artifact, author, timestamp);
}

/**
 * Project a successful `publish_artifact` MCP call into an artifact card.
 *
 * `reply` with artifact content is the same persisted shape, so it reuses the
 * arguments as well; only `publish_artifact` is accepted here, and the server
 * is the one that decided the source and payload.
 */
function buildArtifactEntryFromMcpToolCall(
  item: Extract<ThreadItem, { type: "mcpToolCall" }>,
  author: string,
  timestamp: string,
): ConversationEntry | null {
  // Only the client-owned morpheus_browser server may produce these cards; a
  // third-party server exposing the same tool name must not impersonate them.
  if (item.server !== MORPHEUS_BROWSER_SERVER_NAME) {
    return null;
  }
  if (item.status !== "completed" || item.error != null) {
    return null;
  }
  const args = objectOrNull(item.arguments);
  if (!args) {
    return null;
  }
  if (item.tool === ARTIFACT_TOOL_NAME) {
    const normalized = normalizeArtifactArguments(item.arguments);
    return normalized.artifact
      ? artifactConversationEntry(item.id, normalized.artifact, author, timestamp)
      : null;
  }
  // `reply` with artifact content: the persisted arguments carry
  // `{source, content: {type:"artifact", ...}}`.
  if (item.tool !== "reply") {
    return null;
  }
  const content = objectOrNull(args.content);
  if (content?.type !== "artifact") {
    return null;
  }
  const normalized = normalizeReplyArtifactArguments(content);
  return normalized.artifact
    ? artifactConversationEntry(item.id, normalized.artifact, author, timestamp)
    : null;
}

// The TCE control-plane MCP server. Its agent communication tools (spawn a
// sandbox agent, send it input, stop it) surface as the same first-class
// communication cards as the client-owned agent tools. Its Lark tools are
// projected separately (delivered reply cards / ordinary tool rows).
const MORPHEUS_CONTROL_SERVER_NAME = "morpheus_control";

// One card builder per (server, tool). Returning `null` means "not a card":
// the caller falls back to the generic tool row (query/management tools, or a
// communication tool whose required facts are missing). Keeping the mapping
// declarative lets a future server add a row here without growing an if/else
// chain.
type InterAgentCardContext = {
  item: Extract<ThreadItem, { type: "mcpToolCall" }>;
  args: Record<string, unknown>;
  // Typed payload of a persisted CallToolResult (under `structuredContent`),
  // or the raw result when no envelope is present.
  result: Record<string, unknown> | null;
  senderPath: string | null;
  // `"sending"` while the tool is still in progress, else the raw tool status.
  status: string;
};
type InterAgentCardBuilder = (
  ctx: InterAgentCardContext,
) => NonNullable<ConversationEntry["interAgent"]> | null;

function cloudSourceChips(): string[] {
  return [getTranslator("conversation")("sourceCloud")];
}

// Client-owned agent tools. A third-party server exposing the same names must
// not be impersonated, so the mapping is keyed by the exact server name.
function buildClientSpawnAgentCard({
  args,
  result,
  senderPath,
  status,
}: InterAgentCardContext): NonNullable<ConversationEntry["interAgent"]> {
  // spawn_agent has no target path until it allocates one, so fall back to the
  // returned agentPath, then the bare task_name.
  const taskName = stringOrNull(args.task_name);
  const targetPath =
    stringOrNull(result?.agentPath) ?? (taskName ? `/${taskName}` : null);
  const targetPaths = targetPath ? [targetPath] : [];
  const primaryPath = targetPath ?? senderPath ?? "unknown";
  return {
    kind: "spawn",
    direction: "outgoing",
    senderPath,
    agentThreadId: stringOrNull(result?.threadId),
    targetPaths,
    primaryPath,
    title: formatAgentMention(primaryPath),
    body: stringOrNull(args.message),
    status,
    chips: [],
  };
}

function buildClientFollowupCard({
  args,
  result,
  senderPath,
  status,
}: InterAgentCardContext): NonNullable<ConversationEntry["interAgent"]> {
  const targetPath = stringOrNull(args.target);
  const targetPaths = targetPath ? [targetPath] : [];
  const primaryPath = targetPath ?? senderPath ?? "unknown";
  return {
    kind: "followup",
    direction: "outgoing",
    senderPath,
    agentThreadId: stringOrNull(result?.threadId),
    targetPaths,
    primaryPath,
    title: formatAgentMention(primaryPath),
    body: interAgentContentText(args.content),
    status,
    chips: [],
  };
}

// Cloud sandbox agent: target is the returned threadId. When the spawn carries
// a human `name`, show that instead of the bare thread id, but still navigate by
// the thread id.
function buildCloudSpawnInstanceCard({
  args,
  result,
  senderPath,
  status,
}: InterAgentCardContext): NonNullable<ConversationEntry["interAgent"]> | null {
  const threadId = stringOrNull(result?.threadId);
  if (!threadId) {
    // Without the returned thread id there is no real target; do not fabricate
    // one — fall back to the generic tool row.
    return null;
  }
  const name = stringOrNull(args.name);
  const primaryPath = name ?? threadId;
  return {
    kind: "spawn",
    direction: "outgoing",
    senderPath,
    agentThreadId: threadId,
    targetPaths: [primaryPath],
    primaryPath,
    title: formatAgentMention(primaryPath),
    body:
      stringOrNull(args.initialInstruction) ??
      stringOrNull(args.instruction) ??
      stringOrNull(args.message),
    status,
    chips: cloudSourceChips(),
  };
}

function buildCloudSendInputCard({
  args,
  senderPath,
  status,
}: InterAgentCardContext): NonNullable<ConversationEntry["interAgent"]> | null {
  const threadId = stringOrNull(args.threadId) ?? stringOrNull(args.thread_id);
  if (!threadId) {
    return null;
  }
  return {
    kind: "followup",
    direction: "outgoing",
    senderPath,
    agentThreadId: threadId,
    targetPaths: [threadId],
    primaryPath: threadId,
    title: formatAgentMention(threadId),
    body: interAgentInputText(args.input),
    status,
    chips: cloudSourceChips(),
  };
}

function buildCloudStopInstanceCard({
  item,
  args,
  senderPath,
}: InterAgentCardContext): NonNullable<ConversationEntry["interAgent"]> | null {
  // Only a successful stop is a status card; a failure keeps the existing
  // failure styling on the generic tool row.
  if (item.status !== "completed" || item.error != null) {
    return null;
  }
  const threadId = stringOrNull(args.threadId) ?? stringOrNull(args.thread_id);
  if (!threadId) {
    return null;
  }
  return {
    kind: "status",
    direction: "event",
    senderPath,
    agentThreadId: threadId,
    targetPaths: [threadId],
    primaryPath: threadId,
    title: formatAgentMention(threadId),
    body: null,
    status: getTranslator("conversation")("instanceStopped", { target: threadId }),
    chips: cloudSourceChips(),
  };
}

// server -> tool -> card builder. Tools absent here (list_instances, the Lark
// tools, and the client query tools) intentionally fall back to the generic
// tool row so the activity fold hides them; successful cloud Lark replies get
// their own delivered reply card before this table is consulted.
const INTER_AGENT_CARD_BUILDERS: Record<
  string,
  Record<string, InterAgentCardBuilder>
> = {
  [MORPHEUS_BROWSER_SERVER_NAME]: {
    spawn_agent: buildClientSpawnAgentCard,
    followup_task: buildClientFollowupCard,
  },
  [MORPHEUS_CONTROL_SERVER_NAME]: {
    spawn_instance: buildCloudSpawnInstanceCard,
    send_input: buildCloudSendInputCard,
    stop_instance: buildCloudStopInstanceCard,
  },
};

function buildInterAgentEntryFromMcpToolCall(
  item: Extract<ThreadItem, { type: "mcpToolCall" }>,
  author: string,
  timestamp: string,
): ConversationEntry | null {
  // Inter-agent sends are cards only while they succeed or are still in
  // progress. A failed delivery has no meaningful card state; fall back to
  // the generic failed tool row instead of presenting it as an inter-agent
  // handoff. This applies to both client and cloud control tools.
  const normalizedStatus = item.status.toLowerCase();
  const builder = INTER_AGENT_CARD_BUILDERS[item.server]?.[item.tool];
  if (!builder) {
    return null;
  }
  if (
    item.error != null ||
    (normalizedStatus !== "completed" && !isToolStatusInProgress(item.status))
  ) {
    return null;
  }
  const args = objectOrNull(item.arguments) ?? {};
  const presentationStatus = isToolStatusInProgress(item.status) ? "sending" : item.status;
  const senderPath = stringOrNull(author) ?? null;
  // A persisted MCP tool result is the full CallToolResult, so the typed
  // payload lives under `structuredContent` (the MCP server puts the tool's
  // structured payload there). Read both shapes defensively.
  const rawResult = objectOrNull(item.result);
  const result = objectOrNull(rawResult?.structuredContent) ?? rawResult;
  const presentation = builder({
    item,
    args,
    result,
    senderPath,
    status: presentationStatus,
  });
  if (!presentation) {
    return null;
  }

  const text = `${senderPath ?? "agent"} -> ${presentation.targetPaths[0] ?? "agent"}`;
  return {
    id: item.id,
    kind: "tool" as const,
    author,
    role: "system" as const,
    text,
    timestamp,
    attachments: [],
    toolName: item.tool,
    toolStatus: item.status,
    toolDurationMs: item.durationMs,
    toolCategory: "multiAgent",
    interAgent: presentation,
  };
}

// followup_task content is an array of `{type:"text", text}` parts; join the
// text parts into the visible body.
function interAgentContentText(content: unknown): string | null {
  if (!Array.isArray(content)) {
    return null;
  }
  const text = content
    .map((part) =>
      part && typeof part === "object" && (part as { type?: unknown }).type === "text"
        ? stringOrNull((part as { text?: unknown }).text)
        : null,
    )
    .filter((value): value is string => Boolean(value))
    .join("\n\n")
    .trim();
  return text || null;
}

// `send_input.input` is a `thread/input` payload: a single user-input object, an
// array of them, or a bare string. Normalize to the visible text only; never
// invent content when nothing textual is present.
function interAgentInputText(input: unknown): string | null {
  const parts = Array.isArray(input) ? input : input == null ? [] : [input];
  const text = parts
    .map((part) => {
      if (typeof part === "string") {
        return part;
      }
      if (part && typeof part === "object") {
        return stringOrNull((part as { text?: unknown }).text);
      }
      return null;
    })
    .filter((value): value is string => Boolean(value && value.trim()))
    .join("\n\n")
    .trim();
  return text || null;
}

function artifactConversationEntry(
  id: string,
  artifact: NonNullable<ReturnType<typeof normalizeArtifactArguments>["artifact"]>,
  author: string,
  timestamp: string,
): ConversationEntry {
  return {
    id,
    kind: "artifact" as const,
    author,
    role: "agent" as const,
    text: summarizeArtifactCard(artifact.title, artifact.mimeType, artifact.source),
    timestamp,
    attachments: [],
    artifact: {
      title: artifact.title,
      source: artifact.source,
      mimeType: artifact.mimeType,
      content: artifact.content,
      ...(artifact.truncated ? { truncated: true } : {}),
    },
  };
}

function summarizeArtifactCard(
  title: string,
  mimeType: string,
  source: Extract<ConversationEntry["artifact"], object>["source"],
) {
  const summary =
    source.type === "url"
      ? `${title} • ${mimeType} • ${source.url}`
      : `${title} • ${mimeType}`;
  return summary.length > 96 ? summary.slice(0, 96) : summary;
}

/**
 * Projects a `reply` MCP call into the visible reply the agent chose to send.
 *
 * - Client text success: `{ ok: true }` + `content.type === "text"` → a visible
 *   agent message row carrying `content.text` (`replyRow`), never a tool row.
 *   Client artifact success is handled earlier as an artifact row.
 * - External-app success keeps the delivered card.
 * - Any failure is not a visible reply: it falls back to the ordinary tool row
 *   so it folds with other tool calls, like every other failed tool call.
 */
function buildReplyCardEntry(
  item: Extract<ThreadItem, { type: "mcpToolCall" }>,
  author: string,
  timestamp: string,
  inputSourceById: Map<string, InputSourceEntry>,
  larkSourceByMessageId: Map<string, InputSourceEntry>,
  threadId: string,
): ConversationEntry | null {
  if (item.server !== MORPHEUS_BROWSER_SERVER_NAME || item.tool !== "reply") {
    return null;
  }
  const args = objectOrNull(item.arguments);
  // Replies are addressed by source, not by a per-input id. `client` is the
  // default. Lark is no longer handled by this tool: new lark replies come from
  // the lark server's `lark_reply_message` (see `buildLarkReplyCardEntry`).
  // Normalize exactly like the server (trim + lowercase).
  const rawSource =
    typeof args?.source === "string" ? args.source.trim().toLowerCase() : "";
  const messageId =
    typeof args?.message_id === "string" ? args.message_id.trim() : "";
  // Legacy persisted replies carried `{input_id, content}` with no source, and
  // older source=lark replies carried `message_id`. Keep replaying both as their
  // original card instead of dropping them.
  const legacyInputId =
    typeof args?.input_id === "string" ? args.input_id.trim() : "";
  if (!rawSource && !messageId && legacyInputId) {
    // Real pre-refactor replies stored the server's own input id. Client
    // replies used the user-message id (indexed directly); lark replies used
    // the platform message id, which is indexed from the lark body too.
    const legacy = inputSourceById.get(legacyInputId);
    // Keep the old fold semantics when the legacy inbound input is no longer
    // known (e.g. compacted away): do not re-project it as a client reply row.
    if (!legacy) {
      return null;
    }
    return buildLegacyReplyCardEntry(item, legacy, {
      author,
      timestamp,
      threadId,
    });
  }
  const sourceKind =
    rawSource || (messageId ? "lark" : "client");
  const isClient = sourceKind === "client";
  if (!isClient && sourceKind !== "lark") {
    return null;
  }
  // For Lark, find the inbound input by its platform message id so the card can
  // quote readable body text instead of raw structured JSON. The id lives only
  // in Lark's own structured body (`message.id`), never in the protocol source.
  const source = messageId
    ? larkSourceByMessageId.get(messageId)
    : undefined;
  const sourceLabel =
    source?.label?.trim() ||
    getTranslator("conversation")(isClient ? "you" : "externalSource");
  const content = objectOrNull(args?.content);
  const quotedText = summarizeReplyContent(content);
  const replyInThread = args?.reply_in_thread === true;

  const payload = replyPayload(item);
  const card = (status: NonNullable<ConversationEntry["replyCard"]>["status"]): ConversationEntry => ({
    id: item.id,
    kind: "tool" as const,
    author,
    role: "system" as const,
    text: `reply · ${status}`,
    timestamp,
    attachments: [],
    replyCard: {
      status,
      threadId,
      messageId,
      sourceLabel,
      ...(quotedText ? { quotedText } : {}),
      ...(replyInThread ? { replyInThread } : {}),
    },
  });

  if (payload?.ok === true) {
    // A client text reply is the agent's visible answer to the user. The
    // inbound input already sits on the right; this is the matching reply row,
    // so it must not be folded and must not show a delivery status.
    if (
      isClient &&
      content?.type === "text" &&
      typeof content.text === "string" &&
      content.text.trim()
    ) {
      return {
        id: item.id,
        kind: "message" as const,
        author,
        role: "agent" as const,
        text: content.text,
        timestamp,
        attachments: [],
        replyRow: true,
      };
    }
    return card("delivered");
  }
  // Every failure code (unsupported_content, unavailable, input_not_found,
  // invalid_arguments, unsupported_source, unknown) is just a failed tool call.
  // Returning null lets the caller emit the plain tool row.
  return null;
}

/// Feishu/Lark replies are delivered by the lark MCP server's own
/// `lark_reply_message` tool, not by the client `reply` tool. Project a
/// successful call into the same delivered card, addressed by the inbound
/// `message_id`. Match strictly on server+tool so no other server can forge a
/// card by naming a tool `lark_reply_message`. Failures fold as tool rows.
const LARK_REPLY_TOOL_NAME = "lark_reply_message";
const LARK_SEARCH_MESSAGES_TOOL_NAME = "lark_search_messages";
const LARK_GET_MESSAGES_TOOL_NAME = "lark_get_messages";

function buildLarkReplyCardEntry(
  item: Extract<ThreadItem, { type: "mcpToolCall" }>,
  author: string,
  timestamp: string,
  larkSourceByMessageId: Map<string, InputSourceEntry>,
  threadId: string,
): ConversationEntry | null {
  if (item.server !== LARK_SERVER_NAME || item.tool !== LARK_REPLY_TOOL_NAME) {
    return null;
  }
  if (item.status !== "completed") {
    return null;
  }
  // A failed tool call is already `status !== "completed"`; the persisted
  // `McpToolCallResult` has no `isError` field to re-check here.
  const args = objectOrNull(item.arguments);
  const messageId =
    typeof args?.message_id === "string" ? args.message_id.trim() : "";
  const content = larkReplyContent(args);
  if (!messageId || !content) {
    return null;
  }
  return buildDeliveredLarkReplyCardEntry(item, {
    author,
    timestamp,
    threadId,
    messageId,
    quotedText: summarizeReplyContent(content),
    replyInThread: args?.reply_in_thread === true,
    source: larkSourceByMessageId.get(messageId),
  });
}

function buildDeliveredLarkReplyCardEntry(
  item: Extract<ThreadItem, { type: "mcpToolCall" }>,
  {
    author,
    timestamp,
    threadId,
    messageId,
    quotedText,
    replyInThread,
    source,
  }: {
    author: string;
    timestamp: string;
    threadId: string;
    messageId: string;
    quotedText?: string;
    replyInThread: boolean;
    source?: { label?: string };
  },
): ConversationEntry {
  return {
    id: item.id,
    kind: "tool" as const,
    author,
    role: "system" as const,
    text: "reply · delivered",
    timestamp,
    attachments: [],
    replyCard: {
      status: "delivered",
      threadId,
      messageId,
      sourceLabel:
        source?.label?.trim() || getTranslator("conversation")("externalSource"),
      ...(quotedText ? { quotedText } : {}),
      ...(replyInThread ? { replyInThread: true } : {}),
    },
  };
}

/// Cloud threads reach Feishu through the control-plane server, whose
/// `lark_reply_message` uses camelCase arguments (`messageId` / `text` /
/// `replyInThread`). A successful call is the same delivered reply card as
/// desktop Lark; failures stay ordinary tool rows.
function buildCloudLarkReplyCardEntry(
  item: Extract<ThreadItem, { type: "mcpToolCall" }>,
  author: string,
  timestamp: string,
  larkSourceByMessageId: Map<string, InputSourceEntry>,
  threadId: string,
): ConversationEntry | null {
  if (
    item.server !== MORPHEUS_CONTROL_SERVER_NAME ||
    item.tool !== LARK_REPLY_TOOL_NAME ||
    item.status !== "completed" ||
    item.error != null
  ) {
    return null;
  }
  const args = objectOrNull(item.arguments);
  const messageId =
    typeof args?.messageId === "string"
      ? args.messageId.trim()
      : typeof args?.message_id === "string"
        ? args.message_id.trim()
        : "";
  if (!messageId) {
    return null;
  }
  const source = larkSourceByMessageId.get(messageId);
  return buildDeliveredLarkReplyCardEntry(item, {
    author,
    timestamp,
    threadId,
    messageId,
    quotedText: source?.text ?? summarizeCloudLarkReplyText(args),
    replyInThread: args?.replyInThread === true || args?.reply_in_thread === true,
    source,
  });
}

function summarizeCloudLarkReplyText(
  args: Record<string, unknown> | null,
): string | undefined {
  const text = stringOrNull(args?.text);
  return text ?? undefined;
}

/// The lark server's `lark_reply_message` takes eight mutually exclusive
/// content shapes. Map each onto the card's quote shape so the preview matches
/// the client reply card; a blank/unknown shape is not turned into a card.
function larkReplyContent(
  args: Record<string, unknown> | null,
): Record<string, unknown> | null {
  if (!args) {
    return null;
  }
  const asString = (value: unknown) =>
    typeof value === "string" && value.trim() ? value : undefined;
  const text = asString(args.text);
  if (text) {
    return { type: "text", text: args.text };
  }
  const markdown = asString(args.markdown);
  if (markdown) {
    return { type: "markdown", markdown: args.markdown };
  }
  // `post` reuses the legacy quote shape, which carries the body under
  // `content`; the remaining shapes are stored under the same key as their
  // type, matching the `summarizeReplyContent` cases.
  if (asString(args.post)) {
    return { type: "post", content: args.post };
  }
  for (const type of ["interactive", "image", "file", "video", "audio"] as const) {
    if (asString(args[type])) {
      return { type, [type]: args[type] };
    }
  }
  return null;
}

/// Replay a legacy `{input_id, content}` reply (written before replies were
/// addressed by source) using the same visible outcome it had originally:
/// client text was the agent's reply row, external-app success was a delivered
/// card. Only `completed` payloads reach here; failures still fold as tool rows.
function buildLegacyReplyCardEntry(
  item: Extract<ThreadItem, { type: "mcpToolCall" }>,
  legacy: {
    kind: "client" | "agent" | "event" | "external_app";
    label?: string;
    text: string;
  },
  {
    author,
    timestamp,
    threadId,
  }: { author: string; timestamp: string; threadId: string },
): ConversationEntry | null {
  if (legacy.kind !== "client" && legacy.kind !== "external_app") {
    return null;
  }
  const payload = replyPayload(item);
  if (payload?.ok !== true) {
    return null;
  }
  const args = objectOrNull(item.arguments);
  const content = objectOrNull(args?.content);
  const isClient = legacy.kind === "client";
  if (
    isClient &&
    content?.type === "text" &&
    typeof content.text === "string" &&
    content.text.trim()
  ) {
    return {
      id: item.id,
      kind: "message" as const,
      author,
      role: "agent" as const,
      text: content.text,
      timestamp,
      attachments: [],
      replyRow: true,
    };
  }
  const quotedText = summarizeReplyContent(content);
  return {
    id: item.id,
    kind: "tool" as const,
    author,
    role: "system" as const,
    text: "reply · delivered",
    timestamp,
    attachments: [],
    replyCard: {
      status: "delivered",
      threadId,
      messageId: "",
      sourceLabel:
        legacy.label?.trim() ||
        getTranslator("conversation")(isClient ? "you" : "externalSource"),
      ...(quotedText ? { quotedText } : {}),
      ...(args?.reply_in_thread === true ? { replyInThread: true } : {}),
    },
  };
}

/// Human-readable quote for a delivered reply card, per content type.
/// Media/post replies get a short summary. Returns `undefined` only when the
/// content has nothing quotable.
function summarizeReplyContent(content: Record<string, unknown> | null): string | undefined {
  if (!content) {
    return undefined;
  }
  const asString = (value: unknown) => stringOrNull(value) ?? undefined;
  switch (content.type) {
    case "text":
      return asString(content.text);
    case "markdown":
      return asString(content.markdown);
    case "post": {
      const raw = asString(content.content);
      if (!raw) {
        return undefined;
      }
      // Prefer a readable preview of the post body text; fall back to the raw
      // JSON when the shape is unfamiliar.
      try {
        const parsed = JSON.parse(raw) as unknown;
        const text = collectPostText(parsed);
        return text || raw;
      } catch {
        return raw;
      }
    }
    case "image":
      return asString(content.image);
    case "file":
      return asString(content.file);
    case "video":
      return asString(content.video);
    case "audio":
      return asString(content.audio);
    case "interactive": {
      const raw = asString(content.interactive);
      if (!raw) {
        return undefined;
      }
      // Prefer a readable title/plain-text summary of the card JSON; fall back
      // to the raw payload, bounded so a large card cannot flood the quote.
      try {
        const parsed = JSON.parse(raw) as unknown;
        const text = collectInteractiveText(parsed);
        return text || (previewInlineText(raw, 240) ?? undefined);
      } catch {
        return previewInlineText(raw, 240) ?? undefined;
      }
    }
    default:
      return undefined;
  }
}

/// Join every readable string under the allowed JSON keys, bounded to a short
/// preview.
function collectJsonText(
  value: unknown,
  keys: ReadonlySet<string>,
  out: string[] = [],
): string {
  if (Array.isArray(value)) {
    for (const item of value) collectJsonText(item, keys, out);
  } else if (value && typeof value === "object") {
    for (const [key, child] of Object.entries(value as Record<string, unknown>)) {
      if (keys.has(key) && typeof child === "string" && child.trim()) {
        out.push(child.trim());
      } else {
        collectJsonText(child, keys, out);
      }
    }
  }
  return previewInlineText(out.join(" "), 240) ?? out.join(" ");
}

const INTERACTIVE_TEXT_KEYS = new Set(["title", "text", "content"]);
const POST_TEXT_KEYS = new Set(["text", "md"]);

/// Join the first readable `title`/`text`/`content` strings in a Feishu
/// interactive card JSON, bounded to a short preview.
function collectInteractiveText(value: unknown, out: string[] = []): string {
  return collectJsonText(value, INTERACTIVE_TEXT_KEYS, out);
}

/// Join every `text`/`md` run in a Feishu post JSON, bounded to a short preview.
function collectPostText(value: unknown, out: string[] = []): string {
  return collectJsonText(value, POST_TEXT_KEYS, out);
}

/// Extracts the structured `reply` payload (`{ok}` / `{ok:false,error}`) from
/// the persisted MCP result. The server always returns it as structuredContent.
function replyPayload(
  item: Extract<ThreadItem, { type: "mcpToolCall" }>,
): { ok?: boolean; error?: { code?: string; message?: string } } | null {
  const result = item.result as {
    content?: unknown[];
    structuredContent?: unknown;
  } | null;
  const structured = objectOrNull(result?.structuredContent);
  if (structured && typeof structured.ok === "boolean") {
    return structured as { ok?: boolean; error?: { code?: string; message?: string } };
  }
  const first = result?.content?.[0];
  const text = typeof first === "string" ? first : objectOrNull(first)?.text;
  if (typeof text === "string") {
    try {
      const parsed = objectOrNull(JSON.parse(text));
      if (parsed && typeof parsed.ok === "boolean") {
        return parsed as { ok?: boolean; error?: { code?: string; message?: string } };
      }
    } catch {
      return null;
    }
  }
  return null;
}

function buildContextCompactionEntry(
  item: Extract<ThreadItem, { type: "contextCompaction" }>,
  {
    author,
    timestamp,
  }: {
    author: string;
    timestamp: string;
  },
): ConversationEntry {
  return {
    id: item.id,
    kind: "compact",
    author,
    role: "system",
    text: getTranslator("conversation")("contextCompacted"),
    timestamp,
    attachments: [],
  };
}

function itemTimestampMs(
  item: ThreadItem,
  { preferMcpStart = false }: { preferMcpStart?: boolean } = {},
): number | null {
  if (
    (item.type === "commandExecutionNotification" ||
      item.type === "commandWait" ||
      item.type === "commandWriteStdin") &&
    Number.isFinite(item.createdAtMs)
  ) {
    return item.createdAtMs;
  }

  if (
    item.type === "workflowRunProgress" &&
    Number.isFinite(item.event.updatedAt)
  ) {
    return item.event.updatedAt * 1000;
  }

  if (item.type === "eventCommandEvent" && Number.isFinite(item.createdAt)) {
    return item.createdAt * 1000;
  }

  if (item.type === "clientRecovery") {
    const occurredAtMs = Date.parse(item.occurredAt);
    if (Number.isFinite(occurredAtMs)) {
      return occurredAtMs;
    }
  }
  if (
    item.type === "modelStreamRecovery" &&
    Number.isFinite(item.occurredAtMs)
  ) {
    return item.occurredAtMs;
  }

  // An MCP tool call keeps its *start* clock for the whole life of the row:
  // the begin event stamps it, and thread/read replays the same first-known
  // time. Falling back to `completedAtMs` first made the live row jump from
  // start to finish the moment the call settled, which disagreed with replay.
  const timestampMs =
    item.type === "mcpToolCall" && preferMcpStart
      ? (item.createdAtMs ?? item.startedAtMs ?? item.completedAtMs)
      : (item.createdAtMs ?? item.completedAtMs ?? item.startedAtMs);
  return timestampMs ?? null;
}

function formatItemTimestamp(
  item: ThreadItem,
  formatClockTime: (seconds: number) => string,
) {
  const timestampMs = itemTimestampMs(item, { preferMcpStart: true });
  return timestampMs === null ? null : formatClockTime(timestampMs / 1000);
}

function itemOrderKeyMs(item: ThreadItem) {
  const timestampMs = itemTimestampMs(item);
  return timestampMs !== null && Number.isFinite(timestampMs) ? timestampMs : null;
}

function buildCollabAgentMessageEntry(
  item: Extract<ThreadItem, { type: "collabAgentMessage" }>,
  {
    id,
    author,
    timestamp,
  }: {
    id: string;
    author: string;
    timestamp: string;
  },
): ConversationEntry {
  return {
    id,
    kind: "tool",
    author,
    role: "system",
    text: summarizeCollabAgentMessage(item),
    timestamp,
    attachments: [],
    toolName: formatCollabAgentMessageTitle(item),
    toolStatus: "completed",
    ...toolDetails(() => formatCollabAgentMessageDetails(item), [item]),
    toolCategory: formatCollabAgentMessageCategory(item),
    interAgent: buildCollabAgentMessagePresentation(item),
  };
}

function buildCollabAgentStatusEntry(
  item: Extract<ThreadItem, { type: "collabAgentStatusUpdate" }>,
  {
    id,
    author,
    timestamp,
  }: {
    id: string;
    author: string;
    timestamp: string;
  },
): ConversationEntry {
  const presentation = buildCollabAgentStatusPresentation(item);
  return {
    id,
    kind: "tool",
    author,
    role: "system",
    text: presentation.body ?? presentation.status ?? getTranslator("conversation")("agentStatus"),
    timestamp,
    attachments: [],
    toolName: getTranslator("conversation")("agentLifecycle"),
    toolStatus: lifecycleToolStatus(
      item.lifecycleStatus.lifecycleStatus,
    ),
    ...toolDetails(
      () =>
        [
          `${getTranslator("conversation")("from")}\n${stringOrFallback(item.senderPath, "unknown")}`,
          `${getTranslator("conversation")("to")}\n${stringOrFallback(item.recipientPath, "unknown")}`,
          `${getTranslator("conversation")("state")}\n${presentation.status ?? "unknown"}`,
          presentation.body ? `${getTranslator("conversation")("result")}\n${presentation.body}` : null,
        ]
          .filter(Boolean)
          .join("\n\n"),
      [item],
    ),
    toolCategory: "childCompletion",
    interAgent: presentation,
  };
}

function summarizeToolCall(
  item: Extract<
    ThreadItem,
    { type: "dynamicToolCall" | "mcpToolCall" | "eventDrivenToolCall" }
  >,
) {
  if (item.type === "mcpToolCall") {
    const larkSummary = summarizeLarkQueryToolCall(item);
    return larkSummary ?? `${item.server}/${item.tool}`;
  }
  if (item.type === "eventDrivenToolCall") {
    return summarizeEventDrivenToolCall(item);
  }
  if (item.namespace) {
    return `${item.namespace}/${item.tool}`;
  }
  return item.tool;
}

/// Minimal readable summary for the lark server's read-only query tools, so a
/// row says what was asked (search keyword / how many ids were fetched) instead
/// of only `lark/lark_search_messages`. Any other tool keeps the plain
/// `server/tool` label.
function summarizeLarkQueryToolCall(
  item: Extract<ThreadItem, { type: "mcpToolCall" }>,
): string | null {
  if (item.server !== LARK_SERVER_NAME) {
    return null;
  }
  const args = objectOrNull(item.arguments);
  if (item.tool === LARK_SEARCH_MESSAGES_TOOL_NAME) {
    const query = stringOrNull(args?.query);
    const chatId = stringOrNull(args?.chat_id);
    const detail = query ?? chatId;
    return detail
      ? `${LARK_SEARCH_MESSAGES_TOOL_NAME} • ${previewInlineText(detail, 80)}`
      : LARK_SEARCH_MESSAGES_TOOL_NAME;
  }
  if (item.tool === LARK_GET_MESSAGES_TOOL_NAME) {
    const ids = Array.isArray(args?.message_ids)
      ? args.message_ids.filter((id): id is string => typeof id === "string" && id.trim().length > 0)
      : [];
    const csvCount = typeof args?.message_ids_csv === "string"
      ? args.message_ids_csv.split(",").filter((id) => id.trim().length > 0).length
      : 0;
    const count = ids.length + csvCount;
    return count > 0
      ? `${LARK_GET_MESSAGES_TOOL_NAME} • ${count}`
      : LARK_GET_MESSAGES_TOOL_NAME;
  }
  return null;
}

function summarizeBuiltinToolCall(
  item: Extract<ThreadItem, { type: "builtinToolCall" }>,
) {
  if (item.tool === "read_agent") {
    return summarizeReadAgentToolCall(item);
  }
  if (item.tool === "poll_event") {
    const output = objectOrNull(item.output);
    const error = stringOrNull(output?.error);
    const sourceHint = stringOrNull(output?.sourceHint);
    const sourceCategory = stringOrNull(output?.sourceCategory);
    if (item.status === "failed" || error) {
      return error ? getTranslator("conversation")("pollFailedDetail", { detail: error }) : getTranslator("conversation")("pollFailed");
    }
    const currentTimeoutMs = numberOrNull(output?.currentTimeoutMs);
    if (isToolStatusInProgress(item.status) && currentTimeoutMs !== null) {
      return getTranslator("conversation")("pollWaiting", { duration: formatMillisecondsDuration(currentTimeoutMs) });
    }
    if (output?.timedOut === true) {
      return getTranslator("conversation")("pollTimeout");
    }
    if (sourceCategory) {
      return `poll_event • ${sourceCategory}`;
    }
    if (sourceHint) {
      return `poll_event • ${sourceHint}`;
    }
    return getTranslator("conversation")("pollWoke");
  }
  if (item.tool === "list_commands") {
    return summarizeListCommandsToolCall(item);
  }
  const details = extractEventDrivenSummaryDetails(item.tool, item.arguments);
  return details ? `${item.tool} • ${details}` : item.tool;
}

function summarizeListCommandsToolCall(
  item: Extract<ThreadItem, { type: "builtinToolCall" }>,
) {
  if (isToolStatusInProgress(item.status)) {
    return getTranslator("conversation")("checkingCommands");
  }
  const output = objectOrNull(item.output);
  const commands = Array.isArray(output?.commands) ? output.commands : [];
  if (commands.length === 0) {
    return getTranslator("conversation")("noLiveCommands");
  }
  const firstCommand = objectOrNull(commands[0]);
  const label =
    stringOrNull(firstCommand?.label) ??
    stringOrNull(firstCommand?.command_text) ??
    stringOrNull(firstCommand?.call_id);
  const countLabel = getTranslator("conversation")("liveCommands", { count: commands.length });
  return label
    ? `list_commands • ${countLabel} • ${previewInlineText(label, 120)}`
    : `list_commands • ${countLabel}`;
}

function summarizeReadAgentToolCall(
  item: Extract<ThreadItem, { type: "builtinToolCall" }>,
) {
  const argumentsRecord = objectOrNull(item.arguments);
  const output = objectOrNull(item.output);
  const target =
    stringOrNull(output?.target) ?? stringOrNull(argumentsRecord?.target);
  const agentName = stringOrNull(output?.agentName);
  const agentLabel = agentName && agentName !== target ? agentName : null;
  const error = stringOrNull(output?.error);
  if (item.status === "failed" || error) {
    return [
      "read_agent",
      target,
      error ? getTranslator("conversation")("failedDetail", { detail: previewInlineText(error, 120) ?? error }) : getTranslator("conversation")("failed"),
    ]
      .filter((value): value is string => Boolean(value))
      .join(" • ");
  }
  if (isToolStatusInProgress(item.status)) {
    return ["read_agent", target ?? getTranslator("conversation")("reading")].join(" • ");
  }

  const lifecycleStatus = lifecycleStatusFromUnknown(output?.lifecycleStatus);
  const status = lifecycleStatus
    ? formatLifecycleStatus(lifecycleStatus)
    : null;
  const message =
    stringOrNull(output?.lastAgentMessage) ??
    stringOrNull(output?.lastTaskMessage);
  const preview = message ? previewInlineText(message, 120) : null;
  return ["read_agent", target, agentLabel, status, preview]
    .filter((value): value is string => Boolean(value))
    .join(" • ");
}

function buildPollEventProgress(
  item: Extract<ThreadItem, { type: "builtinToolCall" }>,
) {
  if (item.tool !== "poll_event" || !isToolStatusInProgress(item.status)) {
    return undefined;
  }
  const currentTimeoutMs = numberOrNull(
    objectOrNull(item.output)?.currentTimeoutMs,
  );
  const startedAtMs = numberOrNull(item.startedAtMs);
  if (currentTimeoutMs === null || startedAtMs === null) {
    return undefined;
  }
  return {
    startedAtMs,
    currentTimeoutMs,
  };
}

function summarizeCollabAgentToolCall(
  item: Extract<ThreadItem, { type: "collabAgentToolCall" }>,
) {
  const receiverLabel =
    item.receiverPaths.length === 1
      ? item.receiverPaths[0]
      : getTranslator("conversation")("workers", { count: item.receiverPaths.length });
  const senderLabel = resolveAgentPath(item.senderPath);

  switch (item.tool) {
    case "spawnAgent":
      return `${senderLabel} -> ${receiverLabel}`;
    case "sendInput":
      return `${senderLabel} -> ${receiverLabel}`;
    case "resumeAgent":
      return `${senderLabel} -> ${receiverLabel}`;
    case "wait":
      if (
        item.receiverPaths.length > 0 &&
        item.timeoutMs !== null &&
        item.timeoutMs !== undefined
      ) {
        return getTranslator("conversation")("waitOnDuration", { target: receiverLabel, duration: formatWaitTimeout(item.timeoutMs) });
      }
      if (item.receiverPaths.length > 0) {
        return getTranslator("conversation")("waitOn", { target: receiverLabel });
      }
      return "wait_agent";
    case "listAgents":
    case "list_agents":
      if (item.receiverPaths.length === 0) {
        return "list_agents";
      }
      return getTranslator("conversation")("listedAgents", {
        count: item.receiverPaths.length, providers: "",
      });
    case "closeAgent":
      return getTranslator("conversation")("closedAgent", { target: receiverLabel });
    default:
      return getTranslator("conversation")("toolForAgent", { tool: item.tool, target: receiverLabel });
  }
}

function buildCollabAgentToolPresentation(
  item: Extract<ThreadItem, { type: "collabAgentToolCall" }>,
): ConversationEntry["interAgent"] {
  const targetPaths = item.receiverPaths.map((path) =>
    stringOrFallback(path, "unknown"),
  );
  const primaryPath = targetPaths[0] ?? "unknown";
  const targetTitle = `${formatAgentMention(primaryPath)}${
    targetPaths.length > 1 ? ` +${targetPaths.length - 1}` : ""
  }`;
  const status = isToolStatusInProgress(item.status) ? "sending" : item.status;
  const contentParts =
    item.contentParts && item.contentParts.length > 0
      ? item.contentParts
      : undefined;
  const legacyBody =
    contentParts === undefined ? stringOrNull(item.prompt) : null;

  switch (item.tool) {
    case "spawnAgent":
      return {
        kind: "spawn",
        direction: "outgoing",
        senderPath: stringOrNull(item.senderPath),
        agentThreadId: item.receiverThreadIds[0] ?? null,
        targetPaths,
        primaryPath,
        title: targetTitle,
        body: legacyBody,
        ...(contentParts ? { contentParts } : {}),
        status,
        chips: [],
      };
    case "sendInput":
    case "resumeAgent":
      return {
        kind: "followup",
        direction: "outgoing",
        senderPath: stringOrNull(item.senderPath),
        agentThreadId: item.receiverThreadIds[0] ?? null,
        targetPaths,
        primaryPath,
        title: targetTitle,
        body: legacyBody,
        ...(contentParts ? { contentParts } : {}),
        status,
        chips: [],
      };
    default:
      return undefined;
  }
}

function summarizeEventDrivenToolCall(
  item: Extract<ThreadItem, { type: "eventDrivenToolCall" }>,
) {
  const details = extractEventDrivenSummaryDetails(item.tool, item.arguments);
  return details ? `${item.tool} • ${details}` : item.tool;
}

function summarizeEventDrivenTool(
  item: Extract<ThreadItem, { type: "eventDrivenTool" }>,
) {
  const text = stringOrNull(item.text);
  if (!text) {
    return item.title;
  }

  const details = parseEventDrivenToolDetails(text);
  return details.capturedOutput !== null
    ? firstNonEmptyLine(details.summary) || item.title
    : text;
}

function summarizeThreadGoalUpdate(
  item: Extract<ThreadItem, { type: "threadGoalUpdate" }>,
) {
  const objective = firstNonEmptyLine(item.goal.objective) ?? getTranslator("conversation")("threadGoal");
  switch (item.action) {
    case "created":
      return getTranslator("conversation")("goalCreated", { objective });
    case "updated":
      return getTranslator("conversation")("goalUpdated", { objective });
    case "paused":
      return getTranslator("conversation")("goalPaused", { objective });
    case "resumed":
      return getTranslator("conversation")("goalResumed", { objective });
    case "budgetLimited":
      return getTranslator("conversation")("goalBudgetReached", { objective });
    case "completed":
      return getTranslator("conversation")("goalCompleted", { objective });
    default:
      return getTranslator("conversation")("goalChanged", { objective });
  }
}

function summarizeWorkflowRunProgress(
  item: Extract<ThreadItem, { type: "workflowRunProgress" }>,
) {
  return (
    firstNonEmptyLine(item.event.message) ??
    formatWorkflowRunProgressKind(item.event.kind)
  );
}

function workflowRunProgressStatus(
  item: Extract<ThreadItem, { type: "workflowRunProgress" }>,
) {
  switch (item.event.kind) {
    case "started":
    case "resumed":
      return "running";
    case "completed":
      return "completed";
    case "failed":
      return "failed";
    case "aborted":
      return "aborted";
    default:
      return "unknown";
  }
}

function formatWorkflowRunProgressDetails(
  item: Extract<ThreadItem, { type: "workflowRunProgress" }>,
) {
  return formatResponseItemDetails([
    [getTranslator("conversation")("workflow"), item.event.workflowId],
    [getTranslator("conversation")("run"), item.event.runId],
    [getTranslator("conversation")("progress"), formatWorkflowRunProgressKind(item.event.kind)],
    [getTranslator("conversation")("runnerStatus"), item.event.runnerStatus],
    [getTranslator("conversation")("message"), item.event.message],
    [getTranslator("conversation")("runStatus"), item.event.status],
    [getTranslator("conversation")("graph"), getTranslator("conversation")("noGraph")],
  ]);
}

function formatWorkflowRunProgressKind(kind: string) {
  switch (kind) {
    case "started":
      return getTranslator("conversation")("workflowStarted");
    case "resumed":
      return getTranslator("conversation")("workflowResumed");
    case "completed":
      return getTranslator("conversation")("workflowCompleted");
    case "failed":
      return getTranslator("conversation")("workflowFailed");
    case "aborted":
      return getTranslator("conversation")("workflowAborted");
    default:
      return getTranslator("conversation")("workflowUpdated");
  }
}

function formatThreadGoalUpdateDetails(
  item: Extract<ThreadItem, { type: "threadGoalUpdate" }>,
) {
  const sections = [
    `${getTranslator("conversation")("objective")}\n${item.goal.objective}`,
    `${getTranslator("conversation")("status")}\n${formatThreadGoalStatus(item.goal.status)}`,
    `${getTranslator("conversation")("source")}\n${formatThreadGoalUpdateSource(item.source)}`,
  ];

  if (item.previousStatus) {
    sections.push(
      `${getTranslator("conversation")("previousStatus")}\n${formatThreadGoalStatus(item.previousStatus)}`,
    );
  }

  if (item.goal.tokenBudget !== null && item.goal.tokenBudget !== undefined) {
    sections.push(
      `${getTranslator("conversation")("tokenUsage")}\n${formatThreadGoalNumber(item.goal.tokensUsed)} / ${formatThreadGoalNumber(item.goal.tokenBudget)}`,
    );
  } else if (item.goal.tokensUsed > 0) {
    sections.push(
      `${getTranslator("conversation")("tokenUsage")}\n${formatThreadGoalNumber(item.goal.tokensUsed)}`,
    );
  }

  if (item.goal.timeUsedSeconds > 0) {
    sections.push(
      `${getTranslator("conversation")("timeUsed")}\n${formatThreadGoalDuration(item.goal.timeUsedSeconds)}`,
    );
  }

  return sections.join("\n\n");
}

function formatThreadGoalStatus(status: string) {
  switch (status) {
    case "active":
      return getTranslator("conversation")("active");
    case "paused":
      return getTranslator("conversation")("paused");
    case "budgetLimited":
      return getTranslator("conversation")("budgetLimited");
    case "complete":
      return getTranslator("conversation")("complete");
    default:
      return status;
  }
}

function formatThreadGoalUpdateSource(source: string) {
  switch (source) {
    case "modelTool":
      return getTranslator("conversation")("modelTool");
    case "client":
      return getTranslator("conversation")("client");
    case "system":
      return getTranslator("conversation")("system");
    default:
      return source;
  }
}

function formatThreadGoalNumber(value: number) {
  return formatNumber(value);
}

function formatThreadGoalDuration(totalSeconds: number) {
  const seconds = Math.max(0, Math.floor(totalSeconds));
  const minutes = Math.floor(seconds / 60);
  const remainingSeconds = seconds % 60;
  if (minutes <= 0) {
    return getTranslator("conversation")("durationSeconds", { value: remainingSeconds });
  }
  const hours = Math.floor(minutes / 60);
  const remainingMinutes = minutes % 60;
  if (hours <= 0) {
    return getTranslator("conversation")("durationMinutesSeconds", { minutes, seconds: remainingSeconds });
  }
  return getTranslator("conversation")("durationHoursMinutes", { hours, minutes: remainingMinutes });
}

const CAPTURED_OUTPUT_MARKER = "\nCaptured output:\n";

function parseEventDrivenToolDetails(text: string) {
  const markerIndex = text.indexOf(CAPTURED_OUTPUT_MARKER);
  if (markerIndex === -1) {
    return {
      summary: text,
      capturedOutput: null,
    };
  }

  return {
    summary: text.slice(0, markerIndex).trim() || getTranslator("conversation")("eventCompleted"),
    capturedOutput: text
      .slice(markerIndex + CAPTURED_OUTPUT_MARKER.length)
      .trim(),
  };
}

function firstNonEmptyLine(text: string) {
  return text
    .split(/\r?\n/u)
    .map((line) => line.trim())
    .find((line) => line.length > 0);
}

function formatCollabAgentToolName(
  tool: Extract<ThreadItem, { type: "collabAgentToolCall" }>["tool"],
) {
  switch (tool) {
    case "spawnAgent":
      return "spawn_agent";
    case "sendInput":
    case "resumeAgent":
      return "followup_task";
    case "wait":
      return "wait_agent";
    case "listAgents":
    case "list_agents":
      return "list_agents";
    case "closeAgent":
      return "close_agent";
    default:
      return tool;
  }
}

function formatCollabAgentToolDetails(
  item: Extract<ThreadItem, { type: "collabAgentToolCall" }>,
) {
  const sections: Array<[string, unknown]> = [
    [getTranslator("conversation")("tool"), formatCollabAgentToolName(item.tool)],
    [getTranslator("conversation")("status"), item.status],
  ];

  switch (item.tool) {
    case "spawnAgent":
      sections.push(
        ["message", item.prompt?.trim()],
        ["model", item.model],
        ["reasoning_effort", item.reasoningEffort],
        [getTranslator("conversation")("result"), formatCollabAgentToolResult(item)],
      );
      break;
    case "sendInput":
      sections.push(
        [
          formatCollabAgentTargetLabel(item.receiverPaths),
          formatCollabAgentTargets(item),
        ],
        [
          "content",
          formatInterAgentContentPartsForAudit(item.contentParts) ??
            item.prompt?.trim(),
        ],
      );
      break;
    case "resumeAgent":
      sections.push([
        formatCollabAgentTargetLabel(item.receiverPaths),
        formatCollabAgentTargets(item),
      ]);
      break;
    case "wait":
      sections.push(
        [
          formatCollabAgentTargetLabel(item.receiverPaths),
          formatCollabAgentTargets(item),
        ],
        ["timeout_ms", item.timeoutMs],
        [getTranslator("conversation")("result"), formatCollabAgentToolResult(item)],
      );
      break;
    case "listAgents":
    case "list_agents":
      sections.push(
        ["path_prefix", item.prompt?.trim()],
        [getTranslator("conversation")("result"), formatCollabAgentToolResult(item)],
      );
      break;
    case "closeAgent":
      sections.push(
        [
          formatCollabAgentTargetLabel(item.receiverPaths),
          formatCollabAgentTargets(item),
        ],
        [getTranslator("conversation")("result"), formatCollabAgentToolResult(item)],
      );
      break;
    default:
      sections.push(
        [
          formatCollabAgentTargetLabel(item.receiverPaths),
          formatCollabAgentTargets(item),
        ],
        ["content", item.prompt?.trim()],
        ["timeout_ms", item.timeoutMs],
        ["model", item.model],
        ["reasoning_effort", item.reasoningEffort],
        [getTranslator("conversation")("result"), formatCollabAgentToolResult(item)],
      );
  }

  return formatResponseItemDetails(sections);
}

function formatCollabAgentToolResult(
  item: Extract<ThreadItem, { type: "collabAgentToolCall" }>,
) {
  const agentStates = Object.entries(item.agentsStates ?? {});
  if (!shouldShowCollabAgentResult(item) || agentStates.length === 0) {
    return null;
  }

  return agentStates
    .map(([threadId, state]) =>
      [
        stringOrNull(state.path) ?? trimThreadId(threadId),
        formatLifecycleStatus(state.lifecycleStatus),
        stringOrNull(state.message),
      ]
        .filter((value) => value && value.length > 0)
        .join(" • "),
    )
    .join("\n");
}

function shouldShowCollabAgentResult(
  item: Extract<ThreadItem, { type: "collabAgentToolCall" }>,
) {
  switch (item.tool) {
    case "spawnAgent":
    case "listAgents":
    case "list_agents":
    case "wait":
    case "closeAgent":
      return true;
    case "sendInput":
    case "resumeAgent":
      return false;
    default:
      return false;
  }
}

function formatCollabAgentTargets(
  item: Extract<ThreadItem, { type: "collabAgentToolCall" }>,
) {
  if (item.receiverPaths.length === 0) {
    return null;
  }
  return item.receiverPaths
    .map((path) => stringOrFallback(path, "unknown"))
    .join("\n");
}

function formatCollabAgentTargetLabel(receiverPaths: string[]) {
  return getTranslator("conversation")(receiverPaths.length > 1 ? "targets" : "target");
}

function formatWaitTimeout(timeoutMs: number) {
  if (timeoutMs % 1000 !== 0) {
    return getTranslator("conversation")("durationMs", { value: timeoutMs });
  }

  const totalSeconds = timeoutMs / 1000;
  if (totalSeconds % 60 !== 0) {
    return getTranslator("conversation")("durationSeconds", { value: totalSeconds });
  }

  const totalMinutes = totalSeconds / 60;
  if (totalMinutes % 60 !== 0) {
    return getTranslator("conversation")("durationMinutes", { value: totalMinutes });
  }

  const totalHours = totalMinutes / 60;
  return getTranslator("conversation")("durationHours", { value: totalHours });
}

function summarizeCollabAgentMessage(
  item: Extract<ThreadItem, { type: "collabAgentMessage" }>,
) {
  const senderPath = stringOrFallback(item.senderPath, "unknown");
  switch (item.operation) {
    case "spawnAgent":
      return getTranslator("conversation")("initialFrom", { path: senderPath });
    case "sendMessage":
    case "send_message":
    case "followupTask":
      return getTranslator("conversation")("followupFrom", { path: senderPath });
    case "childCompletion": {
      const preview = previewInlineText(
        item.content,
        AGENT_STATUS_PREVIEW_MAX_CHARS,
      );
      return preview
        ? getTranslator("conversation")("completionPreview", { path: senderPath, preview })
        : getTranslator("conversation")("completionFrom", { path: senderPath });
    }
    default:
      return getTranslator("conversation")("agentMessageFrom", { path: senderPath });
  }
}

function collabAgentPresentationPaths(item: {
  senderPath?: unknown;
  recipientPath?: unknown;
}) {
  const typedSenderPath = firstKnownAgentPath([item.senderPath]);
  const typedRecipientPath = firstKnownAgentPath([item.recipientPath]);
  return {
    senderPath: typedSenderPath ?? "unknown",
    recipientPath: typedRecipientPath ?? "unknown",
    direction:
      typedSenderPath && typedRecipientPath
        ? ("incoming" as const)
        : ("event" as const),
  };
}

function buildCollabAgentMessagePresentation(
  item: Extract<ThreadItem, { type: "collabAgentMessage" }>,
): ConversationEntry["interAgent"] {
  const { senderPath, recipientPath, direction } =
    collabAgentPresentationPaths(item);
  const otherRecipients = item.otherRecipientPaths.map((path) =>
    stringOrFallback(path, "unknown"),
  );
  const content = stringOrNull(item.content);
  const contentParts =
    item.contentParts && item.contentParts.length > 0
      ? item.contentParts
      : undefined;
  const legacyBody = contentParts === undefined ? content : null;

  const operation = formatCollabAgentMessageOperation(item.operation);
  return {
    kind: operation === "spawnAgent" ? "spawn" : "incoming",
    direction,
    senderPath,
    agentThreadId: item.senderThreadId,
    targetPaths: [recipientPath, ...otherRecipients],
    primaryPath: senderPath,
    title: formatAgentMention(senderPath),
    body: legacyBody,
    ...(contentParts ? { contentParts } : {}),
    status: "received",
    chips: [],
  };
}

function buildCollabAgentStatusPresentation(
  item: Extract<ThreadItem, { type: "collabAgentStatusUpdate" }>,
): NonNullable<ConversationEntry["interAgent"]> {
  const { senderPath, recipientPath, direction } =
    collabAgentPresentationPaths(item);
  const lifecycle = item.lifecycleStatus.lifecycleStatus;
  const message = stringOrNull(item.lifecycleStatus.message);
  const status = lifecycleStatusLabel(lifecycle);
  const body = lifecycleStatusBody(lifecycle, message);
  return {
    kind: lifecycle.type === "final" ? "completion" : "status",
    direction,
    senderPath,
    agentThreadId: item.senderThreadId,
    targetPaths: [recipientPath],
    primaryPath: senderPath,
    title: formatAgentMention(senderPath),
    body,
    status,
    chips: [],
  };
}

function lifecycleStatusLabel(status: ThreadLifecycleStatus) {
  switch (status.type) {
    case "initializing":
      return getTranslator("conversation")("initializing");
    case "active":
      return status.activeFlags.length > 0
        ? getTranslator("conversation")("activeFlags", {
          flags: status.activeFlags.map((flag) => getTranslator("conversation")(
            flag === "waitingOnApproval" ? "waitingApproval" : "running",
          )).join(", "),
        })
        : getTranslator("conversation")("active");
    case "waiting":
      return getTranslator("conversation")("waitingReason", {
        reason: getTranslator("conversation")(status.reason === "child" ? "reasonChild"
          : status.reason === "command" ? "reasonCommand"
            : status.reason === "retrying" ? "reasonRetrying" : "reasonEvent"),
      });
    case "systemError":
      return getTranslator("conversation")("systemError");
    case "final":
      switch (status.result.type) {
        case "completed":
          return getTranslator("conversation")("finalCompleted");
        case "errored":
          return getTranslator("conversation")("finalErrored");
        case "interrupted":
          return getTranslator("conversation")("finalInterrupted");
        case "shutdown":
          return getTranslator("conversation")("finalShutdown");
      }
  }
}

function lifecycleStatusBody(
  status: ThreadLifecycleStatus,
  message: string | null,
) {
  const typedMessage =
    status.type === "systemError"
      ? status.message
      : status.type === "final" && status.result.type === "completed"
        ? status.result.lastAgentMessage
        : status.type === "final" && status.result.type === "errored"
          ? status.result.message
          : null;
  const value = stringOrNull(typedMessage) ?? message;
  return value
    ? previewInlineText(value, AGENT_STATUS_PREVIEW_MAX_CHARS - 1)
    : null;
}

function lifecycleToolStatus(status: ThreadLifecycleStatus) {
  if (status.type !== "final") {
    return status.type === "systemError" ? "failed" : "inProgress";
  }
  return status.result.type === "completed" ? "completed" : "failed";
}

function formatCollabAgentMessageTitle(
  item: Extract<ThreadItem, { type: "collabAgentMessage" }>,
) {
  if (item.operation === "childCompletion") {
    return getTranslator("conversation")("completionTitle", { path: resolveAgentPath(item.senderPath, item.recipientPath) });
  }
  return getTranslator("conversation")("receivedFrom", { path: resolveAgentPath(item.senderPath, item.recipientPath) });
}

function formatCollabAgentMessageCategory(
  item: Extract<ThreadItem, { type: "collabAgentMessage" }>,
): ConversationEntry["toolCategory"] {
  return item.operation === "childCompletion"
    ? "childCompletion"
    : "multiAgent";
}

function formatCollabAgentMessageDetails(
  item: Extract<ThreadItem, { type: "collabAgentMessage" }>,
) {
  const message =
    formatInterAgentContentPartsForAudit(item.contentParts) ??
    stringOrNull(item.content) ??
    "…";
  const sections = [
    `${getTranslator("conversation")("operation")}\n${formatCollabAgentMessageOperation(item.operation)}`,
    `${getTranslator("conversation")("from")}\n${stringOrFallback(item.senderPath, "unknown")}`,
    `${getTranslator("conversation")("to")}\n${stringOrFallback(item.recipientPath, "unknown")}`,
    `${getTranslator("conversation")("message")}\n${message}`,
    `${getTranslator("conversation")("triggerTurn")}\n${item.triggerTurn ? "true" : "false"}`,
  ];

  if (item.otherRecipientPaths.length > 0) {
    sections.push(
      `${getTranslator("conversation")("otherRecipients")}\n${item.otherRecipientPaths
        .map((path) => stringOrFallback(path, "unknown"))
        .join("\n")}`,
    );
  }

  return sections.join("\n\n");
}

function formatInterAgentContentPartsForAudit(
  contentParts: InterAgentDisplayContentPart[] | undefined,
) {
  if (!contentParts || contentParts.length === 0) {
    return null;
  }
  return contentParts
    .map((part, index) =>
      part.type === "text"
        ? `${getTranslator("conversation")("textNumber", { index: index + 1 })}\n${previewInlineText(
            part.text,
            AGENT_STATUS_PREVIEW_MAX_CHARS,
          )}`
        : `${getTranslator("conversation")("image", { index: index + 1 })}\n${part.attachmentId}`,
    )
    .join("\n\n");
}

function formatCollabAgentMessageOperation(operation: string) {
  return operation === "sendMessage" || operation === "send_message"
    ? "followupTask"
    : operation;
}


function formatAgentMention(path: string) {
  const value = path.trim();
  if (!value) {
    return "@unknown";
  }
  const normalizedPath =
    value.startsWith("/") && value !== "/" ? value.replace(/\/+$/, "") : value;
  const displayLabel = normalizedPath.startsWith("/")
    ? normalizedPath.split("/").at(-1) || "/"
    : normalizedPath.replace(/^@+/, "") || "unknown";
  return `@${displayLabel}`;
}

function formatLifecycleStatus(status: ThreadLifecycleStatus) {
  switch (status.type) {
    case "initializing":
      return getTranslator("conversation")("lifecycleInitializing");
    case "active":
      return getTranslator("conversation")("lifecycleActive");
    case "waiting":
      return getTranslator("conversation")("lifecycleWaiting", { reason:
        getTranslator("conversation")(status.reason === "child" ? "reasonChild"
          : status.reason === "command" ? "reasonCommand"
            : status.reason === "retrying" ? "reasonRetrying" : "reasonEvent"),
      });
    case "final":
      return getTranslator("conversation")(({
        completed: "lifecycleCompleted", errored: "lifecycleErrored",
        cancelled: "lifecycleCancelled", interrupted: "lifecycleInterrupted",
        shutdown: "lifecycleShutdown",
      } as const)[status.result.type]);
    case "systemError":
      return getTranslator("conversation")("lifecycleSystemError");
  }
}

function lifecycleStatusFromUnknown(
  value: unknown,
): ThreadLifecycleStatus | null {
  const record = objectOrNull(value);
  const type = stringOrNull(record?.type);
  switch (type) {
    case "notLoaded":
      return { type: "final", result: { type: "completed" } };
    case "initializing":
      return { type };
    case "active":
      return Array.isArray(record?.activeFlags)
        ? { type, activeFlags: record.activeFlags as never[] }
        : null;
    case "waiting": {
      const reason = stringOrNull(record?.reason);
      return reason ? ({ type, reason } as ThreadLifecycleStatus) : null;
    }
    case "final": {
      const result = objectOrNull(record?.result);
      const resultType = stringOrNull(result?.type);
      return resultType
        ? ({
            type,
            result: { ...result, type: resultType },
          } as ThreadLifecycleStatus)
        : null;
    }
    case "systemError":
      return { type, message: stringOrNull(record?.message) ?? undefined };
    default:
      return null;
  }
}

/// Projects a durable MCP input into a conversation row. The row carries the
/// provenance facts (source chip + platform input id) and the delivered body;
/// it never re-derives them from ordering or text.
function buildMcpInputEntry(
  item: Extract<ThreadItem, { type: "mcpInput" }>,
  {
    author,
    timestamp,
  }: {
    author: string;
    timestamp: string;
  },
): ConversationEntry {
  const attachments = (item.attachments ?? []).map((attachment) => {
    const label =
      stringOrNull(attachment.name) ??
      stringOrNull(attachment.path) ??
      getTranslator("conversation")("attachment");
    const dataUrl = stringOrNull(attachment.dataUrl);
    const path = stringOrNull(attachment.path);
    const isImage = attachment.kind === "image";
    if (isImage && dataUrl) {
      return { kind: "image" as const, label, url: dataUrl };
    }
    if (isImage && path) {
      return { kind: "image" as const, label, path };
    }
    return { kind: "file" as const, label, ...(path ? { path } : {}) };
  });
  const rawText = stringOrNull(item.text);
  // Lark sends its inbound `text` as a structured JSON envelope so the model
  // gets chat/thread/sender facts. The UI shows the human-readable body from
  // that envelope and derives chips; anything that does not parse as the Lark
  // shape falls back to the raw text unchanged.
  const lark =
    item.source?.kind === "external_app" ? parseLarkInputText(rawText) : null;
  const text = lark ? lark.text : rawText;
  return {
    id: item.id,
    kind: "mcpInput",
    author,
    role: "system",
    text: text ?? summarizeMcpInputContent(item.content),
    timestamp,
    attachments,
    mcpInput: {
      serverName: item.serverName,
      ...(item.source ? { source: item.source } : {}),
      ...(lark
        ? {
            lark: {
              chatId: lark.chatId,
              chatType: lark.chatType,
              threadId: lark.threadId,
              senderType: lark.senderType,
              ...(lark.quoted ? { quoted: lark.quoted } : {}),
            },
          }
        : {}),
    },
  };
}

type ParsedLarkInput = {
  text: string;
  chatId: string | null;
  chatType: "p2p" | "group" | null;
  threadId: string | null;
  senderType: string | null;
  messageId: string | null;
  quoted: LarkQuotedMessage | null;
};

/// Parse the Lark server's structured `text` envelope. Returns `null` for any
/// non-JSON text, wrong `source`, or missing/non-string body, so the caller
/// falls back to rendering the raw text verbatim.
function parseLarkInputText(raw: string | null): ParsedLarkInput | null {
  if (!raw) {
    return null;
  }
  const trimmed = raw.trim();
  if (!trimmed.startsWith("{")) {
    return null;
  }
  let parsed: unknown;
  try {
    parsed = JSON.parse(trimmed);
  } catch {
    return null;
  }
  const root = objectOrNull(parsed);
  if (!root || root.source !== "lark") {
    return null;
  }
  const body = root.text;
  if (typeof body !== "string" || !body.trim()) {
    return null;
  }
  const chat = objectOrNull(root.chat);
  const thread = objectOrNull(root.thread);
  const sender = objectOrNull(root.sender);
  const message = objectOrNull(root.message);
  const rawChatType = stringOrNull(chat?.type);
  const chatType =
    rawChatType === "p2p" || rawChatType === "group" ? rawChatType : null;
  return {
    text: body,
    chatId: stringOrNull(chat?.id),
    chatType,
    threadId: stringOrNull(thread?.thread_id),
    senderType: stringOrNull(sender?.type),
    messageId: stringOrNull(message?.id),
    quoted: parseLarkQuoted(root.quoted),
  };
}

/// Project the envelope's `quoted` object (`message_id`, `sender_name`,
/// `msg_type`, `create_time`, `content`) into the UI's read-only fact. Returns
/// `null` when there is no quoted object or none of its facts are usable, so
/// the caller renders no quote block. `content` is normalized to display text
/// (a JSON object/array becomes its serialized form rather than `[object
/// Object]`).
function parseLarkQuoted(raw: unknown): LarkQuotedMessage | null {
  const quoted = objectOrNull(raw);
  if (!quoted) {
    return null;
  }
  const rawContent = quoted.content;
  let content: string | null = null;
  if (typeof rawContent === "string") {
    content = stringOrNull(rawContent);
  } else if (rawContent !== null && rawContent !== undefined) {
    try {
      content = stringOrNull(JSON.stringify(rawContent));
    } catch {
      content = null;
    }
  }
  const parsed: LarkQuotedMessage = {
    messageId: stringOrNull(quoted.message_id),
    senderName: stringOrNull(quoted.sender_name),
    msgType: stringOrNull(quoted.msg_type),
    createTime: stringOrNull(quoted.create_time),
    content,
  };
  const hasFacts =
    parsed.messageId !== null ||
    parsed.senderName !== null ||
    parsed.msgType !== null ||
    parsed.createTime !== null ||
    parsed.content !== null;
  return hasFacts ? parsed : null;
}

/// Compact summary of the opaque `content` fallback used when an input has no
/// `text` body. Keeps the row readable without inlining the raw JSON envelope.
function summarizeMcpInputContent(content: unknown) {
  const text =
    typeof content === "string"
      ? content
      : content === null || content === undefined
        ? ""
        : JSON.stringify(content);
  return previewInlineText(text, 240) ?? "";
}

export function buildInjectedContextConversationEntry(
  item: Extract<ThreadItem, { type: "injectedContext" }>,
  timestamp: string,
  author = "",
): ConversationEntry {
  // Legacy rollouts may still carry removed sections (e.g. the dropped Agent
  // types section); project the same visible sections the Init Context panel
  // shows so historical threads match new ones.
  const visibleSections = withVisibleInitContextSections(item).sections;
  return {
    id: item.id,
    kind: "context",
    author,
    role: "system",
    text: item.preview || getTranslator("conversation")("contextRestored"),
    timestamp,
    attachments: [],
    injectedContext: {
      title: item.title || getTranslator("conversation")("contextRestored"),
      preview: item.preview,
      sections: visibleSections.map((section) => ({
        ...section,
        text: stringOrFallback(section.text, ""),
      })),
    },
  };
}

function buildInjectedContextEntries(
  item: Extract<ThreadItem, { type: "injectedContext" }>,
  {
    author,
    timestamp,
  }: {
    author: string;
    timestamp: string;
  },
): ConversationEntry[] {
  // Legacy rollouts may still carry removed sections (e.g. the dropped Agent
  // types section); project the same visible sections the Init Context panel
  // shows so historical threads match new ones.
  const visibleSections = withVisibleInitContextSections(item).sections;
  if (
    item.kind !== "initializationTools" &&
    item.kind !== "compactionTools"
  ) {
    return [buildInjectedContextConversationEntry(item, timestamp, author)];
  }

  if (visibleSections.length === 0) {
    return [
      {
        id: item.id,
        kind: "tool",
        author,
        role: "system",
        text: item.preview || getTranslator("conversation")("initialContext"),
        timestamp,
        attachments: [],
        toolName: item.title,
        toolStatus: "completed",
        ...toolDetails(
          () => item.preview || item.title || getTranslator("conversation")("contextInjected"),
          [item.preview, item.title],
        ),
        toolCategory: "context",
      },
    ];
  }
  return visibleSections.map((section, index) => {
    const label = section.label || getTranslator("conversation")("section", { index: index + 1 });
    const text = stringOrFallback(section.text, "");
    return {
      id: `${item.id}:section:${index}`,
      kind: "tool",
      author,
      role: "system",
      text: previewInlineText(text, 160) ?? getTranslator("conversation")("emptyContextSection"),
      timestamp,
      attachments: [],
      toolName: `${item.title} · ${label}`,
      toolStatus: "completed",
      ...((item.kind === "initializationTools" ||
        item.kind === "compactionTools") &&
      section.label === "Tools"
        ? { initializationToolsJson: text }
        : {}),
      ...toolDetails(() => `${label}\n${text}`, [label, text]),
      toolCategory: "context",
    };
  });
}

function toolDetails(
  exactFormatter: () => string,
  values: unknown[],
  eagerFormatter: (() => string) | null = null,
): Pick<
  ConversationEntry,
  "toolDetails" | "toolDetailsFactory" | "toolDetailsDeferred"
> {
  if (valuesFitWithinBudget(values, MAX_EAGER_TOOL_DETAIL_VALUE_UNITS)) {
    return { toolDetails: (eagerFormatter ?? exactFormatter)() };
  }
  return {
    toolDetails: getTranslator("conversation")("largeAudit"),
    toolDetailsFactory: exactFormatter,
    toolDetailsDeferred: true,
  };
}

function valuesFitWithinBudget(values: unknown[], budget: number) {
  let remaining = budget;
  const pending: Iterator<unknown>[] = [values.values()];
  const seen = new Set<object>();

  while (pending.length > 0) {
    const iterator = pending.at(-1)!;
    const next = iterator.next();
    if (next.done) {
      pending.pop();
      continue;
    }
    const value = next.value;
    if (value === null || value === undefined) {
      remaining -= 4;
    } else if (typeof value === "string") {
      remaining -= value.length;
    } else if (
      typeof value === "number" ||
      typeof value === "boolean" ||
      typeof value === "bigint"
    ) {
      remaining -= 16;
    } else if (typeof value === "object") {
      if (seen.has(value)) {
        continue;
      }
      seen.add(value);
      if (Array.isArray(value)) {
        remaining -= value.length;
        if (remaining < 0) {
          return false;
        }
        pending.push(value.values());
      } else {
        const record = value as Record<string, unknown>;
        pending.push(ownEnumerableBudgetValues(record));
      }
    } else {
      remaining -= 32;
    }

    if (remaining < 0) {
      return false;
    }
  }
  return true;
}

function* ownEnumerableBudgetValues(
  record: Record<string, unknown>,
): Generator<unknown> {
  for (const key in record) {
    if (!Object.hasOwn(record, key)) {
      continue;
    }
    yield key;
    yield record[key];
  }
}

function basename(filePath: string) {
  const normalized = filePath.replace(/\\/g, "/").replace(/\/+$/u, "");
  const lastSlash = normalized.lastIndexOf("/");
  return lastSlash === -1
    ? normalized
    : normalized.slice(lastSlash + 1) || normalized;
}

function supportedGeneratedImageUrl(value: string | null | undefined) {
  if (!value) {
    return null;
  }
  const match =
    /^data:image\/(?:png|jpe?g|webp);base64,([A-Za-z0-9+/]+={0,2})$/i.exec(
      value,
    );
  if (!match || match[1].length % 4 !== 0) {
    return null;
  }
  return value;
}

function resolveAgentPath(...paths: Array<unknown>) {
  return firstKnownAgentPath(paths) ?? "unknown";
}

function firstKnownAgentPath(paths: Array<unknown>) {
  return paths.map(stringOrNull).find((path) => path !== null) ?? null;
}

function isToolStatusInProgress(status: unknown) {
  const normalized = stringOrNull(status)
    ?.toLowerCase()
    .replace(/[_\s-]+/gu, "");
  return (
    normalized === "inprogress" ||
    normalized === "running" ||
    normalized === "pending" ||
    normalized === "started"
  );
}
