import type { ProjectTask, ProjectTaskStatus } from "../types";

/**
 * Tab order for the task list. Same order as the board's columns, so the two
 * views never disagree about which status comes first.
 */
export const PROJECT_TASK_LIST_TABS: Array<{
  status: ProjectTaskStatus;
  titleKey: "columnTodo" | "columnDoing" | "columnDone";
}> = [
  { status: "todo", titleKey: "columnTodo" },
  { status: "doing", titleKey: "columnDoing" },
  { status: "done", titleKey: "columnDone" },
];

export function projectTaskStatusCounts(
  tasks: ProjectTask[],
): Record<ProjectTaskStatus, number> {
  const counts: Record<ProjectTaskStatus, number> = {
    todo: 0,
    doing: 0,
    done: 0,
  };
  for (const task of tasks) {
    counts[task.status] += 1;
  }
  return counts;
}

/**
 * Which tab the list opens on.
 *
 * "In progress" is the interesting status — it is what the user came to check —
 * so it wins whenever it has tasks. Otherwise fall back to the first non-empty
 * tab in display order. Returns null when every tab is empty, which is the
 * signal to hide the whole section instead of showing three empty panes.
 */
export function resolveProjectTaskTab(tasks: ProjectTask[]): ProjectTaskStatus | null {
  const counts = projectTaskStatusCounts(tasks);
  if (counts.doing > 0) {
    return "doing";
  }
  const firstNonEmpty = PROJECT_TASK_LIST_TABS.find(
    (tab) => counts[tab.status] > 0,
  );
  return firstNonEmpty ? firstNonEmpty.status : null;
}

/**
 * The tab the list shows for a given remembered selection.
 *
 * One place so the container has no inline fallback logic of its own: a
 * remembered tab that still has tasks wins, otherwise the default resolution
 * applies. Returns null only when every status is empty.
 */
export function projectTaskListTab(
  tasks: ProjectTask[],
  requested: ProjectTaskStatus | null,
): ProjectTaskStatus | null {
  return requested
    ? clampProjectTaskTab(tasks, requested)
    : resolveProjectTaskTab(tasks);
}

/**
 * The tab to actually show for a requested one.
 *
 * Data can move under a selected tab: the last in-progress task gets completed
 * and the "In progress" pane would go blank while other statuses still have
 * work. Fall back to the default resolution instead of showing an empty pane
 * the user cannot leave without guessing.
 */
export function clampProjectTaskTab(
  tasks: ProjectTask[],
  requested: ProjectTaskStatus,
): ProjectTaskStatus | null {
  const counts = projectTaskStatusCounts(tasks);
  return counts[requested] > 0 ? requested : resolveProjectTaskTab(tasks);
}

/** Rows per page in the analysis list. */
export const PROJECT_TASK_LIST_PAGE_SIZE = 5;

export type ProjectTaskListPage = {
  /** 1-based page number, already clamped into range. */
  page: number;
  pageCount: number;
  /** The slice of tasks shown on this page. */
  items: ProjectTask[];
};

/**
 * Paginate one status's tasks.
 *
 * The page is clamped rather than trusted: data moves under the user (a task
 * gets completed while page 3 is open), and an unclamped page would leave a
 * blank pane with no way back. With zero tasks there is still one page, so the
 * pager never reports "0 / 0".
 */
export function projectTaskListPage(
  tasks: ProjectTask[],
  requestedPage: number,
  pageSize: number = PROJECT_TASK_LIST_PAGE_SIZE,
): ProjectTaskListPage {
  const pageCount = Math.max(1, Math.ceil(tasks.length / pageSize));
  const page = Math.min(Math.max(1, Math.trunc(requestedPage) || 1), pageCount);
  const start = (page - 1) * pageSize;
  return { page, pageCount, items: tasks.slice(start, start + pageSize) };
}

/**
 * Selection state for the analysis list.
 *
 * Kept as a pure reducer so the rules that are easy to get wrong — a tab change
 * resets paging, leaving the project forgets both — are asserted as behaviour
 * instead of by grepping the component.
 */
export type ProjectTaskListSelection = {
  tab: ProjectTaskStatus | null;
  page: number;
  taskId: string | null;
};

export const initialProjectTaskListSelection: ProjectTaskListSelection = {
  tab: null,
  page: 1,
  taskId: null,
};

export type ProjectTaskListAction =
  | { type: "select-tab"; tab: ProjectTaskStatus }
  | { type: "select-page"; page: number }
  | { type: "select-task"; taskId: string }
  | { type: "back" }
  | { type: "reset" };

export function reduceProjectTaskListSelection(
  state: ProjectTaskListSelection,
  action: ProjectTaskListAction,
): ProjectTaskListSelection {
  switch (action.type) {
    case "select-tab":
      // Page 3 of one status says nothing about page 3 of another.
      return { ...state, tab: action.tab, page: 1 };
    case "select-page":
      return { ...state, page: action.page };
    case "select-task":
      return { ...state, taskId: action.taskId };
    case "back":
      return { ...state, taskId: null };
    case "reset":
      return initialProjectTaskListSelection;
  }
}
