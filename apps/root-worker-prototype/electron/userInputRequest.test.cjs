"use strict";

const assert = require("node:assert/strict");
const test = require("node:test");
const { createUserInputBroker } = require("./userInputRequest.cjs");
const { createBrowserMcpServer } = require("./browserMcpServer.cjs");
const { createBrowserMcpTools } = require("./browserMcpTools.cjs");

function makeBroker() {
  const requests = [];
  const resolved = [];
  const broker = createUserInputBroker({
    sendRequest: (payload) => requests.push(payload),
    sendResolved: (payload) => resolved.push(payload),
  });
  return { broker, requests, resolved };
}

const questions = [{ id: "q1", header: "Pick", question: "Which one?" }];

test("broker resolves answers per requestId and only the first response wins", async () => {
  const { broker, requests, resolved } = makeBroker();
  const first = broker.request({ threadId: "t1", questions });
  const second = broker.request({ threadId: "t2", questions });
  assert.equal(requests.length, 2);
  assert.notEqual(requests[0].requestId, requests[1].requestId);
  assert.equal(broker.pendingCount(), 2);

  // Answer out of order; each request keeps its own threadId.
  assert.deepEqual(broker.respond(requests[1].requestId, { q1: { answers: ["B"] } }), { ok: true });
  assert.deepEqual(broker.respond(requests[0].requestId, { q1: { answers: ["A"] } }), { ok: true });
  assert.deepEqual(await second, { q1: { answers: ["B"] } });
  assert.deepEqual(await first, { q1: { answers: ["A"] } });
  // A duplicate response for a settled request is a typed miss, not a throw.
  assert.deepEqual(broker.respond(requests[0].requestId, { q1: { answers: ["A"] } }), { ok: false, code: "unknown_request" });
  assert.equal(resolved.length, 2);
  assert.equal(broker.pendingCount(), 0);
});

test("broker cancel rejects with a typed error and removes the request", async () => {
  const { broker, requests } = makeBroker();
  const pending = broker.request({ threadId: "t1", questions });
  assert.deepEqual(broker.cancel(requests[0].requestId), { ok: true });
  await assert.rejects(pending, { code: "cancelled" });
  assert.equal(broker.pendingCount(), 0);
  assert.deepEqual(broker.cancel(requests[0].requestId), { ok: false, code: "unknown_request" });
});

test("broker cancelAll fails every pending request when the window goes away", async () => {
  const { broker } = makeBroker();
  const a = broker.request({ threadId: "t1", questions });
  const b = broker.request({ threadId: "t2", questions });
  broker.cancelAll("window_unavailable");
  await assert.rejects(a, { code: "window_unavailable" });
  await assert.rejects(b, { code: "window_unavailable" });
  assert.equal(broker.pendingCount(), 0);
});

test("broker abort signal cancels the pending request", async () => {
  const { broker, requests } = makeBroker();
  const controller = new AbortController();
  const pending = broker.request({ threadId: "t1", questions, signal: controller.signal });
  assert.equal(requests.length, 1);
  controller.abort();
  await assert.rejects(pending, { code: "cancelled" });
  assert.equal(broker.pendingCount(), 0);
});

test("broker rejects immediately when the request cannot reach a renderer", async () => {
  const broker = createUserInputBroker({
    sendRequest: () => {
      throw Object.assign(new Error("no window"), { code: "window_unavailable" });
    },
    sendResolved: () => {},
  });
  await assert.rejects(broker.request({ threadId: "t1", questions }), { code: "window_unavailable" });
  assert.equal(broker.pendingCount(), 0);
});

function mcpHarness() {
  const brokerState = makeBroker();
  const tools = createBrowserMcpTools({
    entries: () => [],
    requestUserInput: ({ threadId, questions: promptQuestions, signal }) =>
      brokerState.broker.request({ threadId, questions: promptQuestions, signal }),
  });
  const server = createBrowserMcpServer(tools, { timeoutMs: 50 });
  const post = async (endpoint, body) => (await fetch(endpoint, {
    method: "POST",
    headers: { "Content-Type": "application/json", Accept: "application/json, text/event-stream" },
    body: JSON.stringify({ jsonrpc: "2.0", ...body }),
  })).json();
  return { ...brokerState, tools, server, post };
}

