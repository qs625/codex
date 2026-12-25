import React, {
  useCallback,
  useId,
  useLayoutEffect,
  useMemo,
  useReducer,
  useRef,
  useState,
} from "react";

import { useI18n } from "../i18n/react";
// Side-effect import: registers the `projectTasks` namespace for this module.
import "../i18n/catalogs/projectTasks";
import { projectTasksText } from "../i18n/catalogs/projectTasks";
import { MarkdownContent } from "../lib/markdown";
import {
  beginProjectTaskComposerSubmit,
  createProjectTask,
  deliverProjectTaskMessage,
  finishProjectTaskComposerSubmit,
  initialProjectTaskComposerState,
  projectTaskAgentParts,
  projectTaskCardSummary,
  projectTaskComposerCanSubmit,
  projectTaskDecisionHeadline,
  projectTaskInlineText,
  projectTaskStatusGlyph,
  projectTaskTimelineEntries,
  updateProjectTaskComposerText,
  type ProjectTaskComposerState,
} from "../lib/projectTaskBoard";
import type { ProjectTask, ProjectTaskStatus } from "../types";
import {
  resolveProjectTaskClient,
  useProjectTaskSnapshot,
} from "./useProjectTaskSnapshot";
import {
  initialProjectTaskListSelection,
  PROJECT_TASK_LIST_TABS,
  projectTaskListPage,
  projectTaskListTab,
  projectTaskStatusCounts,
  reduceProjectTaskListSelection,
} from "../lib/projectTaskList";

/**
 * One card in a status column.
 *
 * The card deliberately carries no status glyph or status word: the column it
 * sits in already states that, with the same glyph plus a count. The line that
 * used to repeat the status is now the assignee, which is the fact the column
 * header cannot show. It is rendered the same way for every status — including
 * `done` — so a finished task still says who handled it.
 */
export function ProjectTaskCard({
  task,
  onSelect,
  variant = "full",
}: {
  task: ProjectTask;
  onSelect: () => void;
  /**
   * "full" is the board card: title, assignee, description summary, decision
   * flag. "row" is the analysis list row, which is deliberately just title +
   * assignee: the detail view already carries the description and decision.
   */
  variant?: "full" | "row";
}) {
  const showDetail = variant === "full";
  const { t } = useI18n("projectTasks");
  const agent = projectTaskAgentParts(task.progress?.[0]?.author);
  const initial = agent.label
    ? Array.from(agent.label)[0]?.toUpperCase() ?? null
    : null;
  return (
    <button
      type="button"
      data-task-id={task.id}
      className={`project-task-card ${task.status}${
        showDetail ? "" : " compact"
      }`}
      onClick={onSelect}
    >
      <span className="project-task-card-actor">
        <span
          aria-hidden="true"
          className={`project-task-card-avatar${
            agent.label ? "" : " unassigned"
          }`}
        >
          {initial ?? "?"}
        </span>
        <span className="project-task-card-actor-body">
          {agent.label ? (
            <span
              className="project-task-card-actor-name"
              title={agent.path ?? undefined}
            >
              {agent.label}
            </span>
          ) : (
            <em className="project-task-card-actor-name project-task-agent-unassigned">
              {t("noAgent")}
            </em>
          )}
        </span>
      </span>
      <span className="project-task-card-title">
        {projectTaskInlineText(task.title)}
      </span>
      {showDetail && task.description ? (
        <span className="project-task-card-desc">
          {projectTaskCardSummary(task.description)}
        </span>
      ) : null}
      {showDetail && task.needsDecision ? (
        <span className="project-task-decision-flag">
          <span aria-hidden="true">⚠</span>
          {t("needsDecision")}
          {task.decisionPrompt ? (
            <span className="project-task-decision-prompt">
              {projectTaskDecisionHeadline(task.decisionPrompt)}
            </span>
          ) : null}
        </span>
      ) : null}
    </button>
  );
}

