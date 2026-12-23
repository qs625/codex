import { configT } from "../i18n/catalogs/config";
import { useI18n } from "../i18n/react";
import { useEffect, useMemo, useRef, useState, type ChangeEvent } from "react";
import { createPortal } from "react-dom";
import QRCode from "qrcode";
import { ApplicationSettings } from "./ApplicationSettings";
import { CopyIcon, RefreshIcon } from "./icons";

import {
  authActionErrorText,
  pendingLoginFromResponse,
  resolveOpenAiAuthState,
  resolveOpenAiProviderAuthState,
  visibleOpenAiLoginMethods,
  type PendingOpenAiLogin,
} from "../lib/accountSettings";
import {
  buildAndroidConnectionPayload,
  validateAndroidConnectionEndpoint,
} from "../lib/androidConnectionPayload";
import {
  buildConfigSaveParams,
  buildGlobalSettingsSections,
  buildSettingsConfigState,
  createProviderRegistryEntry,
  getUnsetDraftValue,
  isModelOptionsDirty,
  isProviderRegistryDirty,
  isSettingsDirty,
  resetModelOptionDrafts,
  resetFieldDrafts,
  resetProviderRegistryDrafts,
  resolveForcedLoginMethod,
  updateFieldDraft,
  validateSettingsDrafts,
  type ConfigInventoryRow,
  type ConfigFieldState,
  type ModelOptionEntry,
  type ProviderRegistryEntry,
  type ResourceOverviewSection,
  type ResourceOverviewRow,
  type SettingsConfigState,
  type SettingsFieldSection,
} from "../lib/configSettings";
import { toErrorMessage } from "../lib/shared";
import type {
  AccountLoginCompletedNotification,
  ConfigReadResponse,
  ConfigWriteResponse,
  ForcedLoginMethod,
  GetAccountResponse,
  LoginAccountResponse,
} from "../types";

type SettingsPanelStatus = "loading" | "ready" | "saving";
type AccountPanelStatus = "loading" | "ready" | "saving";
type DisplayText = string | (() => string);
const displayText = (value: DisplayText | null) => typeof value === "function" ? value() : value;
type AndroidConnectionInfo = Awaited<
  ReturnType<Window["codexDesktop"]["getAndroidConnectionInfo"]>
>;
type AndroidConnectionDraft = {
  endpoint: string;
  token: string;
  autoEndpoint: string | null;
  autoToken: string | null;
};

