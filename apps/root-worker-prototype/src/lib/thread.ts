import type {
  TaskFilter,
  Thread,
  ThreadLifecycleActiveFlag,
  ThreadItem,
  ProjectAgentSidebar,
  SidebarProjectNode,
  ThreadSkill,
  ThreadLifecycleStatus,
  TodoCardItem,
  TreeNode,
  Turn,
} from "../types";
import { isChatCompatCwd } from "./chatCompat";
import { isRunningCommandExecutionStatus } from "./activeCommands";
import { threadText } from "../i18n/catalogs/thread";
import { localeStore } from "../i18n";

function pickInitialThread(threads: Thread[]) {
  return (
    [...threads].sort((left, right) => right.updatedAt - left.updatedAt)[0] ??
    null
  );
}

export function buildAgentTree(
  threads: Thread[],
  selectedTreeRootId: string | null,
): TreeNode[] {
  if (threads.length === 0 && !selectedTreeRootId) {
    return [];
  }

  const threadById = new Map(threads.map((thread) => [thread.id, thread]));
  const { parentIdForThread } = buildThreadTreeParentIndex(threads);
  const roots = threads.filter((thread) => !parentIdForThread(thread));
  const byParent = new Map<string, string[]>();
  for (const thread of threads) {
    const parentId = parentIdForThread(thread);
    if (!parentId) {
      continue;
    }
    const list = byParent.get(parentId) ?? [];
    list.push(thread.id);
    byParent.set(parentId, list);
  }

  const buildNode = (threadId: string): TreeNode => {
    const thread = threadById.get(threadId) ?? null;
    const childIds = [...(byParent.get(threadId) ?? [])].sort((left, right) => {
      const leftThread = threadById.get(left);
      const rightThread = threadById.get(right);
      if (leftThread && rightThread) {
        return leftThread.createdAt - rightThread.createdAt;
      }
      if (leftThread) {
        return -1;
      }
      if (rightThread) {
        return 1;
      }
      return left.localeCompare(right);
    });

    const children = childIds.map(buildNode);
    return {
      key: threadId,
      label: thread ? getTreeNodeLabel(thread) : trimThreadId(threadId),
      path: thread ? getTreeNodeSubtitle(thread) : "Starting worker…",
      thread,
      threadId,
      isPlaceholder: thread === null,
      descendantCount: descendantCountFromChildren(children),
      children,
    };
  };

  const rootIds = [
    ...new Set([
      ...roots.map((thread) => thread.id),
      ...(selectedTreeRootId ? [selectedTreeRootId] : []),
    ]),
  ];

  return rootIds
    .sort((left, right) => {
      const leftThread = threadById.get(left);
      const rightThread = threadById.get(right);
      if (leftThread && rightThread) {
        return leftThread.createdAt - rightThread.createdAt;
      }
      if (leftThread) {
        return -1;
      }
      if (rightThread) {
        return 1;
      }
      return left.localeCompare(right);
    })
    .map(buildNode);
}

export function buildProjectAgentSidebar(
  threads: Thread[],
): ProjectAgentSidebar {
  const { inventory, treeIndex } = buildProjectAgentSidebarContext(threads);

  return {
    projects: buildSidebarProjectNodes(treeIndex, inventory.projectGroups),
    chat: buildSidebarChatSection(treeIndex, inventory.chatThreads),
  };
}

/// A stable key over exactly the thread fields that affect the rendered sidebar
/// tree (labels, ordering, status, parentage, grouping). Turn content — `turns`
/// and the items/message text they carry — is intentionally excluded, so a
/// snapshot that only streams turn content keeps the key identical and lets the
/// sidebar skip re-rendering. Any field the sidebar reads must be added here.
/// (`preview` is kept for defensiveness: it is a backend-provided chat summary
/// and is currently not rendered as a chat-row subtitle, but including it is
/// harmless and guards future display changes.)
export function buildSidebarStructureKey(thread: Thread): string {
  const spawn = getThreadSpawnSource(thread);
  return JSON.stringify([
    thread.id,
    getParentThreadId(thread),
    thread.createdAt,
    thread.updatedAt,
    normalizeProjectCwd(thread.cwd),
    projectPathIdentityForThread(thread),
    thread.agentPath ?? null,
    // `thread.path` participates in project-path identity (`/self` grouping),
    // so it must invalidate the sidebar when it changes.
    thread.path ?? null,
    thread.name ?? null,
    // Backend-provided chat summary; not currently rendered but kept so a future
    // chat-row subtitle cannot go stale.
    thread.preview,
    thread.agentNickname ?? null,
    thread.agentRole ?? null,
    thread.threadSource ?? null,
    thread.source ?? null,
    thread.lifecycleStatus,
    spawn
      ? [
          spawn.parentThreadId ?? spawn.parent_thread_id ?? null,
          spawn.agentPath ?? spawn.agent_path ?? null,
          spawn.agentNickname ?? spawn.agent_nickname ?? null,
          spawn.agentRole ?? spawn.agent_role ?? null,
        ]
      : null,
  ]);
}

type SidebarTreeIndex = {
  threadById: Map<string, Thread>;
  childIdsByParent: Map<string, string[]>;
  parentlessThreadOrder: Map<string, number>;
};

type ProjectAgentSidebarInventory = {
  projectGroups: SidebarProjectRootGroup[];
  chatThreads: Thread[];
};

type SidebarProjectRootGroup = {
  cwd: string;
  projectPath: string | null;
  candidates: Thread[];
};

function buildProjectAgentSidebarContext(
  threads: Thread[],
): {
  inventory: ProjectAgentSidebarInventory;
  treeIndex: SidebarTreeIndex;
} {
  const projectGroupsById = new Map<string, SidebarProjectRootGroup>();
  const chatThreads: Thread[] = [];
  const threadById = new Map<string, Thread>();
  const childIdsByParent = new Map<string, string[]>();
  const parentlessThreadOrder = new Map<string, number>();

  // Parentage is derived client-side (agentPath prefix, then spawn parent),
  // so the tree no longer depends on any server-materialized path tree.
  const { parentIdForThread } = buildThreadTreeParentIndex(threads);

  for (const [index, thread] of threads.entries()) {
    threadById.set(thread.id, thread);
    const parentId = parentIdForThread(thread);
    if (parentId) {
      const childIds = childIdsByParent.get(parentId) ?? [];
      childIds.push(thread.id);
      childIdsByParent.set(parentId, childIds);
      continue;
    }
    if (!parentlessThreadOrder.has(thread.id)) {
      parentlessThreadOrder.set(thread.id, index);
    }
    // A subagent whose identity never reached the client table (legacy spawns
    // from before agent identity moved into the desktop client) has neither a
    // parent edge nor a client agent path. Promoting it would fabricate a
    // project per cwd labelled `/root/<nickname>` and swallow every sibling
    // thread as a duplicate root, so keep it hidden like any other orphan.
    if (isSubagentThread(thread) && !thread.agentPath) {
      continue;
    }
    const projectCwd = normalizeProjectCwd(thread.cwd);
    if (!projectCwd || isChatCompatCwd(projectCwd)) {
      chatThreads.push(thread);
      continue;
    }
    const projectPath = projectPathIdentityForThread(thread);
    const projectKey = projectIdentityKey(projectCwd, projectPath);
    const group = projectGroupsById.get(projectKey) ?? {
      cwd: projectCwd,
      projectPath,
      candidates: [],
    };
    group.candidates.push(thread);
    projectGroupsById.set(projectKey, group);
  }

  return {
    inventory: {
      projectGroups: [...projectGroupsById.values()],
      chatThreads,
    },
    treeIndex: {
      threadById,
      childIdsByParent,
      parentlessThreadOrder,
    },
  };
}

function buildSidebarProjectNodes(
  treeIndex: SidebarTreeIndex,
  groups: readonly SidebarProjectRootGroup[],
): SidebarProjectNode[] {
  return groups
    .map((group) => buildSidebarProjectNode(treeIndex, group))
    .sort((left, right) => right.updatedAt - left.updatedAt);
}

function buildSidebarProjectNode(
  treeIndex: SidebarTreeIndex,
  group: SidebarProjectRootGroup,
): SidebarProjectNode {
  const sortedCandidates = [...group.candidates].sort(
    compareCanonicalProjectRoot,
  );
  const rootThread = sortedCandidates[0];
  const projectLabel = getProjectThreadLabel(rootThread);
  const duplicateRootThreads = sortedCandidates.slice(1);
  const duplicateRootTrees = duplicateRootThreads.map((thread) =>
    buildSidebarRootTree(treeIndex, thread, withProjectDuplicateRootLabel),
  );
  const projectTree = buildSidebarRootTree(
    treeIndex,
    rootThread,
    withProjectRootLabel,
  );
  const projectTreeChildren = [
    ...projectTree.children,
    ...duplicateRootTrees,
  ];
  const finalProjectTree = {
    ...projectTree,
    descendantCount: descendantCountFromChildren(projectTreeChildren),
    children: projectTreeChildren,
  };

  return buildSidebarProjectNodeFromTree({
    cwd: group.cwd,
    projectPath: group.projectPath,
    projectLabel,
    rootThread,
    projectTree: finalProjectTree,
  });
}

function buildSidebarProjectNodeFromTree({
  cwd,
  projectPath,
  projectLabel,
  rootThread,
  projectTree,
}: {
  cwd: string;
  projectPath: string | null;
  projectLabel: string;
  rootThread: Thread;
  projectTree: TreeNode;
}): SidebarProjectNode {
  const summary = summarizeSidebarTree(projectTree);

  return {
    id: projectNodeId(cwd, projectPath),
    label: projectLabel,
    subtitle: getAgentRoleLabel(rootThread),
    cwd,
    statusClass: selfTreeThreadLifecycleStatusClass(rootThread),
    updatedAt: summary.maxUpdatedAt ?? rootThread.updatedAt,
    tree: projectTree,
    descendantCount: projectTree.descendantCount,
    activeCount: summary.activeCount,
    waitingCount: summary.waitingCount,
    failedCount: summary.failedCount,
  };
}

function buildSidebarChatSection(
  treeIndex: SidebarTreeIndex,
  chatThreads: readonly Thread[],
): ProjectAgentSidebar["chat"] {
  const chatConversations = [...chatThreads]
    .sort((left, right) => right.updatedAt - left.updatedAt)
    .map((thread) =>
      buildSidebarRootTree(treeIndex, thread, withChatConversationLabel),
    );
  return {
    id: "chat",
    conversations: chatConversations,
  };
}

export function orderSidebarProjectsStable(
  projects: readonly SidebarProjectNode[],
  previousProjectIds: readonly string[],
): SidebarProjectNode[] {
  const byId = new Map(projects.map((project) => [project.id, project]));
  const ordered: SidebarProjectNode[] = [];
  const seen = new Set<string>();

  const appendProject = (project: SidebarProjectNode | undefined) => {
    if (!project || seen.has(project.id)) {
      return;
    }
    ordered.push(project);
    seen.add(project.id);
  };

  for (const project of [...projects]
    .filter(isSelfSidebarProject)
    .sort(compareSidebarProjectIdentity)) {
    appendProject(project);
  }

  for (const projectId of previousProjectIds) {
    const project = byId.get(projectId);
    if (!project || isSelfSidebarProject(project)) {
      continue;
    }
    appendProject(project);
  }

  for (const project of [...projects]
    .filter((project) => !isSelfSidebarProject(project))
    .sort(compareSidebarProjectIdentity)) {
    appendProject(project);
  }

  return ordered;
}

export function pickInitialProjectThread(
  threads: Thread[],
  options: { excludedThreadIds?: ReadonlySet<string> } = {},
) {
  const excludedThreadIds = options.excludedThreadIds;
  const candidateThreads = excludedThreadIds?.size
    ? threads.filter((thread) => !excludedThreadIds.has(thread.id))
    : threads;
  const sidebar = buildProjectAgentSidebar(candidateThreads);
  return (
    sidebar.projects[0]?.tree.thread ??
    pickInitialThread(candidateThreads) ??
    pickInitialThread(threads)
  );
}

export function pickBootstrapInitialProjectThread(
  threads: Thread[],
  options: {
    focusThreadId?: string | null;
    rememberedThreadId?: string | null;
    excludedThreadIds?: ReadonlySet<string>;
  } = {},
) {
  const focusedThread = options.focusThreadId
    ? (threads.find((thread) => thread.id === options.focusThreadId) ?? null)
    : null;
  if (focusedThread) {
    return focusedThread;
  }

  const rememberedThread = options.rememberedThreadId
    ? (threads.find((thread) => thread.id === options.rememberedThreadId) ??
      null)
    : null;
  if (rememberedThread) {
    return rememberedThread;
  }

  return pickInitialProjectThread(threads, {
    excludedThreadIds: options.excludedThreadIds,
  });
}

export function findProjectByRootIdentity(
  projects: readonly SidebarProjectNode[],
  cwd: string | null | undefined,
  rootAgentPath: string | null | undefined,
) {
  const projectCwd = normalizeProjectCwd(cwd);
  if (!projectCwd) {
    return null;
  }
  const projectPath = normalizeProjectPathIdentity(rootAgentPath);
  return (
    projects.find((project) => {
      if (normalizeProjectCwd(project.cwd) !== projectCwd) {
        return false;
      }
      const existingPath = project.tree.thread
        ? projectPathIdentityForThread(project.tree.thread)
        : null;
      return existingPath === projectPath;
    }) ?? null
  );
}

export function rootAgentPathFromTaskName(taskName: string | null | undefined) {
  const trimmed = taskName?.trim();
  if (!trimmed) {
    return null;
  }
  return normalizeProjectPathIdentity(
    trimmed.startsWith("/") ? trimmed : `/${trimmed}`,
  );
}

export function mergeDefaultCollapsedProjectIds(
  currentCollapsedProjectIds: string[],
  projectIds: readonly string[],
  touchedProjectIds: ReadonlySet<string>,
): string[] {
  const currentCollapsedSet = new Set(currentCollapsedProjectIds);
  const nextCollapsedProjectIds = projectIds.filter(
    (projectId) =>
      currentCollapsedSet.has(projectId) || !touchedProjectIds.has(projectId),
  );
  return areStringArraysEqual(
    currentCollapsedProjectIds,
    nextCollapsedProjectIds,
  )
    ? currentCollapsedProjectIds
    : nextCollapsedProjectIds;
}

export function buildCurrentThreadTodoItems(
  threads: Thread[],
  selectedThreadId: string | null,
  filter: TaskFilter,
): TodoCardItem[] {
  if (!selectedThreadId) {
    return [];
  }
  const { parentIdForThread } = buildThreadTreeParentIndex(threads);
  return filterTodoItems(
    buildTodoCardItems(
      threads.filter(
        (thread) => parentIdForThread(thread) === selectedThreadId,
      ),
    ),
    filter,
  );
}

function areStringArraysEqual(
  left: readonly string[],
  right: readonly string[],
) {
  return (
    left.length === right.length &&
    left.every((value, index) => value === right[index])
  );
}

function buildTodoCardItems(threads: Thread[]): TodoCardItem[] {
  return [...threads]
    .sort((left, right) => right.updatedAt - left.updatedAt)
    .map((thread) => {
      const status = mapTaskStatus(thread.lifecycleStatus);
      return {
        id: thread.id,
        title: getThreadLabel(thread),
        ownerPath: getThreadPath(thread),
        status,
        statusLabel: capitalize(status),
        updatedLabel: formatUpdatedLabel(thread.updatedAt),
        summary: thread.preview,
        threadId: thread.id,
      };
    });
}

function filterTodoItems(items: TodoCardItem[], filter: TaskFilter) {
  if (filter === "all") {
    return items;
  }
  return items.filter((item) => item.status === filter);
}

export function getThreadLabel(thread: Thread) {
  if (isProjectRootThread(thread) || isSubagentThread(thread)) {
    return getProjectThreadLabel(thread);
  }
  if (isRootThread(thread)) {
    return getChatThreadLabel(thread);
  }
  const path = getThreadPath(thread);
  const last = path.split("/").filter(Boolean).at(-1);
  return thread.name ?? thread.agentNickname ?? last ?? "root";
}

function getChatThreadLabel(thread: Thread) {
  return thread.name?.trim() || threadText()("chat");
}

function getTreeNodeLabel(thread: Thread) {
  if (isRootThread(thread)) {
    return getThreadPath(thread);
  }
  return getThreadLabel(thread);
}

function getTreeNodeSubtitle(thread: Thread) {
  return thread.roleDescription?.trim() || thread.agentRole || getAgentRoleLabel(thread);
}

export function getThreadPath(thread: Thread): string {
  if (thread.agentPath) {
    return thread.agentPath;
  }
  const threadSpawn = getThreadSpawnSource(thread);
  if (threadSpawn) {
    return (
      threadSpawn.agentPath ??
      threadSpawn.agent_path ??
      `/root/${thread.agentNickname ?? thread.id.slice(0, 6)}`
    );
  }
  return "/root";
}

