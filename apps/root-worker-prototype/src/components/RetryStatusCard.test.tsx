import test from "node:test";
import assert from "node:assert/strict";
import React from "react";
import { renderToStaticMarkup } from "react-dom/server";

import {
  buildRetryRowModel,
  formatRetryClock,
  formatRetryCount,
  formatRetryRemaining,
  RETRY_ROW_HEIGHT,
  RetryStatusCard,
  type RetryRowState,
} from "./RetryStatusCard";

(globalThis as typeof globalThis & { React: typeof React }).React = React;

function render(state: RetryRowState) {
  return renderToStaticMarkup(<RetryStatusCard state={state} />);
}

test("formatRetryRemaining uses seconds under a minute", () => {
  assert.equal(formatRetryRemaining(8_000), "8s");
  assert.equal(formatRetryRemaining(59_000), "59s");
  assert.equal(formatRetryRemaining(0), "0s");
  assert.equal(formatRetryRemaining(-500), "0s");
});

test("formatRetryRemaining uses m:ss above a minute", () => {
  assert.equal(formatRetryRemaining(60_000), "1:00");
  assert.equal(formatRetryRemaining(278_000), "4:38");
  assert.equal(formatRetryRemaining(3_072_000), "51:12");
});

test("formatRetryRemaining uses h:mm:ss at an hour or more", () => {
  assert.equal(formatRetryRemaining(3_735_000), "1:02:15");
});

test("formatRetryCount shows N/M only for a positive limit", () => {
  assert.equal(formatRetryCount(3, null), "3");
  assert.equal(formatRetryCount(3, undefined), "3");
  assert.equal(formatRetryCount(3, 0), "3");
  assert.equal(formatRetryCount(3, 5), "3/5");
});

test("formatRetryClock is zero-padded 24h HH:MM", () => {
  const at = new Date(2026, 0, 1, 7, 5, 0).getTime();
  assert.equal(formatRetryClock(at), "07:05");
});

test("waiting backoff shows retry count + countdown, no fabricated limit", () => {
  const model = buildRetryRowModel(
    { phase: "waiting", attempt: 3, source: "backoff", nextAttemptAtMs: 0 },
    112_000,
  );
  assert.equal(model.prefix, null);
  assert.equal(model.lead, "重试 ");
  assert.equal(model.count, "3");
  assert.equal(model.countdown, "1:52 后");
  assert.equal(model.tone, "backoff");
});

test("request scope uses connection-retry wording", () => {
  const model = buildRetryRowModel(
    { phase: "waiting", attempt: 2, source: "backoff", scope: "request", nextAttemptAtMs: 0 },
    112_000,
  );
  assert.equal(model.lead, "连接重试 ");
  assert.equal(model.count, "2");
});

test("stream scope keeps the existing retry wording", () => {
  const model = buildRetryRowModel(
    { phase: "waiting", attempt: 2, source: "backoff", scope: "stream", nextAttemptAtMs: 0 },
    112_000,
  );
  assert.equal(model.lead, "重试 ");
});

test("waiting with a positive limit shows N/M", () => {
  const model = buildRetryRowModel(
    { phase: "waiting", attempt: 3, limit: 5, source: "backoff" },
    112_000,
  );
  assert.equal(model.count, "3/5");
});

test("server wait reuses the row with a 等待服务端 prefix and teal tone", () => {
  const model = buildRetryRowModel(
    { phase: "waiting", attempt: 2, limit: 5, source: "retryAfter" },
    3_072_000,
  );
  assert.equal(model.prefix, "等待服务端 ·");
  assert.equal(model.lead, "重试 ");
  assert.equal(model.count, "2/5");
  assert.equal(model.countdown, "51:12 后");
  assert.equal(model.tone, "retryAfter");
});

test("inflight (countdown elapsed) keeps the attempt clock but drops the countdown", () => {
  const nextAttemptAtMs = new Date(2026, 0, 1, 17, 19, 0).getTime();
  const model = buildRetryRowModel(
    { phase: "waiting", attempt: 3, source: "backoff", nextAttemptAtMs },
    0,
  );
  assert.equal(model.lead, "正在重试 · 第 ");
  assert.equal(model.count, "3");
  assert.equal(model.tail, " 次");
  assert.equal(model.countdown, null);
  assert.equal(model.time, "17:19");
});

test("stopping shows the stop clock and a neutral tone", () => {
  const stoppingAtMs = new Date(2026, 0, 1, 17, 21, 0).getTime();
  const model = buildRetryRowModel(
    { phase: "stopping", attempt: 3, stoppingAtMs },
    112_000,
  );
  assert.equal(model.lead, "正在停止 · 第 ");
  assert.equal(model.count, "3");
  assert.equal(model.tail, " 次重试");
  assert.equal(model.time, "17:21");
  assert.equal(model.countdown, null);
});