export function SettingsPanel({
  onClose,
  workspacePath,
  accountOnly = false,
  embeddedSection,
  embeddedTarget,
}: {
  onClose: () => void;
  workspacePath: string;
  accountOnly?: boolean;
  embeddedSection?: "provider" | "application" | null;
  embeddedTarget?: HTMLElement | null;
}) {
  const { locale } = useI18n("config");
  const presentationSource = useRef<ConfigReadResponse | null>(null);
  const [status, setStatus] = useState<SettingsPanelStatus>("loading");
  const [fields, setFields] = useState<ConfigFieldState[]>([]);
  const [providerRegistry, setProviderRegistry] = useState<
    ProviderRegistryEntry[]
  >([]);
  const [modelOptions, setModelOptions] = useState<ModelOptionEntry[]>([]);
  const [configInventory, setConfigInventory] = useState<ConfigInventoryRow[]>(
    [],
  );
  const [resourceOverview, setResourceOverview] = useState<
    ResourceOverviewSection[]
  >([]);
  const [userConfigPath, setUserConfigPath] = useState<string | null>(null);
  const [userVersion, setUserVersion] = useState<string | null>(null);
  const [forcedLoginMethod, setForcedLoginMethod] =
    useState<ForcedLoginMethod | null>(null);
  const [accountResponse, setAccountResponse] =
    useState<GetAccountResponse | null>(null);
  const [accountStatus, setAccountStatus] =
    useState<AccountPanelStatus>("loading");
  const [apiKeyDraft, setApiKeyDraft] = useState("");
  const [pendingLogin, setPendingLogin] = useState<PendingOpenAiLogin | null>(
    null,
  );
  const [authError, setAuthError] = useState<DisplayText | null>(null);
  const completedLogin = useRef<string | null>(null);
  const pendingLoginRef = useRef(pendingLogin);
  const startingLogin = useRef(false);
  const earlyLoginCompletions = useRef<AccountLoginCompletedNotification[]>([]);
  const accountReadSequence = useRef(0);
  const authMutation = useRef(false);
  const [authMutationBusy, setAuthMutationBusy] = useState(false);
  const [error, setError] = useState<DisplayText | null>(null);
  const [notice, setNotice] = useState<(() => string) | null>(null);
  const [androidDraft, setAndroidDraft] = useState<AndroidConnectionDraft>({
    endpoint: "",
    token: "",
    autoEndpoint: null,
    autoToken: null,
  });
  const [androidConnectionInfo, setAndroidConnectionInfo] =
    useState<AndroidConnectionInfo | null>(null);
  const dirty = useMemo(
    () =>
      isSettingsDirty(fields) ||
      isProviderRegistryDirty(providerRegistry) ||
      isModelOptionsDirty(modelOptions),
    [fields, providerRegistry, modelOptions],
  );
  const unsetValue = getUnsetDraftValue();
  const presentation = useMemo(() => presentationSource.current ? buildSettingsConfigState(presentationSource.current) : null, [fields, locale]);
  const globalSections = useMemo(
    () => {
      const localized = presentation?.fields ?? [];
      return buildGlobalSettingsSections(fields.map((field) => {
        const next = localized.find((item) => item.keyPath === field.keyPath);
        return next ? { ...field, label: next.label, placeholder: next.placeholder, unsetLabel: next.unsetLabel, options: next.options, originLabel: next.originLabel } : field;
      }));
    },
    [fields, presentation],
  );
  const openAiAuthState = useMemo(
    () => resolveOpenAiProviderAuthState(accountResponse),
    [accountResponse, locale],
  );

  function applyConfigState(
    state: SettingsConfigState,
    fallback: {
      userConfigPath?: string | null;
      userVersion?: string | null;
    } = {},
  ) {
    setFields(state.fields);
    setProviderRegistry(state.providerRegistry);
    setModelOptions(state.modelOptions);
    setConfigInventory(state.configInventory);
    setResourceOverview(state.resourceOverview);
    setUserConfigPath(state.userConfigPath ?? fallback.userConfigPath ?? null);
    setUserVersion(state.userVersion ?? fallback.userVersion ?? null);
    setForcedLoginMethod(state.forcedLoginMethod);
  }

  useEffect(() => {
    if (embeddedSection !== undefined) return;
    const handleKeyDown = (event: KeyboardEvent) => {
      if (event.key === "Escape") {
        event.preventDefault();
        onClose();
      }
    };
    document.addEventListener("keydown", handleKeyDown);
    return () => document.removeEventListener("keydown", handleKeyDown);
  }, [onClose, embeddedSection]);
  useEffect(() => {
    if (embeddedSection !== undefined && embeddedSection !== "provider") setApiKeyDraft("");
  }, [embeddedSection]);

  // Keep the subscription and in-flight login state alive while the user is on
  // another Config workspace section (Account in particular). Visibility is
  // separate from mount lifetime.
  const sectionVisible = embeddedSection !== undefined && embeddedSection !== null;

  useEffect(() => {
    return window.codexDesktop.subscribe((payload) => {
      if (payload.type === "status" && payload.status?.mobileConnection) {
        applyAndroidConnectionInfo(payload.status.mobileConnection);
        return;
      }
      if (payload.type !== "notification" || !payload.notification) {
        return;
      }
      const { method, params } = payload.notification as {
        method: string;
        params?: unknown;
      };
      if (method === "account/updated") {
        void loadAccount();
      }
      if (method === "account/login/completed") {
        handleLoginCompleted(params as AccountLoginCompletedNotification);
      }
    });
  }, [pendingLogin?.loginId]);

  useEffect(() => {
    if (accountOnly) {
      setStatus("ready");
      return;
    }
    let cancelled = false;
    async function loadConfig() {
      setStatus("loading");
      setError(null);
      setNotice(null);
      try {
        const response = (await window.codexDesktop.readConfig({
          includeLayers: true,
          cwd: workspacePath || null,
        })) as ConfigReadResponse;
        if (cancelled) {
          return;
        }
        presentationSource.current = response;
        applyConfigState(buildSettingsConfigState(response));
        setStatus("ready");
      } catch (loadError) {
        if (cancelled) {
          return;
        }
        setError(toErrorMessage(loadError));
        setStatus("ready");
      }
    }
    void loadConfig();
    return () => {
      cancelled = true;
    };
  }, [workspacePath, accountOnly]);

  useEffect(() => {
    if (accountOnly || embeddedSection !== "provider") return;
    let cancelled = false;
    setForcedLoginMethod(null);
    async function loadForcedLoginMethod() {
      try {
        const response = (await window.codexDesktop.readConfig({
          includeLayers: true,
          cwd: workspacePath || null,
        })) as ConfigReadResponse;
        if (!cancelled) {
          setForcedLoginMethod(resolveForcedLoginMethod(response));
        }
      } catch {
        // Provider sign-in controls remain available; app-server still
        // enforces forced_login_method and returns actionable errors.
      }
    }
    void loadForcedLoginMethod();
    return () => {
      cancelled = true;
    };
  }, [accountOnly, embeddedSection, workspacePath]);

  useEffect(() => {
    if (!sectionVisible) return;
    void loadAccount();
  }, [sectionVisible]);

  useEffect(() => {
    if (!sectionVisible) return;
    let cancelled = false;
    async function loadAndroidConnectionInfo() {
      try {
        const response = await window.codexDesktop.getAndroidConnectionInfo();
        if (cancelled) {
          return;
        }
        applyAndroidConnectionInfo(response);
      } catch (loadError) {
        if (!cancelled) {
          setAndroidConnectionInfo({
            enabled: false,
            reason: toErrorMessage(loadError),
          });
        }
      }
    }
    void loadAndroidConnectionInfo();
    return () => {
      cancelled = true;
    };
  }, []);

  function applyAndroidConnectionInfo(response: AndroidConnectionInfo) {
    setAndroidConnectionInfo(response);
    setAndroidDraft((current) =>
      applyAndroidConnectionInfoDraft(current, response),
    );
  }

  async function loadAccount() {
    const sequence = ++accountReadSequence.current;
    const confirmingLogin = pendingLoginRef.current;
    setAccountStatus("loading");
    try {
      const response = (await window.codexDesktop.readAccount({
        refreshToken: false,
      })) as GetAccountResponse;
      if (sequence !== accountReadSequence.current) return;
      setAccountResponse(response);
      if (response.account && confirmingLogin && pendingLoginRef.current?.loginId === confirmingLogin.loginId
        && completedLogin.current === confirmingLogin.loginId) {
        completedLogin.current = null;
        pendingLoginRef.current = null;
        setPendingLogin(null);
        setAuthError(null);
        setNotice(() => () => configT("openaiAuthenticationCompleted"));
      }
    } catch {
      if (sequence === accountReadSequence.current) setAuthError(() => () => configT("accountReadFailed"));
    } finally {
      if (sequence === accountReadSequence.current) setAccountStatus("ready");
    }
  }

  async function saveSettings() {
    const validationErrors = validateSettingsDrafts(providerRegistry, modelOptions);
    if (validationErrors.length > 0) {
      setError(() => () => validationErrors[0] ?? configT("settingsContainInvalidValues"));
      return;
    }
    const params = buildConfigSaveParams(
      fields,
      userVersion,
      providerRegistry,
      modelOptions,
    );
    if (!params) {
      setNotice(() => () => configT("noChangesToSave"));
      return;
    }
    setStatus("saving");
    setError(null);
    setNotice(null);
    try {
      const response = (await window.codexDesktop.batchWriteConfig(
        params,
      )) as ConfigWriteResponse;
      const nextRead = (await window.codexDesktop.readConfig({
        includeLayers: true,
        cwd: workspacePath || null,
      })) as ConfigReadResponse;
      presentationSource.current = nextRead;
      applyConfigState(buildSettingsConfigState(nextRead), {
        userConfigPath: response.filePath,
        userVersion: response.version,
      });
      setNotice(() => () => buildSaveNotice(response.status, Boolean(params.reloadUserConfig)));
    } catch (saveError) {
      setError(toErrorMessage(saveError));
    } finally {
      setStatus("ready");
    }
  }

  function updateDraft(keyPath: string, value: string) {
    setFields((current) => updateFieldDraft(current, keyPath, value));
    setNotice(null);
  }

  function updateProviderEntry(
    id: string,
    patch: Partial<ProviderRegistryEntry>,
  ) {
    setProviderRegistry((current) =>
      current.map((entry) => (entry.id === id ? { ...entry, ...patch } : entry)),
    );
    setNotice(null);
  }

  function updateModelOption(id: string, patch: Partial<ModelOptionEntry>) {
    setModelOptions((current) =>
      current.map((entry) => (entry.id === id ? { ...entry, ...patch } : entry)),
    );
    setNotice(null);
  }

  function handleLoginCompleted(notification: AccountLoginCompletedNotification) {
    const current = pendingLoginRef.current;
    if (!current) {
      if (startingLogin.current) earlyLoginCompletions.current.push(notification);
      return;
    }
    if (notification.loginId !== current.loginId) return;
    if (notification.success) {
      setAuthError(null);
      completedLogin.current = current.loginId;
      void loadAccount();
      return;
    }
    pendingLoginRef.current = null;
    setPendingLogin(null);
    setAuthError(() => () =>
      authActionErrorText(notification.error, configT("openaiAuthenticationFailed")),
    );
    void loadAccount();
  }

  function beginAuthMutation() {
    authMutation.current = true;
    setAuthMutationBusy(true);
    setAccountStatus("saving");
    setAuthError(null);
  }

  function finishAuthMutation() {
    authMutation.current = false;
    setAuthMutationBusy(false);
    setAccountStatus("ready");
  }

  async function startApiKeyLogin() {
    if (authMutation.current || pendingLoginRef.current) return;
    const apiKey = apiKeyDraft.trim();
    if (!apiKey) {
      setAuthError(() => () => configT("enterAnApiKeyBeforeConnecting"));
      return;
    }
    beginAuthMutation();
    try {
      await window.codexDesktop.startAccountLogin({
        type: "apiKey",
        apiKey,
      });
      setApiKeyDraft("");
      setNotice(() => () => configT("apiKeyConnected"));
      await loadAccount();
    } catch (error) {
      setAuthError(() => () =>
        authActionErrorText(error, configT("openaiAuthenticationFailed")),
      );
    } finally {
      finishAuthMutation();
    }
  }

  async function startChatgptLogin() {
    await startManagedLogin({ type: "chatgpt" });
  }

  async function startDeviceLogin() {
    await startManagedLogin({ type: "chatgptDeviceCode" });
  }

  async function startManagedLogin(
    params: { type: "chatgpt" } | { type: "chatgptDeviceCode" },
  ) {
    if (authMutation.current || pendingLoginRef.current) return;
    beginAuthMutation();
    startingLogin.current = true;
    earlyLoginCompletions.current = [];
    try {
      const response = (await window.codexDesktop.startAccountLogin(
        params,
      )) as LoginAccountResponse;
      const nextPending = pendingLoginFromResponse(response);
      completedLogin.current = null;
      pendingLoginRef.current = nextPending;
      setPendingLogin(nextPending);
      startingLogin.current = false;
      const completion = earlyLoginCompletions.current.find((item) => item.loginId === nextPending?.loginId);
      earlyLoginCompletions.current = [];
      if (completion) handleLoginCompleted(completion);
      if (nextPending?.authUrl) {
        await window.codexDesktop.openLink(nextPending.authUrl);
        setNotice(() => () => configT("openedChatgptSigninInYourBrowser"));
      }
    } catch (error) {
      setAuthError(() => () =>
        authActionErrorText(error, configT("openaiAuthenticationFailed")),
      );
    } finally {
      finishAuthMutation();
      startingLogin.current = false;
      earlyLoginCompletions.current = [];
    }
  }

  async function cancelLogin() {
    if (!pendingLogin || authMutation.current) {
      return;
    }
    beginAuthMutation();
    try {
      await window.codexDesktop.cancelAccountLogin({
        loginId: pendingLogin.loginId,
      });
      completedLogin.current = null;
      pendingLoginRef.current = null;
      setPendingLogin(null);
      setNotice(() => () => configT("openaiSigninCanceled"));
      await loadAccount();
    } catch (error) {
      setAuthError(() => () =>
        authActionErrorText(error, configT("cancelLoginFailed")),
      );
    } finally {
      finishAuthMutation();
    }
  }

  async function signOut() {
    if (authMutation.current || pendingLoginRef.current) return;
    beginAuthMutation();
    try {
      await window.codexDesktop.logoutAccount();
      completedLogin.current = null;
      pendingLoginRef.current = null;
      setPendingLogin(null);
      setAuthError(null);
      await loadAccount();
    } catch (error) {
      setAuthError(() => () =>
        authActionErrorText(error, configT("signOutFailed")),
      );
    } finally {
      finishAuthMutation();
    }
  }

  async function switchAccount() {
    if (authMutation.current || pendingLoginRef.current) return;
    beginAuthMutation();
    try {
      await window.codexDesktop.logoutAccount();
    } catch (error) {
      finishAuthMutation();
      setAuthError(() => () =>
        authActionErrorText(error, configT("switchAccountFailed")),
      );
      return;
    }

    // The old credential is gone; refresh the account view and go straight into
    // a fresh ChatGPT browser sign-in so switching is a single user action.
    completedLogin.current = null;
    pendingLoginRef.current = null;
    setPendingLogin(null);
    await loadAccount();
    finishAuthMutation();
    await startManagedLogin({ type: "chatgpt" });
  }

  if (embeddedSection !== undefined) {
    if (!embeddedTarget || embeddedSection === null) return null;
    return createPortal(<div className="config-connections">
      {embeddedSection === "provider" && <>
        <div className="config-section-heading"><h3 id="config-openai-auth" tabIndex={-1}>{configT("providerAccount")}</h3>
          <button type="button" className="config-open-file" title={configT("retryAccountRead")} aria-label={configT("retryAccountRead")}
            disabled={authMutationBusy || accountStatus !== "ready"} onClick={() => void loadAccount()}><RefreshIcon /></button>
        </div>
        <OpenAiAuthControls accountStatus={authMutationBusy ? "saving" : accountStatus} apiKeyDraft={apiKeyDraft}
          authError={displayText(authError)} authState={openAiAuthState}
          onApiKeyChange={setApiKeyDraft} onCancelLogin={() => void cancelLogin()}
          onStartApiKeyLogin={() => void startApiKeyLogin()} onStartChatgptLogin={() => void startChatgptLogin()}
          onStartDeviceLogin={() => void startDeviceLogin()}
          onSignOut={() => void signOut()} onSwitchAccount={() => void switchAccount()}
          onRetryAccount={() => void loadAccount()}
          forcedLoginMethod={forcedLoginMethod}
          pendingLogin={pendingLogin} />
        {notice && <p role="status">{notice()}</p>}
      </>}
      {embeddedSection === "application" && <>
        <ApplicationSettings />
        <AndroidConnectionSection connectionInfo={androidConnectionInfo} endpoint={androidDraft.endpoint} token={androidDraft.token}
          onEndpointChange={(endpoint) => setAndroidDraft((draft) => ({ ...draft, endpoint }))}
          onTokenChange={(token) => setAndroidDraft((draft) => ({ ...draft, token }))} />
      </>}
    </div>, embeddedTarget);
  }
  const panel = (
    <div
      className="settings-layer"
      onMouseDown={(event) => {
        if (event.target === event.currentTarget) {
          onClose();
        }
      }}
    >
      <section
        className="settings-panel"
        aria-label={configT("settings")}
        onMouseDown={(event) => event.stopPropagation()}
      >
        <header className="settings-header">
          <div className="settings-title-block">
            <h2>{accountOnly ? configT("accountConnections") : configT("settings")}</h2>
            {!accountOnly && <span title={userConfigPath ?? undefined}>
              {userConfigPath ?? configT("userConfigtoml")}
            </span>}
          </div>
          <button type="button" className="settings-close" onClick={onClose}>
            {configT("close")}</button>
        </header>

        <div className="settings-body">
          <nav className="settings-nav" aria-label={configT("settingsSections")}>
            <a href="#settings-android-companion">{configT("androidCompanion")}</a>
            <a href="#settings-providers">{configT("providers")}</a>
            {!accountOnly && <><a href="#settings-models">{configT("models")}</a>
            <a href="#settings-editable">{configT("editableConfig")}</a>
            <a href="#settings-all-config">{configT("allConfig")}</a>
            <a href="#settings-resources">{configT("resources")}</a></>}
          </nav>

          <div className="settings-content">
            {status === "loading" ? (
              <div className="settings-state">{configT("loadingConfig")}</div>
            ) : null}

            {error ? (
              <div className="settings-error" role="alert">
                <span>{displayText(error)}</span>
                <button type="button" onClick={() => setError(null)}>
                  {configT("dismiss")}</button>
              </div>
            ) : null}

            {notice ? <div className="settings-notice">{notice()}</div> : null}

            <AndroidConnectionSection
              connectionInfo={androidConnectionInfo}
              endpoint={androidDraft.endpoint}
              onEndpointChange={(value) =>
                setAndroidDraft((current) => ({ ...current, endpoint: value }))
              }
              onTokenChange={(value) =>
                setAndroidDraft((current) => ({ ...current, token: value }))
              }
              token={androidDraft.token}
            />

            <div className="settings-section" id="settings-providers">
              <div className="settings-section-heading">
                <h3>{configT("providers")}</h3>
              </div>
              <div className="settings-provider-list">
                <OpenAiProviderCard
                  accountStatus={authMutationBusy ? "saving" : accountStatus}
                  authError={displayText(authError)}
                  authState={openAiAuthState}
                  apiKeyDraft={apiKeyDraft}
                  onApiKeyChange={setApiKeyDraft}
                  onCancelLogin={() => void cancelLogin()}
                  onRetryAccount={() => void loadAccount()}
                  onStartApiKeyLogin={() => void startApiKeyLogin()}
                  onStartChatgptLogin={() => void startChatgptLogin()}
                  onStartDeviceLogin={() => void startDeviceLogin()}
                  onSignOut={() => void signOut()}
                  onSwitchAccount={() => void switchAccount()}
                  forcedLoginMethod={forcedLoginMethod}
                  pendingLogin={pendingLogin}
                />
              </div>
            </div>

            {!accountOnly && <><div className="settings-section" id="settings-models">
              <div className="settings-section-heading settings-section-heading-row">
                <h3>{configT("configuredModels")}</h3>
              </div>
              <div className="settings-provider-list">
                {modelOptions.filter((entry) => !entry.isDeleted).length ===
                0 ? (
                  <div className="settings-state compact">
                    {configT("noConfiguredModelCatalogEntries")}</div>
                ) : null}
                {modelOptions
                  .filter((entry) => !entry.isDeleted)
                  .map((entry) => (
                    <ModelOptionCard
                      entry={entry}
                      key={entry.id}
                      onChange={updateModelOption}
                    />
                  ))}
              </div>
            </div>

            <div className="settings-section">
              <div className="settings-section-heading settings-section-heading-row">
                <h3>{configT("customProviders")}</h3>
                <button
                  type="button"
                  onClick={() =>
                    setProviderRegistry((current) => [
                      ...current,
                      createProviderRegistryEntry(current),
                    ])
                  }
                >
                  {configT("addProvider2")}</button>
              </div>
              <div className="settings-provider-list">
                {providerRegistry.filter((entry) => !entry.isDeleted).length ===
                0 ? (
                  <div className="settings-state compact">
                    {configT("noCustomProviderRegistryEntries")}</div>
                ) : null}
                {providerRegistry
                  .filter((entry) => !entry.isDeleted)
                  .map((entry) => (
                    <ProviderRegistryCard
                      entry={{ ...entry, readonlyReason: presentation?.providerRegistry.find((item) => item.id === entry.id)?.readonlyReason ?? entry.readonlyReason }}
                      key={entry.id}
                      onChange={updateProviderEntry}
                    />
                  ))}
              </div>
            </div>

            <div className="settings-section" id="settings-editable">
              <div className="settings-section-heading">
                <h3>{configT("editableConfig")}</h3>
              </div>
              {globalSections.length > 0 ? (
                globalSections.map((section) => (
                  <SettingsSectionFields
                    key={section.id}
                    onChange={updateDraft}
                    section={section}
                    unsetValue={unsetValue}
                  />
                ))
              ) : status !== "loading" ? (
                <div className="settings-state">
                  {configT("noEditableConfigValuesFound")}</div>
              ) : null}
            </div>

            <ReadonlyConfigSection rows={presentation?.configInventory ?? configInventory} />
            <ResourceOverview sections={presentation?.resourceOverview ?? resourceOverview} /></>}
          </div>
        </div>

        {!accountOnly && <footer className="settings-actions">
          <div className="settings-status">
            {dirty ? configT("unsavedChanges") : configT("upToDate")}
          </div>
          <div className="settings-action-buttons">
            <button
              type="button"
              onClick={() => {
                setFields((current) => resetFieldDrafts(current));
                setProviderRegistry((current) =>
                  resetProviderRegistryDrafts(current),
                );
                setModelOptions((current) =>
                  resetModelOptionDrafts(current),
                );
                setNotice(null);
              }}
              disabled={!dirty || status === "saving"}
            >
              {configT("revert")}</button>
            <button
              type="button"
              className="primary"
              onClick={() => void saveSettings()}
              disabled={!dirty || status === "saving"}
            >
              {status === "saving" ? configT("saving2") : configT("save")}
            </button>
          </div>
        </footer>}
      </section>
    </div>
  );

  return createPortal(panel, document.body);
}

