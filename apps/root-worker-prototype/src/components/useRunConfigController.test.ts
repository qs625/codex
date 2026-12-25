import assert from "node:assert/strict";
import ts from "typescript";
import {
  assertIdentifiersAbsent,
  assertMarkerOrder,
  compactText,
  findBlockContaining,
  findNodes,
  functionBody,
  parseSourceFile,
} from "../test/tsxSource";
import test from "node:test";

import type { RunConfigSelection } from "../lib/runConfig";
import type { RunModelListResponse, Thread } from "../types";
import {
  createRunConfigController,
  createRunModelCatalogLoader,
  createThreadScopedModelCatalog,
  subscribeModelCacheRefresh,
} from "./useRunConfigController";

function deferred<T>() {
  let resolve!: (value: T) => void;
  let reject!: (reason: unknown) => void;
  const promise = new Promise<T>((resolvePromise, rejectPromise) => {
    resolve = resolvePromise;
    reject = rejectPromise;
  });
  return { promise, reject, resolve };
}

function selection(model: string): RunConfigSelection {
  return {
    model,
    modelProvider: "openai",
    reasoningEffort: "high",
    serviceTier: "priority",
    contextWindow: 200_000,
  };
}

function thread(threadId: string): Thread {
  return {
    id: threadId,
    model: "old-model",
    modelProvider: "openai",
    reasoningEffort: "medium",
    serviceTier: "batch",
  } as Thread;
}

function createHarness({
  persist,
}: {
  persist?: (
    threadId: string,
    nextSelection: RunConfigSelection,
  ) => Promise<void>;
} = {}) {
  let selectedThreadId: string | null = "thread-a";
  const events: string[] = [];
  const projections: Array<{
    threadId: string;
    model: string | null;
  }> = [];
  let controller!: ReturnType<typeof createRunConfigController>;
  controller = createRunConfigController({
    applyThreadSelection: (threadId, nextSelection) => {
      events.push(
        `override-before-projection:${
          controller.threadForSubmit(threadId, thread(threadId))?.model
        }`,
      );
      projections.push({ threadId, model: nextSelection.model });
    },
    clearGlobalError: () => events.push("global-error:null"),
    formatError: (error) =>
      error instanceof Error ? error.message : String(error),
    getSelectedThreadId: () => selectedThreadId,
    persist:
      persist ??
      (async (threadId, nextSelection) => {
        events.push(`persist:${threadId}:${nextSelection.model}`);
      }),
    reportGlobalError: (message) => events.push(`global-error:${message}`),
    setApplying: (threadId, applying) =>
      events.push(`applying:${threadId}:${applying}`),
  });
  return {
    controller,
    events,
    projections,
    select: (threadId: string | null) => {
      selectedThreadId = threadId;
    },
  };
}

test("model catalog loader preserves success, failure, finally, and cancellation", async () => {
  const response = {
    data: [
      {
        id: "model-a",
        model: "model-a",
        displayName: "Model A",
        description: "",
        hidden: false,
        supportedReasoningEfforts: [],
        defaultReasoningEffort: "medium",
        isDefault: true,
      },
    ],
  } satisfies RunModelListResponse;
  const successEvents: string[] = [];
  const success = createRunModelCatalogLoader({
    applyError: (error) => successEvents.push(`error:${error}`),
    applyLoading: (loading) => successEvents.push(`loading:${loading}`),
    applyModels: (models) =>
      successEvents.push(`models:${models.map((model) => model.model)}`),
    listModels: async () => response,
  });
  await success.load();
  assert.deepEqual(successEvents, [
    "models:model-a",
    "error:",
    "loading:false",
  ]);

  const failureEvents: string[] = [];
  const failure = createRunModelCatalogLoader({
    applyError: (error) => failureEvents.push(`error:${error}`),
    applyLoading: (loading) => failureEvents.push(`loading:${loading}`),
    applyModels: (models) => failureEvents.push(`models:${models.length}`),
    listModels: async () => {
      throw new Error("catalog failed");
    },
  });
  await failure.load();
  assert.deepEqual(failureEvents, [
    "error:catalog failed",
    "loading:false",
  ]);

  const pending = deferred<RunModelListResponse>();
  const cancelledEvents: string[] = [];
  const cancelled = createRunModelCatalogLoader({
    applyError: (error) => cancelledEvents.push(`error:${error}`),
    applyLoading: (loading) => cancelledEvents.push(`loading:${loading}`),
    applyModels: () => cancelledEvents.push("models"),
    listModels: () => pending.promise,
  });
  const load = cancelled.load();
  cancelled.cancel();
  pending.resolve(response);
  await load;
  assert.deepEqual(cancelledEvents, []);

  const resolved = deferred<RunModelListResponse>();
  const late = createRunModelCatalogLoader({
    applyError: () => assert.fail("Cancelled resolved request published an error"),
    applyLoading: () => assert.fail("Cancelled resolved request changed loading"),
    applyModels: () => assert.fail("Cancelled resolved request replaced the refreshed catalog"),
    listModels: () => resolved.promise,
  });
  const lateLoad = late.load();
  resolved.resolve(response);
  late.cancel(); // Invalidate after resolution, before its await continuation.
  await lateLoad;
});

