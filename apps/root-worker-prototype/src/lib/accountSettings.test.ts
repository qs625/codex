import test from "node:test";
import assert from "node:assert/strict";

import {
  authActionErrorText,
  pendingLoginFromResponse,
  resolveOpenAiAuthState,
  resolveOpenAiProviderAuthState,
  visibleOpenAiLoginMethods,
} from "./accountSettings";

test("visibleOpenAiLoginMethods hides only the method disallowed by forced_login_method", () => {
  assert.deepEqual(visibleOpenAiLoginMethods(null), {
    chatgpt: true,
    apiKey: true,
  });
  assert.deepEqual(visibleOpenAiLoginMethods("chatgpt"), {
    chatgpt: true,
    apiKey: false,
  });
  assert.deepEqual(visibleOpenAiLoginMethods("api"), {
    chatgpt: false,
    apiKey: true,
  });
});

test("resolveOpenAiAuthState maps unauthenticated required account", () => {
  const state = resolveOpenAiAuthState({
    account: null,
    requiresOpenaiAuth: true,
  });

  assert.equal(state.status, "required");
  assert.equal(state.label, "Authentication required");
});

test("resolveOpenAiAuthState maps authenticated api key and chatgpt accounts", () => {
  const apiKey = resolveOpenAiAuthState({
    account: { type: "apiKey" },
    requiresOpenaiAuth: true,
  });
  const chatgpt = resolveOpenAiAuthState({
    account: { type: "chatgpt", email: "user@example.com", planType: "pro" },
    requiresOpenaiAuth: true,
  });

  assert.equal(apiKey.status, "authenticated");
  assert.equal(apiKey.label, "API key connected");
  assert.equal(apiKey.accountKind, "apiKey");
  assert.equal(chatgpt.status, "authenticated");
  assert.equal(chatgpt.label, "Signed in");
  assert.equal(chatgpt.accountKind, "chatgpt");
  assert.match(chatgpt.detail, /user@example.com/);
});

test("resolveOpenAiAuthState reports expired for every permanent auth failure reason", () => {
  const reasons = ["expired", "exhausted", "revoked", "other"] as const;
  for (const reason of reasons) {
    for (const account of [
      { type: "chatgpt" as const, email: "user@example.com", planType: "pro" },
      { type: "apiKey" as const },
    ]) {
      const state = resolveOpenAiAuthState({
        account,
        requiresOpenaiAuth: true,
        authFailure: { reason, message: "Your refresh token was already used." },
      });
      assert.equal(state.status, "expired", `${account.type}/${reason}`);
      assert.equal(state.label, "Sign-in expired");
      assert.match(state.detail, /refresh token was already used/);
    }
  }
});

test("resolveOpenAiAuthState falls back to a re-login hint when the failure message is blank", () => {
  const state = resolveOpenAiAuthState({
    account: { type: "chatgpt", email: "user@example.com", planType: "pro" },
    requiresOpenaiAuth: true,
    authFailure: { reason: "revoked", message: "   " },
  });

  assert.equal(state.status, "expired");
  assert.equal(state.detail, "Sign in again to continue.");
});

test("resolveOpenAiAuthState keeps prior semantics when authFailure is absent or null", () => {
  const absent = resolveOpenAiAuthState({
    account: { type: "chatgpt", email: "user@example.com", planType: "pro" },
    requiresOpenaiAuth: true,
  });
  const nulled = resolveOpenAiAuthState({
    account: { type: "chatgpt", email: "user@example.com", planType: "pro" },
    requiresOpenaiAuth: true,
    authFailure: null,
  });

  assert.equal(absent.status, "authenticated");
  assert.equal(nulled.status, "authenticated");
});

test("resolveOpenAiAuthState keeps notRequired when no OpenAI account is needed, even with a stale failure", () => {
  const state = resolveOpenAiAuthState({
    account: null,
    requiresOpenaiAuth: false,
    authFailure: { reason: "revoked", message: "stale" },
  });

  assert.equal(state.status, "notRequired");
});

test("resolveOpenAiProviderAuthState shows a clear signed-out state in the OpenAI provider panel", () => {
  const notRequired = resolveOpenAiProviderAuthState({
    account: null,
    requiresOpenaiAuth: false,
  });
  const required = resolveOpenAiProviderAuthState({
    account: null,
    requiresOpenaiAuth: true,
  });

  assert.equal(notRequired.status, "required");
  assert.equal(notRequired.label, "Not signed in");
  assert.equal(notRequired.accountKind, null);
  assert.equal(required.status, "required");
  assert.equal(required.label, "Not signed in");
  assert.match(required.detail, /ChatGPT account or an OpenAI API key/);
});