export function applyAndroidConnectionInfoDraft(
  draft: AndroidConnectionDraft,
  connectionInfo: AndroidConnectionInfo,
): AndroidConnectionDraft {
  if (!connectionInfo.enabled) {
    return draft;
  }
  const followsEndpoint =
    draft.endpoint === "" || draft.endpoint === draft.autoEndpoint;
  const followsToken = draft.token === "" || draft.token === draft.autoToken;
  return {
    endpoint: followsEndpoint ? connectionInfo.endpoint : draft.endpoint,
    token: followsToken ? connectionInfo.token : draft.token,
    autoEndpoint: connectionInfo.endpoint,
    autoToken: connectionInfo.token,
  };
}

export function AndroidConnectionSection({
  connectionInfo,
  endpoint,
  onEndpointChange,
  onTokenChange,
  token,
}: {
  connectionInfo?: AndroidConnectionInfo | null;
  endpoint: string;
  onEndpointChange: (value: string) => void;
  onTokenChange: (value: string) => void;
  token: string;
}) {
  useI18n("config");
  const [qrDataUrl, setQrDataUrl] = useState<string | null>(null);
  const [revealed, setRevealed] = useState(false);
  const [qrError, setQrError] = useState<string | null>(null);
  const [copyState, setCopyState] = useState<"idle" | "copied" | "failed">(
    "idle",
  );
  const endpointError = validateAndroidConnectionEndpoint(endpoint);
  const payload = useMemo(
    () =>
      endpointError
        ? ""
        : buildAndroidConnectionPayload({
            endpoint,
            token,
          }),
    [endpoint, endpointError, token],
  );

  useEffect(() => {
    let cancelled = false;
    setCopyState("idle");
    setQrError(null);
    if (!payload || !revealed) {
      setQrDataUrl(null);
      return;
    }
    void QRCode.toDataURL(payload, {
      errorCorrectionLevel: "M",
      margin: 1,
      width: 192,
    })
      .then((dataUrl) => {
        if (!cancelled) {
          setQrDataUrl(dataUrl);
        }
      })
      .catch((error: unknown) => {
        if (!cancelled) {
          setQrDataUrl(null);
          setQrError(toErrorMessage(error));
        }
      });
    return () => {
      cancelled = true;
    };
  }, [payload, revealed]);

  async function copyPayload() {
    if (!payload || !navigator.clipboard) {
      setCopyState("failed");
      return;
    }
    try {
      await navigator.clipboard.writeText(payload);
      setCopyState("copied");
    } catch {
      setCopyState("failed");
    }
  }

  return (
    <div className="settings-section" id="settings-android-companion">
      <div className="settings-section-heading">
        <h3>{configT("androidCompanion")}</h3>
      </div>
      <section className="settings-provider-card android-connect-card">
        <header className="settings-provider-header">
          <div className="settings-provider-title">
            <strong>{configT("mobileConnectQr")}</strong>
          </div>
        </header>
        {connectionInfo?.enabled ? (
          <div className="settings-auth-status authenticated">
            <span>{configT("sameruntimeListenerReady")}</span>
            <small>
              {configT("boundAt")}{connectionInfo.bindEndpoint}{configT("qrUses")}{connectionInfo.endpoint}
            </small>
          </div>
        ) : connectionInfo ? (
          <div className="settings-auth-error">
            {configT("mobileListenerUnavailable")}{connectionInfo.reason}
          </div>
        ) : (
          <div className="settings-state compact">{configT("checkingMobileListener")}</div>
        )}
        <div className="android-connect-grid">
          <div className="settings-form-grid android-connect-fields">
            <TextInput
              label={configT("websocketEndpoint")}
              onChange={onEndpointChange}
              value={endpoint}
            />
            <TextInput
              label={configT("bearerToken")}
              onChange={onTokenChange}
              type="password"
              value={token}
            />
          </div>
          <div className="android-connect-qr-panel">
            <button type="button" disabled={!payload} onClick={() => setRevealed((value) => !value)}>{revealed ? configT("hideQr") : configT("showQr")}</button>
            {revealed && payload && qrDataUrl ? (
              <img
                alt={configT("androidCompanionConnectionQr")}
                className="android-connect-qr"
                src={qrDataUrl}
              />
            ) : (
              <div className="android-connect-qr-placeholder">
                {endpointError ?? qrError ?? (revealed ? configT("generatingQr") : "")}
              </div>
            )}
          </div>
        </div>
        <div className="android-connect-payload-row">
          {revealed && <code>{payload}</code>}
          <button className="config-open-file" type="button" title={configT("copyAndroidPayload")} aria-label={configT("copyAndroidPayload")} onClick={() => void copyPayload()} disabled={!payload}><CopyIcon /></button>
          {copyState === "copied" && <span role="status">{configT("copied2")}</span>}
        </div>
        {copyState === "failed" ? (
          <div className="settings-auth-error">
            {configT("connectionCopyFailed")}</div>
        ) : null}
      </section>
    </div>
  );
}