test("quiet catalog refresh updates models without flashing loading or surfacing errors", async () => {
  const response = {
    data: [
      {
        id: "model-b",
        model: "model-b",
        displayName: "Model B",
        description: "",
        hidden: false,
        supportedReasoningEfforts: [],
        defaultReasoningEffort: "medium",
        isDefault: true,
      },
    ],
  } satisfies RunModelListResponse;
  const events: string[] = [];
  const quiet = createRunModelCatalogLoader({
    applyError: (error) => events.push(`error:${error}`),
    applyLoading: (loading) => events.push(`loading:${loading}`),
    applyModels: (models) =>
      events.push(`models:${models.map((model) => model.model)}`),
    listModels: async () => response,
    quiet: true,
  });
  await quiet.load();
  assert.deepEqual(events, ["models:model-b", "error:", "loading:false"]);

  const failedEvents: string[] = [];
  const failed = createRunModelCatalogLoader({
    applyError: (error) => failedEvents.push(`error:${error}`),
    applyLoading: (loading) => {
      if (loading) {
        failedEvents.push("loading:true");
      }
    },
    applyModels: () => failedEvents.push("models"),
    listModels: async () => {
      throw new Error("cache write raced the re-list");
    },
    quiet: true,
  });
  await failed.load();
  assert.deepEqual(
    failedEvents,
    [],
    "a background refresh must keep the current catalog instead of replacing it with an error or a loading flash",
  );
});

test("model cache change subscribes and re-lists quietly", () => {
  const refreshes: Array<{ quiet?: boolean } | undefined> = [];
  const subscription: { listener?: () => void } = {};
  let unsubscribed = 0;
  const unsubscribe = subscribeModelCacheRefresh({
    refreshModels: (options) => refreshes.push(options),
    subscribe: (next) => {
      subscription.listener = next;
      return () => {
        unsubscribed += 1;
      };
    },
  });
  assert.equal(refreshes.length, 0);
  subscription.listener?.();
  assert.deepEqual(refreshes, [{ quiet: true }]);
  unsubscribe?.();
  assert.equal(unsubscribed, 1);
});

test("a quiet refresh surfaces failure when no catalog was ever loaded", async () => {
  const events: string[] = [];
  const loader = createRunModelCatalogLoader({
    applyError: (error) => events.push(`error:${error}`),
    applyLoading: (loading) => events.push(`loading:${loading}`),
    applyModels: () => events.push("models"),
    hasModels: () => false,
    listModels: async () => {
      throw new Error("startup list failed");
    },
    quiet: true,
  });
  await loader.load();
  assert.deepEqual(events, ["error:startup list failed", "loading:false"]);
});