test("resolveOpenAiProviderAuthState keeps expired and authenticated states unchanged", () => {
  const expired = resolveOpenAiProviderAuthState({
    account: { type: "chatgpt", email: "user@example.com", planType: "pro" },
    requiresOpenaiAuth: true,
    authFailure: { reason: "expired", message: "expired" },
  });
  const chatgpt = resolveOpenAiProviderAuthState({
    account: { type: "chatgpt", email: "user@example.com", planType: "pro" },
    requiresOpenaiAuth: true,
  });
  const apiKey = resolveOpenAiProviderAuthState({
    account: { type: "apiKey" },
    requiresOpenaiAuth: true,
  });

  assert.equal(expired.status, "expired");
  assert.equal(expired.label, "Sign-in expired");
  assert.equal(chatgpt.status, "authenticated");
  assert.equal(chatgpt.accountKind, "chatgpt");
  assert.equal(apiKey.accountKind, "apiKey");
});

test("resolveOpenAiAuthState maps provider states that do not require OpenAI", () => {
  const state = resolveOpenAiAuthState({
    account: null,
    requiresOpenaiAuth: false,
  });

  assert.equal(state.status, "notRequired");
});

test("resolveOpenAiAuthState does not treat non-OpenAI accounts as OpenAI auth", () => {
  const required = resolveOpenAiAuthState({
    account: { type: "amazonBedrock" },
    requiresOpenaiAuth: true,
  });
  const notRequired = resolveOpenAiAuthState({
    account: { type: "amazonBedrock" },
    requiresOpenaiAuth: false,
  });

  assert.equal(required.status, "required");
  assert.match(required.detail, /not an OpenAI credential/);
  assert.equal(notRequired.status, "notRequired");
});

test("pendingLoginFromResponse maps managed login responses without secrets", () => {
  const browser = pendingLoginFromResponse({
    type: "chatgpt",
    loginId: "login-1",
    authUrl: "https://chatgpt.example/auth",
  });
  const device = pendingLoginFromResponse({
    type: "chatgptDeviceCode",
    loginId: "login-2",
    verificationUrl: "https://auth.example/device",
    userCode: "ABCD-1234",
  });
  const apiKey = pendingLoginFromResponse({ type: "apiKey" });

  assert.deepEqual(browser, {
    loginId: "login-1",
    mode: "chatgpt",
    authUrl: "https://chatgpt.example/auth",
  });
  assert.deepEqual(device, {
    loginId: "login-2",
    mode: "device",
    verificationUrl: "https://auth.example/device",
    userCode: "ABCD-1234",
  });
  assert.equal(apiKey, null);
});

test("authActionErrorText surfaces the server message for login failures", () => {
  assert.equal(
    authActionErrorText(
      new Error("ChatGPT login is disabled. Use API key login instead."),
      "fallback",
    ),
    "ChatGPT login is disabled. Use API key login instead.",
  );
  assert.equal(
    authActionErrorText(
      { message: "API key login is disabled. Use ChatGPT login instead." },
      "fallback",
    ),
    "API key login is disabled. Use ChatGPT login instead.",
  );
});

test("authActionErrorText unwraps Electron IPC and app-server JSON-RPC prefixes", () => {
  assert.equal(
    authActionErrorText(
      new Error(
        "Error invoking remote method 'codex:startAccountLogin': Error: app-server request failed (-32602): ChatGPT login is disabled. Use API key login instead.",
      ),
      "fallback",
    ),
    "ChatGPT login is disabled. Use API key login instead.",
  );
  assert.equal(
    authActionErrorText(
      new Error("app-server request failed (-32602): logout failed: permission denied"),
      "fallback",
    ),
    "logout failed: permission denied",
  );
});

test("authActionErrorText prefers the raw rpcMessage over the wrapped message", () => {
  const error = new Error("app-server request failed (-32602): wrapped");
  (error as Error & { rpcMessage?: string }).rpcMessage =
    "External auth is active. Use account/login/start (chatgptAuthTokens) to update it or account/logout to clear it.";
  assert.equal(
    authActionErrorText(error, "fallback"),
    "External auth is active. Use account/login/start (chatgptAuthTokens) to update it or account/logout to clear it.",
  );
});

test("authActionErrorText falls back for empty, sentinel, URL, or stack messages", () => {
  for (const error of [
    null,
    undefined,
    new Error(""),
    new Error("   "),
    new Error("RAW_SECRET_URL"),
    new Error("failed to reach https://auth.example/token"),
    new Error("boom\n    at fn (/tmp/x.ts:1:1)"),
  ]) {
    assert.equal(authActionErrorText(error, "fallback"), "fallback");
  }
});

test("authActionErrorText truncates overlong server messages to one bounded line", () => {
  const long = `${"x".repeat(300)}`;
  const error = new Error(`ChatGPT login is disabled. ${long}\nsecond line`);
  const text = authActionErrorText(error, "fallback");
  assert.equal(text.length, 240);
  assert.equal(text.endsWith("…"), true);
  assert.doesNotMatch(text, /second line/);
});