function buildSaveNotice(status: ConfigWriteResponse["status"], reloaded: boolean) {
  const reloadNotice = reloaded
    ? configT("runtimerefreshableSettingsWereReloaded")
    : configT("modelDefaultsProviderAndCatalogChangesApplyToNewThreadsOrExplicitRunConfigUpdates");
  return status === "okOverridden"
    ? configT("savedSettingsOverridden", { notice: reloadNotice })
    : configT("savedSettings", { notice: reloadNotice });
}

function OpenAiProviderCard({
  accountStatus,
  apiKeyDraft,
  authError,
  authState,
  forcedLoginMethod,
  onApiKeyChange,
  onCancelLogin,
  onRetryAccount,
  onSignOut,
  onStartApiKeyLogin,
  onStartChatgptLogin,
  onStartDeviceLogin,
  onSwitchAccount,
  pendingLogin,
}: {
  accountStatus: AccountPanelStatus;
  apiKeyDraft: string;
  authError: string | null;
  authState: ReturnType<typeof resolveOpenAiAuthState>;
  forcedLoginMethod: ForcedLoginMethod | null;
  onApiKeyChange: (value: string) => void;
  onCancelLogin: () => void;
  onRetryAccount?: () => void;
  onSignOut: () => void;
  onStartApiKeyLogin: () => void;
  onStartChatgptLogin: () => void;
  onStartDeviceLogin: () => void;
  onSwitchAccount: () => void;
  pendingLogin: PendingOpenAiLogin | null;
}) {
  return (
    <section className="settings-provider-card">
      <header className="settings-provider-header">
        <div className="settings-provider-title">
          <strong>OpenAI</strong>
        </div>
      </header>

      <OpenAiAuthControls
        accountStatus={accountStatus}
        apiKeyDraft={apiKeyDraft}
        authError={authError}
        authState={authState}
        forcedLoginMethod={forcedLoginMethod}
        onApiKeyChange={onApiKeyChange}
        onCancelLogin={onCancelLogin}
        onRetryAccount={onRetryAccount}
        onSignOut={onSignOut}
        onStartApiKeyLogin={onStartApiKeyLogin}
        onStartChatgptLogin={onStartChatgptLogin}
        onStartDeviceLogin={onStartDeviceLogin}
        onSwitchAccount={onSwitchAccount}
        pendingLogin={pendingLogin}
      />
    </section>
  );
}