export function isSubagentThread(thread: Thread) {
  return (
    Boolean(thread.agentParentThreadId) ||
    getThreadSpawnSource(thread) !== null ||
    thread.threadSource === "subagent"
  );
}

/**
 * Parent thread id from the client-owned identity table. app-server no longer
 * stores spawn edges, so the desktop client (`inter-agents.sqlite`) is the only
 * source of parentage.
 */
export function getParentThreadId(thread: Thread): string | null {
  const parent = thread.agentParentThreadId;
  return typeof parent === "string" && parent ? parent : null;
}

/**
 * Normalizes a client-owned agent path for tree parenting. Returns `null` for
 * paths that cannot be used to build a hierarchy (missing, not absolute, empty
 * or `.`/`..` segments), so callers can fall back to the spawn parent.
 */
function normalizeAgentTreePath(
  agentPath: string | null | undefined,
): string | null {
  const trimmed = agentPath?.trim();
  if (!trimmed || !trimmed.startsWith("/")) {
    return null;
  }
  // A bare `/` (or only slashes) is a top-level path, not a malformed one.
  if (isTopLevelOnlyAgentPath(trimmed)) {
    return null;
  }
  const normalized = trimmed.replaceAll("\\", "/").replace(/\/+$/, "");
  if (!normalized) {
    return null;
  }
  const segments = normalized.slice(1).split("/");
  if (
    segments.some(
      (segment) =>
        segment === "" || segment === "." || segment === "..",
    )
  ) {
    return null;
  }
  return `/${segments.join("/")}`;
}

/** True when the path carries no segments (`/`, `//`, `\\`, ...). */
function isTopLevelOnlyAgentPath(agentPath: string): boolean {
  return agentPath.replaceAll("\\", "/").replaceAll("/", "") === "";
}

/** The parent path of a normalized agent path, or `null` for a top-level path. */
function parentAgentTreePath(normalizedPath: string): string | null {
  const segments = normalizedPath.slice(1).split("/");
  if (segments.length <= 1) {
    return null;
  }
  return `/${segments.slice(0, -1).join("/")}`;
}

export type ThreadTreeParentIndex = {
  /**
   * Resolved tree parent per thread id (`null` means it is a root), used by the
   * id-keyed callers. When the same id appears more than once the last record
   * wins, matching the `threadById` last-write semantics. Note this can
   * disagree with `parentIdForThread` for duplicate ids, so do not mix the two
   * views within one traversal.
   */
  parentIdByThreadId: ReadonlyMap<string, string | null>;
  /**
   * Resolved tree parent for one specific thread record. Unlike
   * `parentIdByThreadId`, this keeps duplicate-id records independent, which is
   * required by the record-oriented tree builders. See the note above: the two
   * views are intentionally independent for duplicate ids.
   */
  parentIdForThread: (thread: Thread) => string | null;
};

/**
 * Builds the client-owned thread tree parentage.
 *
 * Parenting priority per thread (server spawn edges no longer exist, so this is
 * fully client-owned):
 * 1. client `agentParentThreadId` (from `inter-agents.sqlite`) when that parent
 *    thread is in the list — this is the authoritative edge the store wrote at
 *    spawn time.
 * 2. `agentPath` prefix fallback: a thread whose client `agentPath` is
 *    `/self/a/b` nests under the thread whose `agentPath` is exactly `/self/a`.
 *    Matching is by whole path segments, so `/self/abc` never nests under
 *    `/self/a`. This only recovers legacy identities whose parent record is
 *    missing but whose path is still known.
 * 3. otherwise the thread is a root.
 *
 * A malformed `agentPath` (present but not usable) is ignored and reported via
 * `console.warn` so the degradation is never silent. Warnings are deduped per
 * thread id for the lifetime of the process (a module-level, never-reset set)
 * because this index is rebuilt by several hot render paths; a malformed path
 * that is later fixed and then breaks again will not warn a second time.
 * Missing `agentPath` (including a bare `/`) is normal and not warned about.
 */

// Process-scoped, append-only dedupe for malformed-path warnings. See the note
// on `buildThreadTreeParentIndex`: this is intentionally not reset per build.
const warnedInvalidAgentPathThreadIds = new Set<string>();

export function buildThreadTreeParentIndex(
  threads: Thread[],
): ThreadTreeParentIndex {
  const pathToThreadId = new Map<string, string>();
  for (const thread of threads) {
    const normalized = normalizeAgentTreePath(thread.agentPath);
    if (normalized && !pathToThreadId.has(normalized)) {
      pathToThreadId.set(normalized, thread.id);
    }
  }

  const parentIdByThreadId = new Map<string, string | null>();
  const parentIdByRecord = new Map<Thread, string | null>();
  const newlyInvalidAgentPaths: string[] = [];

  for (const thread of threads) {
    const rawAgentPath = thread.agentPath?.trim();
    const normalized = normalizeAgentTreePath(rawAgentPath);
    if (
      rawAgentPath &&
      !isTopLevelOnlyAgentPath(rawAgentPath) &&
      !normalized &&
      !warnedInvalidAgentPathThreadIds.has(thread.id)
    ) {
      warnedInvalidAgentPathThreadIds.add(thread.id);
      newlyInvalidAgentPaths.push(thread.id);
    }

    // 1. Authoritative client parent edge. Like the old spawn-parent fallback,
    // the parent id is kept even if that thread is not in this list: an orphan
    // stays hidden (unreachable root) instead of being promoted to a root.
    let parentId: string | null = null;
    const clientParentId = getParentThreadId(thread);
    if (clientParentId && clientParentId !== thread.id) {
      parentId = clientParentId;
    }

    // 2. Path-prefix fallback for legacy identities without a parent record.
    if (parentId === null && normalized) {
      const parentPath = parentAgentTreePath(normalized);
      const pathParentId = parentPath
        ? pathToThreadId.get(parentPath) ?? null
        : null;
      if (pathParentId && pathParentId !== thread.id) {
        parentId = pathParentId;
      }
    }

    parentIdByThreadId.set(thread.id, parentId);
    parentIdByRecord.set(thread, parentId);
  }

  if (newlyInvalidAgentPaths.length > 0) {
    console.warn(
      `[agent-tree] ignored ${newlyInvalidAgentPaths.length} malformed agentPath value(s); ` +
        `threads fall back to spawn parentage: ${newlyInvalidAgentPaths.join(", ")}`,
    );
  }

  return {
    parentIdByThreadId,
    parentIdForThread: (thread) => parentIdByRecord.get(thread) ?? null,
  };
}

export function isRootThread(thread: Thread) {
  return !getParentThreadId(thread);
}

export function selectThreadTreeSession(
  threads: Thread[],
  selectedThreadId: string | null,
) {
  const threadById = new Map(threads.map((thread) => [thread.id, thread]));
  const { parentIdByThreadId } = buildThreadTreeParentIndex(threads);
  const rootIdByThreadId = new Map<string, string>();
  const seedThread =
    threads.find((thread) => thread.id === selectedThreadId) ??
    pickInitialThread(threads);
  if (!seedThread) {
    return {
      rootId: null,
      threads: [],
    };
  }
  const rootId = getTreeRootThreadIdFromIndex(
    threadById,
    parentIdByThreadId,
    seedThread.id,
    rootIdByThreadId,
  );
  return {
    rootId,
    threads: threads.filter(
      (thread) =>
        getTreeRootThreadIdFromIndex(
          threadById,
          parentIdByThreadId,
          thread.id,
          rootIdByThreadId,
        ) === rootId,
    ),
  };
}

function getTreeRootThreadIdFromIndex(
  threadById: ReadonlyMap<string, Thread>,
  parentIdByThreadId: ReadonlyMap<string, string | null>,
  threadId: string,
  rootIdByThreadId?: Map<string, string>,
) {
  const cachedRootId = rootIdByThreadId?.get(threadId);
  if (cachedRootId) {
    return cachedRootId;
  }
  const path: string[] = [];
  const visited = new Set<string>();
  let currentId = threadId;

  while (true) {
    const cachedCurrentRootId = rootIdByThreadId?.get(currentId);
    if (cachedCurrentRootId) {
      for (const pathThreadId of path) {
        rootIdByThreadId?.set(pathThreadId, cachedCurrentRootId);
      }
      return cachedCurrentRootId;
    }
    if (visited.has(currentId)) {
      return threadId;
    }
    visited.add(currentId);
    path.push(currentId);

    const parentId = parentIdByThreadId.get(currentId) ?? null;
    if (!parentId || !threadById.has(parentId)) {
      for (const pathThreadId of path) {
        rootIdByThreadId?.set(pathThreadId, currentId);
      }
      return currentId;
    }
    currentId = parentId;
  }
}

export function getThreadDepth(threads: Thread[], threadId: string) {
  const { parentIdByThreadId } = buildThreadTreeParentIndex(threads);
  let depth = 0;
  let parentId = parentIdByThreadId.get(threadId) ?? null;
  const visited = new Set<string>([threadId]);

  while (parentId && !visited.has(parentId)) {
    depth += 1;
    visited.add(parentId);
    parentId = parentIdByThreadId.get(parentId) ?? null;
  }

  return depth;
}

export function getThreadSubtreeIds(threads: Thread[], rootThreadId: string) {
  return getThreadSubtreeIdsFromIndex(
    threads,
    buildThreadTreeParentIndex(threads),
    rootThreadId,
  );
}

function getThreadSubtreeIdsFromIndex(
  threads: Thread[],
  index: ThreadTreeParentIndex,
  rootThreadId: string,
) {
  const { parentIdForThread } = index;
  const byParent = new Map<string, string[]>();
  for (const thread of threads) {
    const parentId = parentIdForThread(thread);
    if (!parentId) {
      continue;
    }
    const children = byParent.get(parentId) ?? [];
    children.push(thread.id);
    byParent.set(parentId, children);
  }

  const subtreeIds = new Set<string>();
  const pending = [rootThreadId];
  while (pending.length > 0) {
    const threadId = pending.pop();
    if (!threadId || subtreeIds.has(threadId)) {
      continue;
    }
    subtreeIds.add(threadId);
    pending.push(...(byParent.get(threadId) ?? []));
  }

  return subtreeIds;
}

export function getThreadSubtreeIdsChildrenFirst(
  threads: Thread[],
  rootThreadId: string,
) {
  const index = buildThreadTreeParentIndex(threads);
  const { parentIdByThreadId } = index;
  // Subtree membership uses the record-level view (via
  // `getThreadSubtreeIdsFromIndex`) while depth uses the id-level view, matching
  // the pre-existing behavior. For duplicate ids the two views can disagree, so
  // the depth is best-effort there; normal (unique-id) data is unaffected.
  const depthOf = (threadId: string) => {
    let depth = 0;
    let parentId = parentIdByThreadId.get(threadId) ?? null;
    const visited = new Set<string>([threadId]);
    while (parentId && !visited.has(parentId)) {
      depth += 1;
      visited.add(parentId);
      parentId = parentIdByThreadId.get(parentId) ?? null;
    }
    return depth;
  };
  const depthById = new Map<string, number>();
  for (const threadId of getThreadSubtreeIdsFromIndex(
    threads,
    index,
    rootThreadId,
  )) {
    depthById.set(threadId, depthOf(threadId));
  }
  return [...depthById.keys()].sort(
    (left, right) => (depthById.get(right) ?? 0) - (depthById.get(left) ?? 0),
  );
}

export function getThreadAncestorIds(threads: Thread[], threadId: string) {
  const byId = new Map(threads.map((thread) => [thread.id, thread]));
  const { parentIdByThreadId } = buildThreadTreeParentIndex(threads);
  const ancestorIds: string[] = [];
  let parentId = parentIdByThreadId.get(threadId) ?? null;
  const visited = new Set<string>([threadId]);

  while (parentId && !visited.has(parentId)) {
    ancestorIds.push(parentId);
    visited.add(parentId);
    if (!byId.has(parentId)) {
      break;
    }
    parentId = parentIdByThreadId.get(parentId) ?? null;
  }

  return ancestorIds;
}

type SidebarNavigationIndex = {
  expandableThreadIds: string[];
  parentThreadIdByThreadId: ReadonlyMap<string, string | null>;
  projectIdByThreadId: ReadonlyMap<string, string>;
};

export function buildSidebarNavigationIndex(
  projectSidebar: ProjectAgentSidebar,
  threads: Thread[],
): SidebarNavigationIndex {
  const sourceThreadIds = new Set(threads.map((thread) => thread.id));
  const expandableThreadIds: string[] = [];
  const parentThreadIdByThreadId = new Map<string, string | null>();
  const projectIdByThreadId = new Map<string, string>();

  const indexTree = (
    root: TreeNode,
    projectId: string | null,
    collectExpandableIds: boolean,
    rootParentThreadId: string | null = null,
  ) => {
    const pending = [{ node: root, parentThreadId: rootParentThreadId }];
    while (pending.length > 0) {
      const current = pending.pop();
      if (!current) {
        continue;
      }
      const { node, parentThreadId } = current;
      if (
        sourceThreadIds.has(node.threadId) &&
        !parentThreadIdByThreadId.has(node.threadId)
      ) {
        parentThreadIdByThreadId.set(node.threadId, parentThreadId);
        if (projectId) {
          projectIdByThreadId.set(node.threadId, projectId);
        }
        if (
          collectExpandableIds &&
          parentThreadId !== null &&
          node.children.length > 0
        ) {
          expandableThreadIds.push(node.threadId);
        }
      }
      for (let index = node.children.length - 1; index >= 0; index -= 1) {
        pending.push({
          node: node.children[index]!,
          parentThreadId: node.threadId,
        });
      }
    }
  };

  for (const project of projectSidebar.projects) {
    indexTree(project.tree, project.id, true);
  }
  for (const conversation of projectSidebar.chat.conversations) {
    indexTree(conversation, null, false);
  }

  return {
    expandableThreadIds,
    parentThreadIdByThreadId,
    projectIdByThreadId,
  };
}

export function threadSidebarSelectionReveal({
  navigationIndex,
  threadId,
}: {
  navigationIndex: SidebarNavigationIndex;
  threadId: string;
}) {
  if (!navigationIndex.parentThreadIdByThreadId.has(threadId)) {
    return { threadIds: [], projectId: null };
  }

  const projectId = navigationIndex.projectIdByThreadId.get(threadId) ?? null;
  const ancestorIds: string[] = [];
  const visited = new Set([threadId]);
  let parentId =
    navigationIndex.parentThreadIdByThreadId.get(threadId) ?? null;
  while (parentId && !visited.has(parentId)) {
    visited.add(parentId);
    ancestorIds.push(parentId);
    parentId =
      navigationIndex.parentThreadIdByThreadId.get(parentId) ?? null;
  }
  const projectRootId =
    projectId === null
      ? null
      : (ancestorIds[ancestorIds.length - 1] ?? threadId);
  const targetIsProjectRoot = projectId !== null && projectRootId === threadId;
  return {
    threadIds: targetIsProjectRoot
      ? []
      : ancestorIds.filter((ancestorId) => ancestorId !== projectRootId),
    projectId: projectId && !targetIsProjectRoot ? projectId : null,
  };
}

export function getAgentRoleLabel(thread: Thread) {
  const description = thread.roleDescription?.trim();
  if (description) {
    return description;
  }
  const role = thread.agentRole?.trim();
  if (role) {
    return role;
  }
  const source = thread.source;
  if (typeof source === "object" && "subAgent" in source) {
    return threadText()("worker");
  }
  if (isProjectRootThread(thread)) {
    return threadText()("defaultAgent");
  }
  return threadText()("chat");
}

export function getRootThreadConversationTitle(thread: Thread) {
  return isProjectRootThread(thread)
    ? getProjectThreadLabel(thread)
    : getChatThreadLabel(thread);
}

export function getProjectThreadLabel(thread: Thread) {
  const agentPath = normalizeProjectPathIdentity(
    isSubagentThread(thread)
      ? getThreadPath(thread)
      : projectPathIdentityForThread(thread),
  );
  if (agentPath) {
    return agentPath;
  }
  const projectCwd = normalizeProjectCwd(thread.cwd);
  return projectCwd ? projectLabelFromCwd(projectCwd) : "root";
}

function isProjectRootThread(thread: Thread) {
  const projectCwd = normalizeProjectCwd(thread.cwd);
  return (
    isRootThread(thread) && projectCwd !== null && !isChatCompatCwd(projectCwd)
  );
}

export function isCompletedFinalLifecycleStatus(
  lifecycleStatus: ThreadLifecycleStatus,
) {
  return (
    lifecycleStatus.type === "final" &&
    lifecycleStatus.result.type === "completed"
  );
}

export function shouldNotifyProjectThreadCompleted(
  thread: Thread,
  nextLifecycleStatus: ThreadLifecycleStatus,
) {
  return (
    isProjectRootThread(thread) &&
    !isCompletedFinalLifecycleStatus(thread.lifecycleStatus) &&
    isCompletedFinalLifecycleStatus(nextLifecycleStatus)
  );
}

