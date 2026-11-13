import "../i18n/catalogs/usage";
import { getTranslator } from "../i18n";
import type {
  Thread,
  ThreadContextUsage,
  ThreadItem,
  ThreadSkill,
  ThreadTokenUsage,
} from "../types";

type ContextUsageCategoryId =
  | "compact"
  | "skillsMetadata"
  | "concreteSkills"
  | "toolsMetadata"
  | "toolCalls"
  | "fileWrites"
  | "fileReads"
  | "commands"
  | "interAgent"
  | "searchMedia"
  | "otherTools"
  | "userMessages"
  | "llmMessages"
  | "reasoning";

type ContextUsageCategorySummary = {
  id: ContextUsageCategoryId;
  label: string;
  shortLabel: string;
  description: string;
  units: number;
  sharePercent: number;
  unknown?: boolean;
};

type LoadedSkillSummary = {
  name: string;
  path: string;
  kind: ThreadSkill["kind"];
  loadCount: number;
};

type ContextUsageToolBreakdownId =
  | "applyPatch"
  | "fileOperations"
  | "commands"
  | "interAgent"
  | "searchMedia"
  | "otherTools";

type ContextUsageTurnTrendCell = {
  turnId: string;
  label: string;
  units: number;
  intensity: number;
};

type ContextUsageTurnTrendRow = {
  id: ContextUsageCategoryId;
  label: string;
  shortLabel: string;
  color: string;
  cells: ContextUsageTurnTrendCell[];
};

export type ContextUsageAnalysis = {
  hasBudgetData: boolean;
  budgetUsedPercent: number;
  usedTokens: number | null;
  contextWindowTokens: number | null;
  loadedSkills: number;
  totalSkills: number;
  totalConcreteLoads: number;
  reasoningSharePercent: number;
  categories: ContextUsageCategorySummary[];
  loadedConcreteSkills: LoadedSkillSummary[];
  turnTrend: {
    turns: Array<{
      turnId: string;
      label: string;
    }>;
    rows: ContextUsageTurnTrendRow[];
  };
};

type ThreadUsageSnapshot = {
  tokenUsage: ThreadTokenUsage | null | undefined;
  contextUsage: ThreadContextUsage | null | undefined;
  skillLoads: Map<string, LoadedSkillSummary>;
  turnTrend: ContextUsageAnalysis["turnTrend"];
};

function categoryOrder(): Array<{
  id: ContextUsageCategoryId;
  label: string;
  shortLabel: string;
  description: string;
}> { return [
  {
    id: "compact",
    label: getTranslator("usage")("compact"),
    shortLabel: getTranslator("usage")("compact"),
    description: getTranslator("usage")("compactDescription"),
  },
  {
    id: "skillsMetadata",
    label: getTranslator("usage")("skillMetadata"),
    shortLabel: getTranslator("usage")("skillMeta"),
    description:
      getTranslator("usage")("skillMetadataDescription"),
  },
  {
    id: "concreteSkills",
    label: getTranslator("usage")("concreteSkills"),
    shortLabel: getTranslator("usage")("skills"),
    description: getTranslator("usage")("concreteSkillsDescription"),
  },
  {
    id: "toolsMetadata",
    label: getTranslator("usage")("toolsMetadata"),
    shortLabel: getTranslator("usage")("toolMeta"),
    description: getTranslator("usage")("toolsMetadataDescription"),
  },
  {
    id: "toolCalls",
    label: getTranslator("usage")("toolCalls"),
    shortLabel: getTranslator("usage")("toolIO"),
    description:
      getTranslator("usage")("toolCallsDescription"),
  },
  {
    id: "fileWrites",
    label: getTranslator("usage")("fileWrites"),
    shortLabel: getTranslator("usage")("writes"),
    description: getTranslator("usage")("fileWritesDescription"),
  },
  {
    id: "fileReads",
    label: getTranslator("usage")("fileReads"),
    shortLabel: getTranslator("usage")("reads"),
    description: getTranslator("usage")("fileReadsDescription"),
  },
  {
    id: "commands",
    label: getTranslator("usage")("commands"),
    shortLabel: getTranslator("usage")("cmd"),
    description:
      getTranslator("usage")("commandsDescription"),
  },
  {
    id: "interAgent",
    label: getTranslator("usage")("interAgent"),
    shortLabel: getTranslator("usage")("agents"),
    description: getTranslator("usage")("interAgentDescription"),
  },
  {
    id: "searchMedia",
    label: getTranslator("usage")("searchMedia"),
    shortLabel: getTranslator("usage")("search"),
    description: getTranslator("usage")("searchMediaDescription"),
  },
  {
    id: "otherTools",
    label: getTranslator("usage")("otherTools"),
    shortLabel: getTranslator("usage")("other"),
    description: getTranslator("usage")("otherToolsDescription"),
  },
  {
    id: "userMessages",
    label: getTranslator("usage")("userMessages"),
    shortLabel: getTranslator("usage")("user"),
    description: getTranslator("usage")("userDescription"),
  },
  {
    id: "llmMessages",
    label: getTranslator("usage")("llmMessages"),
    shortLabel: getTranslator("usage")("llm"),
    description: getTranslator("usage")("llmDescription"),
  },
  {
    id: "reasoning",
    label: getTranslator("usage")("reasoning"),
    shortLabel: getTranslator("usage")("reason"),
    description: getTranslator("usage")("reasoningDescription"),
  },
]; }

