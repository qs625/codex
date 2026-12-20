import "../i18n/catalogs/cloudAgent";
import { useI18n } from "../i18n/react";
import {
  useCallback,
  useEffect,
  useId,
  useMemo,
  useRef,
  useState,
} from "react";
import { createPortal } from "react-dom";

import {
  cloudAgentCounts,
  cloudAgentDotTone,
  cloudAgentTone,
  filterCloudAgents,
  formatCountdown,
  formatCreatedAt,
  isValidAgentName,
  shortSessionId,
  shortThreadId,
  type CloudAgentApi,
  type CloudAgentDeviceAuth,
  type CloudAgentFailure,
  type CloudAgentFilter,
  type CloudAgentProfile,
  type CloudAgentRow,
} from "../lib/cloudAgent";
import { cloudAgentFailureCopyKey } from "../lib/cloudAgentFailure";
import type { CloudAgentSnapshot } from "../lib/useCloudAgentSnapshot";
import type { ConversationCell, Thread } from "../types";
import { ConversationVirtualList } from "./ConversationVirtualList";
import {
  ChevronDownIcon,
  OpenIcon,
  PlusIcon,
  RefreshIcon,
  SendIcon,
  XIcon,
} from "./icons";
import "./CloudAgentConsole.css";

type Translate = (
  key:
    | "statusRunning"
    | "statusStopped"
    | "statusFailed"
    | "statusUnknown",
) => string;

type FailureTranslate = (
  key:
    | "errorNotConfigured"
    | "errorInvalidConfig"
    | "errorUnauthorized"
    | "errorSessionExpired",
) => string;

/// Maps a typed failure code to a localized explanation. Unknown codes fall
/// back to the backend message so new errors are never swallowed.
function failureText(
  failure: CloudAgentFailure | null,
  t: FailureTranslate,
): string {
  if (!failure) {
    return "";
  }
  const key = cloudAgentFailureCopyKey(failure.code);
  return key ? t(key) : failure.message;
}

/// Status label is presentation only: known states are localized, anything else
/// shows the backend's raw string instead of being guessed.
function statusText(
  row: CloudAgentRow,
  t: Translate,
): string {
  if (row.status === "running") {
    return t("statusRunning");
  }
  if (row.status === "stopped") {
    return t("statusStopped");
  }
  if (row.status === "failed") {
    return t("statusFailed");
  }
  return row.statusLabel || t("statusUnknown");
}

const EMPTY_AUTH: CloudAgentDeviceAuth = {
  state: "idle",
  verificationUrl: "",
  userCode: "",
  qrDataUrl: null,
  expiresInSec: 0,
  userName: null,
  expiryLabel: null,
};

type CreateDraft = {
  name: string;
  description: string;
  instruction: string;
  mode: "reuse" | "new";
  profileName: string;
  appId: string;
  appSecret: string;
  showSecret: boolean;
};

const EMPTY_DRAFT: CreateDraft = {
  name: "",
  description: "",
  instruction: "",
  // Reusing a profile cannot be completed yet: the control service's
  // lark_bind_profile requires the app secret, and there is no
  // bind-by-profile tool. Default to the only viable path so the user never
  // lands on a dead option.
  mode: "new",
  profileName: "",
  appId: "",
  appSecret: "",
  showSecret: false,
};

/// Reuse is gated on a backend tool that can bind an existing profile without
/// its secret. Until then the card is disabled with an explicit reason.
const REUSE_AVAILABLE = false;