export function getPresenceLabel(lifecycleStatus: ThreadLifecycleStatus) {
  if (lifecycleStatus.type === "active") {
    return getActivePresenceLabel(lifecycleStatus.activeFlags);
  }

  switch (lifecycleStatus.type) {
    case "systemError":
      return threadText()("systemError");
    case "initializing":
      return threadText()("active");
    case "waiting":
      if (lifecycleStatus.reason === "command") {
        return threadText()("waitingTool");
      }
      if (lifecycleStatus.reason === "child") {
        return threadText()("waitingChild");
      }
      if (lifecycleStatus.reason === "eventSubscription") {
        return threadText()("waitingSubscription");
      }
      if (lifecycleStatus.reason === "retrying") {
        return threadText()("waitingRetrying");
      }
      return threadText()("done");
    case "final":
      return threadText()(lifecycleStatus.result.type === "errored" ? "failed" : "done");
    default:
      return threadText()("done");
  }
}

export function getThreadPresenceLabel(thread: Thread | null) {
  if (!thread) {
    return threadText()("done");
  }
  return getPresenceLabel(thread.lifecycleStatus);
}

export function threadDisplayStatusClass(thread: Thread | null) {
  if (!thread) {
    return threadStatusClass({
      type: "final",
      result: { type: "completed" },
    });
  }
  return threadStatusClass(thread.lifecycleStatus);
}

export function updateThreadTurn(thread: Thread, turn: Turn) {
  const normalizedTurn = normalizeTurnSnapshot(turn);
  const hasExistingTurn = thread.turns.some(
    (existing) => existing.id === normalizedTurn.id,
  );
  if (hasExistingTurn) {
    const turns = thread.turns.map((existing) =>
      existing.id === normalizedTurn.id
        ? mergeTurn(existing, normalizedTurn)
        : existing,
    );
    return normalizeThreadCompactionState({ ...thread, turns });
  }
  if (
    threadHasCompactItem(thread) &&
    !turnHasCompactItem(normalizedTurn) &&
    !isTurnSnapshotAfterLatestCompact(thread, normalizedTurn) &&
    !isActiveInFlightTurnSnapshot(thread, normalizedTurn)
  ) {
    return thread;
  }

  const turnMatcher = createTurnItemMatcher(
    buildTurnItemIndex([{ turn: normalizedTurn, items: normalizedTurn.items }]),
  );
  const turns = thread.turns.flatMap((existing) =>
    getRetainedUnmatchedTurn(existing, turnMatcher),
  );
  if (turnHasCompactItem(normalizedTurn)) {
    insertCompactTurnByBoundaryTimestamp(turns, normalizedTurn);
  } else {
    turns.push(normalizedTurn);
  }
  return normalizeThreadCompactionState({ ...thread, turns });
}

export function updateThreadTurnNotification(
  thread: Thread,
  method: "turn/started" | "turn/completed",
  turn: Turn,
) {
  if (method === "turn/started" && turn.items.some(isUserMessageItem)) {
    return updateThreadTurn(thread, {
      ...turn,
      items: turn.items.filter(isUserMessageItem),
    });
  }
  if (method === "turn/completed" && canMergeTurnSnapshotItems(thread, turn)) {
    return updateThreadTurn(thread, turn);
  }
  return updateThreadTurnLifecycle(thread, turn);
}

export function updateThreadTurnSnapshot(thread: Thread, turn: Turn) {
  return canMergeTurnSnapshotItems(thread, turn)
    ? updateThreadTurn(thread, turn)
    : updateThreadTurnLifecycle(thread, turn);
}

export function updateThreadTurnLifecycle(thread: Thread, turn: Turn) {
  const normalizedTurn = normalizeTurnSnapshot(turn);
  const hasExistingTurn = thread.turns.some(
    (existing) => existing.id === normalizedTurn.id,
  );
  if (hasExistingTurn) {
    const turns = thread.turns.map((existing) =>
      existing.id === normalizedTurn.id
        ? mergeTurnLifecycle(existing, normalizedTurn)
        : existing,
    );
    return normalizeThreadCompactionState({ ...thread, turns });
  }

  if (
    threadHasCompactItem(thread) &&
    !isTurnSnapshotAfterLatestCompact(thread, normalizedTurn) &&
    !isActiveInFlightTurnSnapshot(thread, normalizedTurn)
  ) {
    return thread;
  }

  return normalizeThreadCompactionState({
    ...thread,
    turns: [...thread.turns, { ...normalizedTurn, items: [] }],
  });
}

function mergeTurnLifecycle(existing: Turn, next: Turn): Turn {
  return {
    ...existing,
    ...next,
    items: existing.items,
  };
}

export function updateThreadItem(
  thread: Thread,
  turnId: string,
  item: ThreadItem,
  timestamps?: {
    startedAtMs?: number | null;
    completedAtMs?: number | null;
    syntheticTurnStatus?: "running" | "completed";
  },
) {
  const nextItem = normalizeThreadItemSnapshot(
    applyItemTimestamps(item, timestamps),
  );
  const targetTurnId = compactionTurnIdForItem(thread, nextItem) ?? turnId;
  const nextItemIsInitContext = initContextItemKey(nextItem) !== null;
  let shouldUpdateActiveCommandItems = false;
  const finalize = (updated: Thread) => {
    const reconciled =
      reconcileThreadCommandExecutionExitNotifications(updated);
    return shouldUpdateActiveCommandItems
      ? applyActiveCommandItemUpdate(reconciled, nextItem)
      : reconciled;
  };
  const completedCollabSyntheticTurns = thread.turns.filter(
    (turn) =>
      turn.id !== targetTurnId &&
      isLiveDerivedCompletedAgentTurn(turn) &&
      turn.items.every(isCollabCompletionNotificationItem),
  );
  const completedCollabSyntheticTurnIds = new Set(
    completedCollabSyntheticTurns.map((turn) => turn.id),
  );
  const completedCollabSyntheticItems = completedCollabSyntheticTurns.flatMap(
    (turn) => turn.items,
  );
  let foundTurn = false;
  const updatedTurns = thread.turns
    .map((turn) => {
      if (completedCollabSyntheticTurnIds.has(turn.id)) {
        return null;
      }
      if (turn.id !== targetTurnId) {
        return turn;
      }
      foundTurn = true;
      shouldUpdateActiveCommandItems = true;
      const items = [...completedCollabSyntheticItems, nextItem].reduce(
        appendOrMergeThreadItem,
        turn.items,
      );
      if (timestamps?.syntheticTurnStatus === "completed") {
        const startedAt =
          turn.startedAt ?? itemNotificationStartTimeSeconds(timestamps);
        const completedAt =
          itemNotificationCompletedTimeSeconds(timestamps) ??
          turn.completedAt ??
          startedAt;
        const durationMs =
          syntheticTurnDurationMs(timestamps) ??
          (startedAt !== null && completedAt !== null
            ? (completedAt - startedAt) * 1000
            : turn.durationMs);
        return {
          ...turn,
          items,
          status: "completed",
          startedAt,
          completedAt,
          durationMs,
        };
      }
      return { ...turn, items };
    })
    .filter((turn): turn is Turn => turn !== null);
  if (foundTurn) {
    return finalize(
      normalizeThreadCompactionState({
        ...thread,
        turns: updatedTurns,
      }),
    );
  }

  if (nextItemIsInitContext) {
    const existingTurn = thread.turns.find((turn) =>
      turn.items.some((item) => isEquivalentInitContextItem(item, nextItem)),
    );
    if (existingTurn) {
      shouldUpdateActiveCommandItems = true;
      const turns = thread.turns.map((turn) =>
        turn.id === existingTurn.id
          ? { ...turn, items: appendOrMergeThreadItem(turn.items, nextItem) }
          : turn,
      );
      return finalize(normalizeThreadCompactionState({ ...thread, turns }));
    }
  }

  const activeTurn = isCollabCompletionNotificationItem(nextItem)
    ? [...thread.turns].reverse().find(isTurnInFlight)
    : undefined;
  if (activeTurn) {
    shouldUpdateActiveCommandItems = true;
    const turns = thread.turns.map((turn) =>
      turn.id === activeTurn.id
        ? { ...turn, items: appendOrMergeThreadItem(turn.items, nextItem) }
        : turn,
    );
    return finalize(
      normalizeThreadCompactionState({
        ...thread,
        turns,
      }),
    );
  }
  if (shouldRejectMissingTurnItemAfterCompact(thread, nextItem)) {
    return thread;
  }

  shouldUpdateActiveCommandItems = true;
  return finalize(
    normalizeThreadCompactionState({
      ...thread,
      turns: [
        ...thread.turns,
        createSyntheticTurn(targetTurnId, nextItem, timestamps),
      ],
    }),
  );
}

export function updateThreadItemNotification(
  thread: Thread,
  method: "item/started" | "item/completed",
  turnId: string,
  item: ThreadItem,
  timestamps?: {
    startedAtMs?: number | null;
    completedAtMs?: number | null;
    syntheticTurnStatus?: "running" | "completed";
  },
) {
  if (
    method === "item/started" &&
    item.type === "contextCompaction" &&
    findContextCompactionItem(thread, item.id)
  ) {
    const summaryId = `${item.id}:summary`;
    const existingSummaryTurn = thread.turns.find((turn) =>
      turn.items.some(
        (candidate) =>
          candidate.type === "agentMessage" && candidate.id === summaryId,
      ),
    );
    return existingSummaryTurn
      ? thread
      : updateThreadItem(
          thread,
          turnId,
          {
            type: "agentMessage",
            id: summaryId,
            text: item.summary ?? "",
            phase: null,
            memoryCitation: null,
          },
          timestamps,
        );
  }
  if (method === "item/completed" && item.type === "contextCompaction") {
    const completedAtMs = timestamps?.completedAtMs ?? item.completedAtMs;
    const provisionalMarker = findContextCompactionItem(thread, item.id);
    if (completedAtMs == null) {
      return thread;
    }
    if (!provisionalMarker) {
      const latestCommitted = findLatestCompactItemPosition(thread.turns);
      if (
        !item.summary?.trim() ||
        (latestCommitted &&
          (latestCommitted.id === item.id ||
            latestCommitted.timestampMs == null ||
            completedAtMs <= latestCommitted.timestampMs))
      ) {
        return thread;
      }
    } else if (
      provisionalMarker.startedAtMs == null ||
      provisionalMarker.completedAtMs != null
    ) {
      return thread;
    }
    const latestCommitted = findLatestCompletedCompaction(thread);
    if (
      latestCommitted &&
      (latestCommitted.id === item.id ||
        completedAtMs <= latestCommitted.completedAtMs)
    ) {
      return thread;
    }
  }
  const updated = updateThreadItem(
    method === "item/started" && item.type === "commandExecution"
      ? markThreadCommandExecutionRunning(thread)
      : thread,
    turnId,
    item,
    timestamps,
  );
  if (method === "item/started" && item.type === "contextCompaction") {
    return updateThreadItem(
      updated,
      turnId,
      {
        type: "agentMessage",
        id: `${item.id}:summary`,
        text: item.summary ?? "",
        phase: null,
        memoryCitation: null,
      },
      timestamps,
    );
  }
  if (method !== "item/completed" || item.type !== "contextCompaction") {
    return updated;
  }
  // When compaction completes without a usable summary, drop the empty
  // summary slot the UI fabricates on marker start so the UI does not render a
  // placeholder "…" assistant message for a summary that does not exist.
  if (!item.summary?.trim()) {
    const summaryId = `${item.id}:summary`;
    const withoutEmptySummary = removeEmptyCompactSummary(updated, summaryId);
    return pruneThreadToLatestCommittedCompaction(
      recordCompletedCompactionStat(thread, withoutEmptySummary),
    );
  }
  return pruneThreadToLatestCommittedCompaction(
    recordCompletedCompactionStat(thread, updated),
  );
}

function removeEmptyCompactSummary(thread: Thread, summaryId: string): Thread {
  let changed = false;
  const turns = thread.turns.map((turn) => {
    const items = turn.items.filter((candidate) => {
      const isEmptySummary =
        candidate.type === "agentMessage" &&
        candidate.id === summaryId &&
        !candidate.text.trim();
      if (isEmptySummary) {
        changed = true;
      }
      return !isEmptySummary;
    });
    return items.length === turn.items.length ? turn : { ...turn, items };
  });
  return changed ? { ...thread, turns } : thread;
}

function recordCompletedCompactionStat(
  existing: Thread,
  updated: Thread,
): Thread {
  const existingCount =
    existing.stats?.compactionCount !== undefined
      ? validCompactionCount(existing.stats.compactionCount)
      : 0;
  const nextStats = {
    ...(updated.stats ?? existing.stats ?? {}),
    compactionCount: Math.max(
      validCompactionCount(updated.stats?.compactionCount ?? 0),
      existingCount + 1,
    ),
  };
  return { ...updated, stats: nextStats };
}

function findContextCompactionItem(thread: Thread, compactionId: string) {
  for (const turn of thread.turns) {
    const item = turn.items.find(
      (candidate) =>
        candidate.type === "contextCompaction" && candidate.id === compactionId,
    );
    if (item?.type === "contextCompaction") {
      return item;
    }
  }
  return null;
}

function findLatestCompletedCompaction(thread: Thread) {
  for (
    let turnIndex = thread.turns.length - 1;
    turnIndex >= 0;
    turnIndex -= 1
  ) {
    const turn = thread.turns[turnIndex];
    if (!turn) {
      continue;
    }
    for (
      let itemIndex = turn.items.length - 1;
      itemIndex >= 0;
      itemIndex -= 1
    ) {
      const item = turn.items[itemIndex];
      if (item?.type === "contextCompaction" && item.completedAtMs != null) {
        return { id: item.id, completedAtMs: item.completedAtMs };
      }
    }
  }
  return null;
}

function canMergeTurnSnapshotItems(_thread: Thread, nextTurn: Turn) {
  if (nextTurn.items.length === 0) {
    return false;
  }
  return true;
}

function appendOrMergeThreadItem(items: ThreadItem[], nextItem: ThreadItem) {
  const existingItemIndex = items.findIndex(
    (item) =>
      item.id === nextItem.id || isEquivalentInitContextItem(item, nextItem),
  );
  return existingItemIndex === -1
    ? [...items, nextItem]
    : items.map((existing, index) =>
        index === existingItemIndex
          ? // The server can refine an in-flight item into eventDrivenToolCall
            // once it recognizes a generic function call as an event-driven tool.
            mergeThreadItem(existing, nextItem)
          : existing,
      );
}

export function getThreadItemNotificationTargetThreadIds(
  notificationThreadId: string,
  item: ThreadItem,
) {
  const recipientThreadId =
    item.type === "collabAgentStatusUpdate" ||
    (item.type === "collabAgentMessage" && item.operation === "childCompletion")
      ? item.recipientThreadId
      : null;
  const senderThreadId =
    item.type === "collabAgentStatusUpdate" ||
    (item.type === "collabAgentMessage" && item.operation === "childCompletion")
      ? item.senderThreadId
      : null;
  return recipientThreadId &&
    recipientThreadId !== notificationThreadId &&
    senderThreadId === notificationThreadId
    ? [recipientThreadId]
    : [notificationThreadId];
}

export function getThreadItemNotificationSyntheticTurnStatus(
  method: "item/started" | "item/completed",
  item: ThreadItem,
): "completed" | undefined {
  return method === "item/completed" &&
    (isCollabCompletionNotificationItem(item) ||
      item.type === "injectedContext")
    ? "completed"
    : undefined;
}

function isCollabCompletionNotificationItem(item: ThreadItem) {
  return (
    item.type === "collabAgentStatusUpdate" ||
    (item.type === "collabAgentMessage" && item.operation === "childCompletion")
  );
}

function createSyntheticTurn(
  turnId: string,
  item: ThreadItem,
  timestamps?: {
    startedAtMs?: number | null;
    completedAtMs?: number | null;
    syntheticTurnStatus?: "running" | "completed";
  },
): Turn {
  const status = timestamps?.syntheticTurnStatus ?? "running";
  const startedAt = itemNotificationStartTimeSeconds(timestamps);
  const completedAt =
    status === "completed"
      ? (itemNotificationCompletedTimeSeconds(timestamps) ?? startedAt)
      : null;
  return {
    id: turnId,
    items: [item],
    itemsView: "full",
    status,
    error: null,
    startedAt,
    completedAt,
    durationMs:
      status === "completed" ? syntheticTurnDurationMs(timestamps) : null,
  };
}

export function updateThreadSkills(thread: Thread, skills: ThreadSkill[]) {
  return { ...thread, skills };
}

export function retractThreadItems(
  thread: Thread,
  turnId: string,
  itemIds: string[],
) {
  if (itemIds.length === 0) {
    return thread;
  }
  const retracted = new Set(itemIds);
  for (const itemId of itemIds) {
    if (findContextCompactionItem(thread, itemId)) {
      retracted.add(`${itemId}:summary`);
    }
  }
  return {
    ...thread,
    turns: thread.turns.map((turn) => ({
      ...turn,
      items:
        turn.id === turnId
          ? turn.items.filter((item) => !retracted.has(item.id))
          : turn.items,
    })),
  };
}