function CreateTaskForm({
  onCancel,
  onSubmit,
}: {
  onCancel: () => void;
  onSubmit: (input: {
    title: string;
    description: string;
  }) => Promise<{ ok: boolean; error?: string }>;
}) {
  const { t } = useI18n("projectTasks");
  const [title, setTitle] = useState("");
  const [description, setDescription] = useState("");
  const [pending, setPending] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const canSubmit = title.trim().length > 0 && !pending;

  return (
    <form
      className="project-task-form"
      onSubmit={async (event) => {
        event.preventDefault();
        if (!canSubmit) {
          return;
        }
        setPending(true);
        setError(null);
        const result = await onSubmit({ title: title.trim(), description });
        setPending(false);
        if (result.ok) {
          onCancel();
        } else {
          setError(result.error ?? t("createFailed", { error: "" }));
        }
      }}
    >
      <label className="project-task-field">
        <span>{t("createTitle")}</span>
        <input
          type="text"
          value={title}
          disabled={pending}
          placeholder={t("createTitlePlaceholder")}
          onChange={(event) => setTitle(event.target.value)}
        />
      </label>
      <label className="project-task-field">
        <span>{t("createDescription")}</span>
        <textarea
          value={description}
          disabled={pending}
          placeholder={t("createDescriptionPlaceholder")}
          rows={3}
          onChange={(event) => setDescription(event.target.value)}
        />
      </label>
      {error ? (
        <p className="project-task-form-error" role="status">
          {error}
        </p>
      ) : null}
      <div className="project-task-form-actions">
        <button type="button" className="project-task-link" onClick={onCancel}>
          {t("createCancel")}
        </button>
        <button type="submit" className="project-task-action" disabled={!canSubmit}>
          {pending ? t("createSubmitting") : t("createSubmit")}
        </button>
      </div>
    </form>
  );
}

export function TaskDetail({
  task,
  onBack,
  onSendTaskMessage,
}: {
  task: ProjectTask;
  onBack: () => void;
  onSendTaskMessage?: (text: string) => Promise<void>;
}) {
  const { t } = useI18n("projectTasks");
  const [composer, setComposer] = useState<ProjectTaskComposerState>(
    initialProjectTaskComposerState,
  );
  // Guards against a second submit that fires before React commits the
  // pending state (e.g. a fast double Enter), independent of render timing.
  const submittingRef = useRef(false);
  const canSubmit = projectTaskComposerCanSubmit(composer);

  const submit = useCallback(async () => {
    if (submittingRef.current) {
      return;
    }
    const begun = beginProjectTaskComposerSubmit(composer);
    if (!begun) {
      return;
    }
    submittingRef.current = true;
    setComposer(begun.state);
    let delivered = false;
    try {
      // `deliverProjectTaskMessage` never throws today, but treat an
      // unexpected throw as a failed send so the text is kept for retry.
      ({ delivered } = await deliverProjectTaskMessage(
        onSendTaskMessage,
        begun.text,
      ));
    } finally {
      // Success clears the box; failure keeps the exact text plus a one-line
      // status so the user can retry without retyping.
      setComposer((current) =>
        finishProjectTaskComposerSubmit(current, delivered),
      );
      // Always release the guard so the composer can never wedge in "pending".
      submittingRef.current = false;
    }
  }, [composer, onSendTaskMessage]);

  const agent = projectTaskAgentParts(task.progress?.[0]?.author);
  const timeline = projectTaskTimelineEntries(task);

  return (
    <div className="project-task-detail">
      <button type="button" className="project-task-link" onClick={onBack}>
        ← {t("backToTasks")}
      </button>
      <div className="project-task-detail-head">
        <span className={`project-task-status ${task.status}`}>
          <span aria-hidden="true" className="project-task-status-glyph">
            {projectTaskStatusGlyph(task.status)}
          </span>
          {t(
            task.status === "todo"
              ? "columnTodo"
              : task.status === "doing"
                ? "columnDoing"
                : "columnDone",
          )}
        </span>
        <h3>
          <MarkdownContent restrictImagesToAltText inline text={task.title} />
        </h3>
        <span className="project-task-current-agent">
          {t("currentAgent")}:{" "}
          {agent.label ? (
            agent.label
          ) : (
            <em className="project-task-agent-unassigned">{t("noAgent")}</em>
          )}
        </span>
        {agent.path ? (
          <span className="project-task-agent-path">{agent.path}</span>
        ) : null}
      </div>
      <section>
        <h4>{t("description")}</h4>
        {task.description ? (
          <TaskDescription text={task.description} />
        ) : (
          <p>{t("noDescription")}</p>
        )}
      </section>
      {task.needsDecision ? (
        <section className="project-task-decision-block" role="status">
          <h4>
            <span aria-hidden="true">⚠ </span>
            {t("needsDecision")}
          </h4>
          <p>{task.decisionPrompt}</p>
        </section>
      ) : null}
      <section>
        <h4>{t("currentProgress")}</h4>
        {timeline.length === 0 ? (
          <p className="project-task-timeline-empty">
            {t("noProgress")}
          </p>
        ) : (
          <ol className="project-task-timeline">
            {timeline.map((entry, index) => {
              const entryAgent = projectTaskAgentParts(entry.author);
              return (
                <li key={entry.seq}>
                  <span
                    aria-hidden="true"
                    className={`project-task-timeline-node${
                      index === 0 ? " latest" : ""
                    }`}
                  />
                  <div className="project-task-timeline-body">
                    <span className="project-task-timeline-text">
                      {entry.text}
                    </span>
                    <span className="project-task-timeline-meta">
                      {entryAgent.label ? (
                        <span className="project-task-timeline-actor">
                          {entryAgent.label}
                        </span>
                      ) : (
                        <span className="project-task-timeline-actor project-task-agent-unassigned">
                          {t("noAgent")}
                        </span>
                      )}
                      <time>{formatTimestamp(entry.at)}</time>
                    </span>
                  </div>
                </li>
              );
            })}
          </ol>
        )}
      </section>
      <section className="project-task-meta">
        <h4>{t("metadata")}</h4>
        <p>
          {t("created")}: {formatTimestamp(task.createdAt)}
        </p>
        <p>
          {t("updated")}: {formatTimestamp(task.updatedAt)}
        </p>
      </section>
      <form
        className="project-task-composer"
        onSubmit={(event) => {
          event.preventDefault();
          void submit();
        }}
      >
        <label className="project-task-field">
          <span>{t("messageLabel")}</span>
          <textarea
            value={composer.text}
            rows={2}
            disabled={composer.pending}
            placeholder={t("messagePlaceholder")}
            onChange={(event) => {
              const value = event.target.value;
              setComposer((current) =>
                updateProjectTaskComposerText(current, value),
              );
            }}
            onKeyDown={(event) => {
              // Enter confirms an IME candidate mid-composition; never treat
              // that as a send, matching the main composer's convention.
              if (event.nativeEvent.isComposing) {
                return;
              }
              // Enter sends; Shift+Enter inserts a newline.
              if (event.key === "Enter" && !event.shiftKey) {
                event.preventDefault();
                void submit();
              }
            }}
          />
        </label>
        <div className="project-task-composer-actions">
          <button
            type="submit"
            className="project-task-action"
            disabled={!canSubmit}
          >
            {composer.pending ? t("messageSending") : t("messageSend")}
          </button>
        </div>
        {composer.failed ? (
          <p className="project-task-form-error" role="status">
            {t("messageSendFailed")}
          </p>
        ) : null}
      </form>
    </div>
  );
}

