import type {
  ProjectTask,
  ProjectTaskCreateResult,
  ProjectTaskProgress,
  ProjectTaskSnapshotResult,
  ProjectTaskStatus,
} from "../types";
import { stringOrNull } from "./shared";

/**
 * Project id from an agent path: the first path segment.
 * `/self`, `/self/owner_dev`, `/self/owner_dev/reviewer` -> `/self`.
 * `/psm_analysis/x` -> `/psm_analysis`. Non-absolute or empty -> null.
 */
export function projectPathFromAgentPath(
  agentPath: string | null | undefined,
): string | null {
  if (typeof agentPath !== "string") {
    return null;
  }
  const trimmed = agentPath.trim();
  if (!trimmed.startsWith("/")) {
    return null;
  }
  const [firstSegment] = trimmed.slice(1).split("/");
  return firstSegment ? `/${firstSegment}` : null;
}

/**
 * Resolve the project id a thread's task board belongs to.
 *
 * The agent path wins because it expresses project membership (a sub-agent runs
 * in its own checkout but shares its parent's board). Threads without an agent
 * path — chat threads, plain project threads — fall back to their cwd.
 */
export function resolveProjectTaskScope(
  agentPath: string | null | undefined,
  cwd: string | null | undefined,
): string | null {
  const fromAgent = projectPathFromAgentPath(agentPath);
  if (fromAgent) {
    return fromAgent;
  }
  return stringOrNull(cwd);
}

/**
 * Whether a thread is the project's root thread: its agent path IS the project
 * id (`/self`), or it has no agent path at all (a plain project thread).
 */
export function isProjectTaskRootThread(
  agentPath: string | null | undefined,
  projectPath: string | null | undefined,
): boolean {
  const trimmed = typeof agentPath === "string" ? agentPath.trim() : "";
  if (!trimmed) {
    return true;
  }
  return projectPath != null && trimmed === projectPath;
}

/**
 * Tasks visible in one thread's board.
 *
 * Tasks carry the thread that created them: `self` and its sub-agents share a
 * project path, so the project alone cannot tell whose task it is. A task is
 * shown only in its creator's thread; pre-scope history (no creator) is shown
 * in the project root thread only, never in every sub-agent.
 */
export function filterProjectTasksForThread<T extends {
  creatorThreadId?: string | null;
}>(tasks: readonly T[], {
  threadId,
  isRootThread,
}: {
  threadId: string | null | undefined;
  isRootThread: boolean;
}): T[] {
  return tasks.filter((task) => {
    const creator = task.creatorThreadId ?? null;
    if (creator) {
      return threadId != null && creator === threadId;
    }
    return isRootThread;
  });
}

export type ProjectTaskBoardState =
  | { status: "loading" }
  | {
      status: "ready";
      tasks: ProjectTask[];
      version: number;
      projectPath: string;
    }
  | {
      status: "empty";
      tasks: ProjectTask[];
      version: number;
      projectPath: string;
    }
  | {
      status: "uninitialized";
      tasks: ProjectTask[];
      version: number;
      projectPath: string;
    };

/**
 * Plain-text card summary for a task description.
 *
 * The card is a dense preview: it shows the first prose paragraph with inline
 * Markdown markers removed, so `**bold**` or a fenced block never leaks raw
 * syntax into the board. The full Markdown stays in the detail view.
 */
