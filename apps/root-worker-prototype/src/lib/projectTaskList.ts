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