function formatTimestamp(value: number) {
  if (!Number.isFinite(value) || value <= 0) {
    return "";
  }
  try {
    return new Date(value).toLocaleString();
  } catch {
    return "";
  }
}

// Rendered height at which a long description collapses. Matches the design's
// 210px fold: only the visible height is clipped, never the DOM, so assistive
// technology still reads the whole text while collapsed.
const TASK_DESCRIPTION_FOLD_PX = 210;

function TaskDescription({ text }: { text: string }) {
  const { t } = useI18n("projectTasks");
  const bodyRef = useRef<HTMLDivElement | null>(null);
  const bodyId = useId();
  const [overflowing, setOverflowing] = useState(false);
  const [expanded, setExpanded] = useState(false);

  useLayoutEffect(() => {
    const node = bodyRef.current;
    if (!node) {
      return;
    }
    const measure = () => {
      setOverflowing(node.scrollHeight > TASK_DESCRIPTION_FOLD_PX + 1);
    };
    measure();
    if (typeof ResizeObserver === "undefined") {
      return;
    }
    const observer = new ResizeObserver(measure);
    observer.observe(node);
    return () => observer.disconnect();
  }, [text]);

  const collapsed = overflowing && !expanded;

  return (
    <div className="project-task-description">
      <div
        id={bodyId}
        ref={bodyRef}
        className={`project-task-description-body${collapsed ? " collapsed" : ""}`}
      >
        <MarkdownContent restrictImagesToAltText text={text} />
      </div>
      {collapsed ? (
        <button
          type="button"
          className="project-task-link project-task-expand"
          aria-expanded={false}
          aria-controls={bodyId}
          onClick={() => setExpanded(true)}
        >
          {t("expandFullText")}
        </button>
      ) : null}
    </div>
  );
}

/**
 * Pure view for the task list inside Thread analysis.
 *
 * Split from the container so the tab/count/hide rules can be asserted from
 * static markup: the container only owns the snapshot and the selected ids.
 * When `tab` is null (every status empty) it still renders the section header
 * so the create entry stays reachable, and shows the empty-project copy.
 */
