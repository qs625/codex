import { configT } from "../i18n/catalogs/config";
import { useI18n } from "../i18n/react";
import { useEffect, useMemo, useRef, useState } from "react";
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
import { resolveForcedLoginMethod } from "../lib/configSettings";
import { toErrorMessage } from "../lib/shared";
import type {
  AccountLoginCompletedNotification,
  ConfigReadResponse,
  ForcedLoginMethod,
  GetAccountResponse,
  LoginAccountResponse,
} from "../types";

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
  workspacePath,
  embeddedSection,
  embeddedTarget,
}: {
  workspacePath: string;
  embeddedSection?: "provider" | "application" | null;
  embeddedTarget?: HTMLElement | null;
}) {
  const { locale } = useI18n("config");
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
  const [notice, setNotice] = useState<(() => string) | null>(null);
  const [androidDraft, setAndroidDraft] = useState<AndroidConnectionDraft>({
    endpoint: "",
    token: "",
    autoEndpoint: null,
    autoToken: null,
  });
  const [androidConnectionInfo, setAndroidConnectionInfo] =
    useState<AndroidConnectionInfo | null>(null);
  const openAiAuthState = useMemo(
    () => resolveOpenAiProviderAuthState(accountResponse),
    [accountResponse, locale],
  );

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
  }, []);

  useEffect(() => {
    if (embeddedSection !== "provider") return;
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
  }, [embeddedSection, workspacePath]);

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
  }, [sectionVisible]);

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

  if (!embeddedTarget || embeddedSection === null || embeddedSection === undefined) {
    return null;
  }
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
