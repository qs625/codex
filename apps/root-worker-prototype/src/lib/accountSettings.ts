import { configT } from "../i18n/catalogs/config";
import type { Account, GetAccountResponse, LoginAccountResponse } from "../types";

type OpenAiAuthState = {
  status: "authenticated" | "expired" | "required" | "notRequired" | "unknown";
  /** Which OpenAI credential is active, when the account is authenticated. */
  accountKind: "chatgpt" | "apiKey" | null;
  label: string;
  detail: string;
};

export type PendingOpenAiLogin = {
  loginId: string;
  mode: "chatgpt" | "device";
  authUrl?: string;
  verificationUrl?: string;
  userCode?: string;
};

export function resolveOpenAiAuthState(
  accountResponse: GetAccountResponse | null,
): OpenAiAuthState {
  if (!accountResponse) {
    return {
      status: "unknown",
      accountKind: null,
      label: configT("unknown"),
      detail: configT("accountStatusHasNotLoaded"),
    };
  }

  const account = accountResponse.account;

  // If the current provider does not need OpenAI auth and there is no OpenAI
  // account, a stale cached OpenAI credential failure is irrelevant. Keep the
  // existing `notRequired` semantics rather than surfacing a re-login prompt.
  if (!accountResponse.requiresOpenaiAuth && !account) {
    return {
      status: "notRequired",
      accountKind: null,
      label: configT("notRequired"),
      detail: configT("currentProviderCanRunWithoutOpenaiCredentials"),
    };
  }

  // A permanent credential failure (expired / exhausted / revoked refresh
  // token) means the cached credential can no longer be refreshed, even though
  // the account still reports as a ChatGPT or API-key login. Surface that ahead
  // of the "authenticated" branch so the user is not told they are signed in
  // when every authenticated request will fail.
  const authFailure = accountResponse.authFailure ?? null;
  if (authFailure) {
    const message = authFailure.message.trim();
    return {
      status: "expired",
      accountKind: null,
      label: configT("signInExpired"),
      detail: message.length > 0 ? message : configT("signInAgain"),
    };
  }

  if (account?.type === "apiKey" || account?.type === "chatgpt") {
    return {
      status: "authenticated",
      accountKind: account.type,
      label: accountLabel(account),
      detail: accountDetail(account),
    };
  }

  if (accountResponse.requiresOpenaiAuth) {
    return {
      status: "required",
      accountKind: null,
      label: configT("authenticationRequired"),
      detail: account
        ? configT("currentAccountIsNotAnOpenaiCredential")
        : configT("openaiCredentialsAreNeededForTheCurrentProvider"),
    };
  }

  return {
    status: "notRequired",
    accountKind: null,
    label: configT("notRequired"),
    detail: configT("currentProviderCanRunWithoutOpenaiCredentials"),
  };
}

/**
 * OpenAI provider detail panel view of the auth state.
 *
 * The shared resolver intentionally keeps `notRequired` for callers whose
 * provider does not need OpenAI credentials, and `required` reads as
 * "Authentication required". In the built-in OpenAI provider card both read as
 * ambiguous, so map them to an explicit signed-out state. Every other status
 * passes through unchanged (including `expired`, which must keep precedence
 * over the signed-out wording).
 */
export function resolveOpenAiProviderAuthState(
  accountResponse: GetAccountResponse | null,
): OpenAiAuthState {
  const state = resolveOpenAiAuthState(accountResponse);
  if (state.status !== "notRequired" && state.status !== "required") {
    return state;
  }
  return {
    status: "required",
    accountKind: null,
    label: configT("notSignedIn"),
    detail: configT("signInWithChatgptOrApiKey"),
  };
}

export function pendingLoginFromResponse(
  response: LoginAccountResponse,
): PendingOpenAiLogin | null {
  if (response.type === "chatgpt") {
    return {
      loginId: response.loginId,
      mode: "chatgpt",
      authUrl: response.authUrl,
    };
  }
  if (response.type === "chatgptDeviceCode") {
    return {
      loginId: response.loginId,
      mode: "device",
      verificationUrl: response.verificationUrl,
      userCode: response.userCode,
    };
  }
  return null;
}

function accountLabel(account: Account) {
  switch (account.type) {
    case "apiKey":
      return configT("apiKeyConnected2");
    case "chatgpt":
      return configT("signedIn");
    default:
      return configT("connected");
  }
}

function accountDetail(account: Account) {
  if (account.type === "chatgpt") {
    return `${account.email} · ${account.planType}`;
  }
  if (account.type === "apiKey") {
    return configT("storedByTheAppServer");
  }
  return configT("storedByTheAppServer");
}
