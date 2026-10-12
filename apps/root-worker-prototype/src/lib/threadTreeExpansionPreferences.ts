const THREAD_TREE_EXPANSION_STORAGE_KEY =
  "root-worker-prototype:thread-tree-expansion-preferences";
const THREAD_TREE_EXPANSION_SCHEMA_VERSION = 1;
export const MAX_THREAD_TREE_EXPANSION_PREFERENCES = 512;

export type ThreadTreeExpansionPreference = {
  threadId: string;
  expanded: boolean;
  updatedAt: number;
};

export type ThreadTreeExpansionPreferences = {
  version: typeof THREAD_TREE_EXPANSION_SCHEMA_VERSION;
  entries: ThreadTreeExpansionPreference[];
};

export type ThreadTreeSelectionRevealState = {
  selectedThreadId: string | null;
  revealedThreadIds: string[];
  revealedProjectIds: string[];
  suppressedThreadIds: string[];
  suppressedProjectIds: string[];
};

type PreferenceStorage = Pick<Storage, "getItem" | "setItem">;

const EMPTY_THREAD_TREE_EXPANSION_PREFERENCES: ThreadTreeExpansionPreferences =
  {
    version: THREAD_TREE_EXPANSION_SCHEMA_VERSION,
    entries: [],
  };

export function emptyThreadTreeSelectionRevealState(): ThreadTreeSelectionRevealState {
  return {
    selectedThreadId: null,
    revealedThreadIds: [],
    revealedProjectIds: [],
    suppressedThreadIds: [],
    suppressedProjectIds: [],
  };
}

export function readThreadTreeExpansionPreferences(
  storage: PreferenceStorage | null | undefined = getLocalStorage(),
): ThreadTreeExpansionPreferences {
  if (!storage) {
    return EMPTY_THREAD_TREE_EXPANSION_PREFERENCES;
  }

  try {
    const stored = storage.getItem(THREAD_TREE_EXPANSION_STORAGE_KEY);
    if (!stored) {
      return EMPTY_THREAD_TREE_EXPANSION_PREFERENCES;
    }
    return normalizeThreadTreeExpansionPreferences(JSON.parse(stored));
  } catch {
    return EMPTY_THREAD_TREE_EXPANSION_PREFERENCES;
  }
}

export function setThreadTreeExpansionPreference(
  preferences: ThreadTreeExpansionPreferences,
  threadId: string,
  expanded: boolean,
  updatedAt = Date.now(),
): ThreadTreeExpansionPreferences {
  const normalizedThreadId = threadId.trim();
  if (!normalizedThreadId) {
    return preferences;
  }
  return normalizeThreadTreeExpansionPreferences({
    version: THREAD_TREE_EXPANSION_SCHEMA_VERSION,
    entries: [
      ...preferences.entries.filter(
        (entry) => entry.threadId !== normalizedThreadId,
      ),
      { threadId: normalizedThreadId, expanded, updatedAt },
    ],
  });
}

export function reconcileThreadTreeExpansionPreferences(
  preferences: ThreadTreeExpansionPreferences,
  knownThreadIds: ReadonlySet<string>,
): ThreadTreeExpansionPreferences {
  const entries = preferences.entries.filter((entry) =>
    knownThreadIds.has(entry.threadId),
  );
  if (entries.length === preferences.entries.length) {
    return preferences;
  }
  return {
    version: THREAD_TREE_EXPANSION_SCHEMA_VERSION,
    entries,
  };
}

export function removeThreadTreeExpansionPreferences(
  preferences: ThreadTreeExpansionPreferences,
  removedThreadIds: ReadonlySet<string>,
): ThreadTreeExpansionPreferences {
  if (removedThreadIds.size === 0) {
    return preferences;
  }
  return reconcileThreadTreeExpansionPreferences(
    preferences,
    new Set(
      preferences.entries
        .map((entry) => entry.threadId)
        .filter((threadId) => !removedThreadIds.has(threadId)),
    ),
  );
}

export function expandedThreadIdsFromPreferences(
  preferences: ThreadTreeExpansionPreferences,
): Set<string> {
  return new Set(
    preferences.entries
      .filter((entry) => entry.expanded)
      .map((entry) => entry.threadId),
  );
}

export function collapsedThreadIdsFromPreferences(
  expandableThreadIds: readonly string[],
  preferences: ThreadTreeExpansionPreferences,
  selectionRevealedThreadIds: ReadonlySet<string> = new Set(),
): Set<string> {
  const expandedThreadIds = expandedThreadIdsFromPreferences(preferences);
  return new Set(
    expandableThreadIds.filter(
      (threadId) =>
        !expandedThreadIds.has(threadId) &&
        !selectionRevealedThreadIds.has(threadId),
    ),
  );
}