export function appendAgentDelta(
  thread: Thread,
  turnId: string,
  itemId: string,
  delta: string,
) {
  const targetTurnId =
    compactionTurnIdForSummaryItemId(thread, itemId) ?? turnId;
  const hasTargetTurn = thread.turns.some((turn) => turn.id === targetTurnId);
  if (!hasTargetTurn && threadHasCompactItem(thread)) {
    return thread;
  }
  const appendDelta = (item: Extract<ThreadItem, { type: "agentMessage" }>) => {
    return markStreamingAgentMessage({
      ...item,
      text: item.text + delta,
    });
  };
  const turns = hasTargetTurn
    ? thread.turns.map((turn) => {
        if (turn.id !== targetTurnId) {
          return turn;
        }
        const hasItem = turn.items.some((item) => item.id === itemId);
        let items: ThreadItem[];
        if (hasItem) {
          items = [];
          turn.items.forEach((item) => {
            items.push(
              item.id === itemId && item.type === "agentMessage"
                ? appendDelta(item)
                : item,
            );
          });
        } else {
          items = [
            ...turn.items,
            markStreamingAgentMessage({
              type: "agentMessage",
              id: itemId,
              text: delta,
              phase: null,
              memoryCitation: null,
            } satisfies ThreadItem),
          ];
        }
        return { ...turn, items };
      })
    : [
        ...thread.turns,
        {
          id: targetTurnId,
          items: [
            markStreamingAgentMessage({
              type: "agentMessage",
              id: itemId,
              text: delta,
              phase: null,
              memoryCitation: null,
            } satisfies ThreadItem),
          ],
          itemsView: "full" as const,
          status: "running" as const,
          error: null,
          startedAt: null,
          completedAt: null,
          durationMs: null,
        } satisfies Turn,
      ];
  return normalizeThreadCompactionState({ ...thread, turns });
}

function compactionTurnIdForItem(thread: Thread, item: ThreadItem) {
  const compactionId =
    item.type === "contextCompaction"
      ? item.id
      : item.type === "agentMessage"
        ? legacyCompactionIdFromSummaryItemId(item.id)
        : null;
  return compactionId
    ? thread.turns.find((turn) =>
        turn.items.some(
          (candidate) =>
            candidate.type === "contextCompaction" &&
            candidate.id === compactionId,
        ),
      )?.id
    : undefined;
}

function compactionTurnIdForSummaryItemId(thread: Thread, itemId: string) {
  const compactionId = legacyCompactionIdFromSummaryItemId(itemId);
  return compactionId
    ? thread.turns.find((turn) =>
        turn.items.some(
          (item) =>
            item.type === "contextCompaction" && item.id === compactionId,
        ),
      )?.id
    : undefined;
}

function isThreadActive(thread: Thread) {
  return thread.lifecycleStatus.type === "active";
}

function threadHasCompactItem(thread: Thread) {
  return thread.turns.some(turnHasCompactItem);
}

function turnHasCompactItem(turn: Turn) {
  return turn.items.some(isCommittedContextCompactionItem);
}

export function isCommittedContextCompactionItem(
  item: ThreadItem,
): item is Extract<ThreadItem, { type: "contextCompaction" }> {
  return (
    item.type === "contextCompaction" &&
    (item.completedAtMs != null || item.startedAtMs == null)
  );
}

function isTurnSnapshotAfterLatestCompact(thread: Thread, turn: Turn) {
  return isTimestampAfterLatestCompact(
    thread,
    timestampMsFromSeconds(turn.startedAt) ??
      timestampMsFromSeconds(turn.completedAt),
  );
}

function isTimestampAfterLatestCompact(
  thread: Thread,
  timestampMs?: number | null,
) {
  if (!Number.isFinite(timestampMs)) {
    return false;
  }
  const latestCompact = findLatestCompactItemPosition(thread.turns);
  if (!latestCompact || !Number.isFinite(latestCompact.timestampMs)) {
    return false;
  }
  return timestampMs! > latestCompact.timestampMs!;
}

function shouldRejectMissingTurnItemAfterCompact(
  thread: Thread,
  item: ThreadItem,
) {
  const latestCompact = findLatestCompactItemPosition(thread.turns);
  if (
    !latestCompact ||
    item.type === "contextCompaction" ||
    (item.type === "agentMessage" &&
      item.id === `${latestCompact.id}:summary`) ||
    initContextItemKey(item) !== null
  ) {
    return false;
  }
  const itemTimestampMs = threadItemOrderTimestampMs(item);
  return (
    itemTimestampMs === null ||
    latestCompact.timestampMs === null ||
    itemTimestampMs <= latestCompact.timestampMs
  );
}

export function timestampMsFromSeconds(timestampSeconds?: number | null) {
  return Number.isFinite(timestampSeconds) ? timestampSeconds! * 1000 : null;
}

function isActiveInFlightTurnSnapshot(thread: Thread, turn: Turn) {
  return isThreadActive(thread) && isTurnInFlight(turn);
}

export function appendCommandExecutionDelta(
  thread: Thread,
  turnId: string,
  itemId: string,
  delta: string,
) {
  const appendDelta = (
    item: Extract<ThreadItem, { type: "commandExecution" }>,
  ): ThreadItem => ({
    ...item,
    aggregatedOutput: `${item.aggregatedOutput ?? ""}${delta}`,
  });
  let shouldUpdateActiveCommandItems = false;
  const turns = thread.turns.map((turn) => {
    if (turn.id !== turnId) {
      return turn;
    }
    const hasCommandItem = turn.items.some(
      (item) => item.id === itemId && item.type === "commandExecution",
    );
    if (!hasCommandItem) {
      return turn;
    }
    shouldUpdateActiveCommandItems = true;
    return {
      ...turn,
      items: turn.items.map((item) =>
        item.id === itemId && item.type === "commandExecution"
          ? appendDelta(item)
          : item,
      ),
    };
  });
  const updated = normalizeThreadCompactionState({ ...thread, turns });
  return shouldUpdateActiveCommandItems
    ? appendActiveCommandExecutionDelta(updated, itemId, delta)
    : updated;
}

function applyActiveCommandItemUpdate(
  thread: Thread,
  item: ThreadItem,
): Thread {
  if (item.type !== "commandExecution") {
    return thread;
  }
  const activeCommandItems = thread.activeCommandItems ?? [];
  if (!isRunningCommandExecutionStatus(item.status)) {
    if (!activeCommandItems.some((activeItem) => activeItem.id === item.id)) {
      return thread;
    }
    return {
      ...thread,
      activeCommandItems: activeCommandItems.filter(
        (activeItem) => activeItem.id !== item.id,
      ),
    };
  }

  const existingIndex = activeCommandItems.findIndex(
    (activeItem) => activeItem.id === item.id,
  );
  const nextItem =
    existingIndex === -1
      ? item
      : mergeThreadItem(activeCommandItems[existingIndex]!, item);
  const nextActiveCommandItems =
    existingIndex === -1
      ? [...activeCommandItems, nextItem]
      : activeCommandItems.map((activeItem, index) =>
          index === existingIndex ? nextItem : activeItem,
        );
  return { ...thread, activeCommandItems: nextActiveCommandItems };
}

function appendActiveCommandExecutionDelta(
  thread: Thread,
  itemId: string,
  delta: string,
): Thread {
  const activeCommandItems = thread.activeCommandItems ?? [];
  const existingIndex = activeCommandItems.findIndex(
    (item) => item.id === itemId && item.type === "commandExecution",
  );
  const appendDelta = (
    item: Extract<ThreadItem, { type: "commandExecution" }>,
  ): ThreadItem => ({
    ...item,
    aggregatedOutput: `${item.aggregatedOutput ?? ""}${delta}`,
  });
  if (existingIndex === -1) {
    return thread;
  }
  const nextItem = appendDelta(
    activeCommandItems[existingIndex]! as Extract<
      ThreadItem,
      { type: "commandExecution" }
    >,
  );
  const nextActiveCommandItems = activeCommandItems.map((item, index) =>
    index === existingIndex ? nextItem : item,
  );
  return { ...thread, activeCommandItems: nextActiveCommandItems };
}

function isLegacyOrphanCommandOutputPlaceholder(item: ThreadItem) {
  if (item.type !== "commandExecution") {
    return false;
  }
  return (
    item.command === "Command output" &&
    item.cwd === "cwd pending" &&
    isRunningCommandExecutionStatus(item.status) &&
    !item.processId &&
    item.notifyOn == null &&
    item.exitCode === null &&
    item.durationMs === null
  );
}

function dropLegacyOrphanCommandOutputPlaceholders(items: ThreadItem[]) {
  return items.filter((item) => !isLegacyOrphanCommandOutputPlaceholder(item));
}

function mergeTurn(existing: Turn, next: Turn): Turn {
  const existingItems = existing.items;
  const nextItems = next.items;
  const mergedItems = mergeTurnItemsFromSnapshot(
    existing,
    next,
    existingItems,
    nextItems,
  );

  return {
    ...existing,
    ...next,
    items: mergedItems,
  };
}

function mergeTurnItemsFromSnapshot(
  existing: Turn,
  next: Turn,
  existingItems: ThreadItem[],
  nextItems: ThreadItem[],
) {
  const latestNextCompact = findLatestCompactItemPosition([
    { ...next, items: nextItems },
  ]);
  const matchingExistingCompactIndex = latestNextCompact
    ? existingItems.findIndex(
        (item) =>
          item.type === "contextCompaction" && item.id === latestNextCompact.id,
      )
    : -1;
  const retainedNextItems =
    matchingExistingCompactIndex === 0 && latestNextCompact
      ? nextItems.slice(latestNextCompact.itemIndex)
      : nextItems;
  const existingItemsById = new Map(
    existingItems.map((item) => [item.id, item]),
  );
  const mergedItems = retainedNextItems.map((item) => {
    const existingItem = existingItemsById.get(item.id);
    return existingItem ? mergeThreadItem(existingItem, item) : item;
  });

  if (isTurnInFlight(existing) || isTurnInFlight(next)) {
    const mergedItemsMatcher = createTurnItemMatcher(
      buildTurnItemIndex([{ turn: next, items: mergedItems }]),
    );
    for (const [itemIndex, item] of existingItems.entries()) {
      if (
        latestNextCompact &&
        !shouldRetainExistingItemAfterSnapshotCompact(
          itemIndex,
          matchingExistingCompactIndex,
        )
      ) {
        continue;
      }
      if (!consumeMatchingTurnItem(mergedItemsMatcher, existing, item)) {
        insertTurnItemByTimestamp(mergedItems, item);
      }
    }
  }

  return mergedItems;
}

function shouldRetainExistingItemAfterSnapshotCompact(
  itemIndex: number,
  matchingExistingCompactIndex: number,
) {
  return (
    matchingExistingCompactIndex !== -1 &&
    itemIndex >= matchingExistingCompactIndex
  );
}

function insertTurnItemByTimestamp(items: ThreadItem[], item: ThreadItem) {
  const timestampMs = threadItemOrderTimestampMs(item);
  if (timestampMs === null) {
    items.push(item);
    return;
  }
  const insertIndex = items.findIndex((candidate) => {
    const candidateTimestampMs = threadItemOrderTimestampMs(candidate);
    return candidateTimestampMs !== null && candidateTimestampMs > timestampMs;
  });
  if (insertIndex === -1) {
    items.push(item);
    return;
  }
  items.splice(insertIndex, 0, item);
}

function insertTurnByTimestamp(turns: Turn[], turn: Turn) {
  const timestampSeconds = turnOrderTimestampSeconds(turn);
  if (timestampSeconds === null) {
    turns.push(turn);
    return;
  }
  const insertIndex = turns.findIndex((candidate) => {
    const candidateTimestampSeconds = turnOrderTimestampSeconds(candidate);
    return (
      candidateTimestampSeconds !== null &&
      candidateTimestampSeconds > timestampSeconds
    );
  });
  if (insertIndex === -1) {
    turns.push(turn);
    return;
  }
  turns.splice(insertIndex, 0, turn);
}

function insertCompactTurnByBoundaryTimestamp(turns: Turn[], turn: Turn) {
  const timestampMs = compactTurnBoundaryTimestampMs(turn);
  if (timestampMs === null) {
    turns.push(turn);
    return;
  }
  const insertIndex = turns.findIndex((candidate) => {
    const candidateTimestampMs = turnOrderTimestampMs(candidate);
    return candidateTimestampMs === null
      ? isTurnInFlight(candidate)
      : candidateTimestampMs > timestampMs;
  });
  if (insertIndex === -1) {
    turns.push(turn);
    return;
  }
  turns.splice(insertIndex, 0, turn);
}

function turnOrderTimestampSeconds(turn: Turn) {
  const timestampSeconds = turn.startedAt ?? turn.completedAt;
  return typeof timestampSeconds === "number" &&
    Number.isFinite(timestampSeconds)
    ? timestampSeconds
    : null;
}

function turnOrderTimestampMs(turn: Turn) {
  const timestampSeconds = turnOrderTimestampSeconds(turn);
  return timestampSeconds === null ? null : timestampSeconds * 1000;
}

function compactTurnBoundaryTimestampMs(turn: Turn) {
  return (
    turnOrderTimestampMs(turn) ??
    turn.items
      .filter((item) => item.type === "contextCompaction")
      .map(threadItemOrderTimestampMs)
      .find((timestampMs) => timestampMs !== null) ??
    null
  );
}

function threadItemOrderTimestampMs(item: ThreadItem) {
  const timestampMs =
    item.startedAtMs ??
    item.completedAtMs ??
    ("createdAtMs" in item ? item.createdAtMs : null);
  return typeof timestampMs === "number" && Number.isFinite(timestampMs)
    ? timestampMs
    : null;
}

export function mergeThreadSnapshot(existing: Thread | null, next: Thread) {
  const nextSpecifiedActiveCommandItems =
    next.activeCommandItems !== undefined;
  let normalizedNext = normalizeThreadSnapshot(next);
  if (!existing || existing.id !== normalizedNext.id) {
    return normalizedNext;
  }
  if (normalizedNext.effectiveInitContext === undefined) {
    normalizedNext = {
      ...normalizedNext,
      effectiveInitContext: existing.effectiveInitContext,
    };
  }

  const existingCompactBoundary = findLatestCompactItemPosition(
    existing.turns,
  );
  const snapshotCompactBoundary = findLatestCompactItemPosition(
    normalizedNext.turns,
  );
  if (
    shouldPreserveExistingCompactLineage(
      existing,
      normalizedNext,
      existingCompactBoundary,
      snapshotCompactBoundary,
    )
  ) {
    normalizedNext = { ...normalizedNext, turns: existing.turns };
  }
  const nextTurnIds = new Set(normalizedNext.turns.map((turn) => turn.id));
  const nextHasCommittedCompaction = threadHasCompactItem(normalizedNext);
  const nextCompactBoundary = findLatestCompactItemPosition(
    normalizedNext.turns,
  );
  const matchingExistingCompactBoundary = nextCompactBoundary
    ? findContextCompactionPosition(existing.turns, nextCompactBoundary.id)
    : null;
  const turns = normalizedNext.turns.map((turn) => {
    const existingTurn = existing.turns.find(
      (candidate) => candidate.id === turn.id,
    );
    return existingTurn ? mergeTurn(existingTurn, turn) : turn;
  });
  const nextItemsMatcher = createTurnItemMatcher(
    buildTurnItemIndex(turns.map((turn) => ({ turn, items: turn.items }))),
  );
  let positionProvenInsertIndex = nextCompactBoundary
    ? nextCompactBoundary.turnIndex + 1
    : turns.length;

  for (const [existingTurnIndex, turn] of existing.turns.entries()) {
    if (nextTurnIds.has(turn.id)) {
      if (
        matchingExistingCompactBoundary &&
        existingTurnIndex > matchingExistingCompactBoundary.turnIndex
      ) {
        const anchorIndex = turns.findIndex(
          (candidate) => candidate.id === turn.id,
        );
        if (anchorIndex >= 0) {
          positionProvenInsertIndex = Math.max(
            positionProvenInsertIndex,
            anchorIndex + 1,
          );
        }
      }
      continue;
    }
    const compactProof = nextHasCommittedCompaction
      ? unmatchedTurnAfterSnapshotCompactProof(
          existingTurnIndex,
          nextCompactBoundary,
          matchingExistingCompactBoundary,
        )
      : "none";
    if (!nextHasCommittedCompaction || compactProof !== null) {
      for (const retainedTurn of getRetainedUnmatchedTurn(
        turn,
        nextItemsMatcher,
      )) {
        if (compactProof === "position") {
          turns.splice(positionProvenInsertIndex, 0, retainedTurn);
          positionProvenInsertIndex += 1;
        } else {
          insertTurnByTimestamp(turns, retainedTurn);
        }
      }
    }
  }

  const tokenUsage =
    normalizedNext.tokenUsage ??
    existing.tokenUsage ??
    existing.threadUsage?.tokenUsage ??
    null;
  const contextUsage =
    normalizedNext.contextUsage ??
    existing.contextUsage ??
    existing.threadUsage?.contextUsage ??
    null;
  const threadUsage = normalizedNext.threadUsage
    ? {
        tokenUsage: normalizedNext.threadUsage.tokenUsage ?? tokenUsage,
        contextUsage: normalizedNext.threadUsage.contextUsage ?? contextUsage,
      }
    : (existing.threadUsage ?? {
        tokenUsage,
        contextUsage,
      });

  const merged = dropDuplicateInitContextItems(
    normalizeThreadCompactionState({
      ...existing,
      ...normalizedNext,
      lifecycleStatus: authoritativeLifecycleStatusFromSnapshot(
        existing,
        normalizedNext,
      ),
      threadUsage,
      tokenUsage,
      contextUsage,
      cacheUsage: Object.prototype.hasOwnProperty.call(normalizedNext, "cacheUsage")
        ? normalizedNext.cacheUsage ?? null
        : existing.cacheUsage ?? null,
      stats: mergeThreadStats(existing.stats, normalizedNext.stats),
      // `pendingInput` is an authoritative live snapshot fact: a read that
      // omits it means the queue is empty (or the thread is cold), so never
      // carry the previous queue forward.
      pendingInput: normalizedNext.pendingInput ?? null,
      turns,
      activeCommandItems: mergeActiveCommandItemsForSnapshot(
        existing,
        normalizedNext,
        nextSpecifiedActiveCommandItems,
      ),
    }),
  );
  return nextHasCommittedCompaction
    ? pruneThreadToLatestCommittedCompaction(merged)
    : merged;
}

