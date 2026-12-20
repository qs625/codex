import { useEffect, useRef, useState } from "react";
import { configT } from "../i18n/catalogs/config";
import { useI18n } from "../i18n/react";
import {
  broadcastCloudAuthChanged,
  setCloudAuthStatus,
  useCloudAuthStatus,
} from "../lib/useCloudAuthStatus";
import { UserIcon } from "./icons";

export function cloudLoginErrorMessage(code: string | undefined): string {
  switch (code) {
    case "timeout":
      return configT("accountErrorTimeout");
    case "state_mismatch":
      return configT("accountErrorStateMismatch");
    case "open_failed":
      return configT("accountErrorOpenFailed");
    case "not_configured":
      return configT("accountErrorNotConfigured");
    case "write_failed":
      return configT("accountErrorWriteFailed");
    default:
      return configT("accountErrorGeneric");
  }
}

export function ConfigAccount() {
  useI18n("config");
  const status = useCloudAuthStatus();
  const [pending, setPending] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const [loggingOut, setLoggingOut] = useState(false);
  const requestRef = useRef(0);

  // Refresh is owned by the shared useCloudAuthStatus store (first subscriber,
  // sidebar tab switches, window focus, and explicit broadcasts).
  useEffect(() => {
    return () => {
      requestRef.current += 1;
    };
  }, []);

  useEffect(() => {
    if (pending && status.state === "loggedIn") {
      setPending(false);
    }
  }, [pending, status.state]);

  async function login() {
    if (pending) {
      return;
    }
    const request = ++requestRef.current;
    setPending(true);
    setError(null);
    const bridge =
      typeof window === "undefined" ? undefined : window.codexDesktop;
    if (!bridge?.cloudLogin) {
      if (request === requestRef.current) {
        setPending(false);
        setError(cloudLoginErrorMessage("not_configured"));
      }
      return;
    }
    try {
      const result = await bridge.cloudLogin();
      if (request !== requestRef.current) {
        return;
      }
      if (result?.ok) {
        setPending(false);
        setCloudAuthStatus({
          state: "loggedIn",
          username: result.username?.trim() || null,
        });
        broadcastCloudAuthChanged();
      } else {
        setPending(false);
        setError(cloudLoginErrorMessage(result?.code));
      }
    } catch {
      if (request === requestRef.current) {
        setPending(false);
        setError(cloudLoginErrorMessage(undefined));
      }
    }
  }

  function cancel() {
    requestRef.current += 1;
    setPending(false);
  }

  async function logout() {
    if (loggingOut) {
      return;
    }
    setLoggingOut(true);
    setError(null);
    const bridge =
      typeof window === "undefined" ? undefined : window.codexDesktop;
    if (!bridge?.cloudLogout) {
      setLoggingOut(false);
      setError(configT("accountLogoutFailed"));
      return;
    }
    try {
      const result = await bridge.cloudLogout();
      setLoggingOut(false);
      if (result?.ok) {
        setCloudAuthStatus({ state: "loggedOut", username: null });
        broadcastCloudAuthChanged();
      } else {
        setError(configT("accountLogoutFailed"));
      }
    } catch {
      setLoggingOut(false);
      setError(configT("accountLogoutFailed"));
    }
  }

  const loggedIn = status.state === "loggedIn";
  const username = status.username?.trim() ?? "";
  const initial = username ? username.slice(0, 1).toUpperCase() : "";
  const title = loggedIn
    ? username || configT("accountLoggedIn")
    : configT("accountLoggedOut");
  const hint = pending
    ? configT("accountLoginPending")
    : status.state === "loading"
      ? configT("accountLoading")
      : error
        ? error
        : loggedIn
          ? configT("accountLoggedInHint")
          : configT("accountLoggedOutHint");

  return (
    <div className="config-account">
      <h2 id="config-account-heading">{configT("cloudAccountTitle")}</h2>
      <div
        className={`config-account-card${pending ? " pending" : ""}`}
        aria-busy={pending ? "true" : undefined}
      >
        <span
          className={`config-account-avatar${loggedIn ? " signed-in" : ""}`}
          aria-hidden="true"
        >
          {loggedIn && initial ? initial : <UserIcon />}
        </span>
        <div className="config-account-copy">
          <strong>{title}</strong>
          <small
            className={`config-account-hint${error ? " error" : ""}`}
            role={error ? "alert" : pending ? "status" : undefined}
            title={hint}
          >
            {hint}
          </small>
        </div>
        <div className="config-account-action">
          {loggedIn ? (
            <button
              type="button"
              className="config-account-text-button"
              disabled={loggingOut}
              onClick={() => void logout()}
            >
              {configT("accountLogout")}
            </button>
          ) : pending ? (
            <button
              type="button"
              className="config-account-text-button"
              onClick={cancel}
            >
              {configT("accountCancel")}
            </button>
          ) : (
            <button
              type="button"
              className="config-account-primary"
              disabled={status.state === "loading"}
              onClick={() => void login()}
            >
              {configT("accountLogin")}
            </button>
          )}
        </div>
      </div>
    </div>
  );
}