test("interrupted keeps the stop attempt count and a clock", () => {
  const endedAtMs = new Date(2026, 0, 1, 17, 17, 0).getTime();
  const model = buildRetryRowModel(
    { phase: "interrupted", attempt: 3, endedAtMs },
    0,
  );
  assert.equal(model.lead, "已中断 · 第 ");
  assert.equal(model.count, "3");
  assert.equal(model.tail, " 次重试时停止");
  assert.equal(model.time, "17:17");
});

test("cancel-failed keeps counting with a red count", () => {
  const model = buildRetryRowModel(
    { phase: "cancelFailed", attempt: 3, nextAttemptAtMs: 0 },
    112_000,
  );
  assert.equal(model.prefix, "停止失败 ·");
  assert.equal(model.count, "3");
  assert.equal(model.countdown, "1:52 后");
  assert.equal(model.tone, "cancelFailed");
});

test("settled shows recovered summary and a start→end span", () => {
  const startedAtMs = new Date(2026, 0, 1, 17, 16, 0).getTime();
  const endedAtMs = new Date(2026, 0, 1, 17, 20, 0).getTime();
  const model = buildRetryRowModel(
    { phase: "settled", attempt: 3, startedAtMs, endedAtMs },
    0,
  );
  assert.equal(model.lead, "重试 ");
  assert.equal(model.count, "3");
  assert.equal(model.tail, " 次后恢复");
  assert.equal(model.time, "17:16 → 17:20");
  assert.equal(model.tone, "terminal");
});

test("exhausted shows failed summary with the same span shape", () => {
  const startedAtMs = new Date(2026, 0, 1, 17, 16, 0).getTime();
  const endedAtMs = new Date(2026, 0, 1, 17, 20, 0).getTime();
  const model = buildRetryRowModel(
    { phase: "exhausted", attempt: 3, startedAtMs, endedAtMs },
    0,
  );
  assert.equal(model.tail, " 次后失败");
  assert.equal(model.time, "17:16 → 17:20");
});

test("waiting row is a single line: no button, countdown aria-hidden, static live region", () => {
  const html = render({
    phase: "waiting",
    attempt: 3,
    source: "backoff",
    nextAttemptAtMs: Date.now() + 112_000,
  });
  assert.doesNotMatch(html, /<button/);
  // Visual main (incl. countdown) is hidden from AT.
  assert.match(html, /class="retry-inline__main" aria-hidden="true"/);
  // Countdown lives inside the aria-hidden main, so it is not announced.
  assert.match(html, /retry-inline__countdown/);
  // The live region is a separate static node.
  assert.match(html, /class="sr-only" role="status" aria-live="polite"/);
  // Static accessible text does not embed the ticking countdown.
  assert.doesNotMatch(html, /role="status"[^>]*>重试中[^<]*\d+:\d+/);
});

test("all six phases render a visible clock", () => {
  const at = (hour: number, minute: number) =>
    new Date(2026, 0, 1, hour, minute, 0).getTime();
  const phases: RetryRowState[] = [
    { phase: "waiting", attempt: 3, nextAttemptAtMs: Date.now() + 112_000 },
    { phase: "waiting", attempt: 3, nextAttemptAtMs: at(17, 19) },
    { phase: "stopping", attempt: 3, stoppingAtMs: at(17, 20) },
    { phase: "cancelFailed", attempt: 3, nextAttemptAtMs: at(17, 21) },
    { phase: "settled", attempt: 3, startedAtMs: at(17, 16), endedAtMs: at(17, 22) },
    { phase: "exhausted", attempt: 3, startedAtMs: at(17, 16), endedAtMs: at(17, 22) },
    { phase: "interrupted", attempt: 3, endedAtMs: at(17, 23) },
  ];
  for (const state of phases) {
    const html = render(state);
    assert.match(
      html,
      /class="retry-inline__time" aria-hidden="true">\d{2}:\d{2}/,
      `phase ${state.phase} must render a clock`,
    );
  }
});

test("the live region text never embeds the ticking clock or countdown", () => {
  const html = render({
    phase: "waiting",
    attempt: 3,
    nextAttemptAtMs: Date.now() + 112_000,
  });
  const liveRegion = /role="status" aria-live="polite">([^<]*)</.exec(html)?.[1] ?? "";
  assert.ok(liveRegion.length > 0);
  assert.doesNotMatch(liveRegion, /\d{2}:\d{2}/);
  assert.doesNotMatch(liveRegion, /\d+s 后/);
});

test("row height constant matches the design single line", () => {
  assert.equal(RETRY_ROW_HEIGHT, 19);
});
