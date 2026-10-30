import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import test from "node:test";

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
    /onRequestsCommitted: \(hasPendingForThread\) => \{[\s\S]*subscribedThreadIdsRef\.current[\s\S]*hasPendingForThread\(threadId\)[\s\S]*scheduleThreadIdleUnsubscribe\(threadId\)/,
  );

  const timerSource = appSource.slice(
    appSource.indexOf("function scheduleThreadIdleUnsubscribe("),
    appSource.indexOf("async function ensureThreadSubscribed("),
  );
  assert.ok(
    (timerSource.match(/hasPendingApprovalRequestForThread\(threadId\)/g) ?? [])
      .length >= 3,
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