test("a degraded catalog (only the configured fallback model) re-lists until the provider catalog lands", async () => {
  const degraded = {
    data: [
      {
        id: "configured:traex:DeepSeek-V4.1-Flash-1214",
        model: "DeepSeek-V4.1-Flash-1214",
        modelProvider: "traex",
        displayName: "DeepSeek-V4.1-Flash-1214",
        description: "当前配置中的模型 · traex",
        hidden: false,
        supportedReasoningEfforts: [],
        defaultReasoningEffort: "low",
        isDefault: false,
      },
    ],
  } satisfies RunModelListResponse;
  const responses: RunModelListResponse[] = [degraded, degraded, catalogResponse("Seed-2.2-Turbo")];
  let calls = 0;
  const published: string[] = [];
  const scheduled: Array<{ delayMs: number; run: () => void }> = [];
  const loader = createRunModelCatalogLoader({
    applyError: () => {},
    applyLoading: () => {},
    applyModels: (models) => published.push(models.map((model) => model.model).join(",")),
    listModels: async () => responses[calls++],
    quiet: true,
    retryDegradedDelaysMs: [10, 20, 30],
    scheduleRetry: (run, delayMs) => {
      scheduled.push({ delayMs, run });
      return () => {};
    },
  });

  await loader.load();
  assert.equal(published.length, 1);
  assert.equal(scheduled.length, 1, "a degraded catalog schedules a re-list");
  assert.equal(scheduled[0].delayMs, 10);

  scheduled[0].run();
  await new Promise((resolve) => setTimeout(resolve, 0));
  assert.equal(published.length, 2);
  assert.equal(scheduled.length, 2, "still degraded → the next delay is used");
  assert.equal(scheduled[1].delayMs, 20);

  scheduled[1].run();
  await new Promise((resolve) => setTimeout(resolve, 0));
  assert.equal(calls, 3);
  assert.deepEqual(published[2], "Seed-2.2-Turbo");
  assert.equal(scheduled.length, 2, "a real catalog stops the retry loop");
});

test("degraded catalog retries stop on cancel and after the last delay", async () => {
  const empty = { data: [] } satisfies RunModelListResponse;
  const scheduled: Array<{ delayMs: number; run: () => void; cancelled: boolean }> = [];
  const loader = createRunModelCatalogLoader({
    applyError: () => {},
    applyLoading: () => {},
    applyModels: () => {},
    listModels: async () => empty,
    quiet: true,
    retryDegradedDelaysMs: [10, 20],
    scheduleRetry: (run, delayMs) => {
      const entry = { delayMs, run, cancelled: false };
      scheduled.push(entry);
      return () => {
        entry.cancelled = true;
      };
    },
  });

  await loader.load();
  scheduled[0].run();
  await new Promise((resolve) => setTimeout(resolve, 0));
  assert.equal(scheduled.length, 2);
  scheduled[1].run();
  await new Promise((resolve) => setTimeout(resolve, 0));
  assert.equal(scheduled.length, 2, "the retry budget is bounded");

  // A new source cancels the pending retry of the previous loader.
  const fresh: typeof scheduled = [];
  const cancellable = createRunModelCatalogLoader({
    applyError: () => {},
    applyLoading: () => {},
    applyModels: () => {},
    listModels: async () => empty,
    quiet: true,
    retryDegradedDelaysMs: [10],
    scheduleRetry: (run, delayMs) => {
      const entry = { delayMs, run, cancelled: false };
      fresh.push(entry);
      return () => {
        entry.cancelled = true;
      };
    },
  });
  await cancellable.load();
  cancellable.cancel();
  assert.equal(fresh.length, 1);
  assert.equal(fresh[0].cancelled, true);
});

test("an empty catalog failure retries on the degraded schedule and clears the error once a list lands", async () => {
  let calls = 0;
  const errors: string[] = [];
  const scheduled: Array<{ delayMs: number; run: () => void }> = [];
  const loader = createRunModelCatalogLoader({
    applyError: (error) => errors.push(error),
    applyLoading: () => {},
    applyModels: () => {},
    listModels: async () => {
      calls += 1;
      if (calls === 1) {
        throw new Error("remote app-server connection is not open");
      }
      return catalogResponse("Seed-2.2-Turbo");
    },
    retryDegradedDelaysMs: [10, 20],
    scheduleRetry: (run, delayMs) => {
      scheduled.push({ delayMs, run });
      return () => {};
    },
  });

  await loader.load();
  assert.deepEqual(errors, ["remote app-server connection is not open"]);
  assert.equal(scheduled.length, 1, "a failed first list schedules a retry");
  assert.equal(scheduled[0].delayMs, 10);

  scheduled[0].run();
  await new Promise((resolve) => setTimeout(resolve, 0));
  assert.equal(calls, 2);
  assert.deepEqual(errors, ["remote app-server connection is not open", ""]);
  assert.equal(scheduled.length, 1, "a successful list ends the retry loop");
});