const CATEGORY_COLORS: Record<ContextUsageCategoryId, string> = {
  compact: "#9a8f7b",
  skillsMetadata: "#c0841a",
  concreteSkills: "#d97706",
  toolsMetadata: "#0f766e",
  toolCalls: "#0d9488",
  fileWrites: "#b45309",
  fileReads: "#0284c7",
  commands: "#16a34a",
  interAgent: "#7c3aed",
  searchMedia: "#db2777",
  otherTools: "#64748b",
  userMessages: "#4f46e5",
  llmMessages: "#6366f1",
  reasoning: "#8b5cf6",
};

const MAX_TREND_TURNS = 16;

function toolBreakdownOrder(): Array<{
  id: ContextUsageToolBreakdownId;
  categoryId: ContextUsageCategoryId;
  label: string;
  description: string;
}> { return [
  {
    id: "applyPatch",
    categoryId: "fileWrites",
    label: getTranslator("usage")("fileWrites"),
    description: getTranslator("usage")("patchDescription"),
  },
  {
    id: "fileOperations",
    categoryId: "fileReads",
    label: getTranslator("usage")("fileReads"),
    description: getTranslator("usage")("readsDescription"),
  },
  {
    id: "commands",
    categoryId: "commands",
    label: getTranslator("usage")("commands"),
    description: getTranslator("usage")("shellDescription"),
  },
  {
    id: "interAgent",
    categoryId: "interAgent",
    label: getTranslator("usage")("interAgent"),
    description: getTranslator("usage")("interAgentDescription"),
  },
  {
    id: "searchMedia",
    categoryId: "searchMedia",
    label: getTranslator("usage")("searchMedia"),
    description: getTranslator("usage")("mediaDescription"),
  },
  {
    id: "otherTools",
    categoryId: "otherTools",
    label: getTranslator("usage")("otherTools"),
    description: getTranslator("usage")("otherToolsDescription"),
  },
]; }

export function getContextUsageCategoryColor(
  categoryId: ContextUsageCategoryId,
) {
  return CATEGORY_COLORS[categoryId];
}

function buildEmptyTurnTrend(): ContextUsageAnalysis["turnTrend"] {
  return {
    turns: [],
    rows: categoryOrder().map((category) => ({
      id: category.id,
      label: category.label,
      shortLabel: category.shortLabel,
      color: getContextUsageCategoryColor(category.id),
      cells: [],
    })),
  };
}

export function buildContextUsageAnalysis(
  thread: Thread | null,
  totalSkillMetadataCount: number,
  modelContextWindowOverride?: number | null,
): ContextUsageAnalysis {
  if (!thread) {
    return buildEmptyContextUsageAnalysis(totalSkillMetadataCount);
  }

  const snapshot = buildThreadUsageSnapshot(thread);

  const { contextUsage } = snapshot;
  if (contextUsage) {
    return buildBackendContextUsageAnalysis(
      { ...snapshot, contextUsage },
      totalSkillMetadataCount,
      modelContextWindowOverride,
    );
  }

  return buildEstimatedContextUsageAnalysis(
    snapshot,
    totalSkillMetadataCount,
    modelContextWindowOverride,
  );
}

