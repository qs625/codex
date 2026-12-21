import "../i18n/catalogs/cloudAgent";
import QRCode from "qrcode";
import { useI18n } from "../i18n/react";
import {
  useCallback,
  useEffect,
  useRef,
  useState,
} from "react";
import {
  formatCountdown,
  isValidAgentName,
  type CloudAgentApi,
  type CloudAgentBuiltinModel,
  type CloudAgentDeviceAuth,
  type CloudAgentFailure,
  type CloudAgentProfile,
} from "../lib/cloudAgent";
import "./CloudAgentConsole.css";

const EMPTY_AUTH: CloudAgentDeviceAuth = {
  state: "idle",
  verificationUrl: "",
  userCode: "",
  qrDataUrl: null,
  expiresInSec: 0,
  userName: null,
  expiryLabel: null,
};

type ReasoningEffort = "low" | "medium" | "high";

const REASONING_EFFORTS: ReasoningEffort[] = ["low", "medium", "high"];

type CreateDraft = {
  name: string;
  description: string;
  mode: "reuse" | "new";
  profileName: string;
  builtinModel: string;
  reasoningEffort: ReasoningEffort;
  /// Raw text from the optional context input; empty means the model default.
  contextWindow: string;
};

const EMPTY_DRAFT: CreateDraft = {
  name: "",
  description: "",
  mode: "new",
  profileName: "",
  builtinModel: "",
  reasoningEffort: "high",
  contextWindow: "",
};

type BotSetup = {
  state: "idle" | "starting" | "pending" | "ready" | "failed" | "expired";
  setupId: string | null;
  url: string | null;
  appId: string | null;
  message: string | null;
  warnings: string[];
};

const EMPTY_BOT_SETUP: BotSetup = {
  state: "idle",
  setupId: null,
  url: null,
  appId: null,
  message: null,
  warnings: [],
};

/// Reuse is gated on a backend tool that can bind an existing profile without
/// its secret. Until then the card is disabled with an explicit reason.
const REUSE_AVAILABLE = false;