function ModelOptionCard({
  entry,
  onChange,
}: {
  entry: ModelOptionEntry;
  onChange: (id: string, patch: Partial<ModelOptionEntry>) => void;
}) {
  return (
    <section className="settings-provider-card">
      <header className="settings-provider-header">
        <div className="settings-provider-title">
          <strong>{entry.model || configT("newConfiguredModel")}</strong>
          {entry.provider && <span>{entry.provider}</span>}
        </div>
        <button
          type="button"
          onClick={() => onChange(entry.id, { isDeleted: true })}
        >
          {configT("remove")}</button>
      </header>
      <div className="settings-form-grid">
        <TextInput label={configT("modelId")} value={entry.model} onChange={(model) => onChange(entry.id, { model })} />
        <TextInput label={configT("providerId2")} value={entry.provider} onChange={(provider) => onChange(entry.id, { provider })} />
        <TextInput label={configT("baseUrl")} value={entry.baseUrl} onChange={(baseUrl) => onChange(entry.id, { baseUrl })} />
        <SelectInput
          label={configT("wireApi")}
          value={entry.wireApi}
          options={[
            ["azure_chat_completions", configT("azureChatCompletions")],
            ["responses", configT("responses")],
            ["chat_completions", configT("chatCompletions")],
          ]}
          onChange={(wireApi) => onChange(entry.id, { wireApi })}
        />
        <TextInput label={configT("akQueryParam")} value={entry.ak} onChange={(ak) => onChange(entry.id, { ak })} />
        <TextInput label={configT("envKey")} value={entry.envKey} onChange={(envKey) => onChange(entry.id, { envKey })} />
        <TextInput label={configT("contextWindow")} value={entry.contextWindow} inputMode="numeric" onChange={(contextWindow) => onChange(entry.id, { contextWindow })} />
        <TextInput label={configT("maxTokens")} value={entry.maxTokens} inputMode="numeric" onChange={(maxTokens) => onChange(entry.id, { maxTokens })} />
      </div>
    </section>
  );
}

