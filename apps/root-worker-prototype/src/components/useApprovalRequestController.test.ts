import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import test from "node:test";
import { localeStore } from "../i18n";
import { buildApprovalResponse } from "../lib/approvalRequests";

import type {
  ApprovalDecision,
  ApprovalRequest,
  JsonRpcRequestId,
} from "../types";
import {
  createApprovalRequestController,
  selectApprovalRequests,
} from "./useApprovalRequestController";

function deferred<T>() {
  let resolve!: (value: T) => void;
  let reject!: (reason: unknown) => void;
  const promise = new Promise<T>((resolvePromise, rejectPromise) => {
    resolve = resolvePromise;
    reject = rejectPromise;
  });
  return { promise, reject, resolve };
}

function serverRequest({
  id,
  threadId,
  startedAtMs = 1,
}: {
  id: JsonRpcRequestId;
  threadId: string;
  startedAtMs?: number;
}) {
  return {
    id,
    method: "item/commandExecution/requestApproval",
    params: {
      threadId,
      turnId: `turn-${threadId}`,
      itemId: `item-${id}`,
      command: `echo ${id}`,
      startedAtMs,
    },
  };
}

function createHarness({
  rejectServerRequest = async () => {},
  respondServerRequest = async () => {},
}: {
  rejectServerRequest?: (request: {
    requestId: JsonRpcRequestId;
    message: string;
  }) => Promise<unknown>;
  respondServerRequest?: (request: {
    requestId: JsonRpcRequestId;
    result: unknown;
  }) => Promise<unknown>;
} = {}) {
  let requests: Record<string, ApprovalRequest> = {};
  const events: string[] = [];
  const controller = createApprovalRequestController({
    clearGlobalError: () => events.push("global-error:null"),
    formatError: (error) =>
      error instanceof Error ? error.message : String(error),
    getRequests: () => requests,
    rejectServerRequest,
    reportGlobalError: (message) =>
      events.push(`global-error:${message}`),
    respondServerRequest,
    setRequests: (update) => {
      requests = update(requests);
    },
  });
  return {
    controller,
    events,
    getRequests: () => requests,
  };
}

test("the same pending or failed approval reprojects locale without changing request facts or response", () => {
  const originalLocale = localeStore.getSnapshot().preference;
  try {
    localeStore.setPreference("en");
    const harness = createHarness();
    const source = serverRequest({ id: "raw-审批", threadId: "thread-1", startedAtMs: 123 });
    harness.controller.handleServerRequest(source);
    const requests = harness.getRequests();
    const rawState = JSON.stringify(requests);
    const en = selectApprovalRequests(requests, "thread-1")[0];
    const expectedResponse = buildApprovalResponse(en, "accept");
    for (const status of ["pending", "failed"] as const) {
      const sameRequest = { ...requests, "raw-审批": {
        ...requests["raw-审批"], status, error: status === "failed" ? "RAW server diagnostic" : null,
      } };
      const before = JSON.stringify(sameRequest);
      for (const locale of ["zh-CN", "en"] as const) {
        localeStore.setPreference(locale);
        const projected = selectApprovalRequests(sameRequest, "thread-1")[0];
        assert.equal(projected.title, locale === "en" ? "Command approval" : "命令审批");
        assert.equal(projected.detail, "echo raw-审批");
        assert.equal(projected.startedAtMs, 123);
        assert.equal(projected.status, status);
        assert.equal(projected.error, sameRequest["raw-审批"].error);
        assert.deepEqual(projected.permissions, en.permissions);
        assert.deepEqual(projected.availableDecisions, en.availableDecisions);
        assert.deepEqual(buildApprovalResponse(projected, "accept"), expectedResponse);
        assert.equal(JSON.stringify(sameRequest), before);
      }
    }
    assert.equal(JSON.stringify(requests), rawState);
  } finally {
    localeStore.setPreference(originalLocale);
  }
});