function buildEmptyContextUsageAnalysis(
  totalSkillMetadataCount: number,
): ContextUsageAnalysis {
  return {
    hasBudgetData: false,
    budgetUsedPercent: 0,
    usedTokens: null,
    contextWindowTokens: null,
    loadedSkills: 0,
    totalSkills: totalSkillMetadataCount,
    totalConcreteLoads: 0,
    reasoningSharePercent: 0,
    categories: buildCategorySummaries(
      initializeCategoryUnits(),
      0,
      0,
      0,
      0,
      false,
    ),
    loadedConcreteSkills: [],
    turnTrend: buildEmptyTurnTrend(),
  };
}

function buildThreadUsageSnapshot(thread: Thread): ThreadUsageSnapshot {
  const { skillLoads, turnTrend } = collectThreadUsage(thread);
  return {
    tokenUsage: thread.threadUsage?.tokenUsage ?? thread.tokenUsage,
    contextUsage: thread.threadUsage?.contextUsage ?? thread.contextUsage,
    skillLoads,
    turnTrend,
  };
}

function buildEstimatedContextUsageAnalysis(
  snapshot: ThreadUsageSnapshot,
  totalSkillMetadataCount: number,
  modelContextWindowOverride?: number | null,
): ContextUsageAnalysis {
  const loadedConcreteSkills = [...snapshot.skillLoads.values()]
    .map((skill) => ({
      ...skill,
      loadCount: Math.max(skill.loadCount, 1),
    }))
    .sort(
      (left, right) =>
        right.loadCount - left.loadCount || left.name.localeCompare(right.name),
    );
  const totalConcreteLoads = loadedConcreteSkills.reduce(
    (sum, skill) => sum + skill.loadCount,
    0,
  );
  const normalizedTotalSkills = Math.max(
    totalSkillMetadataCount,
    loadedConcreteSkills.length,
  );

  return {
    hasBudgetData: hasContextWindow(
      snapshot.tokenUsage,
      modelContextWindowOverride,
    ),
    budgetUsedPercent: budgetPercentFromTokenUsage(
      snapshot.tokenUsage,
      modelContextWindowOverride,
    ),
    usedTokens: usedTokensFromTokenUsage(snapshot.tokenUsage),
    contextWindowTokens: contextWindowTokensFromTokenUsage(
      snapshot.tokenUsage,
      modelContextWindowOverride,
    ),
    loadedSkills: loadedConcreteSkills.length,
    totalSkills: normalizedTotalSkills,
    totalConcreteLoads,
    reasoningSharePercent: 0,
    categories: buildCategorySummaries(
      initializeCategoryUnits(),
      0,
      0,
      0,
      0,
      false,
    ).map((category) => category.id === "reasoning"
      ? { ...category, unknown: true } : category),
    loadedConcreteSkills,
    turnTrend: snapshot.turnTrend,
  };
}

function projectedCategoryUnits(contextUsage: ThreadContextUsage) {
  const rawCategoryUnits = initializeCategoryUnits();
  rawCategoryUnits.compact = contextUsage.categories.compact;
  rawCategoryUnits.skillsMetadata = contextUsage.categories.skillsMetadata;
  rawCategoryUnits.concreteSkills = contextUsage.categories.concreteSkills;
  const registered = contextUsage.toolsMetadataSource === "registeredTools";
  rawCategoryUnits.toolsMetadata = registered ? contextUsage.categories.toolsMetadata : 0;
  const toolBucketUnits = buildToolCategoryUnits(contextUsage);
  if (toolBucketUnits) {
    for (const [categoryId, units] of Object.entries(toolBucketUnits) as Array<
      [ContextUsageCategoryId, number]
    >) {
      rawCategoryUnits[categoryId] = units;
    }
  } else {
    rawCategoryUnits.toolCalls = contextUsage.categories.toolCalls;
  }
  rawCategoryUnits.userMessages = contextUsage.categories.userMessages;
  // Old snapshots mixed instructions into Tools. Preserve that occupancy without
  // presenting it as an observed registered definition set.
  rawCategoryUnits.llmMessages = contextUsage.categories.llmMessages +
    (registered ? 0 : contextUsage.categories.toolsMetadata);
  rawCategoryUnits.reasoning = contextUsage.categories.reasoning;
  return { rawCategoryUnits, hasToolBuckets: toolBucketUnits != null };
}