async function waitFor(predicate, message, timeoutMs = 5000) {
  const deadline = Date.now() + timeoutMs;
  while (Date.now() < deadline) {
    if (predicate()) return;
    await new Promise((resolve) => setTimeout(resolve, 5));
  }
  throw new Error(message);
}

function callBody(id, threadId, questionsArg) {
  return {
    id,
    method: "tools/call",
    params: { name: "request_user_input", arguments: { questions: questionsArg }, _meta: { threadId } },
  };
}

test("MCP request_user_input waits past the browser timeout and returns the user's answers", async () => {
  const { server, post, requests, broker } = mcpHarness();
  const endpoint = await server.start();
  try {
    const call = post(endpoint, callBody(1, "thread-A", questions));
    await waitFor(() => requests.length === 1, "request_user_input never reached the broker");
    // Wait past the 50ms browser timeout: the prompt must still be pending.
    await new Promise((resolve) => setTimeout(resolve, 120));
    assert.equal(broker.pendingCount(), 1);
    assert.equal(requests[0].threadId, "thread-A");
    broker.respond(requests[0].requestId, { q1: { answers: ["A"] } });
    const reply = await call;
    assert.equal(reply.result.isError, false);
    assert.deepEqual(reply.result.structuredContent, { answers: { q1: { answers: ["A"] } } });
  } finally {
    await server.stop();
  }
});

test("MCP request_user_input keeps two concurrent requests separate", async () => {
  const { server, post, requests, broker } = mcpHarness();
  const endpoint = await server.start();
  try {
    const first = post(endpoint, callBody(11, "thread-A", [{ id: "qa", header: "A", question: "Ask A" }]));
    const second = post(endpoint, callBody(12, "thread-B", [{ id: "qb", header: "B", question: "Ask B" }]));
    await waitFor(() => requests.length === 2, "concurrent requests never reached the broker");
    const byThread = new Map(requests.map((request) => [request.threadId, request]));
    broker.respond(byThread.get("thread-B").requestId, { qb: { answers: ["B answer"] } });
    broker.respond(byThread.get("thread-A").requestId, { qa: { answers: ["A answer"] } });
    const [replyA, replyB] = await Promise.all([first, second]);
    assert.deepEqual(replyA.result.structuredContent, { answers: { qa: { answers: ["A answer"] } } });
    assert.deepEqual(replyB.result.structuredContent, { answers: { qb: { answers: ["B answer"] } } });
  } finally {
    await server.stop();
  }
});

test("MCP request_user_input returns a typed error when the user cancels", async () => {
  const { server, post, requests, broker } = mcpHarness();
  const endpoint = await server.start();
  try {
    const call = post(endpoint, callBody(21, "thread-A", questions));
    await waitFor(() => requests.length === 1, "request_user_input never reached the broker");
    broker.cancel(requests[0].requestId);
    const reply = await call;
    assert.equal(reply.result.isError, true);
    assert.deepEqual(reply.result.structuredContent.error, {
      code: "cancelled",
      message: "The user input request was cancelled.",
    });
  } finally {
    await server.stop();
  }
});

test("MCP request_user_input returns a typed error when no window can answer", async () => {
  const { server, post, requests, broker } = mcpHarness();
  const endpoint = await server.start();
  try {
    const call = post(endpoint, callBody(31, "thread-A", questions));
    await waitFor(() => requests.length === 1, "request_user_input never reached the broker");
    broker.cancelAll("window_unavailable");
    const reply = await call;
    assert.equal(reply.result.isError, true);
    assert.equal(reply.result.structuredContent.error.code, "window_unavailable");
  } finally {
    await server.stop();
  }
});

test("MCP request_user_input rejects invalid arguments without waiting", async () => {
  const { server, post, requests } = mcpHarness();
  const endpoint = await server.start();
  try {
    const reply = await post(endpoint, callBody(41, "thread-A", []));
    assert.equal(reply.result.isError, true);
    assert.equal(reply.result.structuredContent.error.code, "invalid_arguments");
    assert.equal(requests.length, 0);
  } finally {
    await server.stop();
  }
});