export function ProjectTaskListView({
  tasks,
  tab,
  selectedTaskId,
  onSelectTab,
  onSelectTask,
  onBack,
  onSendTaskMessage,
  page,
  onSelectPage,
  headerActions,
  belowHeader,
}: {
  tasks: ProjectTask[];
  tab: ProjectTaskStatus | null;
  selectedTaskId: string | null;
  onSelectTab: (status: ProjectTaskStatus) => void;
  onSelectTask: (id: string) => void;
  onBack: () => void;
  onSendTaskMessage?: (text: string) => Promise<void>;
  page: number;
  onSelectPage: (page: number) => void;
  /** Rendered at the right of the section header (create + refresh controls). */
  headerActions?: React.ReactNode;
  /** Rendered inside the card, directly under the header (the create form). */
  belowHeader?: React.ReactNode;
}) {
  const { t } = useI18n("projectTasks");
  const counts = projectTaskStatusCounts(tasks);
  const selectedTask =
    selectedTaskId != null
      ? tasks.find((task) => task.id === selectedTaskId) ?? null
      : null;

  const panelId = "project-task-list-panel";
  const header = (
    <div className="context-section-header">
      <h3 className="analysis-section-title">{t("listTitle")}</h3>
      {headerActions ? (
        <div className="project-task-list-header-actions">{headerActions}</div>
      ) : null}
    </div>
  );

  // A selected task always has a status, so its detail is reachable even when
  // the remembered tab was cleared by a data change.
  if (selectedTask) {
    return (
      <section
        className="context-section-card project-task-list-card"
        aria-label={t("listTitle")}
      >
        {header}
        {belowHeader}
        <TaskDetail
          task={selectedTask}
          onBack={onBack}
          onSendTaskMessage={onSendTaskMessage}
        />
      </section>
    );
  }

  // No status has a task: keep the section (and its create entry) visible so a
  // project with zero tasks can still create its first one.
  if (!tab) {
    return (
      <section
        className="context-section-card project-task-list-card"
        aria-label={t("listTitle")}
      >
        {header}
        {belowHeader}
        <p className="project-task-list-empty">{t("emptyTitle")}</p>
      </section>
    );
  }

  // `tab` comes from resolve/clamp, which only ever returns a status that has
  // at least one task, so this list is never empty here.
  const visibleTasks = tasks.filter((task) => task.status === tab);
  const { page: currentPage, pageCount, items } = projectTaskListPage(
    visibleTasks,
    page,
  );

  return (
    <section
      className="context-section-card project-task-list-card"
      aria-label={t("listTitle")}
    >
      {header}
      {belowHeader}
      <div
        className="project-task-list-tabs"
        role="tablist"
        aria-label={t("listTitle")}
      >
        {PROJECT_TASK_LIST_TABS.map((entry) => (
          <button
            key={entry.status}
            type="button"
            role="tab"
            id={`project-task-tab-${entry.status}`}
            aria-selected={entry.status === tab}
            aria-controls={panelId}
            className={`project-task-list-tab ${entry.status}${
              entry.status === tab ? " selected" : ""
            }`}
            onClick={() => onSelectTab(entry.status)}
          >
            <span className="project-task-list-tab-label">
              {t(entry.titleKey)}
            </span>
            <span className="project-task-list-tab-count">
              {counts[entry.status]}
            </span>
          </button>
        ))}
      </div>
      <div
        id={panelId}
        className="project-task-list"
        role="tabpanel"
        aria-labelledby={`project-task-tab-${tab}`}
      >
        {items.map((task) => (
          <ProjectTaskCard
            key={task.id}
            task={task}
            variant="row"
            onSelect={() => onSelectTask(task.id)}
          />
        ))}
      </div>
      {pageCount > 1 ? (
        <div className="project-task-list-pager">
          <button
            type="button"
            className="project-task-pager-button"
            disabled={currentPage <= 1}
            onClick={() => onSelectPage(currentPage - 1)}
          >
            {t("previousPage")}
          </button>
          <span className="project-task-pager-indicator">
            {t("pageIndicator", {
              page: currentPage,
              total: pageCount,
            })}
          </span>
          <button
            type="button"
            className="project-task-pager-button"
            disabled={currentPage >= pageCount}
            onClick={() => onSelectPage(currentPage + 1)}
          >
            {t("nextPage")}
          </button>
        </div>
      ) : null}
    </section>
  );
}

/**
 * The task list shown inside Thread analysis.
 *
 * Reads the same snapshot as the (removed) task board did, then hands it to the
 * pure view. The section hides itself only while loading; a project with zero
 * tasks still renders its header so the create entry is reachable.
 */
