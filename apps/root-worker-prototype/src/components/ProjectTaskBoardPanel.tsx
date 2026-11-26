import React, {
  useCallback,
  useEffect,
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
import { MarkdownContent } from "../lib/markdown";
import {
  buildProjectTaskColumns,
  buildProjectTaskMessage,
  beginProjectTaskComposerSubmit,
  createProjectTaskIdempotencyKey,
  deliverProjectTaskMessage,
  finishProjectTaskComposerSubmit,
  initialProjectTaskComposerState,
  projectTaskAgentParts,
  projectTaskBadgeCount,
  projectTaskCardSummary,
  projectTaskComposerCanSubmit,
  projectTaskDecisionHeadline,
  projectTaskInlineText,
  projectTaskStatusGlyph,
  projectTaskTimelineEntries,
  projectTaskTotal,
  updateProjectTaskComposerText,
  type ProjectTaskBoardState,
  type ProjectTaskComposerState,
} from "../lib/projectTaskBoard";
import type { ProjectTask, ProjectTaskStatus } from "../types";
import {
  getProjectTaskClient,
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

type ProjectTaskBoardPanelProps = {
  cwd: string | null;
  /** Whether this panel is the active right-panel view. */
  active: boolean;
  onRequestCreate: () => void;
  createFormOpen: boolean;
  onCloseCreate: () => void;
  onTaskCreated: (task: ProjectTask) => void;
  /** Reports the current task total so the rail badge can stay in sync. */
  onTaskCountChange: (count: number) => void;
  /**
   * Sends the plain user message that announces a new task. Rejects on
   * failure; the panel keeps the task and offers a one-line retry.
   */
  onSendTaskMessage?: (text: string) => Promise<void>;
  /** Registers a refresh callback so the panel can be reloaded externally. */
  onRegisterRefresh?: (refresh: () => void) => void;
};

export function ProjectTaskBoardPanel({
  cwd,
  active,
  onRequestCreate,
  createFormOpen,
  onCloseCreate,
  onTaskCreated,
  onTaskCountChange,
  onSendTaskMessage,
  onRegisterRefresh,
}: ProjectTaskBoardPanelProps) {
  const { t } = useI18n("projectTasks");
  const [selectedTaskId, setSelectedTaskId] = useState<string | null>(null);
  const { state, hasProject, syncError, refresh } = useProjectTaskSnapshot({
    cwd,
    active,
  });
  // Holds the message body that failed to send, so retry re-sends the same
  // text without re-creating the task.
  const [undeliveredMessage, setUndeliveredMessage] = useState<string | null>(
    null,
  );
  const boardScrollRef = useRef(0);

  // A detail view is scoped to one project; leaving the project closes it.
  useLayoutEffect(() => {
    setSelectedTaskId(null);
  }, [cwd]);

  useEffect(() => {
    onRegisterRefresh?.(() => {
      void refresh();
    });
  }, [onRegisterRefresh, refresh]);

  const taskCount = state.status === "loading" ? 0 : projectTaskTotal(state.tasks);
  useLayoutEffect(() => {
    onTaskCountChange(taskCount);
  }, [onTaskCountChange, taskCount]);

  const columns = useMemo(
    () => (state.status === "loading" ? [] : buildProjectTaskColumns(state.tasks)),
    [state],
  );
  const selectedTask =
    selectedTaskId && state.status !== "loading"
      ? state.tasks.find((task) => task.id === selectedTaskId) ?? null
      : null;

  const handleCreateTask = useCallback(
    async (input: { title: string; description: string }) => {
      if (!cwd) {
        return { ok: false as const, error: "No project selected." };
      }
      const client = getProjectTaskClient();
      if (!client) {
        return { ok: false as const, error: "Task storage is unavailable." };
      }
      const result = (await client.create({
        cwd,
        title: input.title,
        description: input.description,
        idempotencyKey: createProjectTaskIdempotencyKey(),
      })) as
        | { ok: true; task: ProjectTask }
        | { ok: false; error: { message: string } };
      if (!result?.ok) {
        return {
          ok: false as const,
          error: result?.error?.message ?? t("createFailed", { error: "" }),
        };
      }
      // Whole-snapshot refetch: never optimistically insert a local card.
      await refresh();
      onTaskCreated(result.task);
      const text = buildProjectTaskMessage(result.task);
      setUndeliveredMessage(null);
      // The task is already persisted. A send failure (including "no sender
      // available") never rolls it back; it only surfaces a one-line retry.
      const { delivered } = await deliverProjectTaskMessage(
        onSendTaskMessage,
        text,
      );
      if (!delivered) {
        setUndeliveredMessage(text);
      }
      return { ok: true as const };
    },
    [cwd, onSendTaskMessage, onTaskCreated, refresh, t],
  );

  return (
    <div className="skills-panel project-task-panel">
      <header className="panel-content-header project-task-header">
        <div className="panel-content-copy">
          <h2>{t("title")}</h2>
          <span className="project-task-scope" title={cwd ?? undefined}>
            {cwd ?? t("scope")}
          </span>
        </div>
        <div className="project-task-header-actions">
          <button
            type="button"
            className="project-task-action project-task-new-task"
            // A chat thread has no project, so create would fail with
            // "No project selected." Hide the dead control instead of
            // letting it open a form that can never submit.
            disabled={!hasProject}
            aria-label={t("newTask")}
            onClick={onRequestCreate}
          >
            <span aria-hidden="true" className="project-task-new-task-icon">
              +
            </span>
            <span className="project-task-new-task-label">{t("newTask")}</span>
          </button>
        </div>
      </header>

      {undeliveredMessage ? (
        <div className="project-task-note project-task-note-warn" role="status">
          <span>{t("messageFailed")}</span>
          <button
            type="button"
            className="project-task-link"
            // Without a sender the retry cannot succeed, so disable it rather
            // than offer a button that silently does nothing.
            disabled={!onSendTaskMessage}
            onClick={async () => {
              if (!onSendTaskMessage || !undeliveredMessage) {
                return;
              }
              const { delivered } = await deliverProjectTaskMessage(
                onSendTaskMessage,
                undeliveredMessage,
              );
              if (delivered) {
                setUndeliveredMessage(null);
              }
            }}
          >
            {t("retry")}
          </button>
        </div>
      ) : null}
      {syncError ? (
        <div className="project-task-note project-task-note-warn" role="status">
          <span>{syncError}</span>
          <button type="button" className="project-task-link" onClick={() => void refresh()}>
            {t("syncRetry")}
          </button>
        </div>
      ) : null}

      {/* A chat thread has no project, so a form opened in a project thread
          must not survive the switch and offer a submit that can only fail. */}
      {createFormOpen && hasProject ? (
        <CreateTaskForm
          onCancel={onCloseCreate}
          onSubmit={handleCreateTask}
        />
      ) : null}

      {!hasProject ? (
        <div className="project-task-empty">
          <h3>{t("noProjectTitle")}</h3>
        </div>
      ) : state.status === "loading" ? (
        <div className="project-task-empty">{t("loading")}</div>
      ) : selectedTask ? (
        <TaskDetail
          task={selectedTask}
          onBack={() => setSelectedTaskId(null)}
          onSendTaskMessage={onSendTaskMessage}
        />
      ) : state.status === "ready" ? (
        <div
          className="project-task-board"
          ref={(node) => {
            if (node) {
              node.scrollLeft = boardScrollRef.current;
            }
          }}
          onScroll={(event) => {
            boardScrollRef.current = event.currentTarget.scrollLeft;
          }}
        >
          {columns.map((column) => (
            <section
              key={column.status}
              className={`project-task-column ${column.status}`}
            >
              <header className="project-task-column-header">
                <span className="project-task-column-label">
                  <span aria-hidden="true" className="project-task-status-glyph">
                    {projectTaskStatusGlyph(column.status)}
                  </span>
                  {t(column.titleKey)}
                </span>
                <span className="project-task-column-count">
                  {column.tasks.length}
                </span>
              </header>
              <div className="project-task-column-body">
                {column.tasks.length === 0 ? (
                  <p className="project-task-column-empty">
                    {t("columnEmpty")}
                  </p>
                ) : (
                  column.tasks.map((task) => {
                    return (
                      <ProjectTaskCard
                        key={task.id}
                        task={task}
                        onSelect={() => {
                          boardScrollRef.current =
                            boardScrollRef.current ?? 0;
                          setSelectedTaskId(task.id);
                        }}
                      />
                    );
                  })
                )}
              </div>
            </section>
          ))}
        </div>
      ) : (
        <div className="project-task-empty">
          <h3>
            {state.status === "uninitialized"
              ? t("uninitializedTitle")
              : t("emptyTitle")}
          </h3>
        </div>
      )}
    </div>
  );
}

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

export function projectTaskMessageForCreate(task: ProjectTask) {
  return buildProjectTaskMessage(task);
}

export function projectTaskRailBadge(state: ProjectTaskBoardState) {
  return projectTaskBadgeCount(state);
}

/**
 * Pure view for the task list inside Thread analysis.
 *
 * Split from the container so the tab/count/hide rules can be asserted from
 * static markup: the container only owns the snapshot and the selected ids.
 * Renders nothing when `tab` is null (the caller's signal that every status is
 * empty), so an empty analysis panel never carries a dead block.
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
}) {
  const { t } = useI18n("projectTasks");
  const counts = projectTaskStatusCounts(tasks);
  const selectedTask =
    selectedTaskId != null
      ? tasks.find((task) => task.id === selectedTaskId) ?? null
      : null;

  if (!tab) {
    return null;
  }

  const panelId = "project-task-list-panel";

  if (selectedTask) {
    return (
      <section
        className="context-section-card project-task-list-card"
        aria-label={t("listTitle")}
      >
        <TaskDetail
          task={selectedTask}
          onBack={onBack}
          onSendTaskMessage={onSendTaskMessage}
        />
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
      <div className="context-section-header">
        <h3 className="analysis-section-title">{t("listTitle")}</h3>
      </div>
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
 * Reads the same snapshot as the task board, then hands it to the pure view.
 * The section hides itself while loading and when the project has no tasks at
 * all, so the analysis panel does not flicker or show three empty panes.
 */
export function ProjectTaskListSection({
  cwd,
  active,
  onSendTaskMessage,
}: {
  /** Resolved project scope; null for chat threads. */
  cwd: string | null;
  active: boolean;
  onSendTaskMessage?: (text: string) => Promise<void>;
}) {
  const { state } = useProjectTaskSnapshot({ cwd, active });
  const [selection, dispatch] = useReducer(
    reduceProjectTaskListSelection,
    initialProjectTaskListSelection,
  );
  const tasks = state.status === "loading" ? [] : state.tasks;
  // A remembered tab can go empty when the data moves (the last in-progress
  // task is completed). Fall back instead of rendering an empty pane the user
  // has no obvious way to leave.
  const tab = useMemo(
    () => projectTaskListTab(tasks, selection.tab),
    [tasks, selection.tab],
  );

  // Leaving the project closes any open detail view, forgets the tab and
  // returns to the first page.
  useLayoutEffect(() => {
    dispatch({ type: "reset" });
  }, [cwd]);

  if (state.status === "loading") {
    return null;
  }

  return (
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
    />
  );
}