export function reconcileThreadTreeSelectionReveal({
  collapsedProjectIds,
  explicitlyExpandedThreadIds,
  projectId,
  selectedThreadId,
  state,
  threadIds,
}: {
  collapsedProjectIds: ReadonlySet<string>;
  explicitlyExpandedThreadIds: ReadonlySet<string>;
  projectId: string | null;
  selectedThreadId: string | null;
  state: ThreadTreeSelectionRevealState;
  threadIds: readonly string[];
}): ThreadTreeSelectionRevealState {
  const selectionChanged = state.selectedThreadId !== selectedThreadId;
  const suppressedThreadIds = selectionChanged ? [] : state.suppressedThreadIds;
  const suppressedProjectIds = selectionChanged
    ? []
    : state.suppressedProjectIds;
  const suppressedThreadIdSet = new Set(suppressedThreadIds);
  const suppressedProjectIdSet = new Set(suppressedProjectIds);

  return {
    selectedThreadId,
    revealedThreadIds: selectedThreadId
      ? threadIds.filter(
          (threadId) =>
            !explicitlyExpandedThreadIds.has(threadId) &&
            !suppressedThreadIdSet.has(threadId),
        )
      : [],
    revealedProjectIds:
      selectedThreadId &&
      projectId &&
      collapsedProjectIds.has(projectId) &&
      !suppressedProjectIdSet.has(projectId)
        ? [projectId]
        : [],
    suppressedThreadIds,
    suppressedProjectIds,
  };
}

export function suppressThreadTreeSelectionReveal(
  state: ThreadTreeSelectionRevealState,
  threadId: string,
): ThreadTreeSelectionRevealState {
  return {
    ...state,
    revealedThreadIds: state.revealedThreadIds.filter(
      (value) => value !== threadId,
    ),
    suppressedThreadIds: appendUnique(state.suppressedThreadIds, threadId),
  };
}

export function suppressProjectTreeSelectionReveal(
  state: ThreadTreeSelectionRevealState,
  projectId: string,
): ThreadTreeSelectionRevealState {
  return {
    ...state,
    revealedProjectIds: state.revealedProjectIds.filter(
      (value) => value !== projectId,
    ),
    suppressedProjectIds: appendUnique(state.suppressedProjectIds, projectId),
  };
}

export function removeThreadTreeSelectionRevealIds(
  state: ThreadTreeSelectionRevealState,
  removedThreadIds: ReadonlySet<string>,
): ThreadTreeSelectionRevealState {
  return {
    ...state,
    revealedThreadIds: state.revealedThreadIds.filter(
      (threadId) => !removedThreadIds.has(threadId),
    ),
    suppressedThreadIds: state.suppressedThreadIds.filter(
      (threadId) => !removedThreadIds.has(threadId),
    ),
  };
}

export function storeThreadTreeExpansionPreferences(
  preferences: ThreadTreeExpansionPreferences,
  storage: PreferenceStorage | null | undefined = getLocalStorage(),
) {
  if (!storage) {
    return;
  }
  try {
    storage.setItem(
      THREAD_TREE_EXPANSION_STORAGE_KEY,
      JSON.stringify(normalizeThreadTreeExpansionPreferences(preferences)),
    );
  } catch {
    // Tree interaction must remain available when persistence is unavailable.
  }
}

function normalizeThreadTreeExpansionPreferences(
  value: unknown,
): ThreadTreeExpansionPreferences {
  if (!value || typeof value !== "object") {
    return EMPTY_THREAD_TREE_EXPANSION_PREFERENCES;
  }
  const candidate = value as Partial<ThreadTreeExpansionPreferences>;
  if (
    candidate.version !== THREAD_TREE_EXPANSION_SCHEMA_VERSION ||
    !Array.isArray(candidate.entries)
  ) {
    return EMPTY_THREAD_TREE_EXPANSION_PREFERENCES;
  }

  const entriesByThreadId = new Map<string, ThreadTreeExpansionPreference>();
  for (const value of candidate.entries) {
    if (!value || typeof value !== "object") {
      continue;
    }
    const entry = value as Partial<ThreadTreeExpansionPreference>;
    const threadId =
      typeof entry.threadId === "string" ? entry.threadId.trim() : "";
    if (
      !threadId ||
      typeof entry.expanded !== "boolean" ||
      typeof entry.updatedAt !== "number" ||
      !Number.isFinite(entry.updatedAt)
    ) {
      continue;
    }
    const existing = entriesByThreadId.get(threadId);
    if (!existing || existing.updatedAt <= entry.updatedAt) {
      entriesByThreadId.set(threadId, {
        threadId,
        expanded: entry.expanded,
        updatedAt: entry.updatedAt,
      });
    }
  }

  return {
    version: THREAD_TREE_EXPANSION_SCHEMA_VERSION,
    entries: [...entriesByThreadId.values()]
      .sort((left, right) => left.updatedAt - right.updatedAt)
      .slice(-MAX_THREAD_TREE_EXPANSION_PREFERENCES),
  };
}

function appendUnique(values: readonly string[], value: string): string[] {
  return values.includes(value) ? [...values] : [...values, value];
}

function getLocalStorage(): PreferenceStorage | null {
  if (typeof window === "undefined") {
    return null;
  }
  try {
    return window.localStorage;
  } catch {
    return null;
  }
}