function shouldPreserveExistingCompactLineage(
  existing: Thread,
  next: Thread,
  existingBoundary: ReturnType<typeof findLatestCompactItemPosition>,
  nextBoundary: ReturnType<typeof findLatestCompactItemPosition>,
) {
  if (!existingBoundary || existingBoundary.id === nextBoundary?.id) {
    return false;
  }
  if (!nextBoundary) {
    return true;
  }
  const existingCount = compactionCountEvidence(existing.stats);
  const nextCount = compactionCountEvidence(next.stats);
  if (
    existingCount !== null &&
    nextCount !== null &&
    existingCount !== nextCount
  ) {
    return existingCount > nextCount;
  }
  if (
    existingBoundary.timestampMs !== null &&
    nextBoundary.timestampMs !== null
  ) {
    return existingBoundary.timestampMs >= nextBoundary.timestampMs;
  }
  return true;
}

function findContextCompactionPosition(turns: Turn[], compactionId: string) {
  for (let turnIndex = turns.length - 1; turnIndex >= 0; turnIndex -= 1) {
    const items = turns[turnIndex]?.items ?? [];
    for (let itemIndex = items.length - 1; itemIndex >= 0; itemIndex -= 1) {
      const item = items[itemIndex];
      if (item?.type === "contextCompaction" && item.id === compactionId) {
        return { turnIndex, itemIndex };
      }
    }
  }
  return null;
}

function unmatchedTurnAfterSnapshotCompactProof(
  existingTurnIndex: number,
  nextBoundary: ReturnType<typeof findLatestCompactItemPosition>,
  existingBoundary: ReturnType<typeof findContextCompactionPosition>,
) {
  if (!nextBoundary) {
    return "none" as const;
  }
  if (existingBoundary) {
    return existingTurnIndex > existingBoundary.turnIndex
      ? ("position" as const)
      : null;
  }
  return null;
}

function mergeActiveCommandItemsForSnapshot(
  existing: Thread,
  next: Thread,
  nextSpecifiedActiveCommandItems: boolean,
): Thread["activeCommandItems"] {
  const existingItems = existing.activeCommandItems ?? [];
  const nextItems = next.activeCommandItems ?? [];
  if (isTerminalThreadLifecycle(next.lifecycleStatus)) {
    return [];
  }
  if (existingItems.length === 0) {
    return nextItems;
  }
  if (!nextSpecifiedActiveCommandItems) {
    return hasRunningActiveCommandItem(existing) ? existingItems : nextItems;
  }
  if (nextItems.length === 0) {
    // An explicit empty set is authoritative. Keeping the old items here would
    // resurrect commands whose process already exited, because `thread/read`
    // reconciles `activeCommandItems` against the live process table and sends
    // an empty array precisely when nothing is running. Reads that omit the
    // field (undefined) are handled above and still preserve live state.
    return [];
  }
  const existingById = new Map(existingItems.map((item) => [item.id, item]));
  return nextItems.map((item) => {
    const existingItem = existingById.get(item.id);
    return existingItem ? mergeThreadItem(existingItem, item) : item;
  });
}

function hasRunningActiveCommandItem(thread: Thread) {
  return (thread.activeCommandItems ?? []).some(
    (item) =>
      item.type === "commandExecution" &&
      (item.status === "running" || item.status === "inProgress"),
  );
}

function mergeThreadStats(
  existing: Thread["stats"] | null | undefined,
  next: Thread["stats"] | null | undefined,
): Thread["stats"] | null | undefined {
  if (!existing) {
    return next;
  }
  if (!next) {
    return existing;
  }
  return {
    ...next,
    compactionCount: Math.max(
      validCompactionCount(existing.compactionCount),
      validCompactionCount(next.compactionCount),
    ),
  };
}

function validCompactionCount(value: number) {
  return Number.isFinite(value) && value >= 0 ? Math.floor(value) : 0;
}

function compactionCountEvidence(
  stats: Thread["stats"] | null | undefined,
) {
  const value = stats?.compactionCount;
  return typeof value === "number" &&
    Number.isFinite(value) &&
    value >= 0
    ? Math.floor(value)
    : null;
}

function authoritativeLifecycleStatusFromSnapshot(
  existing: Thread,
  next: Thread,
) {
  return mergeThreadLifecycleStatus(
    existing.lifecycleStatus,
    next.lifecycleStatus,
    { authoritative: true },
  );
}

export function mergeThreadLifecycleStatus(
  existing: ThreadLifecycleStatus,
  next: ThreadLifecycleStatus,
  options: { authoritative?: boolean } = {},
) {
  if (options.authoritative) {
    return next;
  }
  return preserveTerminalLifecycleStatus(existing, next);
}

export function updateThreadLifecycleStatusFromNotification(
  thread: Thread,
  lifecycleStatus: ThreadLifecycleStatus,
): Thread {
  return {
    ...thread,
    lifecycleStatus: mergeThreadLifecycleStatus(
      thread.lifecycleStatus,
      lifecycleStatus,
      { authoritative: true },
    ),
  };
}

export function markThreadCommandExecutionRunning(thread: Thread): Thread {
  return {
    ...thread,
    lifecycleStatus: mergeThreadLifecycleStatus(
      thread.lifecycleStatus,
      { type: "active", activeFlags: ["running"] },
      { authoritative: true },
    ),
  };
}

export function preserveTerminalLifecycleStatus(
  existing: ThreadLifecycleStatus,
  next: ThreadLifecycleStatus,
) {
  if (existing.type === "final" && next.type !== "final") {
    return existing;
  }
  return next;
}

export function normalizeThreadSnapshot(thread: Thread): Thread {
  const identityNormalizedThread =
    thread.threadId === thread.id &&
    thread.runtimeSessionId === thread.sessionId
      ? thread
      : {
          ...thread,
          threadId: thread.threadId ?? thread.id,
          runtimeSessionId: thread.runtimeSessionId ?? thread.sessionId,
        };
  const activeSubscriptionItems = [
    ...(identityNormalizedThread.activeSubscriptionItems ?? []),
  ];
  let activeCommandItems = dropLegacyOrphanCommandOutputPlaceholders([
    ...(identityNormalizedThread.activeCommandItems ?? []),
  ]);
  const turns = identityNormalizedThread.turns.reduce<Turn[]>(
    (normalizedTurns, turn) => {
      if (isActiveSubscriptionsTurn(turn)) {
        activeSubscriptionItems.splice(
          0,
          activeSubscriptionItems.length,
          ...turn.items,
        );
        return normalizedTurns;
      }
      if (isActiveCommandsTurn(turn)) {
        activeCommandItems.splice(
          0,
          activeCommandItems.length,
          ...dropLegacyOrphanCommandOutputPlaceholders(turn.items),
        );
        return normalizedTurns;
      }

      const normalizedTurn = normalizeTurnSnapshot(turn);
      const existingIndex = normalizedTurns.findIndex(
        (candidate) => candidate.id === normalizedTurn.id,
      );
      if (existingIndex !== -1) {
        return normalizedTurns.map((existing, index) =>
          index === existingIndex
            ? mergeTurn(existing, normalizedTurn)
            : existing,
        );
      }

      const incomingMatcher = createTurnItemMatcher(
        () => buildTurnItemIndex([
          { turn: normalizedTurn, items: normalizedTurn.items },
        ]),
      );
      const retainedExistingTurns = normalizedTurns.flatMap((existing) =>
        getRetainedUnmatchedTurn(existing, incomingMatcher),
      );
      const existingMatcher = createTurnItemMatcher(
        () => buildTurnItemIndex(
          retainedExistingTurns.map((existing) => ({
            turn: existing,
            items: existing.items,
          })),
        ),
      );
      return [
        ...retainedExistingTurns,
        ...getRetainedUnmatchedTurn(normalizedTurn, existingMatcher),
      ];
    },
    [],
  );

  const activeSubscriptionItemsChanged = !threadItemsArrayEqual(
    activeSubscriptionItems,
    identityNormalizedThread.activeSubscriptionItems ?? [],
  );
  const activeCommandItemsChanged = !threadItemsArrayEqual(
    activeCommandItems,
    identityNormalizedThread.activeCommandItems ?? [],
  );
  const normalizedThread =
    turns.length === identityNormalizedThread.turns.length &&
    turns.every(
      (turn, index) => turn === identityNormalizedThread.turns[index],
    ) &&
    !activeSubscriptionItemsChanged &&
    !activeCommandItemsChanged
      ? identityNormalizedThread
      : {
          ...identityNormalizedThread,
          turns,
          activeSubscriptionItems,
          activeCommandItems,
        };
  const displayNormalizedThread = dropDuplicateInitContextItems(
    reconcileThreadCommandExecutionExitNotifications(
      normalizeThreadCompactionState(normalizedThread),
    ),
  );
  return displayNormalizedThread;
}

export function pruneThreadToLatestCommittedCompaction(thread: Thread): Thread {
  const latestCompact = findLatestCompactItemPosition(thread.turns);
  if (!latestCompact) {
    return thread;
  }
  const canonicalTools = thread.turns
    .flatMap((turn) =>
      turn.items
        .filter(
          (item) =>
            item.type === "injectedContext" &&
            (item.kind === "initializationTools" ||
              item.kind === "compactionTools"),
        )
        .map((item) => ({ turn, item })),
    )
    .at(0);

  const compactTurn = thread.turns[latestCompact.turnIndex];
  if (!compactTurn) {
    return thread;
  }
  const compactItems = retainCommittedCompactionHeadAndContinuation(
    compactTurn.items,
    latestCompact.itemIndex,
  );
  let turns = [
    compactItems.length === compactTurn.items.length
      ? compactTurn
      : { ...compactTurn, items: compactItems },
    ...thread.turns.slice(latestCompact.turnIndex + 1),
  ];
  if (canonicalTools) {
    turns = turns
      .map((turn) => ({
        ...turn,
        items: turn.items.filter(
          (item) =>
            item.id !== canonicalTools.item.id &&
            !(
              item.type === "injectedContext" &&
              (item.kind === "initializationTools" ||
                item.kind === "compactionTools")
            ),
        ),
      }))
      .filter((turn) => turn.items.length > 0 || turn.status === "inProgress");
    const initContextTurnIndex = turns.findIndex((turn) =>
      turn.items.some(
        (item) =>
          item.type === "injectedContext" &&
          item.kind !== "initializationTools" &&
          item.kind !== "compactionTools",
      ),
    );
    if (initContextTurnIndex >= 0) {
      const initContextTurn = turns[initContextTurnIndex]!;
      const initContextIndex = initContextTurn.items.findIndex(
        (item) =>
          item.type === "injectedContext" &&
          item.kind !== "initializationTools" &&
          item.kind !== "compactionTools",
      );
      turns[initContextTurnIndex] = {
        ...initContextTurn,
        items: [
          ...initContextTurn.items.slice(0, initContextIndex + 1),
          canonicalTools.item,
          ...initContextTurn.items.slice(initContextIndex + 1),
        ],
      };
    } else {
      const sourceTurnIndex = turns.findIndex(
        (turn) => turn.id === canonicalTools.turn.id,
      );
      if (sourceTurnIndex >= 0) {
        const sourceTurn = turns[sourceTurnIndex]!;
        turns[sourceTurnIndex] = {
          ...sourceTurn,
          items: [canonicalTools.item, ...sourceTurn.items],
        };
      } else {
        turns.unshift({
          ...canonicalTools.turn,
          items: [canonicalTools.item],
        });
      }
    }
  }
  if (
    turns.length === thread.turns.length &&
    turns.every((turn, index) => turn === thread.turns[index])
  ) {
    return thread;
  }
  return { ...thread, turns };
}

export function retainCommittedCompactionHeadAndContinuation(
  items: ThreadItem[],
  markerIndex: number,
) {
  const marker = items[markerIndex];
  if (!marker || marker.type !== "contextCompaction") {
    return [];
  }
  const summaryId = `${marker.id}:summary`;
  const pairEnd =
    items[markerIndex + 1]?.type === "agentMessage" &&
    items[markerIndex + 1]?.id === summaryId
      ? markerIndex + 2
      : markerIndex + 1;
  const continuationOffset = items
    .slice(pairEnd)
    .findIndex((item) => item.type === "injectedContext");
  return [
    ...items.slice(markerIndex, pairEnd),
    ...(continuationOffset < 0
      ? []
      : items.slice(pairEnd + continuationOffset)),
  ];
}

function threadItemsArrayEqual(left: ThreadItem[], right: ThreadItem[]) {
  return (
    left.length === right.length &&
    left.every((item, index) => threadItemsEqual(item, right[index]))
  );
}

export function threadItemsEqual(
  left: ThreadItem,
  right: ThreadItem | undefined,
) {
  if (!right) {
    return false;
  }
  return allocationSafeValuesEqual(left, right);
}

function allocationSafeValuesEqual(left: unknown, right: unknown): boolean {
  const pending: Array<[unknown, unknown]> = [[left, right]];
  while (pending.length > 0) {
    const [leftValue, rightValue] = pending.pop()!;
    if (Object.is(leftValue, rightValue)) {
      continue;
    }
    if (
      leftValue === null ||
      rightValue === null ||
      typeof leftValue !== "object" ||
      typeof rightValue !== "object"
    ) {
      return false;
    }
    if (Array.isArray(leftValue) || Array.isArray(rightValue)) {
      if (!Array.isArray(leftValue) || !Array.isArray(rightValue)) {
        return false;
      }
      if (leftValue.length !== rightValue.length) {
        return false;
      }
      for (let index = 0; index < leftValue.length; index += 1) {
        pending.push([leftValue[index], rightValue[index]]);
      }
      continue;
    }

    const leftRecord = leftValue as Record<string, unknown>;
    const rightRecord = rightValue as Record<string, unknown>;
    const leftKeys = Object.keys(leftRecord);
    const rightKeys = Object.keys(rightRecord);
    if (leftKeys.length !== rightKeys.length) {
      return false;
    }
    for (const key of leftKeys) {
      if (!Object.hasOwn(rightRecord, key)) {
        return false;
      }
      pending.push([leftRecord[key], rightRecord[key]]);
    }
  }
  return true;
}

function normalizeThreadCompactionState(thread: Thread): Thread {
  let activeSubscriptionItems = thread.activeSubscriptionItems;
  let rawActiveCommandItems = thread.activeCommandItems;
  let turns: Turn[] = [];
  thread.turns.forEach((turn) => {
    if (isActiveSubscriptionsTurn(turn)) {
      activeSubscriptionItems = turn.items ?? thread.activeSubscriptionItems;
      return;
    }
    if (isActiveCommandsTurn(turn)) {
      rawActiveCommandItems = turn.items ?? thread.activeCommandItems;
      return;
    }
    const items = normalizeCompactionDisplayItems(turn.items);
    turns.push(items === turn.items ? turn : { ...turn, items });
  });
  const activeCommandItems = rawActiveCommandItems
    ? dropLegacyOrphanCommandOutputPlaceholders(rawActiveCommandItems)
    : rawActiveCommandItems;
  turns = dedupeCompactionDisplayPairsAcrossTurns(turns);

  if (
    turns.length === thread.turns.length &&
    turns.every((turn, index) => turn === thread.turns[index]) &&
    activeSubscriptionItems === thread.activeSubscriptionItems &&
    activeCommandItems === thread.activeCommandItems
  ) {
    return thread;
  }

  return { ...thread, turns, activeSubscriptionItems, activeCommandItems };
}