export function CloudAgentConsole({
  api,
  snapshot,
  selectedThreadId,
  onSelectThread,
  createPending = false,
  onCreateConsumed,
}: {
  api: CloudAgentApi;
  snapshot: CloudAgentSnapshot;
  selectedThreadId: string | null;
  onSelectThread: (threadId: string | null) => void;
  createPending?: boolean;
  onCreateConsumed?: () => void;
}) {
  const [wizardOpen, setWizardOpen] = useState(false);
  const wizardOpenerRef = useRef<HTMLElement | null>(null);
  // A create that produced an instance but failed a later stage is not a plain
  // failure: surface it on the list so the user knows the bot is not bound.
  const [partialFailure, setPartialFailure] = useState<CloudAgentFailure | null>(null);
  const selected =
    snapshot.rows.find((row) => row.threadId === selectedThreadId) ?? null;

  useEffect(() => {
    if (selectedThreadId && !selected && snapshot.state === "ready") {
      onSelectThread(null);
    }
  }, [onSelectThread, selected, selectedThreadId, snapshot.state]);

  // A create request from the sidebar is a one-shot flag the console consumes,
  // so the first mount (tab created and wizard requested in the same click)
  // still opens the wizard.
  useEffect(() => {
    if (!createPending) {
      return;
    }
    onCreateConsumed?.();
    wizardOpenerRef.current =
      document.activeElement instanceof HTMLElement
        ? document.activeElement
        : null;
    setWizardOpen(true);
    // Only the pending flag should drive this; a fresh callback identity on
    // parent re-render must not re-open the wizard.
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [createPending]);

  const openWizard = useCallback(() => {
    wizardOpenerRef.current =
      document.activeElement instanceof HTMLElement
        ? document.activeElement
        : null;
    setWizardOpen(true);
  }, []);

  const closeWizard = useCallback(() => {
    setWizardOpen(false);
    const opener = wizardOpenerRef.current;
    wizardOpenerRef.current = null;
    if (opener?.isConnected) {
      opener.focus();
    }
  }, []);

  return (
    <div className="cloud-agent-console">
      {selected ? (
        <CloudAgentDetailView
          api={api}
          row={selected}
          onBack={() => onSelectThread(null)}
          onReload={snapshot.reload}
        />
      ) : (
        <CloudAgentListView
          rows={snapshot.rows}
          state={snapshot.state}
          failure={snapshot.failure}
          notice={partialFailure}
          onDismissNotice={() => setPartialFailure(null)}
          onReload={snapshot.reload}
          onCreate={openWizard}
          onOpen={(row) => onSelectThread(row.threadId)}
        />
      )}
      {wizardOpen ? (
        <CloudAgentCreateWizard
          api={api}
          onClose={closeWizard}
          onCreated={(failure) => {
            setPartialFailure(failure ?? null);
            closeWizard();
            snapshot.reload();
          }}
        />
      ) : null}
    </div>
  );
}

export function CloudAgentListView({
  rows,
  state,
  failure,
  notice,
  onDismissNotice,
  onReload,
  onCreate,
  onOpen,
}: {
  rows: CloudAgentRow[];
  state: "loading" | "ready" | "error";
  failure: CloudAgentFailure | null;
  notice?: CloudAgentFailure | null;
  onDismissNotice?: () => void;
  onReload: () => void;
  onCreate: () => void;
  onOpen: (row: CloudAgentRow) => void;
}) {
  const { t, locale } = useI18n("cloudAgent");
  const [filter, setFilter] = useState<CloudAgentFilter>("all");
  const [query, setQuery] = useState("");
  const [summaryDismissed, setSummaryDismissed] = useState(false);
  const [copied, setCopied] = useState<string | null>(null);
  const counts = useMemo(() => cloudAgentCounts(rows), [rows]);
  const visible = useMemo(
    () => filterCloudAgents(rows, filter, query),
    [rows, filter, query],
  );
  const filterRefs = useRef<Array<HTMLButtonElement | null>>([]);
  const titleId = useId();
  const filters: Array<{ id: CloudAgentFilter; label: string; count: number }> = [
    { id: "all", label: t("filterAll"), count: counts.all },
    { id: "running", label: t("filterRunning"), count: counts.running },
    { id: "needs_auth", label: t("filterNeedsAuth"), count: counts.needsAuth },
    { id: "stopped", label: t("filterStopped"), count: counts.stopped },
  ];
  const unavailable = state === "error" && failure?.code === "tool_unavailable";
  const failed = state === "error" && !unavailable;

  function copyThreadId(threadId: string) {
    void navigator.clipboard?.writeText(threadId).catch(() => {});
    setCopied(threadId);
    window.setTimeout(() => setCopied((value) => (value === threadId ? null : value)), 1500);
  }

  return (
    <section className="cloud-agent-page" aria-labelledby={titleId}>
      <header className="cloud-agent-page-head">
        <div>
          <h1 id={titleId}>{t("title")}</h1>
          <p className="cloud-agent-subtitle">{t("subtitle")}</p>
        </div>
        <div className="cloud-agent-page-actions">
          <button type="button" className="cloud-agent-secondary" onClick={onReload}>
            <RefreshIcon />
            <span>{t("refresh")}</span>
          </button>
          <button type="button" className="cloud-agent-primary" onClick={onCreate}>
            <PlusIcon />
            <span>{t("create")}</span>
          </button>
        </div>
      </header>

      {notice ? (
        <div className="cloud-agent-summary cloud-agent-partial" role="alert">
          <span className="cloud-agent-summary-badge" aria-hidden="true">!</span>
          <span>
            <strong>{t("partialCreateTitle")}</strong>{" "}
            {notice.message}
          </span>
          <button
            type="button"
            className="cloud-agent-icon-button"
            aria-label={t("summaryDismiss")}
            onClick={onDismissNotice}
          >
            <XIcon />
          </button>
        </div>
      ) : null}

      {counts.needsAuth > 0 && !summaryDismissed ? (
        <div className="cloud-agent-summary" role="status">
          <span className="cloud-agent-summary-badge" aria-hidden="true">!</span>
          <span>
            {t("runningCount", { count: counts.running })} ·{" "}
            {t("expiredSummary", { count: counts.needsAuth })}
          </span>
          <button
            type="button"
            className="cloud-agent-icon-button"
            aria-label={t("summaryDismiss")}
            onClick={() => setSummaryDismissed(true)}
          >
            <XIcon />
          </button>
        </div>
      ) : null}

      {state === "loading" ? (
        <div className="cloud-agent-empty" aria-busy="true">
          <p>{t("loading")}</p>
        </div>
      ) : unavailable || (state === "ready" && rows.length === 0) ? (
        <div className="cloud-agent-empty" role="status">
          <h2>{unavailable ? t("emptyTitle") : t("emptyNoInstancesTitle")}</h2>
          <p>{unavailable ? t("emptyBody") : t("emptyNoInstancesBody")}</p>
          <button type="button" className="cloud-agent-secondary" onClick={onCreate}>
            {t("create")}
          </button>
        </div>
      ) : failed ? (
        <div className="cloud-agent-empty cloud-agent-failed" role="alert">
          <h2>{t("errorTitle")}</h2>
          <p>{failureText(failure, t)}</p>
          <button type="button" className="cloud-agent-secondary" onClick={onReload}>
            {t("errorRetry")}
          </button>
        </div>
      ) : (
        <>
          <div className="cloud-agent-toolbar">
            <input
              type="search"
              className="cloud-agent-search"
              value={query}
              placeholder={t("searchPlaceholder")}
              aria-label={t("searchPlaceholder")}
              onChange={(event) => setQuery(event.target.value)}
            />
            <div
              className="cloud-agent-filters"
              role="tablist"
              aria-label={t("title")}
              onKeyDown={(event) => {
                if (event.key !== "ArrowRight" && event.key !== "ArrowLeft") {
                  return;
                }
                event.preventDefault();
                const index = filters.findIndex((item) => item.id === filter);
                const next =
                  (index + (event.key === "ArrowRight" ? 1 : -1) + filters.length) %
                  filters.length;
                setFilter(filters[next]!.id);
                filterRefs.current[next]?.focus();
              }}
            >
              {filters.map((item, index) => (
                <button
                  key={item.id}
                  ref={(node) => {
                    filterRefs.current[index] = node;
                  }}
                  type="button"
                  role="tab"
                  aria-selected={filter === item.id}
                  tabIndex={filter === item.id ? 0 : -1}
                  className={`cloud-agent-filter${filter === item.id ? " active" : ""}`}
                  onClick={() => setFilter(item.id)}
                >
                  <span>{item.label}</span>
                  <span className="cloud-agent-filter-count">{item.count}</span>
                </button>
              ))}
            </div>
          </div>

          {visible.length === 0 ? (
            <div className="cloud-agent-empty" role="status">
              <h2>{t("noResults")}</h2>
              <button
                type="button"
                className="cloud-agent-secondary"
                onClick={() => {
                  setFilter("all");
                  setQuery("");
                }}
              >
                {t("clearFilters")}
              </button>
            </div>
          ) : (
            <>
              <table className="cloud-agent-table">
                <thead>
                  <tr>
                    <th scope="col">{t("columnAgent")}</th>
                    <th scope="col">{t("columnBot")}</th>
                    <th scope="col">{t("columnIdentity")}</th>
                    <th scope="col">{t("columnStatus")}</th>
                    <th scope="col">{t("columnCreated")}</th>
                    <th scope="col" aria-label={t("rowMenu")} />
                  </tr>
                </thead>
                <tbody>
                  {visible.map((row) => (
                    <tr key={row.threadId} className="cloud-agent-row">
                      <td className="cloud-agent-cell-agent">
                        <span className={`cloud-agent-dot ${cloudAgentDotTone(row)}`} aria-hidden="true" />
                        <div className="cloud-agent-cell-copy">
                          <button type="button" className="cloud-agent-row-link" onClick={() => onOpen(row)}>
                            {row.name || t("unnamedAgent")}
                          </button>
                          <span className="cloud-agent-row-sub">
                            thread {shortThreadId(row.threadId) || "—"}
                            {row.sandboxSessionId
                              ? ` · sandbox ${shortSessionId(row.sandboxSessionId)}`
                              : ""}
                          </span>
                          {!row.botName ? (
                            <span className="cloud-agent-unbound">{t("unboundBot")}</span>
                          ) : null}
                        </div>
                      </td>
                      <td>
                        <span className="cloud-agent-bot-name">{row.botName || "—"}</span>
                        {row.appId ? (
                          <span className="cloud-agent-appid">
                            {row.appId.length > 11 ? `${row.appId.slice(0, 9)}…` : row.appId}
                          </span>
                        ) : null}
                      </td>
                      <td>
                        <IdentityTag row={row} />
                      </td>
                      <td>
                        <StatusCell row={row} />
                      </td>
                      <td className="cloud-agent-created">
                        {formatCreatedAt(row.createdAt, locale) || "—"}
                      </td>
                      <td className="cloud-agent-menu-cell">
                        <RowMenu
                          row={row}
                          copied={copied === row.threadId}
                          onCopyThreadId={() => copyThreadId(row.threadId)}
                        />
                      </td>
                    </tr>
                  ))}
                </tbody>
              </table>
              <div className="cloud-agent-cards">
                {visible.map((row) => (
                  <article key={row.threadId} className="cloud-agent-card-row">
                    <div className="cloud-agent-card-head">
                      <span className={`cloud-agent-dot ${cloudAgentDotTone(row)}`} aria-hidden="true" />
                      <button type="button" className="cloud-agent-row-link" onClick={() => onOpen(row)}>
                        {row.name || t("unnamedAgent")}
                      </button>
                      <RowMenu
                        row={row}
                        copied={copied === row.threadId}
                        onCopyThreadId={() => copyThreadId(row.threadId)}
                      />
                    </div>
                    <p className="cloud-agent-card-sub">
                      thread {shortThreadId(row.threadId) || "—"}
                      {row.sandboxSessionId
                        ? ` · sandbox ${shortSessionId(row.sandboxSessionId)}`
                        : ""}
                    </p>
                    {!row.botName ? (
                      <span className="cloud-agent-unbound">{t("unboundBot")}</span>
                    ) : null}
                    <div className="cloud-agent-card-bot">
                      <span>{row.botName || "—"}</span>
                      <IdentityTag row={row} />
                    </div>
                    <StatusCell row={row} />
                  </article>
                ))}
              </div>
            </>
          )}

          <footer className="cloud-agent-footnote">
            <span>{t("footnoteCount", { count: rows.length })}</span>
            <span>{t("footnoteSource")}</span>
            <span>{t("stoppedFootnote")}</span>
          </footer>
        </>
      )}
    </section>
  );
}

function IdentityTag({ row }: { row: CloudAgentRow }) {
  const { t } = useI18n("cloudAgent");
  const expired = row.identity === "bot+user" && row.userExpired;
  return (
    <span
      className={`cloud-agent-identity ${
        row.identity === "bot+user" ? (expired ? "expired" : "authorized") : "bot"
      }`}
    >
      {row.identity === "bot"
        ? t("identityBot")
        : row.identity === "bot+user"
          ? expired
            ? t("identityUserExpired")
            : t("identityUserAuthorized")
          : "—"}
    </span>
  );
}

function StatusCell({ row }: { row: CloudAgentRow }) {
  const { t } = useI18n("cloudAgent");
  return (
    <div className="cloud-agent-status-cell">
      <span className={`cloud-agent-status ${cloudAgentTone(row)}`}>
        {statusText(row, t)}
      </span>
      {row.status === "running" && row.identity === "bot+user" && row.userExpiryLabel ? (
        <span className={`cloud-agent-expiry ${row.userExpired ? "expired" : "soon"}`}>
          {row.userExpired
            ? t("expiryExpired")
            : t("expirySoon", { label: row.userExpiryLabel })}
        </span>
      ) : null}
    </div>
  );
}

function RowMenu({
  row,
  copied,
  onCopyThreadId,
}: {
  row: CloudAgentRow;
  copied: boolean;
  onCopyThreadId: () => void;
}) {
  const { t } = useI18n("cloudAgent");
  const [open, setOpen] = useState(false);
  const buttonRef = useRef<HTMLButtonElement | null>(null);
  const menuRef = useRef<HTMLDivElement | null>(null);

  useEffect(() => {
    if (!open) {
      return;
    }
    const dismiss = (event: PointerEvent) => {
      const target = event.target;
      if (
        target instanceof Node &&
        !menuRef.current?.contains(target) &&
        !buttonRef.current?.contains(target)
      ) {
        setOpen(false);
      }
    };
    document.addEventListener("pointerdown", dismiss);
    return () => document.removeEventListener("pointerdown", dismiss);
  }, [open]);

  function close() {
    setOpen(false);
    buttonRef.current?.focus();
  }

  return (
    <div className="cloud-agent-menu-wrap">
      <button
        ref={buttonRef}
        type="button"
        className="cloud-agent-menu-button"
        aria-label={t("rowMenu")}
        aria-haspopup="menu"
        aria-expanded={open}
        onClick={() => setOpen((value) => !value)}
        onKeyDown={(event) => {
          if (event.key === "Escape" && open) {
            event.preventDefault();
            close();
          }
        }}
      >
        ⋯
      </button>
      {open ? (
        <div
          ref={menuRef}
          className="cloud-agent-menu"
          role="menu"
          onKeyDown={(event) => {
            if (event.key === "Escape") {
              event.preventDefault();
              close();
            }
          }}
        >
          {row.feishuUrl ? (
            <a
              role="menuitem"
              className="cloud-agent-menu-item"
              href={row.feishuUrl}
              target="_blank"
              rel="noopener"
            >
              {t("menuOpenInFeishu")}
            </a>
          ) : null}
          <button
            type="button"
            role="menuitem"
            className="cloud-agent-menu-item"
            onClick={() => {
              onCopyThreadId();
              close();
            }}
          >
            {copied ? t("copied") : t("menuCopyThreadId")}
          </button>
        </div>
      ) : null}
    </div>
  );
}

export function CloudAgentCreateWizard({
  api,
  onClose,
  onCreated,
}: {
  api: CloudAgentApi;
  onClose: () => void;
  /// `failure` is set only for a partial success (instance exists, bind/send
  /// failed) so the list can warn instead of silently reporting success.
  onCreated: (failure?: CloudAgentFailure, threadId?: string) => void;
}) {
  const { t } = useI18n("cloudAgent");
  const [step, setStep] = useState<1 | 2 | 3>(1);
  const [draft, setDraft] = useState<CreateDraft>(EMPTY_DRAFT);
  const [profiles, setProfiles] = useState<CloudAgentProfile[]>([]);
  const [profilesLoading, setProfilesLoading] = useState(false);
  const [profilesFailure, setProfilesFailure] = useState<CloudAgentFailure | null>(null);
  const [auth, setAuth] = useState<CloudAgentDeviceAuth>(EMPTY_AUTH);
  const [botSaved, setBotSaved] = useState(false);
  const [confirmDiscard, setConfirmDiscard] = useState(false);
  const [starting, setStarting] = useState(false);
  const [startFailure, setStartFailure] = useState<CloudAgentFailure | null>(null);
  const [nameTouched, setNameTouched] = useState(false);
  const dialogRef = useRef<HTMLElement | null>(null);

  const dirty =
    draft.name.trim().length > 0 ||
    draft.description.trim().length > 0 ||
    draft.instruction.trim().length > 0 ||
    draft.appId.trim().length > 0 ||
    draft.appSecret.trim().length > 0 ||
    draft.profileName.trim().length > 0;
  const nameValid = isValidAgentName(draft.name);
  const nameEmpty = draft.name.trim().length === 0;
  const showNameError = nameTouched && !nameValid;
  const selectedProfile =
    profiles.find((profile) => profile.name === draft.profileName) ?? null;
  const hasBot =
    draft.mode === "new"
      ? botSaved && draft.appId.trim().length > 0 && draft.appSecret.length > 0
      : Boolean(selectedProfile);

  const requestClose = useCallback(() => {
    if (dirty && !starting) {
      setConfirmDiscard(true);
      return;
    }
    onClose();
  }, [dirty, onClose, starting]);

  useEffect(() => {
    const onKeyDown = (event: KeyboardEvent) => {
      if (event.key === "Tab") {
        // Keep focus inside the modal; the list behind it is not inert.
        const root = dialogRef.current;
        if (!root) {
          return;
        }
        const focusable = root.querySelectorAll<HTMLElement>(
          'a[href], button:not([disabled]), input:not([disabled]), textarea:not([disabled]), select:not([disabled]), [tabindex]:not([tabindex="-1"])',
        );
        if (focusable.length === 0) {
          return;
        }
        const first = focusable[0]!;
        const last = focusable[focusable.length - 1]!;
        if (event.shiftKey && document.activeElement === first) {
          event.preventDefault();
          last.focus();
        } else if (!event.shiftKey && document.activeElement === last) {
          event.preventDefault();
          first.focus();
        }
        return;
      }
      if (event.key !== "Escape" || starting) {
        return;
      }
      event.preventDefault();
      if (confirmDiscard) {
        setConfirmDiscard(false);
        return;
      }
      requestClose();
    };
    document.addEventListener("keydown", onKeyDown);
    return () => document.removeEventListener("keydown", onKeyDown);
  }, [confirmDiscard, requestClose, starting]);

  useEffect(() => {
    if (step !== 2) {
      return;
    }
    let cancelled = false;
    setProfilesLoading(true);
    void api.listProfiles().then((result) => {
      if (cancelled) {
        return;
      }
      setProfilesLoading(false);
      if (result.ok) {
        setProfiles(result.data);
        setProfilesFailure(null);
        // With no reusable profile, creating a bot is the only viable path.
        if (result.data.length === 0) {
          setDraft((current) =>
            current.mode === "reuse" ? { ...current, mode: "new" } : current,
          );
        }
      } else {
        setProfiles([]);
        setProfilesFailure(result);
      }
    });
    return () => {
      cancelled = true;
    };
  }, [api, step]);

  function update(patch: Partial<CreateDraft>) {
    setDraft((current) => ({ ...current, ...patch }));
  }

  async function start() {
    if (starting) {
      return;
    }
    setStarting(true);
    setStartFailure(null);
    const result = await api.spawnInstance({
      name: draft.name.trim(),
      description: draft.description.trim(),
      initialInstruction: draft.instruction.trim(),
      profileName: draft.profileName,
      appId: draft.appId.trim(),
      appSecret: draft.appSecret,
      newBot: draft.mode === "new",
    });
    setStarting(false);
    if (result.ok) {
      onCreated(undefined, result.data.threadId);
      return;
    }
    // A partial failure already created the instance. Close the wizard so the
    // user cannot spawn a duplicate; the list shows the new instance plus a
    // warning that the bot binding or initial instruction did not complete.
    if (result.threadId) {
      onCreated(result, result.threadId);
      return;
    }
    setStartFailure(result);
  }

  const steps: Array<{ index: 1 | 2 | 3; label: string }> = [
    { index: 1, label: t("stepBasic") },
    { index: 2, label: t("stepBind") },
    { index: 3, label: t("stepConfirm") },
  ];

  const identityLabel =
    selectedProfile?.userReady || auth.state === "authorized" ? "bot + user" : "bot";

  const wizard = (
    <div
      className="cloud-agent-wizard-layer"
      onMouseDown={(event) => {
        if (event.target === event.currentTarget && !starting) {
          requestClose();
        }
      }}
    >
    <section
      ref={dialogRef}
      className="cloud-agent-wizard"
      role="dialog"
      aria-modal="true"
      aria-labelledby="cloud-agent-wizard-title"
    >
      <header className="cloud-agent-wizard-head">
        <div>
          <h1 id="cloud-agent-wizard-title">
            {t("createTitle")}
          </h1>
          <p className="cloud-agent-subtitle">{t("createSubtitle")}</p>
        </div>
        <button type="button" className="cloud-agent-text-button" onClick={requestClose} disabled={starting}>
          {t("cancel")}
        </button>
      </header>

      <ol className="cloud-agent-steps" aria-label={t("createTitle")}>
        {steps.map((item) => (
          <li
            key={item.index}
            className={`cloud-agent-step${step === item.index ? " current" : ""}${
              step > item.index ? " done" : ""
            }`}
            aria-current={step === item.index ? "step" : undefined}
          >
            <button
              type="button"
              className="cloud-agent-step-button"
              disabled={step <= item.index || starting}
              onClick={() => setStep(item.index)}
            >
              <span className="cloud-agent-step-index" aria-hidden="true">
                {step > item.index ? "✓" : item.index}
              </span>
              <span>{item.label}</span>
            </button>
          </li>
        ))}
      </ol>

      <div className="cloud-agent-wizard-body">
        <div className="cloud-agent-wizard-main">
          {step === 1 ? (
            <section className="cloud-agent-panel">
              <h2>{t("stepBasic")}</h2>
              <label className="cloud-agent-field">
                <span>{t("nameLabel")}</span>
                <input
                  autoFocus
                  value={draft.name}
                  maxLength={40}
                  aria-invalid={showNameError}
                  aria-describedby={showNameError ? "cloud-agent-name-error" : undefined}
                  onBlur={() => setNameTouched(true)}
                  onChange={(event) => update({ name: event.target.value })}
                />
                {showNameError ? (
                  <small id="cloud-agent-name-error" className="cloud-agent-field-error">
                    {nameEmpty ? t("nameRequired") : t("nameError")}
                  </small>
                ) : (
                  <small>{t("nameHint")}</small>
                )}
              </label>
              <label className="cloud-agent-field">
                <span>
                  {t("descriptionLabel")}
                  <em className="cloud-agent-optional">{t("optional")}</em>
                </span>
                <input
                  value={draft.description}
                  placeholder={t("descriptionPlaceholder")}
                  onChange={(event) => update({ description: event.target.value })}
                />
              </label>
              <label className="cloud-agent-field">
                <span>
                  {t("instructionLabel")}
                  <em className="cloud-agent-optional">{t("optional")}</em>
                </span>
                <textarea
                  rows={4}
                  value={draft.instruction}
                  placeholder={t("instructionPlaceholder")}
                  onChange={(event) => update({ instruction: event.target.value })}
                />
                <small>{t("instructionHint")}</small>
              </label>
            </section>
          ) : null}

          {step === 2 ? (
            <StepBindBot
              draft={draft}
              botSaved={botSaved}
              profiles={profiles}
              profilesLoading={profilesLoading}
              profilesFailure={profilesFailure}
              selectedProfile={selectedProfile}
              auth={auth}
              api={api}
              onAuthChange={setAuth}
              onChange={update}
              onBotSaved={() => setBotSaved(true)}
            />
          ) : null}

          {step === 3 ? (
            <StepConfirm draft={draft} profile={selectedProfile} identity={identityLabel} />
          ) : null}
        </div>

        <aside className="cloud-agent-wizard-aside">
          {step === 1 ? (
            <section className="cloud-agent-panel cloud-agent-will-create">
              <h3>{t("willCreate")}</h3>
              <dl>
                <div><dt>{t("controlService")}</dt><dd>sia.cp.morpheus_control</dd></div>
                <div><dt>{t("runtime")}</dt><dd>TAE Sandbox (terminal)</dd></div>
                <div><dt>{t("threadLabel")}</dt><dd>{t("createdAfterStart")}</dd></div>
                <div><dt>{t("botBinding")}</dt><dd>{t("chooseNextStep")}</dd></div>
              </dl>
            </section>
          ) : null}
          {step === 2 ? (
            <>
              <section className="cloud-agent-panel cloud-agent-will-create">
                <h3>{t("willCreate")}</h3>
                <dl>
                  <div><dt>{t("nameLabel")}</dt><dd>{draft.name || "—"}</dd></div>
                  <div><dt>{t("controlService")}</dt><dd>sia.cp.morpheus_control</dd></div>
                  <div>
                    <dt>{t("botBinding")}</dt>
                    <dd>
                      {draft.mode === "new"
                        ? t("newBot")
                        : selectedProfile?.name || t("chooseNextStep")}
                    </dd>
                  </div>
                  <div>
                    <dt>{t("identity")}</dt>
                    <dd>
                      {auth.state === "waiting"
                        ? `bot + user（${t("pendingAuth")}）`
                        : identityLabel}
                    </dd>
                  </div>
                </dl>
              </section>
              <section className="cloud-agent-panel cloud-agent-note-card">
                <h3>bot 身份 vs user 身份</h3>
                <p>bot 身份只需要 appId / appSecret，零授权成本，能力限于机器人可见范围。</p>
                <p>user 身份以真人身份操作（读私聊、代表你发消息），需要走 device flow 授权，token 会过期。</p>
              </section>
            </>
          ) : null}
          {step === 3 ? (
            <section className="cloud-agent-panel cloud-agent-will-create">
              <h3>{t("willGet")}</h3>
              <dl>
                <div><dt>{t("railInstance")}</dt><dd>TAE Sandbox</dd></div>
                <div><dt>{t("threadLabel")}</dt><dd>{t("createdAfterStart")}</dd></div>
                <div><dt>{t("endpoint")}</dt><dd>MCP streamable HTTP</dd></div>
              </dl>
            </section>
          ) : null}
        </aside>
      </div>

      {step === 3 ? (
        <section className="cloud-agent-panel cloud-agent-start-card">
          <h3>{t("startTitle")}</h3>
          <p>{t("startBody")}</p>
          <p className="cloud-agent-start-note">{t("startNoStop")}</p>
          {startFailure ? (
            <p className="cloud-agent-auth-error" role="alert">
              {t("startFailed")}：{startFailure.message}
              {startFailure.code ? `（${startFailure.code}）` : ""}
            </p>
          ) : null}
        </section>
      ) : null}

      <footer className="cloud-agent-wizard-footer">
        <span>{t("stepIndicator", { current: step })}</span>
        <div className="cloud-agent-wizard-actions">
          <button
            type="button"
            className="cloud-agent-secondary"
            disabled={step === 1 || starting}
            onClick={() => setStep((current) => (current > 1 ? ((current - 1) as 1 | 2) : current))}
          >
            {t("back")}
          </button>
          {step === 1 ? (
            <button
              type="button"
              className="cloud-agent-primary"
              disabled={!nameValid}
              onClick={() => setStep(2)}
            >
              {t("nextBind")}
            </button>
          ) : null}
          {step === 2 ? (
            <button
              type="button"
              className="cloud-agent-primary"
              disabled={!hasBot}
              onClick={() => setStep(3)}
            >
              {t("nextConfirm")}
            </button>
          ) : null}
          {step === 3 ? (
            <button
              type="button"
              className="cloud-agent-primary"
              disabled={starting}
              onClick={() => void start()}
            >
              {starting ? t("starting") : t("startButton")}
            </button>
          ) : null}
        </div>
      </footer>

      {confirmDiscard
        ? createPortal(
            <div
              className="cloud-agent-confirm-layer"
              onMouseDown={(event) => {
                if (event.target === event.currentTarget) {
                  setConfirmDiscard(false);
                }
              }}
            >
              <div
                className="cloud-agent-confirm"
                role="dialog"
                aria-modal="true"
                aria-labelledby="cloud-agent-discard-title"
              >
                <h3 id="cloud-agent-discard-title">{t("discardTitle")}</h3>
                <p>{t("discardBody")}</p>
                <div className="cloud-agent-confirm-actions">
                  <button
                    type="button"
                    className="cloud-agent-secondary"
                    onClick={() => setConfirmDiscard(false)}
                  >
                    {t("keepEditing")}
                  </button>
                  <button type="button" className="cloud-agent-danger" onClick={onClose}>
                    {t("discard")}
                  </button>
                </div>
              </div>
            </div>,
            document.body,
          )
        : null}
    </section>
    </div>
  );

  return wizard;
}

function StepBindBot({
  draft,
  botSaved,
  profiles,
  profilesLoading,
  profilesFailure,
  selectedProfile,
  auth,
  api,
  onAuthChange,
  onChange,
  onBotSaved,
}: {
  draft: CreateDraft;
  botSaved: boolean;
  profiles: CloudAgentProfile[];
  profilesLoading: boolean;
  profilesFailure: CloudAgentFailure | null;
  selectedProfile: CloudAgentProfile | null;
  auth: CloudAgentDeviceAuth;
  api: CloudAgentApi;
  onAuthChange: (auth: CloudAgentDeviceAuth) => void;
  onChange: (patch: Partial<CreateDraft>) => void;
  onBotSaved: () => void;
}) {
  const { t } = useI18n("cloudAgent");
  // The secret stays in the draft so the instance can be bound on start; only
  // the echo is hidden once the user confirms the credentials.
  const saved = botSaved && draft.appId.trim().length > 0;

  return (
    <section className="cloud-agent-panel cloud-agent-bind">
      <h2>{t("botCardTitle")}</h2>
      <p className="cloud-agent-panel-sub">{t("botCardBody")}</p>

      <div className={`cloud-agent-radio-card${draft.mode === "new" ? " selected" : ""}`}>
        <label className="cloud-agent-radio-head">
          <input
            type="radio"
            name="cloud-agent-bot-mode"
            checked={draft.mode === "new"}
            onChange={() => onChange({ mode: "new" })}
          />
          <span className="cloud-agent-radio-title">{t("newBot")}</span>
        </label>
        <p>{t("newBotBody")}</p>
        {draft.mode === "new" ? (
          <div className="cloud-agent-new-bot">
            <ol>
              <li className="done">{t("newBotStep1")}</li>
              <li>{t("newBotStep2")}</li>
              <li>{t("newBotStep3")}</li>
            </ol>
            <div className="cloud-agent-new-bot-actions">
              <button
                type="button"
                className="cloud-agent-secondary"
                onClick={() => window.open("https://open.feishu.cn/app", "_blank", "noopener")}
              >
                {t("openConsole")}
              </button>
              <button
                type="button"
                className="cloud-agent-secondary"
                onClick={() =>
                  document.getElementById("cloud-agent-app-id")?.focus()
                }
              >
                {t("pasteCredentials")}
              </button>
            </div>
            {saved ? (
              <div className="cloud-agent-saved-bot" role="status">
                <span>{t("savedBot")}</span>
                <strong>{draft.appId}</strong>
              </div>
            ) : (
              <>
                <label className="cloud-agent-field">
                  <span>{t("appId")}</span>
                  <input
                    id="cloud-agent-app-id"
                    value={draft.appId}
                    autoComplete="off"
                    onChange={(event) => onChange({ appId: event.target.value })}
                  />
                </label>
                <label className="cloud-agent-field">
                  <span>{t("appSecret")}</span>
                  <div className="cloud-agent-secret-field">
                    <input
                      type={draft.showSecret ? "text" : "password"}
                      value={draft.appSecret}
                      autoComplete="new-password"
                      onChange={(event) => onChange({ appSecret: event.target.value })}
                    />
                    <button
                      type="button"
                      className="cloud-agent-text-button"
                      onClick={() => onChange({ showSecret: !draft.showSecret })}
                    >
                      {draft.showSecret ? t("hideSecret") : t("showSecret")}
                    </button>
                  </div>
                  <small>{t("secretHint")}</small>
                </label>
                <button
                  type="button"
                  className="cloud-agent-secondary"
                  disabled={!draft.appId.trim() || !draft.appSecret.trim()}
                  // Keep the secret in the draft (spawnInstance needs it) but
                  // stop echoing it once saved.
                  onClick={() => onBotSaved()}
                >
                  {t("saveBot")}
                </button>
              </>
            )}
          </div>
        ) : null}
      </div>

      <div
        className={`cloud-agent-radio-card${draft.mode === "reuse" ? " selected" : ""}${
          REUSE_AVAILABLE ? "" : " disabled"
        }`}
      >
        <label className="cloud-agent-radio-head">
          <input
            type="radio"
            name="cloud-agent-bot-mode"
            checked={draft.mode === "reuse"}
            disabled={!REUSE_AVAILABLE}
            onChange={() => onChange({ mode: "reuse" })}
          />
          <span className="cloud-agent-radio-title">{t("reuseBot")}</span>
        </label>
        <p>{t("reuseBotBody", { count: profiles.length })}</p>
        {REUSE_AVAILABLE ? null : (
          <p className="cloud-agent-auth-error" role="status">
            {t("reuseUnavailable")}
          </p>
        )}
        {draft.mode === "reuse" ? (
          <div className="cloud-agent-profile-list">
            {profilesLoading ? <p>{t("loading")}</p> : null}
            {profilesFailure ? (
              <p className="cloud-agent-auth-error" role="alert">
                {profilesFailure.code === "tool_unavailable"
                  ? t("profilesUnavailable")
                  : profilesFailure.message}
              </p>
            ) : null}
            {!profilesLoading && !profilesFailure && profiles.length === 0 ? (
              <p>{t("reuseEmpty")}</p>
            ) : null}
            {profiles.map((profile) => (
              <label
                key={`${profile.name}:${profile.appId}`}
                className={`cloud-agent-profile-row${
                  draft.profileName === profile.name ? " selected" : ""
                }`}
              >
                <input
                  type="radio"
                  name="cloud-agent-profile"
                  checked={draft.profileName === profile.name}
                  onChange={() => onChange({ profileName: profile.name })}
                />
                <span className="cloud-agent-profile-copy">
                  <span>{profile.name}</span>
                  <span className="cloud-agent-profile-meta">
                    {profile.appId}
                    {profile.botReady ? ` · ${t("botReady")}` : ""}
                    {profile.userReady && profile.userExpiryLabel
                      ? ` · user ${profile.userExpiryLabel}`
                      : ""}
                  </span>
                </span>
              </label>
            ))}
          </div>
        ) : null}
      </div>

      {selectedProfile ? (
        <UserAuthCard
          api={api}
          auth={auth}
          profileName={selectedProfile.name}
          onChange={onAuthChange}
        />
      ) : null}
    </section>
  );
}

function StepConfirm({
  draft,
  profile,
  identity,
}: {
  draft: CreateDraft;
  profile: CloudAgentProfile | null;
  identity: string;
}) {
  const { t } = useI18n("cloudAgent");
  return (
    <section className="cloud-agent-panel">
      <h2>{t("confirmTitle")}</h2>
      <p className="cloud-agent-panel-sub">{t("confirmBody")}</p>
      <dl className="cloud-agent-confirm-list">
        <div><dt>{t("confirmName")}</dt><dd>{draft.name || "—"}</dd></div>
        <div><dt>{t("confirmDescription")}</dt><dd>{draft.description || "—"}</dd></div>
        <div><dt>{t("confirmInstruction")}</dt><dd>{draft.instruction || "—"}</dd></div>
        <div>
          <dt>{t("confirmBot")}</dt>
          <dd>
            {draft.mode === "new"
              ? draft.appId || "—"
              : `${profile?.name ?? "—"} · ${profile?.appId ?? "—"}`}
          </dd>
        </div>
        <div>
          <dt>{t("confirmIdentity")}</dt>
          <dd><span className="cloud-agent-identity bot">{identity}</span></dd>
        </div>
        <div><dt>{t("controlService")}</dt><dd>sia.cp.morpheus_control</dd></div>
      </dl>
    </section>
  );
}

export function CloudAgentDetailView({
  api,
  row,
  onBack,
  onReload,
}: {
  api: CloudAgentApi;
  row: CloudAgentRow;
  onBack: () => void;
  onReload: () => void;
}) {
  const { t, locale } = useI18n("cloudAgent");
  const [draft, setDraft] = useState("");
  const [sending, setSending] = useState(false);
  const [sendFailure, setSendFailure] = useState<CloudAgentFailure | null>(null);
  const [railOpen, setRailOpen] = useState(false);
  const [auth, setAuth] = useState<CloudAgentDeviceAuth>(EMPTY_AUTH);
  const [conversation, setConversation] = useState<{
    state: "loading" | "ready" | "unavailable";
    cells: ConversationCell[];
    message: string;
  }>({ state: "loading", cells: [], message: "" });
  const titleRef = useRef<HTMLHeadingElement | null>(null);
  const scrollRef = useRef<HTMLDivElement | null>(null);
  // Unknown is not a failure: show the raw status, keep the composer usable,
  // and only treat a definite stop as unavailable.
  // Stopped and failed both mean there is no live instance to talk to.
  const unavailable = row.status === "stopped" || row.status === "failed";

  useEffect(() => {
    titleRef.current?.focus();
  }, [row.threadId]);

  useEffect(() => {
    let cancelled = false;
    setConversation({ state: "loading", cells: [], message: "" });
    void api.readConversation(row.threadId).then(async (result) => {
      if (cancelled) {
        return;
      }
      if (!result.ok) {
        setConversation({
          state: "unavailable",
          cells: [],
          message: result.code === "tool_unavailable" ? "" : result.message,
        });
        return;
      }
      const payload = result.data as { thread?: Thread } | Thread | null;
      const rawThread =
        payload && typeof payload === "object" && "thread" in payload
          ? (payload as { thread?: Thread }).thread
          : (payload as Thread | null);
      if (!rawThread) {
        setConversation({ state: "unavailable", cells: [], message: "" });
        return;
      }
      try {
        const { projectCloudAgentConversation } = await import(
          "../lib/cloudAgentConversation"
        );
        setConversation({
          state: "ready",
          cells: projectCloudAgentConversation(result.data),
          message: "",
        });
      } catch {
        setConversation({ state: "unavailable", cells: [], message: "" });
      }
    });
    return () => {
      cancelled = true;
    };
  }, [api, row.threadId]);

  async function send() {
    const text = draft.trim();
    if (!text || sending || unavailable) {
      return;
    }
    setSending(true);
    setSendFailure(null);
    const result = await api.sendInput(row.threadId, text);
    setSending(false);
    if (result.ok) {
      setDraft("");
    } else {
      setSendFailure(result);
    }
  }

  return (
    <section
      className="cloud-agent-detail"
      aria-label={row.name || t("unnamedAgent")}
      data-cloud-detail-thread={row.threadId}
    >
      <header className="cloud-agent-detail-head">
        <button
          type="button"
          className="cloud-agent-back-button"
          onClick={onBack}
          aria-label={t("detailBack")}
        >
          ←
        </button>
        <span className="cloud-agent-avatar" aria-hidden="true">
          {row.botName ? row.botName.slice(0, 1) : "云"}
        </span>
        <div className="cloud-agent-detail-title">
          <h2 ref={titleRef} tabIndex={-1}>{row.name || t("unnamedAgent")}</h2>
          <div className="cloud-agent-detail-badges">
            <IdentityTag row={row} />
            <span className={`cloud-agent-status-pill ${cloudAgentTone(row)}`}>
              {statusText(row, t)}
            </span>
          </div>
        </div>
        <div className="cloud-agent-detail-actions">
          {row.feishuUrl ? (
            <a
              className="cloud-agent-secondary"
              href={row.feishuUrl}
              target="_blank"
              rel="noopener"
            >
              <OpenIcon />
              <span>{t("detailOpenFeishu")}</span>
            </a>
          ) : (
            <button
              type="button"
              className="cloud-agent-secondary"
              disabled
              title={t("detailNoFeishu")}
            >
              <OpenIcon />
              <span>{t("detailOpenFeishu")}</span>
            </button>
          )}
        </div>
      </header>

      {unavailable ? (
        <CloudAgentUnavailableAlert
          row={row}
          onReload={onReload}
        />
      ) : null}

      <div className="cloud-agent-detail-body">
        <div className="cloud-agent-conversation" ref={scrollRef}>
          {conversation.state === "loading" ? (
            <p className="cloud-agent-conversation-empty" aria-busy="true">
              {t("loading")}
            </p>
          ) : conversation.state === "ready" && conversation.cells.length > 0 ? (
            <ConversationVirtualList
              cells={conversation.cells}
              conversationKey={row.threadId}
              containerRef={scrollRef}
              focusedItem={null}
              onOpenLocalFile={() => {}}
              onOpenArtifactUrl={() => {}}
              searchCurrentCellId={null}
              searchMatchCellIds={EMPTY_MATCHES}
            />
          ) : conversation.state === "ready" ? (
            <p className="cloud-agent-conversation-empty">{t("conversationEmpty")}</p>
          ) : (
            <p className="cloud-agent-conversation-empty">
              {conversation.message || t("conversationUnavailable")}
            </p>
          )}
        </div>
        <aside
          className={`cloud-agent-rail${railOpen ? " open" : ""}`}
          aria-label={t("railInstance")}
        >
          <button
            type="button"
            className="cloud-agent-rail-drawer"
            aria-expanded={railOpen}
            onClick={() => setRailOpen((open) => !open)}
          >
            <span>{t("railInstance")} · {statusText(row, t)}</span>
            <span className="cloud-agent-rail-drawer-action">
              {railOpen ? t("railCollapse") : t("railExpand")} <ChevronDownIcon />
            </span>
          </button>
          <div className="cloud-agent-rail-cards">
            <section className="cloud-agent-rail-card">
              <header>
                <h3>{t("railInstance")}</h3>
                <span className={`cloud-agent-status-pill ${cloudAgentTone(row)}`}>
                  {statusText(row, t)}
                </span>
              </header>
              <dl>
                <div><dt>{t("railStatus")}</dt><dd>{statusText(row, t)}</dd></div>
                <div><dt>{t("railSandbox")}</dt><dd>{shortSessionId(row.sandboxSessionId) || "—"}</dd></div>
                <div><dt>{t("railThread")}</dt><dd>{shortThreadId(row.threadId) || "—"}</dd></div>
                <div><dt>{t("railCreated")}</dt><dd>{formatCreatedAt(row.createdAt, locale) || "—"}</dd></div>
              </dl>
            </section>
            <section className="cloud-agent-rail-card">
              <header>
                <h3>{t("railBot")}</h3>
                <span className="cloud-agent-identity bot">{t("identityBot")}</span>
              </header>
              <dl>
                <div><dt>{t("railName")}</dt><dd>{row.botName || "—"}</dd></div>
                <div><dt>appId</dt><dd>{row.appId || "—"}</dd></div>
                <div><dt>{t("railProfile")}</dt><dd>{row.profileName || "—"}</dd></div>
              </dl>
            </section>
            <section className="cloud-agent-rail-card">
              <header>
                <h3>{t("railUser")}</h3>
                <span
                  className={`cloud-agent-identity ${
                    row.identity === "bot+user"
                      ? row.userExpired
                        ? "expired"
                        : "authorized"
                      : "bot"
                  }`}
                >
                  {row.identity === "bot+user"
                    ? row.userExpired
                      ? t("identityUserExpired")
                      : t("identityUserAuthorized")
                    : t("railUserNone")}
                </span>
              </header>
              <UserAuthCard
                api={api}
                compact
                auth={
                  row.identity === "bot+user" && row.userExpiryLabel
                    ? {
                        ...auth,
                        state: row.userExpired ? "expired" : "authorized",
                        expiryLabel: row.userExpiryLabel,
                      }
                    : auth
                }
                profileName={row.profileName}
                onChange={setAuth}
              />
            </section>
          </div>
        </aside>
      </div>

      <footer className="cloud-agent-composer">
        <textarea
          value={draft}
          placeholder={unavailable ? t("composerDisabled") : t("composerPlaceholder")}
          aria-label={t("composerPlaceholder")}
          aria-describedby={unavailable ? "cloud-agent-composer-reason" : undefined}
          disabled={unavailable}
          onChange={(event) => {
            setDraft(event.target.value);
            if (sendFailure) {
              setSendFailure(null);
            }
          }}
          onKeyDown={(event) => {
            if (
              (event.metaKey || event.ctrlKey) &&
              event.key === "Enter" &&
              !event.nativeEvent.isComposing
            ) {
              event.preventDefault();
              void send();
            }
          }}
        />
        {unavailable ? (
          <span id="cloud-agent-composer-reason" className="cloud-agent-composer-reason">
            {t("composerDisabled")}
          </span>
        ) : null}
        {sendFailure ? (
          <span className="cloud-agent-composer-error" role="status">
            {t("sendFailed")}
          </span>
        ) : null}
        <button
          type="button"
          className="cloud-agent-send"
          aria-label={t("send")}
          disabled={unavailable || sending || !draft.trim()}
          onClick={() => void send()}
        >
          <SendIcon />
        </button>
      </footer>
    </section>
  );
}

const EMPTY_MATCHES: Set<string> = new Set();

function CloudAgentUnavailableAlert({
  row,
  onReload,
}: {
  row: CloudAgentRow;
  onReload: () => void;
}) {
  const { t } = useI18n("cloudAgent");
  const delivery =
    row.messageDelivery === "delivered"
      ? t("delivered")
      : row.messageDelivery === "undelivered"
        ? t("undelivered")
        : t("deliveryUnknown");
  return (
    <div className="cloud-agent-alert" role="alert">
      <strong>
        {t("unavailableTitle")}
        {row.errorCode ? ` · ${row.errorCode}` : ""}
      </strong>
      {row.errorMessage ? <p>{row.errorMessage}</p> : null}
      <p className="cloud-agent-alert-facts">
        <span>{t("unavailableWhere")}：{statusText(row, t)}{row.botName ? ` · bot ${row.botName}` : ""}</span>
        <span>{t("unavailableDelivery")}：{delivery}</span>
      </p>
      <p className="cloud-agent-alert-note">{t("retryUnavailable")}</p>
      <button type="button" className="cloud-agent-secondary" onClick={onReload}>
        {t("refresh")}
      </button>
    </div>
  );
}

export function UserAuthCard({
  auth,
  onChange,
  profileName,
  api,
  compact = false,
}: {
  auth: CloudAgentDeviceAuth;
  onChange: (auth: CloudAgentDeviceAuth) => void;
  profileName: string;
  api: CloudAgentApi;
  compact?: boolean;
}) {
  const { t } = useI18n("cloudAgent");
  const [expanded, setExpanded] = useState(!compact);
  const [busy, setBusy] = useState(false);
  const [copied, setCopied] = useState(false);
  const [countdown, setCountdown] = useState(auth.expiresInSec);
  const [failure, setFailure] = useState<CloudAgentFailure | null>(null);
  const regenerateRef = useRef<HTMLButtonElement | null>(null);
  const wasExpiredRef = useRef(false);
  const reportedExpiryRef = useRef(false);

  useEffect(() => {
    setCountdown(auth.expiresInSec);
    reportedExpiryRef.current = false;
  }, [auth.expiresInSec, auth.state]);

  useEffect(() => {
    if (auth.state !== "waiting" || countdown <= 0) {
      return;
    }
    const timer = window.setInterval(() => {
      setCountdown((value) => (value > 0 ? value - 1 : 0));
    }, 1000);
    return () => window.clearInterval(timer);
  }, [auth.state, countdown]);

  useEffect(() => {
    // The device code has a real deadline; once the local countdown hits zero
    // the waiting state is over even before the backend poll says so.
    if (
      auth.state === "waiting" &&
      countdown <= 0 &&
      !reportedExpiryRef.current
    ) {
      reportedExpiryRef.current = true;
      onChange({ ...auth, state: "expired" });
    }
  }, [auth, countdown, onChange]);

  useEffect(() => {
    if (auth.state === "expired" && !wasExpiredRef.current) {
      wasExpiredRef.current = true;
      regenerateRef.current?.focus();
    }
    if (auth.state !== "expired") {
      wasExpiredRef.current = false;
    }
  }, [auth.state]);

  async function begin() {
    setBusy(true);
    setFailure(null);
    const result = await api.beginUserAuth(profileName);
    setBusy(false);
    if (result.ok) {
      onChange(result.data);
      setExpanded(true);
    } else {
      setFailure(result);
    }
  }

  async function poll() {
    setBusy(true);
    const result = await api.pollUserAuth(profileName);
    setBusy(false);
    if (result.ok) {
      onChange(result.data);
      if (result.data.state === "authorized") {
        setExpanded(false);
      }
    } else {
      setFailure(result);
    }
  }

  function copyCode() {
    void navigator.clipboard?.writeText(auth.userCode).catch(() => {});
    setCopied(true);
    window.setTimeout(() => setCopied(false), 1500);
  }

  function clearAuth() {
    onChange({ ...EMPTY_AUTH });
  }

  if (auth.state === "authorized" && !expanded) {
    return (
      <div className="cloud-agent-auth-summary" role="status">
        <span>
          {auth.userName && auth.expiryLabel
            ? t("authAuthorized", { name: auth.userName, expiry: auth.expiryLabel })
            : t("authAuthorizedGeneric")}
        </span>
        <button type="button" className="cloud-agent-text-button" onClick={clearAuth}>
          {t("authRevoke")}
        </button>
      </div>
    );
  }

  return (
    <details
      className={`cloud-agent-auth${expanded ? " open" : ""}`}
      open={expanded}
      onToggle={(event) => setExpanded(event.currentTarget.open)}
    >
      <summary>
        <span className="cloud-agent-auth-title">
          {t("authTitle")}
          <span className="cloud-agent-optional">{t("optional")}</span>
        </span>
      </summary>
      <p className="cloud-agent-auth-body">{t("authBody")}</p>
      {failure ? (
        <p className="cloud-agent-auth-error" role="alert">
          {failure.code === "tool_unavailable" ? t("authUnavailable") : failure.message}
        </p>
      ) : null}
      {auth.state === "idle" ? (
        <div className="cloud-agent-auth-idle">
          <span>{t("authIdleHint")}</span>
          <button
            type="button"
            className="cloud-agent-secondary"
            disabled={busy}
            onClick={() => void begin()}
          >
            {t("railAuthorizeUser")}
          </button>
        </div>
      ) : null}
      {auth.state === "waiting" ? (
        <div className="cloud-agent-auth-waiting">
          <div className="cloud-agent-qr">
            {auth.qrDataUrl ? (
              <img src={auth.qrDataUrl} alt={t("authQrAlt")} />
            ) : (
              <span className="cloud-agent-qr-placeholder" aria-hidden="true" />
            )}
          </div>
          <div className="cloud-agent-auth-detail">
            <p>{t("authScan")}</p>
            <p className="cloud-agent-auth-scope">{t("authScope")}</p>
            <div className="cloud-agent-auth-code">
              <code>{auth.userCode}</code>
              <button type="button" className="cloud-agent-text-button" onClick={copyCode}>
                {copied ? t("copied") : t("authCopy")}
              </button>
            </div>
            {auth.verificationUrl ? (
              <a
                className="cloud-agent-auth-link"
                href={auth.verificationUrl}
                target="_blank"
                rel="noopener"
              >
                {auth.verificationUrl}
              </a>
            ) : null}
            <p className="cloud-agent-auth-countdown" aria-live="off">
              {t("authWaiting", { time: formatCountdown(countdown) })}
            </p>
          </div>
        </div>
      ) : null}
      {auth.state === "expired" ? (
        <div className="cloud-agent-auth-expired">
          <p className="cloud-agent-auth-alert" role="status" aria-live="polite">
            {t("authExpired")}
          </p>
          <p>{t("authExpiredBody")}</p>
          <div className="cloud-agent-auth-expired-actions">
            <button
              ref={regenerateRef}
              type="button"
              className="cloud-agent-secondary"
              disabled={busy}
              onClick={() => void begin()}
            >
              {t("authRegenerate")}
            </button>
            <span className="cloud-agent-auth-hint">{t("authRegenerateHint")}</span>
            <button type="button" className="cloud-agent-text-button" onClick={clearAuth}>
              {t("authSkip")}
            </button>
          </div>
        </div>
      ) : null}
      {auth.state === "waiting" ? (
        <div className="cloud-agent-auth-footer">
          <button type="button" className="cloud-agent-text-button" onClick={clearAuth}>
            {t("authSkip")}
          </button>
          <button type="button" className="cloud-agent-primary" disabled>
            {t("authWaitingButton")}
          </button>
          <button
            type="button"
            className="cloud-agent-text-button"
            disabled={busy}
            onClick={() => void poll()}
          >
            {t("refresh")}
          </button>
        </div>
      ) : null}
    </details>
  );
}
