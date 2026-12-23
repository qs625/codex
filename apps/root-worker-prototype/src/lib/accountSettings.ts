import { configT } from "../i18n/catalogs/config";
import type {
  Account,
  ForcedLoginMethod,
  GetAccountResponse,
  LoginAccountResponse,
} from "../types";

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

export function visibleOpenAiLoginMethods(
  forcedLoginMethod: ForcedLoginMethod | null,
): { chatgpt: boolean; apiKey: boolean } {
  return {
    chatgpt: forcedLoginMethod !== "api",
    apiKey: forcedLoginMethod !== "chatgpt",
  };
}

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

const AUTH_ERROR_MAX_CHARS = 240;

/**
 * Turns an auth action failure into a short, user-facing line.
 *
 * app-server returns actionable messages for account/login and account/logout
 * failures (e.g. "ChatGPT login is disabled. Use API key login instead.").
 * Those reach the renderer wrapped in JSON-RPC / Electron IPC prefixes, so pull
 * out the server message and keep only the first line, bounded in length. If
 * there is no usable message, fall back to the caller's localized copy.
 */
export function authActionErrorText(error: unknown, fallback: string): string {
  const raw = rawErrorMessage(error);
  if (!raw) {
    return fallback;
  }
  const firstLine = raw.split(/\r?\n/, 1)[0]?.trim() ?? "";
  const stripped = stripErrorPrefixes(firstLine);
  if (!isUserFacingAuthMessage(stripped)) {
    return fallback;
  }
  return stripped.length > AUTH_ERROR_MAX_CHARS
    ? `${stripped.slice(0, AUTH_ERROR_MAX_CHARS - 1).trimEnd()}…`
    : stripped;
}

/**
 * Only surface messages that read like server-authored copy. Raw sentinels and
 * machine tokens (single word, URLs, stack frames) would leak internals into
 * the UI, so those fall back to the localized copy instead.
 */
function isUserFacingAuthMessage(message: string): boolean {
  if (!message || !/\s/.test(message)) {
    return false;
  }
  if (/:\/\//.test(message) || /\bhttps?\b/i.test(message)) {
    return false;
  }
  if (/^\s*at\s|stack\s*:|traceback/i.test(message)) {
    return false;
  }
  return true;
}

function rawErrorMessage(error: unknown): string {
  if (typeof error === "string") {
    return error;
  }
  if (error && typeof error === "object") {
    const record = error as { rpcMessage?: unknown; message?: unknown };
    if (typeof record.rpcMessage === "string" && record.rpcMessage.trim()) {
      return record.rpcMessage;
    }
    if (typeof record.message === "string") {
      return record.message;
    }
  }
  return "";
}

function stripErrorPrefixes(message: string): string {
  let current = message;
  // Unwrap the Electron IPC envelope ("Error invoking remote method 'x': Error: …")
  // and the app-server JSON-RPC wrapper ("app-server request failed (-32600): …").
  for (let depth = 0; depth < 4; depth += 1) {
    const next = current
      .replace(/^Error invoking remote method '[^']*':\s*/i, "")
      .replace(/^Error:\s*/i, "")
      .replace(/^(?:remote )?app-server request failed \([^)]*\):\s*/i, "")
      .trim();
    if (next === current) {
      break;
    }
    current = next;
  }
  return current;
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