function dedupeCompactionDisplayPairsAcrossTurns(turns: Turn[]) {
  const latestMarkerPositions = new Map<
    string,
    { turnIndex: number; itemIndex: number }
  >();
  const summaryItemsByCompactionId = new Map<
    string,
    Extract<ThreadItem, { type: "agentMessage" }>
  >();
  let allDense = true;
  turns.forEach((turn, turnIndex) => {
    let visitedItems = 0;
    turn.items.forEach((item, itemIndex) => {
      visitedItems += 1;
      if (item.type === "contextCompaction") {
        latestMarkerPositions.set(item.id, { turnIndex, itemIndex });
      } else if (item.type === "agentMessage") {
        const compactionId = legacyCompactionIdFromSummaryItemId(item.id);
        if (compactionId) {
          const existingSummary = summaryItemsByCompactionId.get(compactionId);
          summaryItemsByCompactionId.set(
            compactionId,
            existingSummary
              ? (mergeThreadItem(existingSummary, item) as Extract<
                  ThreadItem,
                  { type: "agentMessage" }
                >)
              : item,
          );
        }
      }
    });
    allDense &&= visitedItems === turn.items.length;
  });

  // Without a marker the second pass only copies unchanged item references.
  if (allDense && latestMarkerPositions.size === 0) {
    return turns;
  }

  let changed = false;
  const dedupedTurns = turns.map((turn, turnIndex) => {
    const items: ThreadItem[] = [];
    turn.items.forEach((item, itemIndex) => {
      if (item.type === "contextCompaction") {
        const latestPosition = latestMarkerPositions.get(item.id);
        if (
          latestPosition?.turnIndex !== turnIndex ||
          latestPosition.itemIndex !== itemIndex
        ) {
          changed = true;
          return;
        }
        items.push(item);
        const summaryItem = summaryItemsByCompactionId.get(item.id);
        if (summaryItem) {
          items.push(summaryItem);
        }
        return;
      }
      if (item.type === "agentMessage") {
        const compactionId = legacyCompactionIdFromSummaryItemId(item.id);
        if (compactionId && latestMarkerPositions.has(compactionId)) {
          changed ||= items.at(-1) !== item;
          return;
        }
      }
      items.push(item);
    });
    if (
      items.length === turn.items.length &&
      items.every((item, index) => item === turn.items[index])
    ) {
      return turn;
    }
    changed = true;
    return { ...turn, items };
  });

  return changed
    ? dedupedTurns.filter(
        (turn, index) =>
          turn.items.length > 0 || turns[index]?.items.length === 0,
      )
    : turns;
}

function isActiveSubscriptionsTurn(turn: Turn) {
  return turn.id === "active-subscriptions";
}

function isActiveCommandsTurn(turn: Turn) {
  return turn.id === "active-commands";
}

function isUserMessageItem(item: ThreadItem) {
  return item.type === "userMessage";
}

function findLatestCompactItemPosition(turns: Turn[]) {
  for (let turnIndex = turns.length - 1; turnIndex >= 0; turnIndex -= 1) {
    const turn = turns[turnIndex];
    if (!turn) {
      continue;
    }
    let hasRecoveryContextAfter = false;
    for (
      let itemIndex = turn.items.length - 1;
      itemIndex >= 0;
      itemIndex -= 1
    ) {
      const item = turn.items[itemIndex];
      if (
        item?.type === "injectedContext" &&
        item.kind !== "initializationTools" &&
        item.kind !== "compactionTools"
      ) {
        hasRecoveryContextAfter = true;
      }
      if (
        item?.type === "contextCompaction" &&
        (isCommittedContextCompactionItem(item) || hasRecoveryContextAfter)
      ) {
        return {
          id: item.id,
          turnIndex,
          itemIndex,
          timestampMs:
            item.completedAtMs ??
            item.startedAtMs ??
            timestampMsFromSeconds(turn.completedAt) ??
            timestampMsFromSeconds(turn.startedAt),
        };
      }
    }
  }
  return null;
}

function normalizeTurnSnapshot(turn: Turn): Turn {
  const items = turn.items.reduce<ThreadItem[]>((normalizedItems, item) => {
    const normalizedItem = normalizeThreadItemSnapshot(item);
    if (isLegacyOrphanCommandOutputPlaceholder(normalizedItem)) {
      return normalizedItems;
    }
    const existingIndex = normalizedItems.findIndex(
      (item) =>
        item.id === normalizedItem.id ||
        isEquivalentInitContextItem(item, normalizedItem),
    );
    if (existingIndex === -1) {
      return [...normalizedItems, normalizedItem];
    }
    return normalizedItems.map((existing, index) =>
      index === existingIndex
        ? mergeThreadItem(existing, normalizedItem)
        : existing,
    );
  }, []);
  const foldedItems = normalizeCompactionDisplayItems(items);
  const reconciledItems =
    reconcileCommandExecutionExitNotificationsInItems(foldedItems);

  return reconciledItems.length === turn.items.length &&
    reconciledItems.every((item, index) => item === turn.items[index])
    ? turn
    : { ...turn, items: reconciledItems };
}

function normalizeCompactionDisplayItems(items: ThreadItem[]) {
  const compactionIds = new Set<string>();
  for (const item of items) {
    if (item.type === "contextCompaction") {
      compactionIds.add(item.id);
    }
  }
  if (compactionIds.size === 0) {
    return items;
  }
  const summaryItemsByCompactionId = new Map<
    string,
    Extract<ThreadItem, { type: "agentMessage" }>
  >();
  for (const item of items) {
    if (item.type !== "agentMessage") {
      continue;
    }
    const compactionId = legacyCompactionIdFromSummaryItemId(item.id);
    if (compactionId && compactionIds.has(compactionId)) {
      summaryItemsByCompactionId.set(compactionId, item);
    }
  }
  const alreadyCanonical = items.every((item, index) => {
    if (item.type === "contextCompaction") {
      return item.summary == null;
    }
    if (item.type !== "agentMessage") {
      return true;
    }
    const compactionId = legacyCompactionIdFromSummaryItemId(item.id);
    if (!compactionId || !compactionIds.has(compactionId)) {
      return true;
    }
    const previous = items[index - 1];
    return (
      previous?.type === "contextCompaction" && previous.id === compactionId
    );
  });
  if (alreadyCanonical) {
    return items;
  }

  let changed = false;
  const normalized: ThreadItem[] = [];
  for (const item of items) {
    if (item.type === "contextCompaction") {
      const summaryItem = summaryItemsByCompactionId.get(item.id);
      const markerSummaryText = item.summary ?? "";
      const typedSummaryText = summaryItem?.text ?? "";
      const preferredSummaryText = preferMoreCompleteText(
        markerSummaryText,
        typedSummaryText,
      );
      const summaryText =
        summaryItem && preferredSummaryText === typedSummaryText
          ? typedSummaryText
          : markerSummaryText.trim();
      const marker = item.summary == null ? item : { ...item, summary: null };
      changed ||= marker !== item;
      normalized.push(marker);
      if (summaryText.trim()) {
        if (summaryItem && summaryItem.text === summaryText) {
          normalized.push(summaryItem);
        } else {
          normalized.push({
            type: "agentMessage",
            id: `${item.id}:summary`,
            text: summaryText,
            phase: null,
            memoryCitation: null,
            ...mergeItemTimestamps(item, summaryItem ?? item),
          });
          changed = true;
        }
      }
      continue;
    }

    if (item.type === "agentMessage") {
      const compactionId = legacyCompactionIdFromSummaryItemId(item.id);
      if (compactionId && compactionIds.has(compactionId)) {
        changed = true;
        continue;
      }
    }

    normalized.push(item);
  }

  return changed ||
    normalized.length !== items.length ||
    normalized.some((item, index) => item !== items[index])
    ? normalized
    : items;
}

function dropDuplicateInitContextItems(thread: Thread): Thread {
  const seenKeys = new Set<string>();
  let changed = false;
  const turns = thread.turns.flatMap((turn) => {
    const items = turn.items.filter((item) => {
      const key = initContextItemKey(item);
      if (key === null) {
        return true;
      }
      if (seenKeys.has(key)) {
        changed = true;
        return false;
      }
      seenKeys.add(key);
      return true;
    });
    if (items.length === 0 && turn.items.length > 0) {
      changed = true;
      return [];
    }
    if (items.length !== turn.items.length) {
      return [{ ...turn, items }];
    }
    return [turn];
  });
  return changed ? { ...thread, turns } : thread;
}

export function upsertThread(threads: Thread[], next: Thread) {
  const existing = threads.find((thread) => thread.id === next.id);
  if (!existing) {
    return [...threads, normalizeThreadSnapshot(next)];
  }
  return threads.map((thread) =>
    thread.id === next.id ? mergeThreadSnapshot(thread, next) : thread,
  );
}

export function upsertThreadMetadataPreservingTurns(
  threads: Thread[],
  next: Thread,
) {
  const existing = threads.find((thread) => thread.id === next.id);
  if (!existing) {
    return [...threads, normalizeThreadSnapshot(next)];
  }
  const normalizedNext = normalizeThreadSnapshot(next);
  return threads.map((thread) =>
    thread.id === next.id
      ? {
          ...normalizedNext,
          lifecycleStatus: authoritativeLifecycleStatusFromSnapshot(
            existing,
            normalizedNext,
          ),
          turns: existing.turns,
          activeSubscriptionItems:
            normalizedNext.activeSubscriptionItems ??
            existing.activeSubscriptionItems,
          activeCommandItems:
            normalizedNext.activeCommandItems ?? existing.activeCommandItems,
          stats: mergeThreadStats(existing.stats, normalizedNext.stats),
        }
      : thread,
  );
}

export function upsertThreadSubscriptionMetadataPreservingTurns(
  threads: Thread[],
  next: Thread,
  lifecycleStatusAtRequestStart: ThreadLifecycleStatus | undefined,
) {
  const existing = threads.find((thread) => thread.id === next.id);
  if (!existing) {
    return [...threads, normalizeThreadSnapshot(next)];
  }
  const lifecycleStatus =
    existing.lifecycleStatus === lifecycleStatusAtRequestStart
      ? next.lifecycleStatus
      : existing.lifecycleStatus;
  return upsertThreadMetadataPreservingTurns(threads, {
    ...next,
    lifecycleStatus,
  });
}

export type ThreadUpdate = (thread: Thread) => Thread;

export function queuePendingThreadUpdate(
  pendingUpdates: Map<string, ThreadUpdate[]>,
  threadId: string,
  update: ThreadUpdate,
) {
  const updates = pendingUpdates.get(threadId) ?? [];
  updates.push(update);
  pendingUpdates.set(threadId, updates);
}

export function applyPendingThreadUpdates(
  thread: Thread,
  pendingUpdates: Map<string, ThreadUpdate[]>,
) {
  const updates = pendingUpdates.get(thread.id);
  if (!updates || updates.length === 0) {
    return thread;
  }
  pendingUpdates.delete(thread.id);
  const updated = dropDuplicatePendingAgentTurns(
    thread,
    updates.reduce((updated, update) => update(updated), thread),
  );
  return dropDuplicatePendingReasoningItems(thread, updated);
}

export function acceptAuthoritativeThreadSnapshot(
  existing: Thread | null,
  thread: Thread,
  pendingUpdates: Map<string, ThreadUpdate[]>,
) {
  pendingUpdates.delete(thread.id);
  return mergeThreadSnapshot(existing, thread);
}

/// Structural equality for the live queued-input projection. Used to skip a
/// state update when a post-turn snapshot reports the same queue.
export function pendingInputEqual(
  left: Thread["pendingInput"] | null | undefined,
  right: Thread["pendingInput"] | null | undefined,
): boolean {
  const a = left ?? null;
  const b = right ?? null;
  if (a === b) return true;
  if (!a || !b) return false;
  if (a.count !== b.count || a.items.length !== b.items.length) return false;
  return a.items.every((item, index) => {
    const other = b.items[index];
    return (
      item.id === other.id &&
      item.preview === other.preview &&
      item.queuedAtMs === other.queuedAtMs
    );
  });
}

export function applyInitializedThreadUpdate(
  threads: Thread[],
  initializedThreadIds: ReadonlySet<string>,
  threadId: string,
  update: ThreadUpdate,
) {
  if (!initializedThreadIds.has(threadId)) {
    return threads;
  }

  let foundThread = false;
  const next = threads.map((thread) => {
    if (thread.id !== threadId) {
      return thread;
    }
    foundThread = true;
    return update(thread);
  });

  return foundThread ? next : threads;
}

// Resolves the selected thread from the (immutable) thread list using a cached
// index hint. A streaming token on a non-selected thread produces a new array
// but preserves object identity for untouched threads, so probing the hinted
// index and checking `arr[hint].id` is O(1). Any structural change (reorder,
// insert, remove) or a hint miss falls back to a full scan that refreshes the
// hint, keeping the result identical to `threads.find(t => t.id === id)`.
//
// Invariant: thread ids are unique within `threads` (every write path goes
// through upsertThread / upsertThreadMetadataPreservingTurns, which key by id).
// This is what makes validating by `arr[hint].id` equivalent to matching the
// exact object that `find` would return.
export type SelectedThreadHint = { id: string | null; index: number };

export function resolveSelectedThread(
  threads: Thread[],
  selectedThreadId: string | null,
  hint: SelectedThreadHint,
): { thread: Thread | null; hint: SelectedThreadHint } {
  if (!selectedThreadId) {
    return { thread: null, hint: { id: selectedThreadId, index: -1 } };
  }
  if (hint.id === selectedThreadId && hint.index >= 0 && hint.index < threads.length) {
    const candidate = threads[hint.index];
    if (candidate && candidate.id === selectedThreadId) {
      return { thread: candidate, hint };
    }
  }
  const index = threads.findIndex((thread) => thread.id === selectedThreadId);
  return {
    thread: index >= 0 ? threads[index] : null,
    hint: { id: selectedThreadId, index },
  };
}

export function applyOrQueueInitializedThreadUpdate(
  threads: Thread[],
  initializedThreadIds: ReadonlySet<string>,
  pendingUpdates: Map<string, ThreadUpdate[]>,
  threadId: string,
  update: ThreadUpdate,
) {
  const canApply =
    initializedThreadIds.has(threadId) &&
    threads.some((thread) => thread.id === threadId);
  if (!canApply) {
    queuePendingThreadUpdate(pendingUpdates, threadId, update);
    return threads;
  }

  return applyInitializedThreadUpdate(
    threads,
    initializedThreadIds,
    threadId,
    update,
  );
}

function isTurnInFlight(turn: Turn) {
  return turn.status === "running" || turn.status === "inProgress";
}

export function getInterruptibleTurn(thread: Thread | null) {
  if (!thread || isTerminalThreadLifecycle(thread.lifecycleStatus)) {
    return null;
  }

  const candidates = thread.turns.filter(
    (turn) => isTurnInFlight(turn) && turn.completedAt == null,
  );
  if (candidates.length === 0) {
    return null;
  }

  const runningCandidates = candidates.filter(
    (turn) => turn.status === "running",
  );
  return pickLatestStartedTurn(
    runningCandidates.length > 0 ? runningCandidates : candidates,
  );
}

function isTerminalThreadLifecycle(status: ThreadLifecycleStatus) {
  return status.type === "final" || status.type === "systemError";
}

/**
 * Whether an idle thread's in-memory `turns` may be reclaimed.
 *
 * The renderer keeps every opened thread's full `turns` array resident until the
 * thread is deleted (`upsertThreadMetadataPreservingTurns` deliberately keeps
 * `turns`). After the idle unsubscribe fires, a thread that is not selected, has
 * no in-flight turn, no pending approval, and no queued update no longer has any
 * consumer for its turns, so they can be dropped and re-hydrated on demand.
 *
 * Selection is the hard invariant: the selected thread's turns are never
 * reclaimed here (the caller also guards on the current selection, but this
 * predicate is self-contained for tests).
 *
 * Reclaim runs only after the idle subscription has been released, so the
 * server can no longer push notifications that would mutate this thread's local
 * turns. Reclaim drops only `turns`; `activeCommandItems`,
 * `activeSubscriptionItems`, stats and metadata are deliberately preserved, so
 * a running command's aggregated output stays live while turn history is freed.
 */
export function canReclaimIdleThreadTurns({
  thread,
  selectedThreadId,
  hasPendingApproval,
  hasQueuedUpdate,
}: {
  thread: Thread | null;
  selectedThreadId: string | null;
  hasPendingApproval: boolean;
  hasQueuedUpdate: boolean;
}): boolean {
  if (!thread) {
    return false;
  }
  if (thread.id === selectedThreadId) {
    return false;
  }
  // An `active` lifecycle means the server still considers this thread running.
  // Keep it resident even if the local `turns` snapshot has not caught up yet.
  if (thread.lifecycleStatus.type === "active") {
    return false;
  }
  if (hasPendingApproval || hasQueuedUpdate) {
    return false;
  }
  // Reclaim only when no turn is in flight. Check the raw turns rather than
  // `getInterruptibleTurn`, which intentionally ignores stale in-flight turns on
  // terminal-lifecycle threads; a reclaimed thread must have no live work at all.
  if (thread.turns.some((turn) => isTurnInFlight(turn) && turn.completedAt == null)) {
    return false;
  }
  // Nothing to reclaim if the turns are already empty.
  if (thread.turns.length === 0) {
    return false;
  }
  return true;
}