test("permissions approvals preserve complete responses and raw permissions across locale changes", () => {
  const originalLocale = localeStore.getSnapshot().preference;
  const permissions = {
    fileSystem: { read: ["/tmp/原始/read"], write: ["/tmp/raw/write"] },
    network: { enabled: true },
  };
  try {
    localeStore.setPreference("en");
    const harness = createHarness();
    harness.controller.handleServerRequest({
      id: 17, method: "item/permissions/requestApproval",
      params: { threadId: "thread-1", turnId: "turn-raw", itemId: "permissions-raw",
        startedAtMs: 456, permissions },
    });
    const requests = harness.getRequests();
    for (const status of ["pending", "failed"] as const) {
      const state = { ...requests, "17": { ...requests["17"], status,
        error: status === "failed" ? "RAW permissions error" : null } };
      const raw = JSON.stringify(state);
      for (const locale of ["zh-CN", "en"] as const) {
        localeStore.setPreference(locale);
        const projected = selectApprovalRequests(state, "thread-1")[0];
        assert.equal(projected.title, locale === "en" ? "Permissions request" : "权限请求");
        assert.deepEqual(projected.permissions, permissions);
        assert.equal(projected.status, status);
        assert.equal(projected.startedAtMs, 456);
        assert.equal(projected.error, state["17"].error);
        assert.deepEqual(buildApprovalResponse(projected, "accept"), { permissions, scope: "turn" });
        assert.deepEqual(buildApprovalResponse(projected, "acceptForSession"), { permissions, scope: "session" });
        assert.deepEqual(buildApprovalResponse(projected, "decline"), { permissions: {}, scope: "turn" });
        assert.equal(JSON.stringify(state), raw);
      }
    }
  } finally {
    localeStore.setPreference(originalLocale);
  }
});

test("accepted requests replace duplicate ids and selected requests stay sorted", () => {
  const harness = createHarness();

  assert.deepEqual(
    harness.controller.handleServerRequest(
      serverRequest({ id: "shared", threadId: "thread-a", startedAtMs: 20 }),
    ),
    { threadId: "thread-a" },
  );
  harness.controller.handleServerRequest(
    serverRequest({ id: "older", threadId: "thread-a", startedAtMs: 10 }),
  );
  harness.controller.handleServerRequest(
    serverRequest({ id: "shared", threadId: "thread-b", startedAtMs: 30 }),
  );

  assert.equal(Object.keys(harness.getRequests()).length, 2);
  assert.equal(harness.controller.hasPendingForThread("thread-a"), true);
  assert.equal(harness.controller.hasPendingForThread("thread-b"), true);
  assert.deepEqual(
    selectApprovalRequests(harness.getRequests(), "thread-a").map(
      (request) => request.requestId,
    ),
    ["older"],
  );
});

test("unsupported requests report before reject and reject failures overwrite", async () => {
  const rejection = deferred<unknown>();
  const events: string[] = [];
  const harness = createHarness({
    rejectServerRequest: (request) => {
      events.push(`reject:${request.requestId}:${request.message}`);
      return rejection.promise;
    },
  });

  const result = harness.controller.handleServerRequest({
    id: "unsupported",
    method: "unknown/request",
  });
  assert.equal(result, null);
  assert.deepEqual(harness.events, [
    "global-error:Unsupported app-server request: unknown/request",
  ]);
  assert.deepEqual(events, [
    "reject:unsupported:Unsupported app-server request: unknown/request",
  ]);

  rejection.reject(new Error("reject failed"));
  await rejection.promise.catch(() => {});
  await Promise.resolve();
  assert.equal(harness.events.at(-1), "global-error:reject failed");
});

