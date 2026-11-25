const test = require("node:test");
const assert = require("node:assert/strict");
const fs = require("node:fs");
const path = require("node:path");

const { listLoadedThreadIds, listThreads } = require("./threadList.cjs");

test("listThreads reads every thread/list page", async () => {
  const requests = [];
  const appServerClient = {
    async request(method, params) {
      requests.push({ method, params });
      if (!params.cursor) {
        return {
          data: [{ id: "thread-1" }],
          nextCursor: "cursor-2",
        };
      }
      assert.equal(params.cursor, "cursor-2");
      return {
        data: [{ id: "thread-2" }],
        nextCursor: null,
      };
    },
  };

  const threads = await listThreads(appServerClient, (thread) => ({
    id: thread.id,
    normalized: true,
  }));

  assert.deepEqual(threads, [
    { id: "thread-1", normalized: true },
    { id: "thread-2", normalized: true },
  ]);
  assert.deepEqual(
    requests.map((request) => ({
      method: request.method,
      cursor: request.params.cursor ?? null,
      useStateDbOnly: request.params.useStateDbOnly,
    })),
    [
      { method: "thread/list", cursor: null, useStateDbOnly: true },
      { method: "thread/list", cursor: "cursor-2", useStateDbOnly: true },
    ],
  );
});

test("listThreads rejects repeated thread/list cursors", async () => {
  const appServerClient = {
    async request() {
      return {
        data: [],
        nextCursor: "cursor-repeat",
      };
    },
  };

  await assert.rejects(
    () => listThreads(appServerClient, (thread) => thread),
    /repeated cursor/,
  );
});

test("listThreads preserves normalizer arguments, order, identity, and this", async () => {
  const page = [{ id: "thread-1" }, { id: "thread-2" }];
  const normalized = [{ id: "normalized-1" }, { id: "normalized-2" }];
  const strictCalls = [];
  const strictResult = await listThreads(
    {
      async request() {
        return { data: page, nextCursor: null };
      },
    },
    function normalize(value, index, source) {
      "use strict";
      strictCalls.push({ value, index, source, thisValue: this });
      return normalized[index];
    },
  );

  assert.deepEqual(
    strictCalls.map(({ value, index, source, thisValue }) => ({
      value,
      index,
      samePage: source === page,
      thisValue,
    })),
    [
      { value: page[0], index: 0, samePage: true, thisValue: undefined },
      { value: page[1], index: 1, samePage: true, thisValue: undefined },
    ],
  );
  assert.equal(strictResult[0], normalized[0]);
  assert.equal(strictResult[1], normalized[1]);

  let sloppyThis;
  await listThreads(
    {
      async request() {
        return { data: [page[0]], nextCursor: null };
      },
    },
    function normalize(value) {
      sloppyThis = this;
      return value;
    },
  );
  assert.equal(sloppyThis, globalThis);
});

test("listThreads preserves sparse holes and inherited page indexes", async () => {
  const inheritedThread = { id: "inherited" };
  const page = [{ id: "own" }, ,];
  page.length = 3;
  Object.setPrototypeOf(
    page,
    Object.assign(Object.create(Array.prototype), {
      1: inheritedThread,
    }),
  );
  const calls = [];

  const threads = await listThreads(
    {
      async request() {
        return { data: page, nextCursor: null };
      },
    },
    (value, index) => {
      calls.push({ value, index });
      return value;
    },
  );

  assert.deepEqual(calls, [
    { value: page[0], index: 0 },
    { value: inheritedThread, index: 1 },
  ]);
  assert.equal(threads.length, 3);
  assert.equal(threads[0], page[0]);
  assert.equal(threads[1], inheritedThread);
  assert.equal(threads[2], undefined);
});