export function ProjectTaskListSection({
  cwd,
  threadId = null,
  isRootThread = true,
  active,
  onSendTaskMessage,
  cloud = false,
}: {
  /** Resolved project scope; null for chat threads. */
  cwd: string | null;
  /** Thread whose tasks are shown; only its own tasks are listed. */
  threadId?: string | null;
  /** True when this is the project root thread (also sees pre-scope history). */
  isRootThread?: boolean;
  active: boolean;
  onSendTaskMessage?: (text: string) => Promise<void>;
  /** True for cloud threads: the board is read from the control service. */
  cloud?: boolean;
}) {
  const { state, syncError, refresh } = useProjectTaskSnapshot({
    cwd,
    threadId,
    isRootThread,
    active,
    cloud,
  });
  const [selection, dispatch] = useReducer(
    reduceProjectTaskListSelection,
    initialProjectTaskListSelection,
  );
  const [createOpen, setCreateOpen] = useState(false);
  const tasks = state.status === "loading" ? [] : state.tasks;
  // A remembered tab can go empty when the data moves (the last in-progress
  // task is completed). Fall back instead of rendering an empty pane the user
  // has no obvious way to leave.
  const tab = useMemo(
    () => projectTaskListTab(tasks, selection.tab),
    [tasks, selection.tab],
  );

  // Leaving the project (or switching to another thread of the same project,
  // which shows a different task set) closes any open detail view and create
  // form, forgets the tab and returns to the first page.
  useLayoutEffect(() => {
    dispatch({ type: "reset" });
    setCreateOpen(false);
  }, [cwd, threadId]);

  const handleCreateTask = useCallback(
    async (input: { title: string; description: string }) => {
      const result = await createProjectTask(
        {
          cwd,
          threadId,
          title: input.title,
          description: input.description,
        },
        {
          client: resolveProjectTaskClient(cloud),
          refresh,
          sendTaskMessage: onSendTaskMessage,
          fallbackError: projectTasksText()("createFailed", { error: "" }),
        },
      );
      if (result.ok) {
        setCreateOpen(false);
        return { ok: true as const };
      }
      return { ok: false as const, error: result.error };
    },
    [cloud, cwd, onSendTaskMessage, refresh, threadId],
  );

  // Chat threads (no project) hide the whole section: there is no create entry
  // to offer. While loading, keep the header + create entry visible (with a
  // loading row instead of a flickering skeleton) so a failed or slow first
  // sync cannot hide the only way to create a task; a sync error is shown by
  // the existing warning note.
  if (!cwd) {
    return null;
  }

  const headerActions = (
    <>
      <button
        type="button"
        className="project-task-link"
        onClick={() => void refresh()}
      >
        {projectTasksText()("syncRetry")}
      </button>
      <button
        type="button"
        className="project-task-action project-task-list-new-task"
        aria-label={projectTasksText()("newTask")}
        onClick={() => setCreateOpen((open) => !open)}
      >
        {projectTasksText()("newTask")}
      </button>
    </>
  );

  if (state.status === "loading") {
    return (
      <div className="project-task-list-section">
        {syncError ? (
          <div className="project-task-note project-task-note-warn" role="status">
            <span>{syncError}</span>
          </div>
        ) : null}
        <section
          className="context-section-card project-task-list-card"
          aria-label={projectTasksText()("listTitle")}
        >
          <div className="context-section-header">
            <h3 className="analysis-section-title">
              {projectTasksText()("listTitle")}
            </h3>
            <div className="project-task-list-header-actions">{headerActions}</div>
          </div>
          <p className="project-task-list-empty">
            {projectTasksText()("loading")}
          </p>
        </section>
      </div>
    );
  }

  return (
    <div className="project-task-list-section">
      {syncError ? (
        <div className="project-task-note project-task-note-warn" role="status">
          <span>{syncError}</span>
        </div>
      ) : null}
      <ProjectTaskListView
        tasks={tasks}
        tab={tab}
        selectedTaskId={selection.taskId}
        onSelectTab={(status) => dispatch({ type: "select-tab", tab: status })}
        onSelectTask={(taskId) => dispatch({ type: "select-task", taskId })}
        onBack={() => dispatch({ type: "back" })}
        onSendTaskMessage={onSendTaskMessage}
        page={selection.page}
        onSelectPage={(page) => dispatch({ type: "select-page", page })}
        headerActions={headerActions}
        belowHeader={
          createOpen ? (
            <CreateTaskForm
              onCancel={() => setCreateOpen(false)}
              onSubmit={handleCreateTask}
            />
          ) : null
        }
      />
    </div>
  );
}