test("a quiet refresh that fails after a good catalog keeps the list and does not retry", async () => {
  let calls = 0;
  const errors: string[] = [];
  let retries = 0;
  const loader = createRunModelCatalogLoader({
    applyError: (error) => errors.push(error),
    applyLoading: () => {},
    applyModels: () => {},
    listModels: async () => {
      calls += 1;
      if (calls === 1) {
        return catalogResponse("Seed-2.2-Turbo");
      }
      throw new Error("socket closed");
    },
    quiet: true,
    retryDegradedDelaysMs: [10],
    scheduleRetry: () => {
      retries += 1;
      return () => {};
    },
  });

  await loader.load();
  assert.equal(retries, 0, "a real catalog never schedules a retry");
  await loader.load();
  assert.equal(calls, 2);
  assert.equal(retries, 0, "a failed background refresh does not restart the retry loop");
  assert.deepEqual(errors, [""], "a quiet failure keeps the visible list without an error");
});

function catalogResponse(model: string) {
  return {
    data: [
      {
        id: model,
        model,
        displayName: model,
        description: "",
        hidden: false,
        supportedReasoningEfforts: [],
        defaultReasoningEffort: "medium",
        isDefault: true,
      },
    ],
  } satisfies RunModelListResponse;
}

test("thread-scoped catalog passes the thread id, clears on null, and cancels stale loads on source change", async () => {
  const requestedThreadIds: Array<string | undefined> = [];
  const pending = deferred<RunModelListResponse>();
  let holdNext = false;
  const listModels = (threadId?: string) => {
    requestedThreadIds.push(threadId);
    if (holdNext) {
      holdNext = false;
      return pending.promise;
    }
    return Promise.resolve(catalogResponse(threadId ? `remote:${threadId}` : "local"));
  };

  // Local (undefined): calls listModels with no thread id.
  const localEvents: string[] = [];
  const local = createThreadScopedModelCatalog({
    applyError: (error) => localEvents.push(`error:${error}`),
    applyLoading: (loading) => localEvents.push(`loading:${loading}`),
    applyModels: (models) => localEvents.push(`models:${models.map((m) => m.model).join(",")}`),
    listModels,
    listModelsThreadId: undefined,
  });
  assert.equal(local.source, undefined);
  await local.load();
  assert.deepEqual(requestedThreadIds, [undefined]);
  assert.deepEqual(localEvents, ["loading:true", "error:", "models:local", "error:", "loading:false"]);

  // Cloud (string): switches to that thread, cancelling the previous load.
  holdNext = true;
  const cloudEvents: string[] = [];
  const cloud = createThreadScopedModelCatalog({
    applyError: (error) => cloudEvents.push(`error:${error}`),
    applyLoading: (loading) => cloudEvents.push(`loading:${loading}`),
    applyModels: (models) => cloudEvents.push(`models:${models.map((m) => m.model).join(",")}`),
    listModels,
    listModelsThreadId: "cloud-1",
    previous: local,
  });
  assert.equal(cloud.source, "cloud-1");
  const cloudLoad = cloud.load();
  // Switching sources cancels the in-flight cloud-1 request: resolving it must
  // not publish into the cloud-2 catalog.
  const switched = createThreadScopedModelCatalog({
    applyError: (error) => cloudEvents.push(`error:${error}`),
    applyLoading: (loading) => cloudEvents.push(`loading:${loading}`),
    applyModels: (models) => cloudEvents.push(`models:${models.map((m) => m.model).join(",")}`),
    listModels,
    listModelsThreadId: "cloud-2",
    previous: cloud,
  });
  pending.resolve(catalogResponse("remote:cloud-1"));
  await cloudLoad;
  await switched.load();
  assert.deepEqual(requestedThreadIds, [undefined, "cloud-1", "cloud-2"]);
  // Only cloud-2's catalog is published; the cancelled cloud-1 response is dropped.
  assert.deepEqual(cloudEvents, [
    "loading:true",
    "error:",
    "loading:true",
    "error:",
    "models:remote:cloud-2",
    "error:",
    "loading:false",
  ]);

  // null: clears the catalog without calling listModels.
  const nullEvents: string[] = [];
  let nullCalls = 0;
  const cleared = createThreadScopedModelCatalog({
    applyError: (error) => nullEvents.push(`error:${error}`),
    applyLoading: (loading) => nullEvents.push(`loading:${loading}`),
    applyModels: (models) => nullEvents.push(`models:${models.length}`),
    listModels: async () => {
      nullCalls += 1;
      return catalogResponse("unexpected");
    },
    listModelsThreadId: null,
    previous: switched,
  });
  assert.equal(cleared.source, null);
  await cleared.load();
  assert.equal(nullCalls, 0);
  // Switching to null is a foreground load: loading flips on, then the empty
  // catalog is published and loading settles.
  assert.deepEqual(nullEvents, [
    "loading:true",
    "error:",
    "models:0",
    "error:",
    "loading:false",
  ]);
});