export function buildComposerContextUsage(
  thread: Thread | null,
  modelContextWindowOverride?: number | null,
) {
  const tokenUsage = thread?.threadUsage?.tokenUsage ?? thread?.tokenUsage;
  const contextUsage = thread?.threadUsage?.contextUsage ?? thread?.contextUsage;
  const last = tokenUsage?.last.totalTokens;
  const window = contextWindowTokensFromTokenUsage(tokenUsage, modelContextWindowOverride);
  const validCounts = typeof last === "number" && Number.isFinite(last) && last >= 0 &&
    typeof window === "number" && Number.isFinite(window) && window > 0;
  const rawPercent = validCounts ? last / window * 100 : null;
  const percent = rawPercent != null && Number.isFinite(rawPercent) ? rawPercent : null;
  const known = percent != null;
  const raw = contextUsage ? projectedCategoryUnits(contextUsage) : null;
  const total = raw ? sumCategoryUnits(raw.rawCategoryUnits) : 0;
  const hasMix = raw != null && Number.isFinite(total) && total > 0 &&
    Object.values(raw.rawCategoryUnits).every((value) => Number.isFinite(value) && value >= 0);
  const categories = raw && hasMix ? categoryOrder()
    .filter((category) => raw.rawCategoryUnits[category.id] > 0)
    .map((category) => ({
      ...category,
      fraction: raw.rawCategoryUnits[category.id] / total,
      color: CATEGORY_COLORS[category.id],
    })) : [];
  return {
    toolsMetadataKnown: contextUsage?.toolsMetadataSource === "registeredTools",
    percent,
    fillPercent: percent == null ? 0 : Math.min(100, percent),
    usedTokens: known && typeof last === "number" ? last : null,
    windowTokens: known ? window : null,
    categories,
  };
}

function buildBackendContextUsageAnalysis(
  snapshot: ThreadUsageSnapshot & { contextUsage: ThreadContextUsage },
  totalSkillMetadataCount: number,
  modelContextWindowOverride?: number | null,
): ContextUsageAnalysis {
  const contextUsage = snapshot.contextUsage;
  const loadedConcreteSkills = mergeLoadedSkills(
    snapshot.skillLoads,
    contextUsage,
  );
  const totalConcreteLoads = loadedConcreteSkills.reduce(
    (sum, skill) => sum + skill.loadCount,
    0,
  );
  const { rawCategoryUnits, hasToolBuckets } = projectedCategoryUnits(contextUsage);

  const totalUnits = sumCategoryUnits(rawCategoryUnits);
  const totalUsedTokens = categoryDistributionTokensFromTokenUsage(
    snapshot.tokenUsage,
  );
  const lastUsedTokens = usedTokensFromTokenUsage(snapshot.tokenUsage) ?? 0;
  const contextWindowTokens =
    contextWindowTokensFromTokenUsage(
      snapshot.tokenUsage,
      modelContextWindowOverride,
    ) ?? 0;
  const categories = buildCategorySummaries(
    rawCategoryUnits,
    totalUnits,
    totalUsedTokens,
    lastUsedTokens,
    contextWindowTokens,
    hasToolBuckets,
  ).map((category) => category.id === "reasoning" && contextUsage.reasoningBytesKnown !== true
    ? { ...category, unknown: true } : category);
  const reasoningSharePercent =
    categories.find((category) => category.id === "reasoning")?.sharePercent ??
    0;
  const normalizedTotalSkills =
    contextUsage.loadedSkills.totalCount ??
    Math.max(totalSkillMetadataCount, loadedConcreteSkills.length);
  const authoritativeLoadedSkills = hasAuthoritativeLoadedSkills(contextUsage);
  const loadedSkillCount = authoritativeLoadedSkills
    ? sanitizeUnitCount(contextUsage.loadedSkills.loadedCount)
    : Math.max(
        sanitizeUnitCount(contextUsage.loadedSkills.loadedCount),
        loadedConcreteSkills.length,
      );

  return {
    hasBudgetData: hasContextWindow(
      snapshot.tokenUsage,
      modelContextWindowOverride,
    ),
    budgetUsedPercent: budgetPercentFromTokenUsage(
      snapshot.tokenUsage,
      modelContextWindowOverride,
    ),
    usedTokens: usedTokensFromTokenUsage(snapshot.tokenUsage),
    contextWindowTokens: contextWindowTokensFromTokenUsage(
      snapshot.tokenUsage,
      modelContextWindowOverride,
    ),
    loadedSkills: loadedSkillCount,
    totalSkills: normalizedTotalSkills,
    totalConcreteLoads,
    reasoningSharePercent,
    categories,
    loadedConcreteSkills,
    turnTrend: snapshot.turnTrend,
  };
}