function ProviderRegistryCard({
  entry,
  onChange,
}: {
  entry: ProviderRegistryEntry;
  onChange: (id: string, patch: Partial<ProviderRegistryEntry>) => void;
}) {
  return (
    <section className={`settings-provider-card ${entry.isReadonly ? "readonly" : ""}`}>
      <header className="settings-provider-header">
        <div className="settings-provider-title">
          <strong>{entry.draftId || configT("newProvider2")}</strong>
          {entry.readonlyReason && <span>{entry.readonlyReason}</span>}
        </div>
        <button
          type="button"
          disabled={entry.isReadonly}
          onClick={() => onChange(entry.id, { isDeleted: true })}
        >
          {configT("remove")}</button>
      </header>
      {entry.isReadonly ? (
        <div className="settings-readonly-value">
          {JSON.stringify(entry.raw)}
        </div>
      ) : (
        <div className="settings-form-grid">
          <TextInput label={configT("providerId2")} value={entry.draftId} onChange={(draftId) => onChange(entry.id, { draftId })} />
          <TextInput label={configT("name")} value={entry.name} onChange={(name) => onChange(entry.id, { name })} />
          <TextInput label={configT("baseUrl")} value={entry.baseUrl} onChange={(baseUrl) => onChange(entry.id, { baseUrl })} />
          <SelectInput
            label={configT("wireApi")}
            value={entry.wireApi}
            options={[
              ["responses", configT("responses")],
              ["azure_chat_completions", configT("azureChatCompletions")],
              ["chat_completions", configT("chatCompletions")],
            ]}
            onChange={(wireApi) => onChange(entry.id, { wireApi })}
          />
          <TextInput label={configT("envKey")} value={entry.envKey} onChange={(envKey) => onChange(entry.id, { envKey })} />
        </div>
      )}
    </section>
  );
}