test("form and unsafe elicitations are declined quietly instead of reported", async () => {
  const calls: Array<{ requestId: JsonRpcRequestId; result: unknown }> = [];
  const harness = createHarness({
    respondServerRequest: (request) => {
      calls.push(request);
      return Promise.resolve({});
    },
  });

  const formResult = harness.controller.handleServerRequest({
    id: "form-1",
    method: "mcpServer/elicitation/request",
    params: {
      threadId: "thread-a",
      serverName: "server",
      mode: "form",
      message: "What is your name?",
      requestedSchema: { type: "object", properties: {} },
    },
  });
  const unsafeResult = harness.controller.handleServerRequest({
    id: "unsafe-1",
    method: "mcpServer/elicitation/request",
    params: {
      threadId: "thread-a",
      serverName: "server",
      mode: "url",
      message: "Authorize",
      url: "file:///etc/passwd",
      elicitationId: "id-1",
    },
  });

  assert.equal(formResult, null);
  assert.equal(unsafeResult, null);
  assert.deepEqual(harness.getRequests(), {});
  assert.deepEqual(harness.events, []);
  await Promise.resolve();
  assert.deepEqual(calls, [
    { requestId: "form-1", result: { action: "decline" } },
    { requestId: "unsafe-1", result: { action: "decline" } },
  ]);
});

test("respond publishes submitting, clears global error, and removes on success", async () => {
  const response = deferred<unknown>();
  const calls: Array<{
    requestId: JsonRpcRequestId;
    result: unknown;
  }> = [];
  const harness = createHarness({
    respondServerRequest: (request) => {
      calls.push(request);
      return response.promise;
    },
  });
  harness.controller.handleServerRequest(
    serverRequest({ id: "approval", threadId: "thread-a" }),
  );
  const request = harness.getRequests().approval;

  const responding = harness.controller.respond(request, "accept");
  assert.equal(harness.getRequests().approval.status, "submitting");
  assert.equal(harness.getRequests().approval.error, null);
  assert.deepEqual(harness.events, ["global-error:null"]);
  assert.deepEqual(calls, [
    { requestId: "approval", result: { decision: "accept" } },
  ]);

  response.resolve({});
  await responding;
  assert.equal(harness.getRequests().approval, undefined);
});

test("respond failure updates only a request that still exists", async () => {
  const first = deferred<unknown>();
  const second = deferred<unknown>();
  const responses = [first, second];
  const harness = createHarness({
    respondServerRequest: () => responses.shift()!.promise,
  });
  harness.controller.handleServerRequest(
    serverRequest({ id: "first", threadId: "thread-a" }),
  );
  harness.controller.handleServerRequest(
    serverRequest({ id: "second", threadId: "thread-b" }),
  );

  const firstResponse = harness.controller.respond(
    harness.getRequests().first,
    "decline",
  );
  const secondResponse = harness.controller.respond(
    harness.getRequests().second,
    "cancel",
  );
  harness.controller.handleResolved("thread-a", "first");
  first.reject(new Error("stale failure"));
  second.reject(new Error("active failure"));
  await Promise.all([firstResponse, secondResponse]);

  assert.equal(harness.getRequests().first, undefined);
  assert.equal(harness.getRequests().second.status, "failed");
  assert.equal(harness.getRequests().second.error, "active failure");
});

test("resolved, clear, and removal preserve thread identity guards", () => {
  const harness = createHarness();
  harness.controller.handleServerRequest(
    serverRequest({ id: "a", threadId: "thread-a" }),
  );
  harness.controller.handleServerRequest(
    serverRequest({ id: "b", threadId: "thread-b" }),
  );
  harness.controller.handleServerRequest(
    serverRequest({ id: "c", threadId: "thread-c" }),
  );

  harness.controller.handleResolved("wrong-thread", "a");
  assert.ok(harness.getRequests().a);
  harness.controller.handleResolved("thread-a", "a");
  assert.equal(harness.getRequests().a, undefined);

  harness.controller.clearThread("thread-b");
  assert.equal(harness.getRequests().b, undefined);
  harness.controller.removeThreads(["thread-c"]);
  assert.deepEqual(harness.getRequests(), {});
});