/**
 * Return `thread` with its in-memory `turns` dropped, preserving every other
 * field (metadata, stats, active command/subscription items, effective init
 * context). Pure so the "only `turns` changes" contract is unit-testable; the
 * caller is responsible for clearing the loaded/live markers and marking the
 * thread stale so a later selection re-hydrates it.
 */
export function reclaimThreadTurns(thread: Thread): Thread {
  return { ...thread, turns: [] };
}

function pickLatestStartedTurn(turns: Turn[]) {
  return [...turns].sort(compareTurnRecency)[0] ?? null;
}

function compareTurnRecency(left: Turn, right: Turn) {
  const leftStarted = left.startedAt ?? Number.NEGATIVE_INFINITY;
  const rightStarted = right.startedAt ?? Number.NEGATIVE_INFINITY;
  if (leftStarted !== rightStarted) {
    return rightStarted - leftStarted;
  }
  return right.id.localeCompare(left.id);
}

export function isActiveTurnMismatchError(message: string) {
  return /\bexpected active turn id \S+ but found \S+\b/i.test(message);
}

export function isThreadThinking(
  thread: Thread | null,
  {
    isLoadingThread,
    isSending,
  }: {
    isLoadingThread: boolean;
    isSending: boolean;
  },
) {
  if (isLoadingThread) {
    return false;
  }
  if (isSending) {
    return true;
  }

  return (
    thread?.lifecycleStatus.type === "active" &&
    thread.lifecycleStatus.activeFlags.includes("running")
  );
}

function mergeThreadItem(existing: ThreadItem, next: ThreadItem): ThreadItem {
  const timestamps = mergeItemTimestamps(existing, next);

  if (existing.type === "agentMessage" && next.type === "agentMessage") {
    return {
      ...existing,
      ...next,
      ...timestamps,
      text: preferMoreCompleteText(existing.text, next.text),
    };
  }

  if (
    existing.type === "commandExecution" &&
    next.type === "commandExecution"
  ) {
    const existingOutput = existing.aggregatedOutput;
    const nextOutput = next.aggregatedOutput;
    return {
      ...existing,
      ...next,
      ...timestamps,
      aggregatedOutput:
        existingOutput !== null && nextOutput !== null
          ? preferMoreCompleteText(existingOutput, nextOutput)
          : (nextOutput ?? existingOutput ?? null),
    };
  }

  if (
    existing.type === "contextCompaction" &&
    next.type === "contextCompaction"
  ) {
    const contextCompactionTimestamps =
      next.startedAtMs == null && next.completedAtMs == null
        ? { startedAtMs: undefined, completedAtMs: undefined }
        : timestamps;
    return {
      ...existing,
      ...next,
      ...contextCompactionTimestamps,
      summary: next.summary ?? existing.summary ?? null,
    };
  }

  if (
    existing.type === "builtinToolCall" &&
    next.type === "builtinToolCall" &&
    existing.status !== "inProgress" &&
    next.status === "inProgress"
  ) {
    return existing;
  }

  if (
    existing.type === "imageGeneration" &&
    next.type === "imageGeneration"
  ) {
    if (
      existing.status !== null &&
      isTerminalImageGenerationStatus(existing.status) &&
      (next.status === null || !isTerminalImageGenerationStatus(next.status))
    ) {
      return {
        ...existing,
        ...timestamps,
      };
    }
    return {
      ...existing,
      ...next,
      ...timestamps,
      arguments:
        next.arguments === null ? existing.arguments : next.arguments,
      revisedPrompt: next.revisedPrompt ?? existing.revisedPrompt,
      result:
        next.arguments === null && existing.result
          ? existing.result
          : next.result || existing.result,
      savedPath: next.savedPath ?? existing.savedPath,
      imageUrl: next.imageUrl ?? existing.imageUrl,
    };
  }

  if (
    existing.type === "collabAgentToolCall" &&
    next.type === "collabAgentToolCall"
  ) {
    return {
      ...existing,
      ...next,
      ...timestamps,
      contentParts:
        next.contentParts && next.contentParts.length > 0
          ? next.contentParts
          : existing.contentParts,
    };
  }

  if (
    existing.type === "collabAgentMessage" &&
    next.type === "collabAgentMessage"
  ) {
    return {
      ...existing,
      ...next,
      ...timestamps,
      contentParts:
        next.contentParts && next.contentParts.length > 0
          ? next.contentParts
          : existing.contentParts,
    };
  }

  return {
    ...next,
    ...timestamps,
  };
}

function isTerminalImageGenerationStatus(status: string) {
  return status === "completed" || status === "failed";
}

function normalizeThreadItemSnapshot(item: ThreadItem): ThreadItem {
  return item;
}

function legacyCompactionIdFromSummaryItemId(itemId: string) {
  const suffix = ":summary";
  return itemId.endsWith(suffix) ? itemId.slice(0, -suffix.length) : null;
}

function reconcileThreadCommandExecutionExitNotifications(thread: Thread) {
  let changed = false;
  const exitNotifications = new Map<
    string,
    Extract<ThreadItem, { type: "commandExecutionNotification" }>
  >();
  const turns = thread.turns.map((turn) => {
    for (const item of turn.items) {
      if (isCommandExecutionExitNotification(item)) {
        exitNotifications.set(item.commandItemId, item);
      }
    }
    return turn;
  });
  const reconciledTurns = turns.map((turn) => {
    const items = reconcileCommandExecutionExitNotificationsInItems(
      turn.items,
      exitNotifications,
    );
    if (items === turn.items) {
      return turn;
    }
    changed = true;
    return { ...turn, items };
  });
  const activeCommandItems = pruneCompletedActiveCommandItems(
    thread.activeCommandItems,
    new Set(exitNotifications.keys()),
  );
  if (activeCommandItems !== thread.activeCommandItems) {
    changed = true;
  }
  return changed
    ? { ...thread, turns: reconciledTurns, activeCommandItems }
    : thread;
}

function reconcileCommandExecutionExitNotificationsInItems(
  items: ThreadItem[],
  exitNotifications = new Map<
    string,
    Extract<ThreadItem, { type: "commandExecutionNotification" }>
  >(
    items
      .filter(isCommandExecutionExitNotification)
      .map((item) => [item.commandItemId, item]),
  ),
) {
  if (exitNotifications.size === 0) {
    return items;
  }
  let changed = false;
  const reconciledItems = items.map((item) => {
    if (item.type !== "commandExecution") {
      return item;
    }
    const notification = exitNotifications.get(item.id);
    if (!notification) {
      return item;
    }
    const nextItem = {
      ...item,
      status: commandExecutionStatusFromExitCode(notification.exitCode),
      exitCode: notification.exitCode,
      aggregatedOutput: item.aggregatedOutput ?? notification.output,
      completedAtMs: item.completedAtMs ?? notification.completedAtMs,
    };
    if (threadItemsEqual(nextItem, item)) {
      return item;
    }
    changed = true;
    return nextItem;
  });
  return changed ? reconciledItems : items;
}

function isCommandExecutionExitNotification(
  item: ThreadItem,
): item is Extract<ThreadItem, { type: "commandExecutionNotification" }> {
  return item.type === "commandExecutionNotification" && item.kind === "exit";
}

function commandExecutionStatusFromExitCode(exitCode: number | null) {
  return exitCode === null || exitCode === 0 ? "completed" : "failed";
}

function pruneCompletedActiveCommandItems(
  activeCommandItems: Thread["activeCommandItems"],
  exitedCommandItemIds: ReadonlySet<string> = new Set(),
) {
  if (!activeCommandItems) {
    return activeCommandItems;
  }
  const runningItems = activeCommandItems.filter(
    (item) =>
      item.type === "commandExecution" &&
      !exitedCommandItemIds.has(item.id) &&
      isRunningCommandExecutionStatus(item.status),
  );
  return runningItems.length === activeCommandItems.length
    ? activeCommandItems
    : runningItems;
}

function markStreamingAgentMessage<
  T extends Extract<ThreadItem, { type: "agentMessage" }>,
>(item: T) {
  return item;
}

function mergeItemTimestamps(
  existing: ThreadItem,
  next: ThreadItem,
): Pick<ThreadItem, "startedAtMs" | "completedAtMs"> {
  const timestamps: Pick<ThreadItem, "startedAtMs" | "completedAtMs"> = {};
  const startedAtMs = existing.startedAtMs ?? next.startedAtMs;
  if (startedAtMs !== null && startedAtMs !== undefined) {
    timestamps.startedAtMs = startedAtMs;
  }
  const completedAtMs = next.completedAtMs ?? existing.completedAtMs;
  if (completedAtMs !== null && completedAtMs !== undefined) {
    timestamps.completedAtMs = completedAtMs;
  }
  return timestamps;
}

function applyItemTimestamps(
  item: ThreadItem,
  timestamps?: {
    startedAtMs?: number | null;
    completedAtMs?: number | null;
  },
): ThreadItem {
  if (
    !timestamps ||
    ((timestamps.startedAtMs === null ||
      timestamps.startedAtMs === undefined) &&
      (timestamps.completedAtMs === null ||
        timestamps.completedAtMs === undefined))
  ) {
    return item;
  }
  const next = { ...item };
  if (timestamps.startedAtMs !== null && timestamps.startedAtMs !== undefined) {
    next.startedAtMs = timestamps.startedAtMs;
  }
  if (
    timestamps.completedAtMs !== null &&
    timestamps.completedAtMs !== undefined
  ) {
    next.completedAtMs = timestamps.completedAtMs;
  }
  return next;
}

function itemNotificationStartTimeSeconds(timestamps?: {
  startedAtMs?: number | null;
  completedAtMs?: number | null;
}) {
  const timestampMs = timestamps?.startedAtMs ?? timestamps?.completedAtMs;
  return timestampMs === null || timestampMs === undefined
    ? null
    : timestampMs / 1000;
}

function itemNotificationCompletedTimeSeconds(timestamps?: {
  completedAtMs?: number | null;
}) {
  const timestampMs = timestamps?.completedAtMs;
  return timestampMs === null || timestampMs === undefined
    ? null
    : timestampMs / 1000;
}

function syntheticTurnDurationMs(timestamps?: {
  startedAtMs?: number | null;
  completedAtMs?: number | null;
}) {
  const startedAtMs = timestamps?.startedAtMs;
  const completedAtMs = timestamps?.completedAtMs;
  return startedAtMs !== null &&
    startedAtMs !== undefined &&
    completedAtMs !== null &&
    completedAtMs !== undefined
    ? completedAtMs - startedAtMs
    : null;
}

type TurnItemIndex = {
  itemsById: Map<string, ThreadItem>;
  initContextKeys: Set<string>;
  reasoningFragments: Map<string, number>;
};

type TurnItemMatcher = {
  index: TurnItemIndex;
};

function createTurnItemMatcher(
  index: TurnItemIndex | (() => TurnItemIndex),
): TurnItemMatcher {
  if (typeof index === "function") {
    let resolved: TurnItemIndex | undefined;
    return {
      get index() {
        return (resolved ??= index());
      },
    };
  }
  return {
    index,
  };
}

function buildTurnItemIndex(
  entries: Array<{ turn?: Turn; items: ThreadItem[] }>,
): TurnItemIndex {
  const itemsById = new Map<string, ThreadItem>();
  const initContextKeys = new Set<string>();
  const reasoningFragments = new Map<string, number>();

  for (const { items } of entries) {
    for (const item of items) {
      itemsById.set(item.id, item);
      const key = initContextItemKey(item);
      if (key) {
        initContextKeys.add(key);
      }
      for (const fragment of reasoningItemFragments(item)) {
        incrementMapCount(reasoningFragments, fragment);
      }
    }
  }

  return {
    itemsById,
    initContextKeys,
    reasoningFragments,
  };
}

function consumeMatchingTurnItem(
  matcher: TurnItemMatcher,
  turn: Turn,
  item: ThreadItem,
) {
  void turn;
  const indexedItem = matcher.index.itemsById.get(item.id);
  if (indexedItem) {
    consumeMatchingReasoningItem(matcher, indexedItem);
    return true;
  }
  return (
    hasMatchingInitContextItem(matcher, item) ||
    consumeMatchingReasoningItem(matcher, item)
  );
}

function getRetainedUnmatchedTurn(
  turn: Turn,
  matcher: TurnItemMatcher,
): Turn[] {
  const normalizedItems = turn.items.map(normalizeThreadItemSnapshot);
  const normalizedTurn = normalizedItems.every(
    (item, index) => item === turn.items[index],
  )
    ? turn
    : { ...turn, items: normalizedItems };

  if (
    !isTurnInFlight(turn) &&
    !isLiveDerivedCompletedAgentTurn(turn) &&
    !normalizedItems.some(
      (item) =>
        hasMatchingInitContextItem(matcher, item) ||
        hasMatchingReasoningItem(matcher, item),
    )
  ) {
    return [normalizedTurn];
  }

  const items = normalizedItems.filter(
    (item) => !consumeMatchingTurnItem(matcher, turn, item),
  );
  if (items.length === 0) {
    return [];
  }
  return [
    items.length === normalizedItems.length
      ? normalizedTurn
      : { ...turn, items },
  ];
}

function dropDuplicatePendingAgentTurns(snapshot: Thread, updated: Thread) {
  const snapshotTurns = snapshot.turns.map(normalizeTurnSnapshot);
  const snapshotTurnIds = new Set(snapshotTurns.map((turn) => turn.id));
  const matcher = createTurnItemMatcher(
    buildTurnItemIndex(
      snapshotTurns.map((turn) => ({ turn, items: turn.items })),
    ),
  );
  const turns = updated.turns.flatMap((turn) => {
    const isPendingAgentTurn = turn.items.every(
      (item) => item.type === "agentMessage",
    );
    const normalizedItems = turn.items.map(normalizeThreadItemSnapshot);
    const normalizedTurn = normalizedItems.every(
      (item, index) => item === turn.items[index],
    )
      ? turn
      : { ...turn, items: normalizedItems };
    if (snapshotTurnIds.has(turn.id) || !isPendingAgentTurn) {
      return [normalizedTurn];
    }
    const items = normalizedItems.filter(
      (item) => !consumeMatchingTurnItem(matcher, turn, item),
    );
    if (items.length === 0) {
      return [];
    }
    return [
      items.length === normalizedItems.length
        ? normalizedTurn
        : { ...turn, items },
    ];
  });
  return { ...updated, turns };
}

function dropDuplicatePendingReasoningItems(snapshot: Thread, updated: Thread) {
  const snapshotTurnsById = new Map(
    snapshot.turns.map((turn) => [turn.id, normalizeTurnSnapshot(turn)]),
  );
  const turns = updated.turns.map((turn) => {
    const snapshotTurn = snapshotTurnsById.get(turn.id);
    if (!snapshotTurn) {
      return turn;
    }
    const snapshotItemIds = new Set(snapshotTurn.items.map((item) => item.id));
    const matcher = createTurnItemMatcher(
      buildTurnItemIndex([{ turn: snapshotTurn, items: snapshotTurn.items }]),
    );
    const items = turn.items.filter((item) => {
      if (snapshotItemIds.has(item.id)) {
        return true;
      }
      return !consumeMatchingReasoningItem(matcher, item);
    });
    return items.length === turn.items.length ? turn : { ...turn, items };
  });
  return { ...updated, turns };
}

function isLiveDerivedCompletedAgentTurn(turn: Turn) {
  return (
    turn.status === "completed" &&
    turn.items.length > 0 &&
    turn.items.every(
      (item) =>
        item.type === "agentMessage" ||
        isCollabCompletionNotificationItem(item),
    ) &&
    (turn.itemsView !== "full" ||
      turn.items.every(isCollabCompletionNotificationItem))
  );
}

function hasMatchingInitContextItem(
  matcher: TurnItemMatcher,
  item: ThreadItem,
) {
  const key = initContextItemKey(item);
  return key !== null && matcher.index.initContextKeys.has(key);
}

function consumeMatchingReasoningItem(
  matcher: TurnItemMatcher,
  item: ThreadItem,
) {
  const fragments = reasoningItemFragments(item);
  if (fragments.length === 0) {
    return false;
  }
  const available = new Map<string, number>();
  for (const fragment of fragments) {
    incrementMapCount(available, fragment);
  }
  if (!hasAvailableReasoningFragments(matcher, available)) {
    return false;
  }
  for (const [fragment, count] of available) {
    decrementMapCount(matcher.index.reasoningFragments, fragment, count);
  }
  return true;
}