function TextInput({
  inputMode,
  label,
  onChange,
  type = "text",
  value,
}: {
  inputMode?: "numeric";
  label: string;
  onChange: (value: string) => void;
  type?: "password" | "text";
  value: string;
}) {
  return (
    <label className="settings-inline-field">
      <span>{label}</span>
      <input
        inputMode={inputMode}
        type={type}
        value={value}
        onChange={(event) => onChange(event.target.value)}
      />
    </label>
  );
}

function SelectInput({
  label,
  onChange,
  options,
  value,
}: {
  label: string;
  onChange: (value: string) => void;
  options: Array<[string, string]>;
  value: string;
}) {
  return (
    <label className="settings-inline-field">
      <span>{label}</span>
      <select value={value} onChange={(event) => onChange(event.target.value)}>
        {options.map(([optionValue, optionLabel]) => (
          <option key={optionValue} value={optionValue}>
            {optionLabel}
          </option>
        ))}
      </select>
    </label>
  );
}

export function OpenAiAuthControls({
  accountStatus,
  apiKeyDraft,
  authError,
  authState,
  forcedLoginMethod,
  onApiKeyChange,
  onCancelLogin,
  onRetryAccount,
  onSignOut,
  onStartApiKeyLogin,
  onStartChatgptLogin,
  onStartDeviceLogin,
  onSwitchAccount,
  pendingLogin,
}: {
  accountStatus: AccountPanelStatus;
  apiKeyDraft: string;
  authError: string | null;
  authState: ReturnType<typeof resolveOpenAiAuthState>;
  forcedLoginMethod: ForcedLoginMethod | null;
  onApiKeyChange: (value: string) => void;
  onCancelLogin: () => void;
  onRetryAccount?: () => void;
  onSignOut: () => void;
  onStartApiKeyLogin: () => void;
  onStartChatgptLogin: () => void;
  onStartDeviceLogin: () => void;
  onSwitchAccount: () => void;
  pendingLogin: PendingOpenAiLogin | null;
}) {
  const isBusy = accountStatus === "saving";
  const isAuthenticated = authState.status === "authenticated";
  const isChecking = accountStatus === "loading";
  const unknownAfterFailure =
    !isChecking && authState.status === "unknown" && Boolean(authError);
  const showLoginMethods =
    !isAuthenticated &&
    !pendingLogin &&
    !unknownAfterFailure;
  const visibleLoginMethods = visibleOpenAiLoginMethods(forcedLoginMethod);
  const statusLabel = isChecking
    ? configT("checkingSignInStatus")
    : unknownAfterFailure
      ? configT("accountStatusUnavailable")
      : authState.label;
  const statusDetail = isChecking
    ? ""
    : unknownAfterFailure
      ? ""
      : authState.detail;

  return (
    <div className="settings-auth-panel">
      {!pendingLogin && (
        <div
          className={`settings-auth-status ${authState.status}`}
          data-account-kind={authState.accountKind ?? undefined}
        >
          <span>{statusLabel}</span>
          {statusDetail ? <small>{statusDetail}</small> : null}
        </div>
      )}

      {authError ? <div className="settings-auth-error">{authError}</div> : null}

      {unknownAfterFailure && !pendingLogin && onRetryAccount ? (
        <div className="settings-auth-actions">
          <button
            type="button"
            onClick={onRetryAccount}
            disabled={isBusy}
          >
            {configT("retryAccountStatus")}
          </button>
        </div>
      ) : null}

      {pendingLogin ? (
        <div className="settings-auth-pending">
          <div>
            <strong>{configT("signinPending")}</strong>
            {pendingLogin.mode === "device" ? (
              <span>
                {pendingLogin.verificationUrl} {configT("code")}{pendingLogin.userCode}
              </span>
            ) : (
              <span>{configT("completeTheBrowserSigninWindow")}</span>
            )}
          </div>
          <button type="button" onClick={onCancelLogin} disabled={isBusy}>
            {configT("cancel")}</button>
        </div>
      ) : null}

      {isAuthenticated && !pendingLogin ? (
        <div className="settings-auth-actions">
          {authState.accountKind === "chatgpt" ? (
            <button
              type="button"
              className="primary"
              onClick={onSwitchAccount}
              disabled={isBusy}
            >
              {configT("switchAccount")}
            </button>
          ) : null}
          <button type="button" onClick={onSignOut} disabled={isBusy}>
            {configT("signOut")}
          </button>
        </div>
      ) : null}

      {showLoginMethods ? (
        <div
          className="settings-auth-methods"
          role="group"
          aria-label={configT("signInMethods")}
        >
          <span className="settings-auth-methods-title">
            {configT("signInMethods")}
          </span>
          {visibleLoginMethods.chatgpt ? <div className="settings-auth-method">
            <span className="settings-auth-method-title">
              {configT("chatgptAccount")}
            </span>
            <div className="settings-auth-actions">
              <button
                type="button"
                className="primary"
                onClick={onStartChatgptLogin}
                disabled={isBusy}
              >
                {configT("signInWithChatgpt")}
              </button>
              <button
                type="button"
                onClick={onStartDeviceLogin}
                disabled={isBusy}
              >
                {configT("deviceCode")}
              </button>
            </div>
          </div> : null}
          {visibleLoginMethods.apiKey ? <div className="settings-auth-method">
            <span className="settings-auth-method-title">
              {configT("apiKeyMethod")}
            </span>
            <div className="settings-api-key-row">
              <input
                value={apiKeyDraft}
                onChange={(event) => onApiKeyChange(event.target.value)}
                placeholder={configT("openaiApiKey")}
                aria-label={configT("openaiApiKey")}
                type="password"
                disabled={isBusy}
              />
              <button
                type="button"
                onClick={onStartApiKeyLogin}
                disabled={isBusy}
              >
                {configT("connect")}
              </button>
            </div>
          </div> : null}
        </div>
      ) : null}
    </div>
  );
}

