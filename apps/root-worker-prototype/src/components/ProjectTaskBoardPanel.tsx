import React, {
  useCallback,
  useEffect,
  useId,
  useLayoutEffect,
  useMemo,
  useRef,
  useState,
} from "react";

import { useI18n } from "../i18n/react";
// Side-effect import: registers the `projectTasks` namespace. It must stay a
// bare import so a bundler cannot elide it when no value from it is used here.
import { projectTasksText } from "../i18n/catalogs/projectTasks";
import { MarkdownContent } from "../lib/markdown";
import {
  buildProjectTaskColumns,
  buildProjectTaskMessage,
  beginProjectTaskComposerSubmit,
  createProjectTaskIdempotencyKey,
  createProjectTaskRefreshGate,
  deliverProjectTaskMessage,
  finishProjectTaskComposerSubmit,
  initialProjectTaskComposerState,
  isProjectTaskSnapshotCurrent,
  projectTaskAgentParts,
  projectTaskBadgeCount,
  projectTaskBoardStateFromSnapshot,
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
import type { ProjectTask } from "../types";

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

type SnapshotClient = {
  snapshot: (payload: { cwd: string }) => Promise<unknown>;
  create: (payload: {
    cwd: string;
    title: string;
    description: string;
    idempotencyKey: string;
  }) => Promise<unknown>;
};

function getSnapshotClient(): SnapshotClient | null {
  const api = (window as unknown as {
    codexDesktop?: Partial<SnapshotClient>;
  }).codexDesktop;
  if (
    !api ||
    typeof api.snapshot !== "function" ||
    typeof api.create !== "function"
  ) {
    return null;
  }
  return api as SnapshotClient;
}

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
  const [state, setState] = useState<ProjectTaskBoardState>({
    status: "loading",
  });
  // A chat thread has no project cwd; that is a distinct state from loading.
  const [hasProject, setHasProject] = useState(Boolean(cwd));
  const [selectedTaskId, setSelectedTaskId] = useState<string | null>(null);
  const [syncError, setSyncError] = useState<string | null>(null);
  // Holds the message body that failed to send, so retry re-sends the same
  // text without re-creating the task.
  const [undeliveredMessage, setUndeliveredMessage] = useState<string | null>(
    null,
  );
  const boardScrollRef = useRef(0);
  // Guards the refresh trigger against re-render storms (see the gate's docs).
  const refreshGateRef = useRef(createProjectTaskRefreshGate());
  // Tracks which project the current `state` belongs to, so switching projects
  // resets instead of briefly showing the previous project's tasks.
  const loadedProjectRef = useRef<string | null>(null);
  // The cwd currently in view, readable from an async callback after await.
  const currentCwdRef = useRef<string | null>(cwd);
  // Sync after commit, not during render: a discarded render must not leave a
  // stale "current" cwd that would let an old response through.
  useLayoutEffect(() => {
    currentCwdRef.current = cwd;
  }, [cwd]);

  // `useI18n` returns a fresh `t` on every render, so it must not appear in a
  // dependency array or refresh would loop. Read the translator inside the
  // callback instead; the language change is handled by the effect below.
  const refresh = useCallback(async () => {
    const requestCwd = cwd;
    if (!requestCwd) {
      return;
    }
    const client = getSnapshotClient();
    if (!client) {
      return;
    }
    try {
      const result = (await client.snapshot({ cwd: requestCwd })) as Parameters<
        typeof projectTaskBoardStateFromSnapshot
      >[0];
      // Drop a response that arrived after the user switched projects: the
      // state has been reset, so the per-project version cannot catch this.
      if (!isProjectTaskSnapshotCurrent(requestCwd, currentCwdRef.current)) {
        return;
      }
      setState((previous) => projectTaskBoardStateFromSnapshot(result, previous));
      if (result?.ok === true) {
        setSyncError(null);
      } else {
        setSyncError(
          result?.error?.message ?? projectTasksText()("syncFailed"),
        );
      }
    } catch (error) {
      if (!isProjectTaskSnapshotCurrent(requestCwd, currentCwdRef.current)) {
        return;
      }
      setSyncError(
        error instanceof Error ? error.message : projectTasksText()("syncFailed"),
      );
    }
  }, [cwd]);

  // Refresh when the board becomes active or the project changes. The gate
  // makes this idempotent per (active, cwd) so a re-render (including a new
  // translator identity) cannot start an IPC loop.
  // Layout effect, not passive: resetting before paint avoids one frame of the
  // previous project's tasks when switching to a chat thread.
  useLayoutEffect(() => {
    // Local state reset is separate from fetching: when the thread has no
    // project (chat thread), clear the previous project's tasks unconditionally
    // and never call the gate/IPC.
    if (!cwd) {
      setHasProject(false);
      setSelectedTaskId(null);
      setSyncError(null);
      setState({ status: "loading" });
      loadedProjectRef.current = null;
      // Clear the gate too: otherwise returning to the same project would hit
      // the remembered key, skip the fetch, and leave the board stuck on
      // "Loading" with no error affordance.
      refreshGateRef.current.invalidate();
      return;
    }
    setHasProject(true);
    if (loadedProjectRef.current !== null && loadedProjectRef.current !== cwd) {
      setSelectedTaskId(null);
      setSyncError(null);
      setState({ status: "loading" });
    }
    loadedProjectRef.current = cwd;
    if (refreshGateRef.current.shouldRefresh(active, cwd)) {
      void refresh();
    }
  }, [active, cwd, refresh]);

  // Live updates: the Host broadcasts after any task mutation, so a model
  // status/progress/decision write becomes visible without leaving the board.
  useEffect(() => {
    if (!active) {
      return;
    }
    const api = (
      window as unknown as {
        codexDesktop?: {
          subscribeProjectTasksChanged?: (
            listener: (event: { projectPath?: string }) => void,
          ) => () => void;
        };
      }
    ).codexDesktop;
    if (!api?.subscribeProjectTasksChanged) {
      return;
    }
    return api.subscribeProjectTasksChanged((event) => {
      // Ignore other projects' changes; only this board's project is relevant.
      if (event?.projectPath && event.projectPath !== cwd) {
        return;
      }
      // A live update is an explicit reason to re-read even if inputs match.
      refreshGateRef.current.invalidate();
      void refresh();
    });
  }, [active, cwd, refresh]);

  useEffect(() => {
    onRegisterRefresh?.(() => {
      void refresh();
    });
  }, [onRegisterRefresh, refresh]);

  const taskCount = state.status === "loading" ? 0 : projectTaskTotal(state.tasks);
  useEffect(() => {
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
      const client = getSnapshotClient();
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
                    const agent = projectTaskAgentParts(
                      task.progress?.[0]?.author,
                    );
                    return (
                    <button
                      key={task.id}
                      type="button"
                      data-task-id={task.id}
                      className={`project-task-card ${task.status}`}
                      onClick={() => {
                        boardScrollRef.current =
                          boardScrollRef.current ?? 0;
                        setSelectedTaskId(task.id);
                      }}
                    >
                      <span className="project-task-card-head">
                        <span className="project-task-card-status">
                          <span
                            aria-hidden="true"
                            className="project-task-status-glyph"
                          >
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
                        <span
                          className="project-task-card-agent"
                          title={agent.path ?? undefined}
                        >
                          {task.status === "done" ? (
                            t("taskCompleted")
                          ) : agent.label ? (
                            agent.label
                          ) : (
                            <em className="project-task-agent-unassigned">
                              {t("noAgent")}
                            </em>
                          )}
                        </span>
                      </span>
                      <span className="project-task-card-title">
                        {projectTaskInlineText(task.title)}
                      </span>
                      {task.description ? (
                        <span className="project-task-card-desc">
                          {projectTaskCardSummary(task.description)}
                        </span>
                      ) : null}
                      {task.needsDecision ? (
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
        ← {t("backToBoard")}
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
