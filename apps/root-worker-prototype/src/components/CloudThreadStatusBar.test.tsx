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
    name: "客服助手",
    status: "running",
    statusLabel: "运行中",
    errorMessage: "",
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

test("a stopped-instance connect failure explains how to recover", () => {
  const markup = renderBar({
    connection: { status: "failed", reason: "instance_not_running" },
    onRetryConnect: () => {},
  });
  assert.match(markup, /role="alert"/);
  assert.match(markup, /实例已停止，重建实例后可继续对话。|The instance is stopped\. Rebuild it to continue chatting\./);
});

test("a stopped instance shows one unified stopped bar with the rebuild action", () => {
  let resumes = 0;
  const markup = renderBar({
    row: row({ status: "stopped" }),
    connection: { status: "connected", reason: null },
    onRefreshStatus: () => {},
    onResumeInstance: () => {
      resumes += 1;
    },
  });
  assert.match(markup, /实例已停止|Instance stopped/);
  assert.doesNotMatch(markup, /实例已停止，重建实例后可继续对话。|The instance is stopped\. Rebuild it to continue chatting\./);
  assert.match(markup, /重建实例|Rebuild instance/);
  assert.match(markup, /刷新状态|Refresh status/);
  assert.doesNotMatch(markup, /新建云端实例|New cloud instance/);
  // The rebuild action is the primary button and is not disabled when idle.
  assert.match(markup, /class="cloud-thread-status-button primary"/);
  assert.doesNotMatch(markup, /disabled=""/);
  assert.doesNotMatch(markup, /aria-busy/);
  assert.equal(resumes, 0);
});

test("the client failed bucket renders the same stopped bar (no second copy)", () => {
  const failed = renderBar({
    row: row({ status: "failed" }),
    connection: { status: "connected", reason: null },
    onRefreshStatus: () => {},
    onResumeInstance: () => {},
  });
  assert.match(failed, /实例已停止|Instance stopped/);
  assert.match(failed, /重建实例|Rebuild instance/);
  assert.doesNotMatch(failed, /实例启动失败|Instance failed/);
  assert.doesNotMatch(failed, /只读历史|read-only history/);
});

test("rebuilding disables the action and shows in-flight copy", () => {
  const markup = renderBar({
    row: row({ status: "stopped" }),
    connection: { status: "connected", reason: null },
    resuming: true,
    onResumeInstance: () => {},
    onRefreshStatus: () => {},
  });
  assert.match(markup, /正在重建|Rebuilding/);
  assert.match(markup, /class="cloud-thread-status-button primary" disabled="" aria-busy="true"/);
  assert.doesNotMatch(markup, /重建实例|Rebuild instance/);
});

test("rebuilding takes precedence when the row is pending during an async rebuild", () => {
  const markup = renderBar({
    row: row({ status: "pending" }),
    connection: { status: "connected", reason: null },
    resuming: true,
    onResumeInstance: () => {},
    onRefreshStatus: () => {},
  });
  assert.match(markup, /正在重建|Rebuilding/);
  assert.doesNotMatch(markup, /正在创建云端实例|Creating the cloud instance/);
  assert.match(markup, /class="cloud-thread-status-button primary" disabled="" aria-busy="true"/);
});

test("a resume failure is surfaced as an alert and keeps the rebuild button for retry", () => {
  const markup = renderBar({
    row: row({ status: "stopped" }),
    connection: { status: "connected", reason: null },
    resumeError: "重建实例失败，请重试。",
    onResumeInstance: () => {},
  });
  assert.match(markup, /role="alert"/);
  assert.match(markup, /重建实例失败/);
  assert.match(markup, /重建实例|Rebuild instance/);
  assert.doesNotMatch(markup, /disabled=""/);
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

test("a pending spawn shows a creating strip without the rebuild action", () => {
  const markup = renderBar({
    row: row({ status: "pending", spawnId: "spawn-1" }),
    connection: { status: "unconnected", reason: null },
    onRefreshStatus: () => {},
    onResumeInstance: () => {},
  });
  assert.match(markup, /aria-busy="true"/);
  assert.match(markup, /正在创建云端实例|Creating the cloud instance/);
  assert.doesNotMatch(markup, /重建实例|Rebuild instance/);
  assert.doesNotMatch(markup, /实例已停止|Instance stopped/);
  assert.doesNotMatch(markup, /查看云端列表|Open cloud list/);
});

test("a failed spawn shows the control-service error on the stopped bar", () => {
  const markup = renderBar({
    row: row({
      status: "failed",
      errorMessage: "spawn interrupted by control-plane restart",
    }),
    connection: { status: "connected", reason: null },
    onResumeInstance: () => {},
    onRefreshStatus: () => {},
  });
  assert.match(markup, /spawn interrupted by control-plane restart/);
  assert.match(markup, /重建实例|Rebuild instance/);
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