function ReadonlyConfigSection({ rows }: { rows: ConfigInventoryRow[] }) {
  return (
    <div className="settings-section" id="settings-all-config">
      <div className="settings-section-heading">
        <h3>{configT("allConfig")}</h3>
      </div>
      {rows.length === 0 ? (
        <div className="settings-state compact">{configT("noEffectiveConfigValues")}</div>
      ) : (
        <div className="settings-inventory-list">
          {rows.map((row) => (
            <ReadonlyConfigRow key={row.keyPath} row={row} />
          ))}
        </div>
      )}
    </div>
  );
}

function ReadonlyConfigRow({ row }: { row: ConfigInventoryRow }) {
  return (
    <div className="settings-inventory-row">
      <div className="settings-inventory-key">
        <span>{row.keyPath}</span>
        <small>
          {row.valueType} · {row.originLabel}
        </small>
      </div>
      <div className="settings-inventory-value">
        <span title={row.summary}>{row.summary}</span>
        {row.detail ? <pre>{row.detail}</pre> : null}
      </div>
    </div>
  );
}

function ResourceOverview({
  sections,
}: {
  sections: ResourceOverviewSection[];
}) {
  return (
    <div className="settings-section" id="settings-resources">
      <div className="settings-section-heading">
        <h3>{configT("resources")}</h3>
      </div>
      <div className="settings-resource-sections">
        {sections.map((section) => (
          <section className="settings-resource-section" key={section.id}>
            <h4>{section.title}</h4>
            <div className="settings-resource-list">
              {section.rows.map((row, index) => (
                <ResourceOverviewRowView
                  key={`${row.sourceLabel}:${row.keyPath || index}`}
                  row={row}
                />
              ))}
            </div>
          </section>
        ))}
      </div>
    </div>
  );
}

function ResourceOverviewRowView({ row }: { row: ResourceOverviewRow }) {
  return (
    <div className={`settings-resource-row ${row.isEmpty ? "empty" : ""}`}>
      <div className="settings-resource-meta">
        <span>{row.label}</span>
        <small>
          {row.sourceLabel}
          {row.keyPath ? ` · ${row.keyPath}` : ""}
        </small>
      </div>
      <div className="settings-resource-value">
        <span title={row.summary}>{row.summary}</span>
        {row.detail ? <pre>{row.detail}</pre> : null}
      </div>
    </div>
  );
}

function SettingsSectionFields({
  onChange,
  section,
  unsetValue,
}: {
  onChange: (keyPath: string, value: string) => void;
  section: SettingsFieldSection;
  unsetValue: string;
}) {
  return (
    <div className="settings-section">
      <div className="settings-section-heading">
        <h3>{section.title}</h3>
      </div>
      <div className="settings-field-list">
        {section.fields.map((field) => (
          <SettingsField
            field={field}
            key={field.keyPath}
            onChange={onChange}
            unsetValue={unsetValue}
          />
        ))}
      </div>
    </div>
  );
}

function SettingsField({
  field,
  onChange,
  unsetValue,
}: {
  field: ConfigFieldState;
  onChange: (keyPath: string, value: string) => void;
  unsetValue: string;
}) {
  const changed = field.draftValue !== field.effectiveValue;
  const effectiveLabel = formatDraftValue(field, field.effectiveValue, unsetValue);

  return (
    <label className={`settings-field ${changed ? "dirty" : ""}`}>
      <div className="settings-field-meta">
        <span>{field.label}</span>
        <small>
          {field.keyPath} · {field.originLabel}
        </small>
      </div>
      <div className="settings-control">
        {field.isUnsupported ? (
          <div className="settings-readonly-value">
            {field.unsupportedValue ?? configT("unsupportedValue")}
          </div>
        ) : field.kind === "select" ? (
          <select
            value={field.draftValue}
            onChange={(event: ChangeEvent<HTMLSelectElement>) =>
              onChange(field.keyPath, event.target.value)
            }
          >
            <option value={unsetValue}>{field.unsetLabel ?? configT("unset")}</option>
            {field.options?.map((option) => (
              <option key={option.value} value={option.value}>
                {option.label}
              </option>
            ))}
          </select>
        ) : (
          <input
            value={field.draftValue === unsetValue ? "" : field.draftValue}
            onChange={(event: ChangeEvent<HTMLInputElement>) =>
              onChange(
                field.keyPath,
                event.target.value.trim() ? event.target.value : unsetValue,
              )
            }
            placeholder={field.placeholder}
          />
        )}
        <small title={effectiveLabel}>{configT("effective")}{effectiveLabel}</small>
      </div>
    </label>
  );
}

function formatDraftValue(
  field: ConfigFieldState,
  value: string,
  unsetValue: string,
) {
  if (value === unsetValue) {
    return field.unsetLabel ?? configT("unset");
  }
  return field.options?.find((option) => option.value === value)?.label ?? value;
}
