import assert from "node:assert/strict";
import ts from "typescript";
import { findNodes, namedCalls, parseSourceFile } from "../test/tsxSource";
import test from "node:test";
import type { PendingUserInputRequest } from "../types";
import {
  createUserInputRequestController,
  selectUserInputRequests,
} from "./useUserInputRequestController";

function requestPayload(requestId: string, threadId: string) {
  return {
    requestId,
    threadId,
    questions: [
      {
        id: "q1",
        header: "Pick",
        question: "Which?",
        options: [{ label: "A", description: "first" }],
      },
    ],
  };
}

function createHarness({ respond, cancel }: {
  respond?: (request: { requestId: string; answers: Record<string, { answers: string[] }> }) => Promise<unknown>;
  cancel?: (request: { requestId: string }) => Promise<unknown>;
} = {}) {
  let requests: Record<string, PendingUserInputRequest> = {};
  const calls: Array<Record<string, unknown>> = [];
  const controller = createUserInputRequestController({
    clearGlobalError: () => calls.push({ type: "clearGlobalError" }),
    formatError: (error) => (error instanceof Error ? error.message : String(error)),
    getRequests: () => requests,
    respondUserInput: async (request) => {
      calls.push({ type: "respond", request });
      if (respond) return respond(request);
    },
    cancelUserInput: async (request) => {
      calls.push({ type: "cancel", request });
      if (cancel) return cancel(request);
    },
    setRequests: (update) => {
      requests = update(requests);
    },
  });
  return { controller, calls, getRequests: () => requests };
}

test("handleRequest stores valid prompts per thread and ignores malformed payloads", () => {
  const harness = createHarness();
  const accepted = harness.controller.handleRequest(requestPayload("req-1", "thread-a"));
  assert.deepEqual(accepted, { threadId: "thread-a" });
  assert.equal(harness.controller.hasPendingForThread("thread-a"), true);
  assert.equal(harness.controller.hasPendingForThread("thread-b"), false);
  assert.equal(harness.controller.handleRequest({ requestId: "", threadId: "x", questions: [] }), null);
  assert.equal(Object.keys(harness.getRequests()).length, 1);
});

test("two concurrent prompts stay isolated by requestId and thread", () => {
  const harness = createHarness();
  harness.controller.handleRequest(requestPayload("req-a", "thread-a"));
  harness.controller.handleRequest(requestPayload("req-b", "thread-b"));
  assert.equal(Object.keys(harness.getRequests()).length, 2);
  assert.deepEqual(
    selectUserInputRequests(harness.getRequests(), "thread-a").map((request) => request.requestId),
    ["req-a"],
  );
  harness.controller.handleResolved("req-a");
  assert.equal(Object.keys(harness.getRequests()).length, 1);
  assert.equal(harness.getRequests()["req-b"].threadId, "thread-b");
  assert.equal(harness.controller.hasPendingForThread("thread-a"), false);
  assert.equal(harness.controller.hasPendingForThread("thread-b"), true);
});

test("respond submits the built answers and removes the prompt", async () => {
  const harness = createHarness();
  harness.controller.handleRequest(requestPayload("req-1", "thread-a"));
  const request = harness.getRequests()["req-1"];
  await harness.controller.respond(request, { q1: { selectedIndex: 0, notes: "note" } });
  assert.deepEqual(harness.calls.filter((call) => call.type === "respond"), [
    { type: "respond", request: { requestId: "req-1", answers: { q1: { answers: ["A", "user_note: note"] } } } },
  ]);
  assert.equal(Object.keys(harness.getRequests()).length, 0);
});

test("respond failure keeps the prompt with a typed error so the user can retry", async () => {
  const harness = createHarness({
    respond: async () => {
      throw new Error("renderer rejected");
    },
  });
  harness.controller.handleRequest(requestPayload("req-1", "thread-a"));
  await harness.controller.respond(harness.getRequests()["req-1"], { q1: { selectedIndex: null, notes: "" } });
  assert.equal(harness.getRequests()["req-1"].status, "failed");
  assert.equal(harness.getRequests()["req-1"].error, "renderer rejected");
});

test("cancel resolves the request through IPC and removes the prompt", async () => {
  const harness = createHarness();
  harness.controller.handleRequest(requestPayload("req-1", "thread-a"));
  await harness.controller.cancel(harness.getRequests()["req-1"]);
  assert.deepEqual(harness.calls.filter((call) => call.type === "cancel"), [
    { type: "cancel", request: { requestId: "req-1" } },
  ]);
  assert.equal(Object.keys(harness.getRequests()).length, 0);
});

test("clearThread and removeThreads only drop prompts for the named threads", () => {
  const harness = createHarness();
  harness.controller.handleRequest(requestPayload("req-a", "thread-a"));
  harness.controller.handleRequest(requestPayload("req-b", "thread-b"));
  harness.controller.clearThread("thread-a");
  assert.deepEqual(Object.keys(harness.getRequests()), ["req-b"]);
  harness.controller.handleRequest(requestPayload("req-c", "thread-c"));
  harness.controller.removeThreads(["thread-b", "thread-c"]);
  assert.deepEqual(Object.keys(harness.getRequests()), []);
});

test("App wires user input controller and keeps pending prompts alive while unsubscribing idle threads", () => {
  const app = parseSourceFile(new URL("../App.tsx", import.meta.url));

  assert.equal(namedCalls(app, "useUserInputRequestController").length, 1);
  // The conversation panel receives the pending prompts and stable handlers.
  const props = new Map<string, string>();
  for (const attribute of findNodes(app, ts.isJsxAttribute)) {
    const name = attribute.name.getText();
    const value = attribute.initializer?.getText() ?? "";
    if (["userInputRequests", "onRespondUserInput", "onCancelUserInput"].includes(name)) {
      props.set(name, value);
    }
  }
  assert.equal(props.get("userInputRequests"), "{selectedUserInputRequests}");
  assert.equal(props.get("onRespondUserInput"), "{onRespondUserInputStable}");
  assert.equal(props.get("onCancelUserInput"), "{onCancelUserInputStable}");
  // Removing threads drops their pending prompts too.
  assert.equal(namedCalls(app, "removeUserInputRequestThreads").length, 1);
});