function buildToolCategoryUnits(
  contextUsage: ThreadContextUsage,
): Partial<Record<ContextUsageCategoryId, number>> | null {
  const raw = contextUsage.toolBreakdown;
  if (!raw) {
    return null;
  }

  const rows = toolBreakdownOrder().map((bucket) => {
    const value = raw[bucket.id];
    const inputUnits = sanitizeUnitCount(value?.input);
    const outputUnits = sanitizeUnitCount(value?.output);
    return {
      ...bucket,
      inputUnits,
      outputUnits,
      totalUnits: inputUnits + outputUnits,
    };
  });
  const totalUnits = rows.reduce((sum, row) => sum + row.totalUnits, 0);
  if (totalUnits <= 0) {
    return null;
  }

  const toolCallUnits = sanitizeUnitCount(contextUsage.categories.toolCalls);
  if (toolCallUnits <= 0) {
    return null;
  }
  const unitsByCategory = rows.reduce<
    Partial<Record<ContextUsageCategoryId, number>>
  >((units, row) => {
    units[row.categoryId] = 0;
    return units;
  }, {});
  const nonZeroRows = rows.filter((row) => row.totalUnits > 0);
  let allocatedUnits = 0;
  return nonZeroRows.reduce<Partial<Record<ContextUsageCategoryId, number>>>(
    (units, row, index) => {
      const isLastRow = index === nonZeroRows.length - 1;
      const allocatedForRow = isLastRow
        ? Math.max(0, toolCallUnits - allocatedUnits)
        : Math.round((row.totalUnits / totalUnits) * toolCallUnits);
      allocatedUnits += allocatedForRow;
      units[row.categoryId] = allocatedForRow;
      return units;
    },
    unitsByCategory,
  );
}

function buildCategorySummaries(
  rawCategoryUnits: Record<ContextUsageCategoryId, number>,
  totalUnits: number,
  totalUsedTokens: number,
  lastUsedTokens: number,
  contextWindowTokens: number,
  hasToolBuckets: boolean,
): ContextUsageCategorySummary[] {
  return categoryOrder().filter((category) =>
    shouldIncludeCategory(
      category.id,
      rawCategoryUnits[category.id],
      hasToolBuckets,
    ),
  ).map((category) => {
    const units = rawCategoryUnits[category.id];
    const mixSharePercent =
      totalUnits > 0 ? roundPercent((units / totalUnits) * 100) : 0;
    const categoryTokens =
      totalUsedTokens > 0
        ? Math.round((mixSharePercent / 100) * totalUsedTokens)
        : 0;
    const lastCategoryTokens =
      lastUsedTokens > 0
        ? Math.round((mixSharePercent / 100) * lastUsedTokens)
        : 0;
    const sharePercent =
      contextWindowTokens > 0 && lastCategoryTokens > 0
        ? roundPercent((lastCategoryTokens / contextWindowTokens) * 100)
        : mixSharePercent;
    return {
      ...category,
      units: categoryTokens,
      sharePercent,
    };
  });
}

function shouldIncludeCategory(
  categoryId: ContextUsageCategoryId,
  units: number,
  hasToolBuckets: boolean,
) {
  if (categoryId === "toolCalls" && hasToolBuckets) {
    return false;
  }
  if (isToolBucketCategory(categoryId)) {
    return hasToolBuckets;
  }
  return true;
}