test("a quiet refresh keeps the source and does not flash loading", async () => {
  const events: string[] = [];
  const first = createThreadScopedModelCatalog({
    applyError: (error) => events.push(`error:${error}`),
    applyLoading: (loading) => events.push(`loading:${loading}`),
    applyModels: (models) => events.push(`models:${models.map((m) => m.model).join(",")}`),
    listModels: async (threadId) => catalogResponse(`remote:${threadId}`),
    listModelsThreadId: "cloud-1",
  });
  await first.load();
  events.length = 0;
  const second = createThreadScopedModelCatalog({
    applyError: (error) => events.push(`error:${error}`),
    applyLoading: (loading) => events.push(`loading:${loading}`),
    applyModels: (models) => events.push(`models:${models.map((m) => m.model).join(",")}`),
    listModels: async (threadId) => catalogResponse(`remote:${threadId}`),
    listModelsThreadId: "cloud-1",
    previous: first,
    quiet: true,
  });
  await second.load();
  assert.deepEqual(events, ["models:remote:cloud-1", "error:", "loading:false"]);
});

test("same-thread updates dedupe while different threads run concurrently", async () => {
  const requests = new Map<
    string,
    ReturnType<typeof deferred<void>>
  >();
  const persistCalls: string[] = [];
  const harness = createHarness({
    persist: (threadId) => {
      persistCalls.push(threadId);
      const request = deferred<void>();
      requests.set(threadId, request);
      return request.promise;
    },
  });

  const first = harness.controller.updateSelected(selection("model-a"));
  const duplicate = harness.controller.updateSelected(selection("ignored"));
  harness.select("thread-b");
  const second = harness.controller.updateSelected(selection("model-b"));

  assert.deepEqual(persistCalls, ["thread-a", "thread-b"]);
  assert.equal(harness.controller.isPending("thread-a"), true);
  assert.equal(harness.controller.isPending("thread-b"), true);
  requests.get("thread-a")!.resolve();
  requests.get("thread-b")!.resolve();
  await Promise.all([first, duplicate, second]);
  assert.equal(harness.controller.isPending("thread-a"), false);
  assert.equal(harness.controller.isPending("thread-b"), false);
});

test("persist acknowledgement publishes override before thread projection", async () => {
  const harness = createHarness();

  await harness.controller.updateSelected(selection("new-model"));

  assert.deepEqual(harness.events, [
    "applying:thread-a:true",
    "global-error:null",
    "persist:thread-a:new-model",
    "override-before-projection:new-model",
    "applying:thread-a:false",
  ]);
  assert.deepEqual(harness.projections, [
    { threadId: "thread-a", model: "new-model" },
  ]);
  assert.equal(
    harness.controller.threadForSubmit("thread-a", thread("thread-a"))
      ?.serviceTier,
    "priority",
  );
  assert.equal(
    harness.controller.contextWindowForThread("thread-a"),
    200_000,
  );
});

