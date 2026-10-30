import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import test from "node:test";

import {
  INITIAL_SELF_COMMAND_STATE,
  loadSelfCommandProject,
  reduceSelfCommandState,
  submitSelfCommand,
  type SelfCommandState,
} from "./useSelfCommandController";

const selfProject = {
  hidden: true,
  id: "/self" as const,
  path: "/self" as const,
  system: true,
  workspace: "/workspace",
};

function stateHarness(initial: SelfCommandState = INITIAL_SELF_COMMAND_STATE) {
  let state = initial;
  const actions: string[] = [];
  return {
    actions,
    dispatch: (action: Parameters<typeof reduceSelfCommandState>[1]) => {
      actions.push(action.type);
      state = reduceSelfCommandState(state, action);
    },
    state: () => state,
  };
}

test("open resets prior dialog state before reporting missing desktop capability", async () => {
  const harness = stateHarness({
    error: "old error",
    isOpen: false,
    isSubmitting: false,
    project: selfProject,
    text: "old text",
    unavailableMessage: "old unavailable",
  });

  await loadSelfCommandProject({
    desktopApi: undefined,
    dispatch: harness.dispatch,
    formatError: String,
  });

  assert.deepEqual(harness.actions, ["open", "unavailableInBrowser"]);
  assert.deepEqual(harness.state(), {
    ...INITIAL_SELF_COMMAND_STATE,
    isOpen: true,
    unavailableMessage: "Self command is only available in the desktop app.",
  });
});

test("open reports absent packaged self project with the existing message", async () => {
  const harness = stateHarness();

  await loadSelfCommandProject({
    desktopApi: {
      getSelfProject: async () => ({ project: null }),
      startSelfCommand: async () => ({ thread: {} }),
    },
    dispatch: harness.dispatch,
    formatError: String,
  });

  assert.equal(harness.state().project, null);
  assert.equal(
    harness.state().unavailableMessage,
    "Self command is available after installing the packaged app.",
  );
});

test("open preserves the load failure message and formatted error", async () => {
  const harness = stateHarness();

  await loadSelfCommandProject({
    desktopApi: {
      getSelfProject: async () => {
        throw new Error("load failed");
      },
      startSelfCommand: async () => ({ thread: {} }),
    },
    dispatch: harness.dispatch,
    formatError: (error) => (error as Error).message,
  });

  assert.equal(
    harness.state().unavailableMessage,
    "Self command is unavailable.",
  );
  assert.equal(harness.state().error, "load failed");
});

test("open loads the self project and busy close remains gated", async () => {
  const harness = stateHarness();

  await loadSelfCommandProject({
    desktopApi: {
      getSelfProject: async () => ({ project: selfProject }),
      startSelfCommand: async () => ({ thread: {} }),
    },
    dispatch: harness.dispatch,
    formatError: String,
  });
  harness.dispatch({ type: "submitStarted" });
  const busyState = harness.state();
  harness.dispatch({ type: "close" });

  assert.equal(harness.state(), busyState);
  assert.equal(harness.state().project, selfProject);
  assert.equal(harness.state().isOpen, true);
});

test("submit ignores empty normalized text", async () => {
  const harness = stateHarness({
    ...INITIAL_SELF_COMMAND_STATE,
    isOpen: true,
    project: selfProject,
    text: " \n\t ",
  });
  let submitted = false;

  await submitSelfCommand({
    desktopApi: {
      startSelfCommand: async () => {
        submitted = true;
        return { thread: {} };
      },
    },
    dispatch: harness.dispatch,
    formatError: String,
    onThreadStarted: () => {},
    state: harness.state(),
  });

  assert.equal(submitted, false);
  assert.deepEqual(harness.actions, []);
});

test("submit awaits thread integration before closing and always finishes", async () => {
  const harness = stateHarness({
    ...INITIAL_SELF_COMMAND_STATE,
    isOpen: true,
    project: selfProject,
    text: "  ship it  ",
  });
  const order: string[] = [];

  await submitSelfCommand({
    desktopApi: {
      startSelfCommand: async ({ text }) => {
        assert.equal(text, "ship it");
        order.push("request");
        return { thread: { id: "thread-1" } };
      },
    },
    dispatch: (action) => {
      order.push(action.type);
      harness.dispatch(action);
    },
    formatError: String,
    onThreadStarted: async () => {
      order.push("integration:start");
      await Promise.resolve();
      order.push("integration:end");
    },
    state: harness.state(),
  });

  assert.deepEqual(order, [
    "submitStarted",
    "request",
    "integration:start",
    "integration:end",
    "submitSucceeded",
    "submitFinished",
  ]);
  assert.equal(harness.state().isOpen, false);
  assert.equal(harness.state().isSubmitting, false);
  assert.equal(harness.state().text, "");
});

test("request and callback failures keep the dialog open and project errors", async (t) => {
  for (const failure of ["request", "callback"] as const) {
    await t.test(failure, async () => {
      const harness = stateHarness({
        ...INITIAL_SELF_COMMAND_STATE,
        isOpen: true,
        project: selfProject,
        text: "repair",
      });

      await submitSelfCommand({
        desktopApi: {
          startSelfCommand: async () => {
            if (failure === "request") {
              throw new Error("request failed");
            }
            return { thread: {} };
          },
        },
        dispatch: harness.dispatch,
        formatError: (error) => (error as Error).message,
        onThreadStarted: () => {
          if (failure === "callback") {
            throw new Error("callback failed");
          }
        },
        state: harness.state(),
      });

      assert.equal(harness.state().isOpen, true);
      assert.equal(harness.state().isSubmitting, false);
      assert.equal(harness.state().text, "repair");
      assert.equal(harness.state().error, `${failure} failed`);
      assert.deepEqual(harness.actions, [
        "submitStarted",
        "submitFailed",
        "submitFinished",
      ]);
    });
  }
});

test("submit reports missing desktop capability without entering busy state", async () => {
  const harness = stateHarness({
    ...INITIAL_SELF_COMMAND_STATE,
    isOpen: true,
    project: selfProject,
    text: "repair",
  });

  await submitSelfCommand({
    desktopApi: undefined,
    dispatch: harness.dispatch,
    formatError: String,
    onThreadStarted: () => {},
    state: harness.state(),
  });

  assert.equal(
    harness.state().error,
    "Self command is only available in the desktop app.",
  );
  assert.equal(harness.state().isSubmitting, false);
});

test("App keeps one shortcut listener and delegates self command ownership", () => {
  const appSource = readFileSync(
    new URL("../App.tsx", import.meta.url),
    "utf8",
  );

  assert.equal(appSource.match(/isSelfCommandShortcut\(event\)/g)?.length, 1);
  assert.match(
    appSource,
    /useSelfCommandController\(\{[\s\S]*onThreadStarted:[\s\S]*markThreadLoaded\(thread\.id\)[\s\S]*markThreadSubscribed\(thread\.id\)[\s\S]*upsertThreadWithPending\(current, thread\)[\s\S]*setSelectedThreadId\(thread\.id\)/,
  );
  assert.doesNotMatch(appSource, /getSelfProject\(/);
  assert.doesNotMatch(appSource, /startSelfCommand\(/);
});