export function projectTaskCardSummary(
  description: string | null | undefined,
): string {
  const lines = (description ?? "").split(/\r?\n/);
  const paragraph: string[] = [];
  for (const line of lines) {
    const trimmed = line.trim();
    if (!trimmed) {
      if (paragraph.length > 0) break;
      continue;
    }
    // Structural lines are not summary prose.
    if (
      /^(#{1,6}\s|>|\||```|~~~)/.test(trimmed) ||
      /^([-*+]|\d+[.)])\s/.test(trimmed) ||
      /^!\[/.test(trimmed)
    ) {
      if (paragraph.length > 0) break;
      continue;
    }
    paragraph.push(trimmed);
  }
  return stripInlineMarkdown(paragraph.join(" "));
}

/**
 * Inline-only plain text for compact card fields (title, decision headline).
 *
 * Card titles and decision prompts are single-line previews: the full
 * Markdown lives in the detail view, so only inline markers are removed.
 */
export function projectTaskInlineText(
  text: string | null | undefined,
): string {
  return stripInlineMarkdown(text ?? "");
}

/** First non-empty line of a decision prompt, as inline plain text. */
export function projectTaskDecisionHeadline(
  prompt: string | null | undefined,
): string {
  const firstLine = (prompt ?? "")
    .split(/\r?\n/)
    .map((line) => line.trim())
    .find((line) => line.length > 0);
  return stripInlineMarkdown(firstLine ?? "");
}

// Code spans are literal text: hide them behind placeholders so emphasis
// stripping cannot delete characters inside `a*b*c`.
function stripInlineMarkdown(text: string): string {
  const codeSpans: string[] = [];
  const withPlaceholders = text.replace(
    /(`+)([\s\S]*?)\1/g,
    (_match, _ticks: string, code: string) => {
      codeSpans.push(code.trim());
      return `\u0000${codeSpans.length - 1}\u0000`;
    },
  );
  return withPlaceholders
    .replace(/!\[([^\]]*)\]\((?:[^()\s]|\([^()]*\))*\)/g, "$1")
    // Link targets may contain one level of balanced parentheses.
    .replace(/\[([^\]]+)\]\((?:[^()\s]|\([^()]*\))*\)/g, "$1")
    // Emphasis only when the delimiter is intraword-invalid, matching
    // CommonMark: `**bold**` and `*em*` strip, but `snake_case` and
    // `a * b * c` keep their characters.
    .replace(/\*\*(?=\S)(.+?)(?<=\S)\*\*/g, "$1")
    .replace(/(^|[^\w\\])__(?=\S)(.+?)(?<=\S)__(?!\w)/g, "$1$2")
    .replace(/\*(?=\S)(.+?)(?<=\S)\*/g, "$1")
    .replace(/(^|[^\w\\])_(?=\S)(.+?)(?<=\S)_(?!\w)/g, "$1$2")
    .replace(/~~(.*?)~~/g, "$1")
    .replace(/\s+/g, " ")
    .replace(/\u0000(\d+)\u0000/g, (_match, index: string) => codeSpans[Number(index)] ?? "")
    .trim();
}

/**
 * Project a raw snapshot IPC result into board state.
 *
 * `version` is monotonic per project. A snapshot whose version is older than
 * the one already applied is a stale response and must be dropped so an
 * out-of-order reply cannot roll the board backwards.
 *
 * Versions are NOT comparable across projects: project A may be at version 3
 * while project B is still at 0. A snapshot for a different project is always
 * accepted, otherwise switching threads would keep showing the old project's
 * tasks and newly created tasks in the new project would never appear.
 */
export function projectTaskBoardStateFromSnapshot(
  result: ProjectTaskSnapshotResult,
  previous: ProjectTaskBoardState = { status: "loading" },
): ProjectTaskBoardState {
  if (!result || result.ok !== true) {
    return previous;
  }
  const sameProject =
    previous.status !== "loading" &&
    previous.projectPath === result.projectPath;
  const previousVersion =
    previous.status === "loading" ? -1 : previous.version;
  if (sameProject && result.version < previousVersion) {
    return previous;
  }
  const base = {
    tasks: result.tasks,
    version: result.version,
    projectPath: result.projectPath,
  };
  if (result.tasks.length > 0) {
    return { status: "ready", ...base };
  }
  // Zero tasks with version 0 means the store has never written this project:
  // "uninitialized". The board has no delete, so an empty-but-written project
  // is only reachable in unusual data states; treat it as "empty".
  if (result.version === 0) {
    return { status: "uninitialized", ...base };
  }
  return { status: "empty", ...base };
}

/**
 * Glyph for a status column/badge. The glyph is decorative only: the adjacent
 * localized label carries the meaning, so callers must mark it aria-hidden.
 * todo = open circle, doing = half-filled, done = check.
 */
export function projectTaskStatusGlyph(status: ProjectTaskStatus): string {
  return status === "doing" ? "◐" : status === "done" ? "✓" : "○";
}

/**
 * Split a stored progress author into the label shown in the card/status row
 * and, when the stored value is itself an absolute agent path, the full path.
 *
 * New writes store only the agent path's last segment (e.g. `reviewer`), so
 * the full path is normally unavailable. Historical rows may hold free text
 * (`PM`) or a full path; both are displayed verbatim, never re-derived from
 * the current thread.
 */
export function projectTaskAgentParts(author: string | null | undefined): {
  label: string | null;
  path: string | null;
} {
  const trimmed = stringOrNull(author) ?? "";
  if (!trimmed) {
    return { label: null, path: null };
  }
  if (!trimmed.startsWith("/")) {
    return { label: trimmed, path: null };
  }
  const segments = trimmed.split("/").filter(Boolean);
  return {
    label: segments.length > 0 ? segments[segments.length - 1] : trimmed,
    path: trimmed,
  };
}

/**
 * Progress entries in the order the timeline renders them: newest `seq` first.
 *
 * Sorting is by server `seq`, never by the client clock, so entries written in
 * the same second keep the order the backend assigned.
 */
export function projectTaskTimelineEntries(
  task: Pick<ProjectTask, "progress">,
): ProjectTaskProgress[] {
  return [...(task.progress ?? [])].sort((a, b) => b.seq - a.seq);
}

/**
 * Detail-view message composer state.
 *
 * The composer only sends a plain user message to the current thread; it never
 * writes tasks, status, or decisions. Keeping the transitions pure lets the
 * component render the same rules the tests assert (empty = disabled, no
 * double submit while pending, clear on success, retain on failure).
 */
export type ProjectTaskComposerState = {
  text: string;
  pending: boolean;
  failed: boolean;
};

export function initialProjectTaskComposerState(): ProjectTaskComposerState {
  return { text: "", pending: false, failed: false };
}

export function projectTaskComposerCanSubmit(
  state: ProjectTaskComposerState,
): boolean {
  return !state.pending && state.text.trim().length > 0;
}

/**
 * Begin a submit. Returns null when the composer is not submittable, which is
 * what prevents a second send while one is already in flight.
 */
export function beginProjectTaskComposerSubmit(
  state: ProjectTaskComposerState,
): { state: ProjectTaskComposerState; text: string } | null {
  if (!projectTaskComposerCanSubmit(state)) {
    return null;
  }
  return {
    state: { ...state, pending: true, failed: false },
    text: state.text.trim(),
  };
}

/** Resolve a submit: success clears the text; failure keeps it for retry. */
export function finishProjectTaskComposerSubmit(
  state: ProjectTaskComposerState,
  delivered: boolean,
): ProjectTaskComposerState {
  return delivered
    ? { text: "", pending: false, failed: false }
    : { ...state, pending: false, failed: true };
}

export function updateProjectTaskComposerText(
  state: ProjectTaskComposerState,
  text: string,
): ProjectTaskComposerState {
  return { ...state, text, failed: false };
}

/**
 * Build the plain user message body sent after a task is created.
 *
 * It is deliberately just the title and description: no prefix, no "auto"
 * marker, so it is indistinguishable from a hand-typed message.
 */
export function buildProjectTaskMessage(task: {
  title: string;
  description?: string | null;
}) {
  const title = task.title.trim();
  const description = (task.description ?? "").trim();
  return description ? `${title}\n\n${description}` : title;
}

export function createProjectTaskIdempotencyKey(
  randomUuid: () => string = defaultRandomUuid,
) {
  return `project-task-${randomUuid()}`;
}

/**
 * Deliver the "new task" user message, never throwing.
 *
 * Task and message are deliberately not one transaction: the task is already
 * persisted, so a send failure must not roll it back. Returns whether the
 * message went out so the caller can show a one-line retry.
 */
export async function deliverProjectTaskMessage(
  send: ((text: string) => Promise<void>) | undefined,
  text: string,
): Promise<{ delivered: boolean }> {
  if (!send) {
    return { delivered: false };
  }
  try {
    await send(text);
    return { delivered: true };
  } catch {
    return { delivered: false };
  }
}

/**
 * Create one task from the Thread analysis list and announce it.
 *
 * Extracted from the component so the create contract is testable without a
 * DOM: the caller supplies the already-resolved project scope, the task client
 * and the refresh/message effects. Behaviour mirrors the former task board:
 * - A missing scope or client is a visible failure, not a silent no-op.
 * - The idempotency key is generated per call, so a retried submit of the same
 *   draft reuses the caller's key only if the caller passes one; a fresh call
 *   always gets a fresh key and cannot double-create.
 * - On success the list is refetched from the server (no optimistic insert),
 *   then the plain "new task" message is delivered best-effort; a send failure
 *   never rolls the task back.
 */
export async function createProjectTask(
  input: {
    cwd: string | null;
    threadId?: string | null;
    title: string;
    description: string;
  },
  deps: {
    client:
      | {
          create: (payload: {
            cwd: string;
            title: string;
            description: string;
            idempotencyKey: string;
            threadId?: string | null;
          }) => Promise<unknown>;
        }
      | null;
    refresh: () => Promise<void>;
    sendTaskMessage?: (text: string) => Promise<void>;
    createIdempotencyKey?: () => string;
    fallbackError: string;
  },
): Promise<{ ok: true } | { ok: false; error: string }> {
  const { cwd, threadId = null, title, description } = input;
  if (!cwd) {
    return { ok: false, error: "No project selected." };
  }
  if (!deps.client) {
    return { ok: false, error: "Task storage is unavailable." };
  }
  const makeKey = deps.createIdempotencyKey ?? createProjectTaskIdempotencyKey;
  let result: ProjectTaskCreateResult;
  try {
    result = (await deps.client.create({
      cwd,
      ...(threadId ? { threadId } : {}),
      title,
      description,
      idempotencyKey: makeKey(),
    })) as ProjectTaskCreateResult;
  } catch (error) {
    // An IPC invoke can reject (handler missing, serialization failure, …)
    // instead of returning `{ok:false}`. Surface it as a visible, retryable
    // error rather than letting the caller's submit stay stuck pending.
    return {
      ok: false,
      error: error instanceof Error && error.message ? error.message : deps.fallbackError,
    };
  }
  if (!result?.ok) {
    return {
      ok: false,
      error: result?.error?.message || deps.fallbackError,
    };
  }
  // Whole-snapshot refetch: never optimistically insert a local card.
  await deps.refresh();
  // The task is already persisted; a send failure must not roll it back.
  await deliverProjectTaskMessage(
    deps.sendTaskMessage,
    buildProjectTaskMessage(result.task),
  );
  return { ok: true };
}

/**
 * Decide whether a board render should (re)load a snapshot.
 *
 * The panel re-renders on every state change, so the refresh trigger must be
 * driven by stable inputs only. Calling this with the same active/cwd pair
 * repeatedly must not request another load; a language change or a state
 * update must not either. Only a change in active/cwd (or an explicit force,
 * e.g. a live-update notification) requests a reload.
 */
export function createProjectTaskRefreshGate() {
  let lastKey: string | null = null;
  return {
    /**
     * @returns true when the caller should fetch a snapshot now.
     */
    shouldRefresh(active: boolean, cwd: string | null): boolean {
      const key = active && cwd ? `${active}:${cwd}` : null;
      if (key === lastKey) {
        return false;
      }
      lastKey = key;
      return key != null;
    },
    /** Force the next shouldRefresh for the same inputs to return true. */
    invalidate() {
      lastKey = null;
    },
  };
}

/**
 * Decide whether a completed snapshot request is still current.
 *
 * A request started for project A can resolve after the user has switched to
 * project B. Because project B's state was reset to `loading`, the snapshot's
 * per-project version can no longer tell us it is stale, so the request must
 * be validated against the cwd that is current *now*. Any mismatch (or a
 * switch to no project) discards the response.
 */
export function isProjectTaskSnapshotCurrent(
  requestCwd: string | null,
  currentCwd: string | null,
): boolean {
  return requestCwd != null && currentCwd != null && requestCwd === currentCwd;
}

function defaultRandomUuid() {
  if (typeof crypto !== "undefined" && typeof crypto.randomUUID === "function") {
    return crypto.randomUUID();
  }
  return `${Date.now()}-${Math.random().toString(16).slice(2)}`;
}
