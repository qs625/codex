import test from "node:test";
import assert from "node:assert/strict";

import {
  applyRunConfigUpdate,
  RunConfigUpdateGate,
  snapshotThreadRunConfig,
} from "./runConfigUpdate";
import {
  applyRunConfigOverride,
  applyRunConfigSelectionToThread,
  buildSendMessagePayload,
} from "./sendMessagePayload";
import type { RunConfigSelection } from "./runConfig";
import type { Thread } from "../types";

function makeThread(serviceTier: string | null | undefined): Thread {
  return {
    id: "thread-1",
    sessionId: "session-1",
    forkedFromId: null,
    preview: "",
    ephemeral: false,
    modelProvider: "openai",
    model: "gpt-5",
    reasoningEffort: "medium",
    ...(serviceTier !== undefined ? { serviceTier } : {}),
    createdAt: 1,
    updatedAt: 1,
    lifecycleStatus: { type: "final", result: { type: "completed" } },
    path: null,
    cwd: "/tmp",
    cliVersion: "test",
    source: "appServer",
    threadSource: null,
    agentNickname: null,
    agentRole: null,
    gitInfo: null,
    name: null,
    skills: [],
    turns: [],
  };
}

const nextSelection: RunConfigSelection = {
  model: "gpt-5.6",
  modelProvider: "openai",
  reasoningEffort: "high",
  serviceTier: "priority",
  contextWindow: null,
  maxContextWindow: null,
  autoCompactTokenLimit: null,
};

async function rejectUpdate({
  previousOverride,
  thread,
}: {
  previousOverride: RunConfigSelection | undefined;
  thread: Thread;
}) {
  let currentThread = thread;
  let currentOverride = previousOverride;

  await assert.rejects(
    applyRunConfigUpdate({
      persist: async () => {
        throw new Error("ipc failed");
      },
      selection: nextSelection,
      setOverride: (selection) => {
        currentOverride = selection;
      },
      setThreadSelection: (selection) => {
        currentThread = applyRunConfigSelectionToThread(
          currentThread,
          selection,
        );
      },
    }),
    /ipc failed/,
  );

  return { currentOverride, currentThread };
}

test("rejected Apply never publishes an unknown-tier draft to the next turn", async () => {
  const { currentOverride, currentThread } = await rejectUpdate({
    previousOverride: undefined,
    thread: makeThread(undefined),
  });

  assert.equal(Object.hasOwn(currentThread, "serviceTier"), false);
  assert.equal(currentOverride, undefined);
  assert.equal(
    Object.hasOwn(
      buildSendMessagePayload({
        draft: { text: "next", skills: [], images: [] },
        thread: applyRunConfigOverride(currentThread, currentOverride ?? null),
        threadId: currentThread.id,
      }),
      "serviceTier",
    ),
    false,
  );
});

test("rejected Apply preserves the exact previously committed override", async () => {
  const previousOverride = {
    ...nextSelection,
    model: "gpt-5",
    serviceTier: "batch",
  };
  const { currentOverride } = await rejectUpdate({
    previousOverride,
    thread: makeThread("batch"),
  });

  assert.equal(currentOverride, previousOverride);
});

test("rejected Apply leaves an explicit standard tier unchanged", async () => {
  const { currentThread } = await rejectUpdate({
    previousOverride: undefined,
    thread: makeThread(null),
  });

  assert.equal(Object.hasOwn(currentThread, "serviceTier"), true);
  assert.equal(currentThread.serviceTier, null);
});

test("rejected Apply leaves an explicit non-default tier unchanged", async () => {
  const { currentThread } = await rejectUpdate({
    previousOverride: undefined,
    thread: makeThread("batch"),
  });

  assert.equal(currentThread.serviceTier, "batch");
});

test("Apply publishes the run config only after persistence acknowledges", async () => {
  const thread = makeThread(null);
  let currentThread = thread;
  let currentOverride: RunConfigSelection | undefined;
  let acknowledge = () => {};
  const persist = new Promise<void>((resolve) => {
    acknowledge = resolve;
  });

  const update = applyRunConfigUpdate({
    persist: async () => persist,
    selection: nextSelection,
    setOverride: (selection) => {
      currentOverride = selection;
    },
    setThreadSelection: (selection) => {
      currentThread = applyRunConfigSelectionToThread(
        currentThread,
        selection,
      );
    },
  });

  assert.equal(currentOverride, undefined);
  assert.deepEqual(snapshotThreadRunConfig(currentThread), {
    model: "gpt-5",
    modelProvider: "openai",
    reasoningEffort: "medium",
    serviceTier: null,
  });

  acknowledge();
  await update;

  assert.equal(currentOverride, nextSelection);
  assert.equal(currentThread.model, nextSelection.model);
  assert.equal(currentThread.reasoningEffort, nextSelection.reasoningEffort);
  assert.equal(currentThread.serviceTier, nextSelection.serviceTier);
});

test("the update gate prevents overlapping Apply operations on one thread", async () => {
  const gate = new RunConfigUpdateGate();
  let rejectFirst = (_error: Error) => {};
  let secondRan = false;
  const first = gate.run(
    "thread-1",
    () =>
      new Promise<void>((_resolve, reject) => {
        rejectFirst = reject;
      }),
  );

  assert.equal(gate.isPending("thread-1"), true);
  assert.equal(
    await gate.run("thread-1", async () => {
      secondRan = true;
    }),
    false,
  );
  assert.equal(secondRan, false);

  rejectFirst(new Error("first failed"));
  await assert.rejects(first, /first failed/);
  assert.equal(gate.isPending("thread-1"), false);
  assert.equal(
    await gate.run("thread-1", async () => {
      secondRan = true;
    }),
    true,
  );
  assert.equal(secondRan, true);
});

test("the update gate allows different threads to update independently", async () => {
  const gate = new RunConfigUpdateGate();
  let resolveFirst = () => {};
  const first = gate.run(
    "thread-1",
    () =>
      new Promise<void>((resolve) => {
        resolveFirst = resolve;
      }),
  );

  assert.equal(await gate.run("thread-2", async () => {}), true);
  resolveFirst();
  assert.equal(await first, true);
});