function isToolBucketCategory(categoryId: ContextUsageCategoryId) {
  return (
    categoryId === "fileWrites" ||
    categoryId === "fileReads" ||
    categoryId === "commands" ||
    categoryId === "interAgent" ||
    categoryId === "searchMedia" ||
    categoryId === "otherTools"
  );
}

function sanitizeUnitCount(value: number | null | undefined) {
  return Number.isFinite(value) && value && value > 0 ? Math.round(value) : 0;
}

function initializeCategoryUnits(): Record<ContextUsageCategoryId, number> {
  return {
    compact: 0,
    skillsMetadata: 0,
    concreteSkills: 0,
    toolsMetadata: 0,
    toolCalls: 0,
    fileWrites: 0,
    fileReads: 0,
    commands: 0,
    interAgent: 0,
    searchMedia: 0,
    otherTools: 0,
    userMessages: 0,
    llmMessages: 0,
    reasoning: 0,
  };
}

function mergeLoadedSkills(
  skillLoads: Map<string, LoadedSkillSummary>,
  contextUsage: ThreadContextUsage,
) {
  const merged = new Map<string, LoadedSkillSummary>();

  if (hasAuthoritativeLoadedSkills(contextUsage)) {
    for (const skill of contextUsage.loadedSkills.skills) {
      merged.set(skill.path, {
        name: skill.name,
        path: skill.path,
        kind: skill.kind,
        loadCount: Math.max(skill.loadCount, 1),
      });
    }
    return sortLoadedSkills(merged);
  }

  for (const skill of skillLoads.values()) {
    merged.set(skill.path, {
      ...skill,
      loadCount: Math.max(skill.loadCount, 1),
    });
  }

  for (const skill of contextUsage.loadedSkills.skills ?? []) {
    merged.set(skill.path, {
      name: skill.name,
      path: skill.path,
      kind: skill.kind,
      loadCount: Math.max(
        skill.loadCount,
        merged.get(skill.path)?.loadCount ?? 0,
        1,
      ),
    });
  }

  return sortLoadedSkills(merged);
}

function hasAuthoritativeLoadedSkills(contextUsage: ThreadContextUsage) {
  return (
    typeof contextUsage.loadedSkills.loadedCount === "number" &&
    Array.isArray(contextUsage.loadedSkills.skills)
  );
}

function sortLoadedSkills(skillLoads: Map<string, LoadedSkillSummary>) {
  return [...skillLoads.values()].sort(
    (left, right) =>
      right.loadCount - left.loadCount || left.name.localeCompare(right.name),
  );
}

function collectThreadUsage(thread: Thread) {
  const turnCategoryUnits: Array<{
    turnId: string;
    label: string;
    units: Record<ContextUsageCategoryId, number>;
  }> = [];
  const skillLoads = new Map<string, LoadedSkillSummary>();

  if (!threadHasCompactBoundary(thread)) {
    for (const skill of thread.skills) {
      skillLoads.set(skill.path, {
        name: skill.name,
        path: skill.path,
        kind: skill.kind,
        loadCount: 0,
      });
    }
  }

  thread.turns.forEach((turn, index) => {
    const perTurnUnits = initializeCategoryUnits();

    for (const item of turn.items) {
      if (item.type === "contextCompaction") {
        skillLoads.clear();
      }
      accumulateItemUnits(item, perTurnUnits, skillLoads);
    }

    turnCategoryUnits.push({
      turnId: turn.id,
      label: String(index + 1),
      units: perTurnUnits,
    });
  });

  return {
    skillLoads,
    turnTrend: buildTurnTrendRows(turnCategoryUnits),
  };
}

function threadHasCompactBoundary(thread: Thread) {
  return thread.turns.some((turn) =>
    turn.items.some((item) => item.type === "contextCompaction"),
  );
}