test("permissions responses retain decision-specific payloads", async () => {
  const calls: unknown[] = [];
  const harness = createHarness({
    respondServerRequest: async (request) => {
      calls.push(request);
    },
  });
  const accepted = harness.controller.handleServerRequest({
    id: "permissions",
    method: "item/permissions/requestApproval",
    params: {
      threadId: "thread-a",
      turnId: "turn-a",
      itemId: "item-a",
      permissions: { network: { enabled: true } },
    },
  });
  assert.deepEqual(accepted, { threadId: "thread-a" });

  await harness.controller.respond(
    harness.getRequests().permissions,
    "acceptForSession" satisfies ApprovalDecision,
  );
  assert.deepEqual(calls, [
    {
      requestId: "permissions",
      result: {
        permissions: { network: { enabled: true } },
        scope: "session",
      },
    },
  ]);
});

test("App retains notification, subscription, live-thread, and selection policy", () => {
  const appSource = readFileSync(new URL("../App.tsx", import.meta.url), "utf8");
  const controllerSource = readFileSync(
    new URL("./useApprovalRequestController.ts", import.meta.url),
    "utf8",
  );

  assert.doesNotMatch(
    appSource,
    /approvalRequestsById|approvalRequestsByIdRef|respondServerRequest\(|rejectServerRequest\(|normalizeApprovalRequest\(/,
  );
  assert.match(
    controllerSource,
    /useEffect\(\(\) => \{\s*requestsByIdRef\.current = requestsById;\s*onRequestsCommittedRef\.current\(controller\.hasPendingForThread\);/,
  );
  assert.match(
    controllerSource,
    /useLayoutEffect\(\(\) => \{[\s\S]*onRequestsCommittedRef\.current = onRequestsCommitted;/,
  );
  assert.match(
    appSource,
    /onRequestsCommitted: reconcileRequestsCommitted[\s\S]*function reconcileRequestsCommitted\([\s\S]*subscribedThreadIdsRef\.current[\s\S]*hasPendingForThread\(threadId\)[\s\S]*scheduleThreadIdleUnsubscribe\(threadId\)/,
  );

  const timerSource = appSource.slice(
    appSource.indexOf("function scheduleThreadIdleUnsubscribe("),
    appSource.indexOf("async function ensureThreadSubscribed("),
  );
  assert.ok(
    (timerSource.match(/hasPendingRequestForThread\(threadId\)/g) ?? [])
      .length >= 3,
  );
  // Pending user-input requests keep their thread subscribed just like
  // approvals: the combined guard must consult both controllers.
  assert.match(
    appSource,
    /function hasPendingRequestForThread\(threadId: string\) \{\s*return \(\s*hasPendingApprovalRequestForThread\(threadId\) \|\|\s*hasPendingUserInputRequestForThread\(threadId\)\s*\);/,
  );
  assert.match(
    appSource,
    /hasPendingForThread: hasPendingUserInputRequestForThread[\s\S]*?useUserInputRequestController\(/,
  );
  assert.match(
    appSource,
    /hasPendingUserInput: hasPendingUserInputRequestForThread\(threadId\),/,
  );

  const serverRequestSource = appSource.slice(
    appSource.indexOf("function handleServerRequest("),
    appSource.indexOf("function handleStreamEvent("),
  );
  assert.match(
    serverRequestSource,
    /handleApprovalServerRequest\(request\)[\s\S]*markThreadLive\(acceptedRequest\.threadId\)[\s\S]*setSelectedThreadId\(acceptedRequest\.threadId\)/,
  );
  assert.match(
    appSource,
    /case "serverRequest\/resolved"[\s\S]*handleApprovalRequestResolved\([\s\S]*notification\.threadId,[\s\S]*notification\.requestId/,
  );
  assert.match(
    appSource,
    /case "turn\/started":[\s\S]*case "turn\/completed":[\s\S]*clearThreadApprovalRequests\(notification\.threadId\)/,
  );
});
