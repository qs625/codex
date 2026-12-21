import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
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
  const appSource = readFileSync(new URL("../App.tsx", import.meta.url), "utf8");
  const controllerSource = readFileSync(
    new URL("./useRunConfigController.ts", import.meta.url),
    "utf8",
  );

  assert.doesNotMatch(
    appSource,
    /runConfigOverrideByThreadIdRef|runConfigUpdateGateRef|applyingRunConfigThreadIds|listModels\(|setThreadRunConfig\(/,
  );
  assert.match(
    controllerSource,
    /useLayoutEffect\(\(\) => \{[\s\S]*selectedThreadIdRef\.current = selectedThreadId;[\s\S]*applyThreadSelectionRef\.current = applyThreadSelection;/,
  );
  assert.match(
    controllerSource,
    /const refreshModels = useCallback\(\(options\?: \{ quiet\?: boolean \}\) => \{[\s\S]*createThreadScopedModelCatalog\([\s\S]*catalogLoadRef\.current = loader;[\s\S]*void loader\.load\(\);[\s\S]*\}, \[listModelsThreadId\]\);[\s\S]*useEffect\(\(\) => \{[\s\S]*refreshModels\(\);[\s\S]*subscribeModelCacheRefresh\(\{[\s\S]*return \(\) => \{[\s\S]*unsubscribe\?\.\(\);[\s\S]*catalogLoadRef\.current\?\.cancel\(\);/,
  );

  const sendMessageSource = appSource.slice(
    appSource.indexOf("async function sendMessage()"),
    appSource.indexOf("function submitComposerDraftToThread("),
  );
  assert.match(
    sendMessageSource,
    /if \(isRunConfigUpdatePending\(threadId\)\) \{\s*return;\s*\}[\s\S]*isClearComposerCommand[\s\S]*parseGoalComposerCommand/,
  );

  const submitSource = appSource.slice(
    appSource.indexOf("function submitComposerDraftToThread("),
    appSource.indexOf("function addAnnotationToPrompt("),
  );
  assert.match(
    submitSource,
    /beginThreadMessageSubmission[\s\S]*if \(!attempt\)[\s\S]*threadWithRunConfigForSubmit\(threadId, thread\)[\s\S]*submitThreadMessage/,
  );

  const annotationSource = appSource.slice(
    appSource.indexOf("async function sendConversationAnnotation("),
    appSource.indexOf("function runComposerSlashCommand("),
  );
  assert.match(
    annotationSource,
    /isRunConfigUpdatePending\(threadId\)[\s\S]*throw new UiError\(appEnglish\.configUpdating,[\s\S]*ensureThreadSubscribed\(threadId\)/,
  );
});