function buildTurnTrendRows(
  turns: Array<{
    turnId: string;
    label: string;
    units: Record<ContextUsageCategoryId, number>;
  }>,
) {
  const visibleTurns = turns.slice(-MAX_TREND_TURNS);
  let maxCategoryUnits = 0;
  const trendCategories = categoryOrder().filter((category) => {
    if (!isToolBucketCategory(category.id)) {
      for (const turn of visibleTurns) {
        maxCategoryUnits = Math.max(maxCategoryUnits, turn.units[category.id]);
      }
      return true;
    }

    let hasUnits = false;
    for (const turn of visibleTurns) {
      const units = turn.units[category.id];
      if (units > 0) {
        hasUnits = true;
      }
      maxCategoryUnits = Math.max(maxCategoryUnits, units);
    }
    return hasUnits;
  });

  return {
    turns: visibleTurns.map((turn) => ({
      turnId: turn.turnId,
      label: turn.label,
    })),
    rows: trendCategories.map((category) => ({
      id: category.id,
      label: category.label,
      shortLabel: category.shortLabel,
      color: getContextUsageCategoryColor(category.id),
      cells: visibleTurns.map((turn) => {
        const units = turn.units[category.id];
        return {
          turnId: turn.turnId,
          label: turn.label,
          units,
          intensity: maxCategoryUnits > 0 ? units / maxCategoryUnits : 0,
        };
      }),
    })),
  };
}

function sumCategoryUnits(units: Record<ContextUsageCategoryId, number>) {
  return Object.values(units).reduce((sum, value) => sum + value, 0);
}

function accumulateItemUnits(
  item: ThreadItem,
  units: Record<ContextUsageCategoryId, number>,
  skillLoads: Map<string, LoadedSkillSummary>,
) {
  if (item.type === "userMessage") {
    for (const content of item.content) {
      if (content.type === "text") {
        units.userMessages += estimateTextUnits(content.text);
        continue;
      }

      if (content.type === "skill") {
        units.skillsMetadata += 36;
        units.concreteSkills += 120;
        if (!content.path) {
          continue;
        }
        const existing = skillLoads.get(content.path);
        if (existing) {
          existing.loadCount += 1;
        } else {
          skillLoads.set(content.path, {
            name: content.name ?? getTranslator("usage")("unnamedSkill"),
            path: content.path,
            kind: "explicit",
            loadCount: 1,
          });
        }
        continue;
      }

      if (content.type === "image") {
        units.userMessages += 48;
      }
    }
    return;
  }

  if (item.type === "agentMessage") {
    units.llmMessages += estimateTextUnits(item.text);
    return;
  }

  if (item.type === "conversationArtifact") {
    units.llmMessages +=
      estimateTextUnits(item.title) +
      estimateTextUnits(item.mimeType) +
      estimateTextUnits(item.language) +
      estimateTextUnits(item.content);
    return;
  }

  if (item.type === "plan") {
    units.llmMessages += estimateTextUnits(item.text);
    return;
  }

  if (item.type === "reasoning") {
    units.reasoning += estimateTextUnits(item.summary.join("\n"));
    units.reasoning += estimateTextUnits(item.content.join("\n"));
    return;
  }

  if (item.type === "injectedContext") {
    for (const section of item.sections) {
      if (!section.label.startsWith("Skill: ")) {
        continue;
      }
      units.concreteSkills +=
        estimateTextUnits(section.label) + estimateTextUnits(section.text);
    }
    return;
  }

  if (item.type === "commandExecution") {
    units.toolCalls += 28;
    units.toolCalls +=
      estimateTextUnits(item.command) + estimateTextUnits(item.cwd);
    units.toolCalls += estimateTextUnits(item.aggregatedOutput);
    return;
  }

  if (item.type === "dynamicToolCall") {
    units.toolCalls += 30 + estimateTextUnits(item.namespace);
    units.toolCalls +=
      estimateObjectUnits(item.arguments) +
      estimateObjectUnits(item.contentItems) +
      24;
    return;
  }

  if (item.type === "builtinToolCall") {
    units.toolCalls += 24;
    units.toolCalls +=
      estimateObjectUnits(item.arguments) +
      estimateObjectUnits(item.output) +
      20;
    return;
  }

  if (item.type === "eventCommandCall") {
    units.toolCalls += 30;
    units.toolCalls +=
      estimateTextUnits(item.command) +
      estimateTextUnits(item.cwd) +
      estimateTextUnits(item.label) +
      estimateObjectUnits(item.output) +
      24;
    return;
  }

  if (item.type === "eventCommandEvent") {
    units.toolCalls += 18;
    units.toolCalls +=
      estimateTextUnits(item.command) +
      estimateTextUnits(item.cwd) +
      estimateTextUnits(item.label) +
      estimateTextUnits(item.line) +
      estimateTextUnits(item.message) +
      estimateTextUnits(item.signal) +
      20;
    return;
  }

  if (item.type === "mcpToolCall") {
    units.toolCalls += 32 + estimateTextUnits(item.server);
    units.toolCalls +=
      estimateObjectUnits(item.arguments) +
      estimateObjectUnits(item.result) +
      estimateObjectUnits(item.error);
    return;
  }

  if (item.type === "collabAgentToolCall") {
    units.toolCalls += 30;
    units.toolCalls +=
      estimateTextUnits(item.tool) +
      estimateTextUnits(item.prompt) +
      estimateObjectUnits(item.agentsStates);
    return;
  }

  if (item.type === "collabAgentMessage") {
    units.toolCalls +=
      estimateTextUnits(item.content) + estimateTextUnits(item.operation) + 32;
    return;
  }

  if (item.type === "collabAgentStatusUpdate") {
    units.toolCalls += 24;
    return;
  }

  if (item.type === "fileChange") {
    units.toolCalls += item.changes.length * 26;
    return;
  }

  if (item.type === "webSearch") {
    units.toolCalls += 18;
    units.toolCalls +=
      estimateTextUnits(item.query) + estimateTextUnits(item.action) + 24;
    return;
  }

  if (item.type === "imageGeneration") {
    units.toolCalls +=
      estimateTextUnits(item.revisedPrompt) +
      estimateTextUnits(item.result) +
      36;
    return;
  }

  if (item.type === "imageView") {
    units.toolCalls += estimateTextUnits(item.path) + 16;
    return;
  }
}

