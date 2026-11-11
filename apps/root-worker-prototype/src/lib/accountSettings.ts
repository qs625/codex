import { configT } from "../i18n/catalogs/config";
import type { Account, GetAccountResponse, LoginAccountResponse } from "../types";

type OpenAiAuthState = {
  status: "authenticated" | "required" | "notRequired" | "unknown";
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