test("listThreads snapshots page length while observing future index mutations", async () => {
  const page = [{ id: "zero" }, , { id: "delete-me" }, { id: "shrink-me" }];
  const added = { id: "added" };
  const regrown = { id: "regrown" };
  const beyondSnapshot = { id: "ignored" };
  const calls = [];

  const threads = await listThreads(
    {
      async request() {
        return { data: page, nextCursor: null };
      },
    },
    (value, index, source) => {
      calls.push(index);
      if (index === 0) {
        source[1] = added;
        delete source[2];
        source.length = 2;
        source[3] = regrown;
        source[4] = beyondSnapshot;
      }
      return value;
    },
  );

  assert.deepEqual(calls, [0, 1, 3]);
  assert.equal(threads.length, 4);
  assert.equal(threads[0], page[0]);
  assert.equal(threads[1], added);
  assert.equal(threads[2], undefined);
  assert.equal(threads[3], regrown);
  assert.equal(threads.includes(beyondSnapshot), false);
});

test("listThreads stops the page and pagination when normalization throws", async () => {
  const error = new Error("normalize failed");
  let requestCount = 0;
  const callbackIndexes = [];
  const appServerClient = {
    async request() {
      requestCount += 1;
      return {
        data: [{ id: "one" }, { id: "two" }, { id: "three" }],
        nextCursor: "next-page",
      };
    },
  };

  await assert.rejects(
    () =>
      listThreads(appServerClient, (thread, index) => {
        callbackIndexes.push(index);
        if (index === 1) {
          throw error;
        }
        return thread;
      }),
    (received) => received === error,
  );
  assert.equal(requestCount, 1);
  assert.deepEqual(callbackIndexes, [0, 1]);
});

test("listThreads propagates request rejection before normalization", async () => {
  const error = new Error("request failed");
  let callbackCount = 0;

  await assert.rejects(
    () =>
      listThreads(
        {
          async request() {
            throw error;
          },
        },
        (thread) => {
          callbackCount += 1;
          return thread;
        },
      ),
    (received) => received === error,
  );
  assert.equal(callbackCount, 0);
});

test("listLoadedThreadIds reads every thread/loaded/list page", async () => {
  const requests = [];
  const appServerClient = {
    async request(method, params) {
      requests.push({ method, params });
      if (!params.cursor) {
        return {
          data: ["thread-1"],
          nextCursor: "thread-1",
        };
      }
      assert.equal(params.cursor, "thread-1");
      return {
        data: ["thread-2"],
        nextCursor: null,
      };
    },
  };

  assert.deepEqual(await listLoadedThreadIds(appServerClient), [
    "thread-1",
    "thread-2",
  ]);
  assert.deepEqual(
    requests.map((request) => ({
      method: request.method,
      cursor: request.params.cursor ?? null,
      limit: request.params.limit,
    })),
    [
      { method: "thread/loaded/list", cursor: null, limit: 200 },
      { method: "thread/loaded/list", cursor: "thread-1", limit: 200 },
    ],
  );
});

test("listLoadedThreadIds rejects repeated thread/loaded/list cursors", async () => {
  const appServerClient = {
    async request() {
      return {
        data: [],
        nextCursor: "cursor-repeat",
      };
    },
  };

  await assert.rejects(
    () => listLoadedThreadIds(appServerClient),
    /repeated cursor/,
  );
});

test("every thread identity entry records both cwd and agent path", () => {
  const raw = fs.readFileSync(path.join(__dirname, "main.cjs"), "utf8");
  const source = raw.replace(/^\s*\/\/.*$/gm, "");
  // Each place that learns a thread's identity must call rememberThreadIdentity
  // (or the list form), or the task tool falls back to the dev-checkout cwd.
  const identityEntries = [
    ...source.matchAll(/rememberThreadIdentit(?:y|ies)\(/g),
  ];
  // Helper definitions plus at least the started/read/subscribe/list entries.
  assert.ok(identityEntries.length >= 7, `expected >=7 identity recordings, saw ${identityEntries.length}`);
  // The subscribe path is the one that first touches a freshly opened thread.
  const subscribeStart = source.indexOf("async function subscribeThread(");
  const subscribeBody = source.slice(subscribeStart, subscribeStart + 900);
  assert.match(subscribeBody, /rememberThreadIdentity\(/, "subscribeThread must record identity");
});