export function CloudAgentCreateWizard({
  api,
  onClose,
  onCreated,
}: {
  api: CloudAgentApi;
  onClose: () => void;
  /// `failure` is set only for a partial success (instance exists, bind/send
  /// failed) so the caller can warn instead of silently reporting success.
  onCreated: (failure?: CloudAgentFailure, threadId?: string) => void;
}) {
  const { t } = useI18n("cloudAgent");
  const [step, setStep] = useState<1 | 2 | 3 | 4>(1);
  const [draft, setDraft] = useState<CreateDraft>(EMPTY_DRAFT);
  const [profiles, setProfiles] = useState<CloudAgentProfile[]>([]);
  const [profilesLoading, setProfilesLoading] = useState(false);
  const [profilesFailure, setProfilesFailure] = useState<CloudAgentFailure | null>(null);
  const [models, setModels] = useState<CloudAgentBuiltinModel[]>([]);
  const [modelsLoading, setModelsLoading] = useState(false);
  const [modelsFailure, setModelsFailure] = useState<CloudAgentFailure | null>(null);
  const [modelsReloadToken, setModelsReloadToken] = useState(0);
  const [contextTouched, setContextTouched] = useState(false);
  const [auth, setAuth] = useState<CloudAgentDeviceAuth>(EMPTY_AUTH);
  const [bot, setBot] = useState<BotSetup>(EMPTY_BOT_SETUP);
  const [starting, setStarting] = useState(false);
  const [startFailure, setStartFailure] = useState<CloudAgentFailure | null>(null);
  const [nameTouched, setNameTouched] = useState(false);
  const dialogRef = useRef<HTMLElement | null>(null);
  const botPollTokenRef = useRef(0);
  const mountedRef = useRef(true);
  const startSessionRef = useRef(0);

  useEffect(() => {
    mountedRef.current = true;
    return () => {
      mountedRef.current = false;
      botPollTokenRef.current += 1;
    };
  }, []);

  const nameValid = isValidAgentName(draft.name);
  const nameEmpty = draft.name.trim().length === 0;
  const showNameError = nameTouched && !nameValid;
  const selectedProfile =
    profiles.find((profile) => profile.name === draft.profileName) ?? null;
  const selectedModel =
    models.find((model) => model.id === draft.builtinModel) ?? null;
  const contextTrimmed = draft.contextWindow.trim();
  const contextNumber = contextTrimmed === "" ? null : Number(contextTrimmed);
  const contextInteger =
    contextNumber !== null && Number.isInteger(contextNumber) && contextNumber > 0
      ? contextNumber
      : null;
  const contextInvalid =
    contextTrimmed !== "" &&
    (contextInteger === null ||
      (selectedModel?.maxContextWindow != null &&
        contextInteger > selectedModel.maxContextWindow));
  const showContextError = contextTouched && contextInvalid;
  const modelStepValid = draft.builtinModel !== "" && !contextInvalid;

  const closeWizard = useCallback(() => {
    botPollTokenRef.current += 1;
    startSessionRef.current += 1;
    onClose();
  }, [onClose]);

  useEffect(() => {
    const onKeyDown = (event: KeyboardEvent) => {
      if (event.key === "Tab") {
        // Keep focus inside the modal; the page behind it is not inert.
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
      if (event.key !== "Escape") {
        return;
      }
      event.preventDefault();
      closeWizard();
    };
    document.addEventListener("keydown", onKeyDown);
    return () => document.removeEventListener("keydown", onKeyDown);
  }, [closeWizard]);

  useEffect(() => {
    if (step !== 2) {
      return;
    }
    let cancelled = false;
    setModelsLoading(true);
    void api.listBuiltinModels().then((result) => {
      if (cancelled) {
        return;
      }
      setModelsLoading(false);
      if (result.ok) {
        setModels(result.data);
        setModelsFailure(null);
        // Preselect the first model so the user can accept the catalog
        // default, while still letting them pick a different one.
        setDraft((current) =>
          current.builtinModel ||
          result.data.some((model) => model.id === current.builtinModel)
            ? current
            : { ...current, builtinModel: result.data[0]?.id ?? "" },
        );
      } else {
        setModels([]);
        setModelsFailure(result);
      }
    });
    return () => {
      cancelled = true;
    };
  }, [api, step, modelsReloadToken]);

  useEffect(() => {
    if (step !== 3) {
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

  function skipBot() {
    if (bot.state !== "ready") {
      botPollTokenRef.current += 1;
      setBot(EMPTY_BOT_SETUP);
    }
    setStep(4);
  }

  function pollBot(token: number, setupId: string, url: string | null) {
    window.setTimeout(() => {
      if (!mountedRef.current || token !== botPollTokenRef.current) {
        return;
      }
      void api.pollBotSetup(setupId).then((result) => {
        if (!mountedRef.current || token !== botPollTokenRef.current) {
          return;
        }
        if (!result.ok) {
          setBot({
            ...EMPTY_BOT_SETUP,
            state: "failed",
            message: result.message,
          });
          return;
        }
        const status = result.data;
        if (status.state === "pending") {
          setBot((current) => ({ ...current, state: "pending" }));
          pollBot(token, setupId, url);
          return;
        }
        if (status.state === "ready") {
          setBot({
            state: "ready",
            setupId,
            url,
            appId: status.appId || null,
            message: null,
            warnings: status.warnings,
          });
          return;
        }
        setBot({
          ...EMPTY_BOT_SETUP,
          state: status.state,
          message: status.message || null,
        });
      }, () => {
        if (mountedRef.current && token === botPollTokenRef.current) {
          setBot({ ...EMPTY_BOT_SETUP, state: "failed", message: t("botStartFailed") });
        }
      });
    }, 2000);
  }

  function startBotSetup() {
    const token = ++botPollTokenRef.current;
    setBot({ ...EMPTY_BOT_SETUP, state: "starting" });
    void api.startBotSetup(draft.name.trim()).then((result) => {
      if (!mountedRef.current || token !== botPollTokenRef.current) {
        return;
      }
      if (!result.ok) {
        setBot({ ...EMPTY_BOT_SETUP, state: "failed", message: result.message });
        return;
      }
      // The Feishu authorization page belongs in the user's system browser,
      // not an Electron popup window. Fall back to window.open only when the
      // desktop bridge is unavailable (plain web preview).
      if (result.data.url) {
        const desktop = window.codexDesktop;
        if (desktop?.openLink) {
          void desktop.openLink(result.data.url).catch(() => {});
        } else {
          window.open(result.data.url, "_blank", "noopener,noreferrer");
        }
      }
      setBot({
        state: "pending",
        setupId: result.data.setupId,
        url: result.data.url,
        appId: null,
        message: null,
        warnings: [],
      });
      pollBot(token, result.data.setupId, result.data.url);
    }, () => {
      if (mountedRef.current && token === botPollTokenRef.current) {
        setBot({ ...EMPTY_BOT_SETUP, state: "failed", message: t("botStartFailed") });
      }
    });
  }

  async function start() {
    if (starting) {
      return;
    }
    const session = ++startSessionRef.current;
    setStarting(true);
    setStartFailure(null);
    const bindBot =
      draft.mode === "new" && bot.state === "ready" && bot.setupId
        ? { botSetupId: bot.setupId }
        : {};
    const builtinModel = draft.builtinModel.trim();
    const contextWindow = contextInteger;
    const result = await api.spawnInstance({
      name: draft.name.trim(),
      description: draft.description.trim(),
      ...bindBot,
      ...(builtinModel ? { builtinModel } : {}),
      reasoningEffort: draft.reasoningEffort,
      ...(contextWindow !== null ? { contextWindow } : {}),
    });
    if (!mountedRef.current || session !== startSessionRef.current) {
      return;
    }
    setStarting(false);
    if (result.ok) {
      onCreated(undefined, result.data.threadId);
      return;
    }
    // A partial failure already created the instance. Close the wizard so the
    // user cannot spawn a duplicate; the caller shows the new instance plus a
    // warning that the bot binding did not complete.
    if (result.threadId) {
      onCreated(result, result.threadId);
      return;
    }
    setStartFailure(result);
  }

  const steps: Array<{ index: 1 | 2 | 3 | 4; label: string }> = [
    { index: 1, label: t("stepBasic") },
    { index: 2, label: t("stepModel") },
    { index: 3, label: t("stepBind") },
    { index: 4, label: t("stepConfirm") },
  ];

  const identityLabel =
    selectedProfile?.userReady || auth.state === "authorized" ? "bot + user" : "bot";

  const wizard = (
    <div
      className="cloud-agent-wizard-layer"
      onMouseDown={(event) => {
        if (event.target === event.currentTarget) {
          closeWizard();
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
        <button type="button" className="cloud-agent-text-button" onClick={closeWizard}>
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
            </section>
          ) : null}

          {step === 2 ? (
            <StepModel
              draft={draft}
              models={models}
              modelsLoading={modelsLoading}
              modelsFailure={modelsFailure}
              selectedModel={selectedModel}
              contextTrimmed={contextTrimmed}
              contextInvalid={contextInvalid}
              showContextError={showContextError}
              onChange={update}
              onContextBlur={() => setContextTouched(true)}
              onRetryModels={() => setModelsReloadToken((current) => current + 1)}
            />
          ) : null}

          {step === 3 ? (
            <StepBindBot
              draft={draft}
              bot={bot}
              profiles={profiles}
              profilesLoading={profilesLoading}
              profilesFailure={profilesFailure}
              selectedProfile={selectedProfile}
              auth={auth}
              api={api}
              onAuthChange={setAuth}
              onChange={update}
              onStartBot={startBotSetup}
            />
          ) : null}

          {step === 4 ? (
            <StepConfirm
              draft={draft}
              model={selectedModel}
              contextWindow={contextInteger}
              profile={selectedProfile}
              identity={identityLabel}
              boundAppId={draft.mode === "new" && bot.state === "ready" ? bot.appId : null}
            />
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
                  <div>
                    <dt>{t("modelLabel")}</dt>
                    <dd>{selectedModel?.displayName || selectedModel?.id || t("modelChoose")}</dd>
                  </div>
                  <div><dt>{t("reasoningLabel")}</dt><dd>{draft.reasoningEffort}</dd></div>
                  <div>
                    <dt>{t("contextLabel")}</dt>
                    <dd>
                      {contextInteger !== null
                        ? contextInteger.toLocaleString("en-US")
                        : t("contextDefaultShort")}
                    </dd>
                  </div>
                </dl>
              </section>
              <section className="cloud-agent-panel cloud-agent-note-card">
                <h3>{t("modelNoteTitle")}</h3>
                <p>{t("modelNoteBody")}</p>
              </section>
            </>
          ) : null}
          {step === 3 ? (
            <>
              <section className="cloud-agent-panel cloud-agent-will-create">
                <h3>{t("willCreate")}</h3>
                <dl>
                  <div><dt>{t("nameLabel")}</dt><dd>{draft.name || "—"}</dd></div>
                  <div><dt>{t("controlService")}</dt><dd>sia.cp.morpheus_control</dd></div>
                  <div>
                    <dt>{t("modelLabel")}</dt>
                    <dd>{selectedModel?.displayName || selectedModel?.id || "—"}</dd>
                  </div>
                  <div>
                    <dt>{t("botBinding")}</dt>
                    <dd>
                      {draft.mode === "new"
                        ? bot.state === "ready" && bot.appId
                          ? bot.appId
                          : t("confirmBotUnbound")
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
                <p>bot 身份只需要飞书 bot 授权，零授权成本，能力限于机器人可见范围。</p>
                <p>user 身份以真人身份操作（读私聊、代表你发消息），需要走 device flow 授权，token 会过期。</p>
              </section>
            </>
          ) : null}
          {step === 4 ? (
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

      {step === 4 ? (
        <section className="cloud-agent-panel cloud-agent-start-card">
          <h3>{t("startTitle")}</h3>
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
            onClick={() =>
              setStep((current) => (current > 1 ? ((current - 1) as 1 | 2 | 3) : current))
            }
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
              {t("nextModel")}
            </button>
          ) : null}
          {step === 2 ? (
            <button
              type="button"
              className="cloud-agent-primary"
              disabled={!modelStepValid}
              onClick={() => setStep(3)}
            >
              {t("nextBind")}
            </button>
          ) : null}
          {step === 3 ? (
            <>
              <button
                type="button"
                className="cloud-agent-secondary"
                onClick={skipBot}
              >
                {t("skipBot")}
              </button>
              <button
                type="button"
                className="cloud-agent-primary"
                onClick={() => {
                  if (bot.state === "ready" || draft.mode === "reuse") {
                    setStep(4);
                    return;
                  }
                  skipBot();
                }}
              >
                {t("nextConfirm")}
              </button>
            </>
          ) : null}
          {step === 4 ? (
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

    </section>
    </div>
  );

  return wizard;
}

function StepModel({
  draft,
  models,
  modelsLoading,
  modelsFailure,
  selectedModel,
  contextTrimmed,
  contextInvalid,
  showContextError,
  onChange,
  onContextBlur,
  onRetryModels,
}: {
  draft: CreateDraft;
  models: CloudAgentBuiltinModel[];
  modelsLoading: boolean;
  modelsFailure: CloudAgentFailure | null;
  selectedModel: CloudAgentBuiltinModel | null;
  contextTrimmed: string;
  contextInvalid: boolean;
  showContextError: boolean;
  onChange: (patch: Partial<CreateDraft>) => void;
  onContextBlur: () => void;
  onRetryModels: () => void;
}) {
  const { t } = useI18n("cloudAgent");
  const defaultContext = selectedModel?.contextWindow ?? null;
  const maxContext = selectedModel?.maxContextWindow ?? null;
  const contextPlaceholder =
    defaultContext !== null
      ? `${t("contextDefaultPlaceholder")} ${defaultContext.toLocaleString("en-US")}`
      : t("contextDefaultPlaceholder");
  return (
    <section className="cloud-agent-panel cloud-agent-model-step">
      <h2>{t("stepModel")}</h2>
      <p className="cloud-agent-panel-sub">{t("modelCardBody")}</p>

      {modelsLoading ? (
        <p className="cloud-agent-panel-sub" role="status">
          {t("modelsLoading")}
        </p>
      ) : null}
      {modelsFailure ? (
        <div className="cloud-agent-auth-error" role="alert">
          <p>
            {modelsFailure.code === "tool_unavailable"
              ? t("modelsUnavailable")
              : modelsFailure.message || t("modelsFailed")}
          </p>
          <button
            type="button"
            className="cloud-agent-secondary"
            onClick={onRetryModels}
          >
            {t("modelsRetry")}
          </button>
        </div>
      ) : null}

      {!modelsLoading && !modelsFailure && models.length === 0 ? (
        <p className="cloud-agent-panel-sub" role="status">
          {t("modelsEmpty")}
        </p>
      ) : null}

      {models.length > 0 ? (
        <>
          <label className="cloud-agent-field">
            <span>{t("modelLabel")}</span>
            <select
              value={draft.builtinModel}
              disabled={modelsLoading}
              onChange={(event) => onChange({ builtinModel: event.target.value })}
            >
              <option value="" disabled>
                {t("modelChoose")}
              </option>
              {models.map((model) => (
                <option key={model.id} value={model.id}>
                  {model.displayName || model.id}
                </option>
              ))}
            </select>
            {selectedModel ? (
              <small>
                {selectedModel.id}
                {defaultContext !== null
                  ? ` · ${t("modelContextHint", {
                      context: defaultContext.toLocaleString("en-US"),
                    })}`
                  : ""}
              </small>
            ) : null}
          </label>

          <label className="cloud-agent-field">
            <span>{t("reasoningLabel")}</span>
            <select
              value={draft.reasoningEffort}
              onChange={(event) =>
                onChange({
                  reasoningEffort: event.target.value as ReasoningEffort,
                })
              }
            >
              {REASONING_EFFORTS.map((effort) => (
                <option key={effort} value={effort}>
                  {t(
                    effort === "low"
                      ? "reasoningLow"
                      : effort === "medium"
                        ? "reasoningMedium"
                        : "reasoningHigh",
                  )}
                </option>
              ))}
            </select>
            <small>{t("reasoningHint")}</small>
          </label>

          <label className="cloud-agent-field">
            <span>
              {t("contextLabel")}
              <em className="cloud-agent-optional">{t("optional")}</em>
            </span>
            <input
              inputMode="numeric"
              value={draft.contextWindow}
              placeholder={contextPlaceholder}
              aria-invalid={showContextError || undefined}
              aria-describedby={
                showContextError ? "cloud-agent-context-error" : undefined
              }
              onBlur={onContextBlur}
              onChange={(event) =>
                onChange({ contextWindow: event.target.value })
              }
            />
            {showContextError ? (
              <small id="cloud-agent-context-error" className="cloud-agent-field-error">
                {contextInvalid && contextTrimmed !== ""
                  ? maxContext !== null &&
                    Number(contextTrimmed) > maxContext
                    ? t("contextTooLarge", {
                        max: maxContext.toLocaleString("en-US"),
                      })
                    : t("contextInvalid")
                  : ""}
              </small>
            ) : (
              <small>
                {maxContext !== null
                  ? t("contextMaxHint", {
                      max: maxContext.toLocaleString("en-US"),
                    })
                  : t("contextHint")}
              </small>
            )}
          </label>
        </>
      ) : null}
    </section>
  );
}

function StepBindBot({
  draft,
  bot,
  profiles,
  profilesLoading,
  profilesFailure,
  selectedProfile,
  auth,
  api,
  onAuthChange,
  onChange,
  onStartBot,
}: {
  draft: CreateDraft;
  bot: BotSetup;
  profiles: CloudAgentProfile[];
  profilesLoading: boolean;
  profilesFailure: CloudAgentFailure | null;
  selectedProfile: CloudAgentProfile | null;
  auth: CloudAgentDeviceAuth;
  api: CloudAgentApi;
  onAuthChange: (auth: CloudAgentDeviceAuth) => void;
  onChange: (patch: Partial<CreateDraft>) => void;
  onStartBot: () => void;
}) {
  const { t } = useI18n("cloudAgent");
  const [qrDataUrl, setQrDataUrl] = useState<string | null>(null);
  const [qrFailed, setQrFailed] = useState(false);

  useEffect(() => {
    let cancelled = false;
    setQrDataUrl(null);
    setQrFailed(false);
    if (bot.state !== "pending" || !bot.url) {
      return;
    }
    void QRCode.toDataURL(bot.url, {
      errorCorrectionLevel: "M",
      margin: 1,
      width: 192,
    })
      .then((dataUrl) => {
        if (!cancelled) {
          setQrDataUrl(dataUrl);
        }
      })
      .catch(() => {
        if (!cancelled) {
          setQrFailed(true);
        }
      });
    return () => {
      cancelled = true;
    };
  }, [bot.state, bot.url]);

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
            {bot.state === "idle" ||
            bot.state === "failed" ||
            bot.state === "expired" ? (
              <>
                {bot.state !== "idle" ? (
                  <p className="cloud-agent-auth-error" role="alert">
                    {bot.message || t("botStartFailed")}
                  </p>
                ) : null}
                <button
                  type="button"
                  className="cloud-agent-primary"
                  onClick={onStartBot}
                >
                  {bot.state === "idle" ? t("botCreateButton") : t("botRetry")}
                </button>
              </>
            ) : null}
            {bot.state === "starting" ? (
              <p className="cloud-agent-panel-sub">{t("botCreating")}</p>
            ) : null}
            {bot.state === "pending" || bot.state === "ready" ? (
              <>
                <p className="cloud-agent-panel-sub">{t("botOpenInFeishu")}</p>
                {bot.state === "pending" && bot.url ? (
                  <div className="cloud-agent-auth-waiting">
                    <div className="cloud-agent-qr">
                      {qrDataUrl ? (
                        <img src={qrDataUrl} alt={t("botScanHint")} />
                      ) : (
                        <span
                          className="cloud-agent-qr-placeholder"
                          aria-hidden="true"
                        />
                      )}
                    </div>
                    <div className="cloud-agent-auth-detail">
                      <p>{qrFailed ? t("botStartFailed") : t("botScanHint")}</p>
                      <div className="cloud-agent-auth-code">
                        <code>{bot.url}</code>
                      </div>
                      <a
                        className="cloud-agent-auth-link"
                        href={bot.url}
                        target="_blank"
                        rel="noopener"
                      >
                        {t("botOpenLink")}
                      </a>
                    </div>
                  </div>
                ) : bot.url ? (
                  <div className="cloud-agent-auth-code">
                    <code>{bot.url}</code>
                  </div>
                ) : null}
              </>
            ) : null}
            {bot.state === "ready" ? (
              <>
                <div className="cloud-agent-saved-bot" role="status">
                  <span>{t("botCreated", { appId: bot.appId || "" })}</span>
                </div>
                {bot.warnings.length > 0 ? (
                  <BotSetupWarnings warnings={bot.warnings} />
                ) : null}
              </>
            ) : bot.state === "pending" ? (
              <p className="cloud-agent-panel-sub">{t("botWaiting")}</p>
            ) : null}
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

function BotSetupWarnings({ warnings }: { warnings: string[] }) {
  const { t } = useI18n("cloudAgent");
  const missing = warnings.find((item) => item.startsWith("missing_scope: "));
  const applyUrl = warnings.find((item) => item.startsWith("scope_apply_url: "));
  return (
    <div role="alert">
      {missing ? (
        <p className="cloud-agent-auth-error">
          {t("botScopeWarning", {
            scopes: missing.slice("missing_scope: ".length),
          })}
        </p>
      ) : null}
      {applyUrl ? (
        <a
          className="cloud-agent-auth-link"
          href={applyUrl.slice("scope_apply_url: ".length)}
          target="_blank"
          rel="noopener"
        >
          {t("botScopeApply")}
        </a>
      ) : null}
      {warnings
        .filter(
          (item) =>
            !item.startsWith("missing_scope: ") &&
            !item.startsWith("scope_apply_url: "),
        )
        .map((warning) => (
          <p className="cloud-agent-auth-error" key={warning}>
            {warning}
          </p>
        ))}
    </div>
  );
}

function StepConfirm({
  draft,
  model,
  contextWindow,
  profile,
  identity,
  boundAppId,
}: {
  draft: CreateDraft;
  model: CloudAgentBuiltinModel | null;
  contextWindow: number | null;
  profile: CloudAgentProfile | null;
  identity: string;
  boundAppId: string | null;
}) {
  const { t } = useI18n("cloudAgent");
  const defaultContext = model?.contextWindow ?? null;
  return (
    <section className="cloud-agent-panel">
      <h2>{t("confirmTitle")}</h2>
      <dl className="cloud-agent-confirm-list">
        <div><dt>{t("confirmName")}</dt><dd>{draft.name || "—"}</dd></div>
        <div><dt>{t("confirmDescription")}</dt><dd>{draft.description || "—"}</dd></div>
        <div>
          <dt>{t("confirmModel")}</dt>
          <dd>
            {model
              ? `${model.displayName || model.id}（${model.id}）`
              : draft.builtinModel || "—"}
          </dd>
        </div>
        <div>
          <dt>{t("confirmReasoning")}</dt>
          <dd>{draft.reasoningEffort}</dd>
        </div>
        <div>
          <dt>{t("confirmContext")}</dt>
          <dd>
            {contextWindow !== null
              ? contextWindow.toLocaleString("en-US")
              : defaultContext !== null
                ? t("contextDefaultValue", {
                    context: defaultContext.toLocaleString("en-US"),
                  })
                : t("contextDefaultShort")}
          </dd>
        </div>
        <div>
          <dt>{t("confirmBot")}</dt>
          <dd>
            {draft.mode === "new"
              ? boundAppId || t("confirmBotUnbound")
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
