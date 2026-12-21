import test from "node:test";
import assert from "node:assert/strict";
import React from "react";
import { renderToStaticMarkup } from "react-dom/server";

import { localeStore } from "../i18n";
import type { CloudAgentRow } from "../lib/cloudAgent";
import { CloudThreadStatusBar } from "./CloudThreadStatusBar";

(globalThis as typeof globalThis & { React: typeof React }).React = React;

function row(patch: Partial<CloudAgentRow> = {}): CloudAgentRow {
  return {
    threadId: "cloud-thread-1",
    sandboxSessionId: "sandbox-1",
    name: "客服助手",
    botName: "bot",
    appId: "cli_1",
    profileName: "profile",
    identity: "bot",
    status: "running",
    statusLabel: "运行中",
    userExpiryLabel: "",
    userExpired: false,
    createdAt: "1796889065Z",
    feishuUrl: null,
    errorCode: "",
    errorMessage: "",
    messageDelivery: "unknown",
    ...patch,
  };
}

function renderBar(props: Partial<React.ComponentProps<typeof CloudThreadStatusBar>>) {
  return renderToStaticMarkup(
    <CloudThreadStatusBar
      row={row()}
      connection={{ status: "connected", reason: null }}
      loggedIn
      {...props}
    />,
  );
}

test("connected cloud thread shows no status bar", () => {
  assert.equal(renderBar({}), "");
});

test("connecting shows a status strip with aria-busy and no actions", () => {
  const markup = renderBar({ connection: { status: "connecting", reason: null } });
  assert.match(markup, /role="status"/);
  assert.match(markup, /aria-busy="true"/);
  assert.doesNotMatch(markup, /<button/);
});

test("disconnected keeps history visible and offers a retry", () => {
  const markup = renderBar({
    connection: { status: "disconnected", reason: "connection closed" },
    onRetryConnect: () => {},
  });
  assert.match(markup, /role="status"/);
  assert.match(markup, /重试连接|Retry connection/);
  assert.match(markup, /<button/);
});

test("connect failure is an alert with a typed reason and retry", () => {
  const markup = renderBar({
    connection: { status: "failed", reason: "unreachable" },
    onRetryConnect: () => {},
  });
  assert.match(markup, /role="alert"/);
  assert.match(markup, /未连接|Not connected/);
  assert.match(markup, /重试连接|Retry connection/);
});

test("stopped and failed instances are read-only with refresh and new instance actions", () => {
  const stopped = renderBar({
    row: row({ status: "stopped" }),
    connection: { status: "connected", reason: null },
    onRefreshStatus: () => {},
    onCreateInstance: () => {},
  });
  assert.match(stopped, /只读历史|read-only history/);
  assert.match(stopped, /刷新状态|Refresh status/);
  assert.match(stopped, /新建云端实例|New cloud instance/);

  const failed = renderBar({
    row: row({ status: "failed" }),
    connection: { status: "connected", reason: null },
    onRefreshStatus: () => {},
    onCreateInstance: () => {},
  });
  assert.match(failed, /role="alert"/);
  assert.match(failed, /只读历史|read-only history/);
});

test("signed-out cloud thread asks to sign in and never calls connect", () => {
  let connects = 0;
  const markup = renderBar({
    loggedIn: false,
    connection: { status: "unconnected", reason: null },
    onLogin: () => {},
    onRetryConnect: () => {
      connects += 1;
    },
  });
  assert.match(markup, /登录|Sign in/);
  assert.doesNotMatch(markup, /重试连接|Retry connection/);
  assert.equal(connects, 0);
});

test("status bar never renders transport secrets", () => {
  const markup = renderBar({
    connection: { status: "failed", reason: "wss://x/?jwt_token=secret ticket=abc session=def" },
    onRetryConnect: () => {},
  });
  assert.doesNotMatch(markup, /jwt_token|secret|ticket=|session=/);
});

test("status bar renders English copy in the en locale", () => {
  const previous = localeStore.getSnapshot().preference;
  localeStore.setPreference("en");
  try {
    const markup = renderBar({
      connection: { status: "connecting", reason: null },
    });
    assert.match(markup, /Connecting to the cloud instance/);
  } finally {
    localeStore.setPreference(previous);
  }
});
