import { configT } from "../i18n/catalogs/config";
import type { Account, GetAccountResponse, LoginAccountResponse } from "../types";

type OpenAiAuthState = {
  status: "authenticated" | "expired" | "required" | "notRequired" | "unknown";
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
      label: configT("signInExpired"),
      detail: message.length > 0 ? message : configT("signInAgain"),
    };
  }

  if (account?.type === "apiKey" || account?.type === "chatgpt") {
    return {
      status: "authenticated",
      label: accountLabel(account),
      detail: accountDetail(account),
    };
  }

  if (accountResponse.requiresOpenaiAuth) {
    return {
      status: "required",
      label: configT("authenticationRequired"),
      detail: account
        ? configT("currentAccountIsNotAnOpenaiCredential")
        : configT("openaiCredentialsAreNeededForTheCurrentProvider"),
    };
  }

  return {
    status: "notRequired",
    label: configT("notRequired"),
    detail: configT("currentProviderCanRunWithoutOpenaiCredentials"),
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
      return configT("chatgptConnected");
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