function hasMatchingReasoningItem(matcher: TurnItemMatcher, item: ThreadItem) {
  const fragments = reasoningItemFragments(item);
  if (fragments.length === 0) {
    return false;
  }
  const available = new Map<string, number>();
  for (const fragment of fragments) {
    incrementMapCount(available, fragment);
  }
  return hasAvailableReasoningFragments(matcher, available);
}

function hasAvailableReasoningFragments(
  matcher: TurnItemMatcher,
  available: Map<string, number>,
) {
  for (const [fragment, count] of available) {
    if ((matcher.index.reasoningFragments.get(fragment) ?? 0) < count) {
      return false;
    }
  }
  return true;
}

function reasoningItemFragments(item: ThreadItem) {
  if (item.type !== "reasoning") {
    return [];
  }
  return [
    ...item.summary.map((text) => reasoningFragmentKey("summary", text)),
    ...item.content.map((text) => reasoningFragmentKey("content", text)),
  ];
}

function reasoningFragmentKey(kind: "summary" | "content", text: string) {
  return `${kind}:${JSON.stringify(text)}`;
}

function incrementMapCount(map: Map<string, number>, key: string) {
  map.set(key, (map.get(key) ?? 0) + 1);
}

function decrementMapCount(
  map: Map<string, number>,
  key: string,
  count: number,
) {
  const next = (map.get(key) ?? 0) - count;
  if (next <= 0) {
    map.delete(key);
    return;
  }
  map.set(key, next);
}

function isEquivalentInitContextItem(left: ThreadItem, right: ThreadItem) {
  const leftKey = initContextItemKey(left);
  return leftKey !== null && leftKey === initContextItemKey(right);
}

function initContextItemKey(item: ThreadItem) {
  if (item.type !== "injectedContext" || item.title !== "Init Context") {
    return null;
  }
  return JSON.stringify({
    title: item.title,
    preview: item.preview,
    sections: item.sections.map((section) => ({
      label: section.label,
      text: section.text,
    })),
  });
}

function preferMoreCompleteText(existing: string, next: string) {
  if (existing === next) {
    return next;
  }
  if (existing.startsWith(next)) {
    return existing;
  }
  return next;
}

export function threadStatusClass(lifecycleStatus: ThreadLifecycleStatus) {
  switch (lifecycleStatus.type) {
    case "initializing":
      return "doing";
    case "active":
      if (lifecycleStatus.activeFlags.includes("waitingOnApproval")) {
        return "waiting-approval";
      }
      if (lifecycleStatus.activeFlags.includes("waitingOnUserInput")) {
        return "waiting-input";
      }
      return "doing";
    case "waiting":
      if (lifecycleStatus.reason === "command") {
        return "waiting-eventtool";
      }
      if (lifecycleStatus.reason === "child") {
        return "waiting-subagent";
      }
      if (lifecycleStatus.reason === "eventSubscription") {
        return "waiting-subscription";
      }
      if (lifecycleStatus.reason === "retrying") {
        return "doing";
      }
      return "todo";
    case "systemError":
      return "blocked";
    case "final":
      return lifecycleStatus.result.type === "errored" ? "blocked" : "done";
    default:
      return "done";
  }
}

type TreeThreadLifecycleStatusClass =
  | "todo"
  | "doing"
  | "blocked"
  | "done"
  | "waiting-approval"
  | "waiting-input"
  | "waiting-subagent"
  | "waiting-eventtool"
  | "waiting-subscription";

export function treeThreadLifecycleStatusClass(
  node: TreeNode,
): TreeThreadLifecycleStatusClass {
  return node.thread ? selfTreeThreadLifecycleStatusClass(node.thread) : "todo";
}

export function treeThreadLifecycleStatusLabel(
  statusClass: TreeThreadLifecycleStatusClass,
) {
  switch (statusClass) {
    case "doing":
      return threadText()("active");
    case "waiting-subagent":
      return threadText()("treeChild");
    case "waiting-eventtool":
      return threadText()("treeTool");
    case "waiting-subscription":
      return threadText()("treeSubscription");
    case "waiting-approval":
      return threadText()("treeApproval");
    case "waiting-input":
      return threadText()("treeInput");
    case "blocked":
      return threadText()("treeError");
    case "done":
      return threadText()("done");
    case "todo":
      return threadText()("done");
  }
}

export function treeThreadLifecycleStatusLabelForNode(node: TreeNode) {
  const lifecycleStatus = node.thread?.lifecycleStatus;
  if (lifecycleStatus?.type === "final") {
    return threadText()(lifecycleStatus.result.type === "errored" ? "failed" : "done");
  }
  return treeThreadLifecycleStatusLabel(treeThreadLifecycleStatusClass(node));
}

function selfTreeThreadLifecycleStatusClass(
  thread: Thread,
): TreeThreadLifecycleStatusClass {
  if (thread.lifecycleStatus.type === "systemError") {
    return "blocked";
  }
  if (thread.lifecycleStatus.type === "final") {
    if (thread.lifecycleStatus.result.type === "errored") {
      return "blocked";
    }
    return "done";
  }
  if (thread.lifecycleStatus.type === "waiting") {
    if (thread.lifecycleStatus.reason === "command") {
      return "waiting-eventtool";
    }
    if (thread.lifecycleStatus.reason === "child") {
      return "waiting-subagent";
    }
    if (thread.lifecycleStatus.reason === "eventSubscription") {
      return "waiting-subscription";
    }
    if (thread.lifecycleStatus.reason === "retrying") {
      return "doing";
    }
    return "todo";
  }
  if (thread.lifecycleStatus.type === "active") {
    if (thread.lifecycleStatus.activeFlags.includes("waitingOnApproval")) {
      return "waiting-approval";
    }
    if (thread.lifecycleStatus.activeFlags.includes("waitingOnUserInput")) {
      return "waiting-input";
    }
    return "doing";
  }
  if (thread.lifecycleStatus.type === "initializing") {
    return "doing";
  }
  return "done";
}

export function normalizeProjectCwd(cwd: string | null | undefined) {
  const trimmed = cwd?.trim();
  if (!trimmed) {
    return null;
  }
  const normalized = trimmed.replaceAll("\\", "/").replace(/\/+$/, "");
  return normalized || "/";
}

function projectLabelFromCwd(cwd: string) {
  return cwd.split("/").filter(Boolean).at(-1) ?? cwd;
}

function projectPathIdentityForThread(thread: Thread) {
  return (
    normalizeProjectPathIdentity(thread.agentPath) ??
    selfProjectPathIdentityForThread(thread)
  );
}

function selfProjectPathIdentityForThread(thread: Thread) {
  if (
    normalizeProjectPathIdentity(thread.path) === "/self" ||
    thread.name === "/self"
  ) {
    return "/self";
  }
  return null;
}

function normalizeProjectPathIdentity(path: string | null | undefined) {
  const trimmed = path?.trim();
  if (!trimmed) {
    return null;
  }
  const normalized = trimmed.replaceAll("\\", "/").replace(/\/+$/, "");
  return normalized || "/";
}

function projectIdentityKey(cwd: string, projectPath: string | null) {
  return projectPath ? `${cwd}\0${projectPath}` : cwd;
}

function projectNodeId(cwd: string, projectPath: string | null) {
  return projectPath ? `project:${cwd}|path:${projectPath}` : `project:${cwd}`;
}

function isSelfSidebarProject(project: SidebarProjectNode) {
  const rootThread = project.tree.thread;
  return rootThread
    ? projectPathIdentityForThread(rootThread) === "/self"
    : project.id.endsWith("|path:/self");
}

function compareSidebarProjectIdentity(
  left: SidebarProjectNode,
  right: SidebarProjectNode,
) {
  const selfDelta =
    Number(isSelfSidebarProject(right)) - Number(isSelfSidebarProject(left));
  if (selfDelta !== 0) {
    return selfDelta;
  }
  return (
    left.label.localeCompare(right.label) ||
    left.cwd.localeCompare(right.cwd) ||
    left.id.localeCompare(right.id)
  );
}

function compareCanonicalProjectRoot(left: Thread, right: Thread) {
  const statusDelta =
    canonicalProjectRootPriority(right.lifecycleStatus) -
    canonicalProjectRootPriority(left.lifecycleStatus);
  if (statusDelta !== 0) {
    return statusDelta;
  }
  if (left.updatedAt !== right.updatedAt) {
    return right.updatedAt - left.updatedAt;
  }
  if (left.createdAt !== right.createdAt) {
    return right.createdAt - left.createdAt;
  }
  return left.id.localeCompare(right.id);
}

function canonicalProjectRootPriority(lifecycleStatus: ThreadLifecycleStatus) {
  if (lifecycleStatus.type === "systemError") {
    return 4;
  }
  if (
    lifecycleStatus.type === "active" ||
    lifecycleStatus.type === "initializing"
  ) {
    return 3;
  }
  if (lifecycleStatus.type === "waiting") {
    return 2;
  }
  return 0;
}

function withProjectRootLabel(node: TreeNode): TreeNode {
  return {
    ...node,
    label: node.thread ? getProjectThreadLabel(node.thread) : node.label,
    path: node.thread ? getAgentRoleLabel(node.thread) : node.path,
  };
}

function withProjectDuplicateRootLabel(node: TreeNode): TreeNode {
  return {
    ...node,
    label: node.thread ? getThreadLabel(node.thread) : node.label,
    path: node.thread ? getAgentRoleLabel(node.thread) : node.path,
  };
}

function withChatConversationLabel(node: TreeNode): TreeNode {
  return {
    ...node,
    label: node.thread ? getChatThreadLabel(node.thread) : node.label,
    path: node.thread?.preview || getThreadPresenceLabel(node.thread),
  };
}

function buildSidebarRootTree(
  treeIndex: SidebarTreeIndex,
  rootThread: Thread,
  mapRoot: (node: TreeNode) => TreeNode,
): TreeNode {
  const selectedRootId = selectIndexedSubtreeRootId(
    treeIndex,
    rootThread.id,
  );
  return mapRoot(
    buildSidebarTreeNode(treeIndex, selectedRootId),
  );
}

function selectIndexedSubtreeRootId(
  treeIndex: SidebarTreeIndex,
  rootThreadId: string,
) {
  const visited = new Set<string>();
  const pending = [rootThreadId];
  let selectedRootId: string | null = null;
  while (pending.length > 0) {
    const threadId = pending.pop();
    if (!threadId || visited.has(threadId)) {
      continue;
    }
    visited.add(threadId);
    if (
      treeIndex.parentlessThreadOrder.has(threadId) &&
      (selectedRootId === null ||
        compareSidebarRootIds(treeIndex, threadId, selectedRootId) < 0)
    ) {
      selectedRootId = threadId;
    }
    pending.push(...(treeIndex.childIdsByParent.get(threadId) ?? []));
  }
  if (
    selectedRootId === null ||
    compareSidebarRootIds(treeIndex, rootThreadId, selectedRootId) < 0
  ) {
    selectedRootId = rootThreadId;
  }
  return selectedRootId;
}

function compareSidebarRootIds(
  treeIndex: SidebarTreeIndex,
  left: string,
  right: string,
) {
  const order = compareTreeThreadIds(treeIndex.threadById, left, right);
  if (order !== 0) {
    return order;
  }
  return (
    (treeIndex.parentlessThreadOrder.get(left) ?? Number.MAX_SAFE_INTEGER) -
    (treeIndex.parentlessThreadOrder.get(right) ?? Number.MAX_SAFE_INTEGER)
  );
}

function buildSidebarTreeNode(
  treeIndex: SidebarTreeIndex,
  threadId: string,
): TreeNode {
  const thread = treeIndex.threadById.get(threadId) ?? null;
  const childIds = [...(treeIndex.childIdsByParent.get(threadId) ?? [])].sort(
    (left, right) =>
      compareTreeThreadIds(treeIndex.threadById, left, right),
  );

  const children = childIds.map((childId) =>
    buildSidebarTreeNode(treeIndex, childId),
  );
  return {
    key: threadId,
    label: thread ? getTreeNodeLabel(thread) : trimThreadId(threadId),
    path: thread ? getTreeNodeSubtitle(thread) : "Starting worker…",
    thread,
    threadId,
    isPlaceholder: thread === null,
    descendantCount: descendantCountFromChildren(children),
    children,
  };
}

function compareTreeThreadIds(
  threadById: ReadonlyMap<string, Thread>,
  left: string,
  right: string,
) {
  const leftThread = threadById.get(left);
  const rightThread = threadById.get(right);
  if (leftThread && rightThread) {
    return leftThread.createdAt - rightThread.createdAt;
  }
  if (leftThread) {
    return -1;
  }
  if (rightThread) {
    return 1;
  }
  return left.localeCompare(right);
}

function descendantCountFromChildren(children: readonly TreeNode[]) {
  return children.reduce(
    (count, child) => count + 1 + child.descendantCount,
    0,
  );
}

type SidebarTreeSummary = {
  activeCount: number;
  waitingCount: number;
  failedCount: number;
  maxUpdatedAt: number | null;
};

function emptySidebarTreeSummary(): SidebarTreeSummary {
  return {
    activeCount: 0,
    waitingCount: 0,
    failedCount: 0,
    maxUpdatedAt: null,
  };
}

function summarizeSidebarTree(
  node: TreeNode,
  summary = emptySidebarTreeSummary(),
): SidebarTreeSummary {
  if (node.thread) {
    const statusClass = selfTreeThreadLifecycleStatusClass(node.thread);
    summary.maxUpdatedAt =
      summary.maxUpdatedAt === null
        ? node.thread.updatedAt
        : Math.max(summary.maxUpdatedAt, node.thread.updatedAt);
    if (statusClass === "doing") {
      summary.activeCount += 1;
    } else if (statusClass === "blocked") {
      summary.failedCount += 1;
    } else if (statusClass.startsWith("waiting-")) {
      summary.waitingCount += 1;
    }
  }
  for (const child of node.children) {
    summarizeSidebarTree(child, summary);
  }
  return summary;
}

export function createClockTimeFormatter(
  locale = localeStore.getSnapshot().locale,
) {
  const formatter = new Intl.DateTimeFormat(locale, {
    hour: "numeric",
    minute: "2-digit",
  });
  return (unixSeconds: number) => formatter.format(new Date(unixSeconds * 1000));
}

export function formatClockTime(unixSeconds: number) {
  return createClockTimeFormatter()(unixSeconds);
}

export function formatUpdatedLabel(unixSeconds: number) {
  const target = new Date(unixSeconds * 1000);
  const now = new Date();
  const diffDays = Math.floor((now.getTime() - target.getTime()) / 86_400_000);
  if (diffDays <= 0) {
    return threadText()("updated", { date: formatClockTime(unixSeconds) });
  }
  if (diffDays === 1) {
    return threadText()("yesterday");
  }
  return threadText()("updated", { date: target.toLocaleDateString(localeStore.getSnapshot().locale, {
    month: "short",
    day: "numeric",
  }) });
}

function capitalize(value: string) {
  return value.charAt(0).toUpperCase() + value.slice(1);
}

export function trimPath(path: string) {
  return path.split("/").slice(-2).join("/");
}

export function trimThreadId(threadId: string) {
  return threadId.slice(0, 8);
}

function mapTaskStatus(
  lifecycleStatus: ThreadLifecycleStatus,
): Exclude<TaskFilter, "all"> {
  const mapped = threadStatusClass(lifecycleStatus);
  if (mapped === "blocked" || mapped === "doing") {
    return mapped;
  }
  return "todo";
}

function getActivePresenceLabel(activeFlags: ThreadLifecycleActiveFlag[]) {
  if (activeFlags.includes("waitingOnApproval")) {
    return threadText()("approval");
  }
  if (activeFlags.includes("waitingOnUserInput")) {
    return threadText()("input");
  }
  if (activeFlags.includes("running")) {
    return threadText()("running");
  }
  return threadText()("active");
}

type ThreadSpawnSource = {
  parent_thread_id?: string;
  parentThreadId?: string;
  depth?: number;
  agent_path?: string | null;
  agentPath?: string | null;
  agent_nickname?: string | null;
  agentNickname?: string | null;
  agent_role?: string | null;
  agentRole?: string | null;
};

type SubAgentSourceRecord = {
  thread_spawn?: ThreadSpawnSource;
  threadSpawn?: ThreadSpawnSource;
};

type ThreadSourceRecord = {
  subAgent?: SubAgentSourceRecord | string;
  subagent?: SubAgentSourceRecord | string;
};

function getThreadSpawnSource(thread: Thread): ThreadSpawnSource | null {
  const source = thread.source;
  if (!source || typeof source !== "object") {
    return null;
  }

  const sourceRecord = source as ThreadSourceRecord;
  const subAgentSource = sourceRecord.subAgent ?? sourceRecord.subagent;
  if (!subAgentSource || typeof subAgentSource !== "object") {
    return null;
  }

  const subAgentSourceRecord = subAgentSource as SubAgentSourceRecord;
  const threadSpawn =
    subAgentSourceRecord.thread_spawn ?? subAgentSourceRecord.threadSpawn;
  return threadSpawn && typeof threadSpawn === "object" ? threadSpawn : null;
}