function estimateTextUnits(value: unknown) {
  if (typeof value !== "string" || value.length === 0) {
    return 0;
  }

  return value.trim().length;
}

function estimateObjectUnits(value: unknown) {
  if (value == null) {
    return 0;
  }

  try {
    return JSON.stringify(value).length;
  } catch {
    return 0;
  }
}

function roundPercent(value: number) {
  return Math.round(value * 10) / 10;
}

function sanitizePercent(value: number | null | undefined) {
  if (!Number.isFinite(value)) {
    return 0;
  }
  return Math.max(0, Math.min(100, roundPercent(value ?? 0)));
}

function budgetPercentFromTokenUsage(
  tokenUsage: ThreadTokenUsage | null | undefined,
  modelContextWindowOverride?: number | null,
) {
  const totalTokens = usedTokensFromTokenUsage(tokenUsage) ?? 0;
  const modelContextWindow =
    contextWindowTokensFromTokenUsage(tokenUsage, modelContextWindowOverride) ??
    0;

  if (modelContextWindow <= 0 || totalTokens <= 0) {
    return 0;
  }

  return sanitizePercent((totalTokens / modelContextWindow) * 100);
}

function hasContextWindow(
  tokenUsage: ThreadTokenUsage | null | undefined,
  modelContextWindowOverride?: number | null,
) {
  return (
    (contextWindowTokensFromTokenUsage(
      tokenUsage,
      modelContextWindowOverride,
    ) ?? 0) > 0
  );
}

function usedTokensFromTokenUsage(
  tokenUsage: ThreadTokenUsage | null | undefined,
) {
  const totalTokens = tokenUsage?.last.totalTokens ?? 0;
  return totalTokens > 0 ? totalTokens : null;
}

function categoryDistributionTokensFromTokenUsage(
  tokenUsage: ThreadTokenUsage | null | undefined,
) {
  const totalTokens = tokenUsage?.total.totalTokens ?? 0;
  return totalTokens > 0 ? totalTokens : 0;
}

function contextWindowTokensFromTokenUsage(
  tokenUsage: ThreadTokenUsage | null | undefined,
  modelContextWindowOverride?: number | null,
) {
  if (modelContextWindowOverride && modelContextWindowOverride > 0) {
    return modelContextWindowOverride;
  }
  const modelContextWindow = tokenUsage?.modelContextWindow ?? 0;
  return modelContextWindow > 0 ? modelContextWindow : null;
}