test("persist failure reports global error without override or projection", async () => {
  const harness = createHarness({
    persist: async () => {
      throw new Error("persist failed");
    },
  });

  await harness.controller.updateSelected(selection("new-model"));

  assert.equal(
    harness.controller.threadForSubmit("thread-a", thread("thread-a"))
      ?.model,
    "old-model",
  );
  assert.deepEqual(harness.projections, []);
  assert.deepEqual(harness.events, [
    "applying:thread-a:true",
    "global-error:null",
    "global-error:persist failed",
    "applying:thread-a:false",
  ]);
});

test("removal deletes only the current override and preserves in-flight completion", async () => {
  const request = deferred<void>();
  const harness = createHarness({ persist: () => request.promise });
  const update = harness.controller.updateSelected(selection("new-model"));

  harness.controller.removeThreads(["thread-a"]);
  assert.equal(harness.controller.isPending("thread-a"), true);
  request.resolve();
  await update;

  assert.equal(
    harness.controller.threadForSubmit("thread-a", thread("thread-a"))
      ?.model,
    "new-model",
  );
  assert.deepEqual(harness.projections, [
    { threadId: "thread-a", model: "new-model" },
  ]);
});

test("App retains submit orchestration and exposes no raw controller internals", () => {
  const app = parseSourceFile(new URL("../App.tsx", import.meta.url));
  const controller = parseSourceFile(new URL("./useRunConfigController.ts", import.meta.url));

  // The shell never reaches into run-config refs or RPCs directly.
  assertIdentifiersAbsent(app, [
    "runConfigOverrideByThreadIdRef",
    "runConfigUpdateGateRef",
    "applyingRunConfigThreadIds",
    "listModels",
    "setThreadRunConfig",
  ]);

  // The controller mirrors the selected thread and apply callback into refs.
  const controllerText = compactText(controller);
  assert.ok(controllerText.includes("selectedThreadIdRef.current=selectedThreadId"));
  assert.ok(controllerText.includes("applyThreadSelectionRef.current=applyThreadSelection"));

  // The catalog loader is created per thread, started, and cancelled on unmount.
  const refreshModels = findBlockContaining(controller, [
    "createThreadScopedModelCatalog",
    "catalogLoadRef.current=loader",
    "loader.load()",
  ]);
  assert.ok(refreshModels, "refreshModels creates and loads a scoped catalog");
  const cancelCleanup = findNodes(controller, ts.isReturnStatement).find((statement) =>
    compactText(statement).includes("catalogLoadRef.current?.cancel()"),
  );
  assert.ok(cancelCleanup, "unmount cancels the in-flight catalog load");

  // Send orchestration: the pending-config gate returns before any goal/compact
  // parsing, then the gate is re-checked at submit.
  const sendMessage = functionBody(app, "sendComposerMessage");
  assertMarkerOrder(sendMessage, [
    "isRunConfigUpdatePending",
    "isClearComposerCommand",
    "parseGoalComposerCommand",
    "submitComposerDraftToThread",
  ]);
  const submit = functionBody(app, "submitComposerDraftToThread");
  assertMarkerOrder(submit, [
    "beginThreadMessageSubmission",
    "threadWithRunConfigForSubmit",
    "submitThreadMessage",
  ]);

  // Annotation drafts go through the same pending-config gate before subscribing.
  const annotationSend = functionBody(app, "sendDraftToThread");
  assertMarkerOrder(annotationSend, ["isRunConfigUpdatePending", "ensureThreadSubscribed"]);
  assert.ok(
    findNodes(annotationSend, ts.isIfStatement).some((statement) =>
      compactText(statement.thenStatement).includes("thrownewUiError(appEnglish.configUpdating"),
    ),
    "pending config update blocks the annotation send",
  );
});
