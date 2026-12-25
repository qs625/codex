import assert from "node:assert/strict";
import ts from "typescript";
import {
  assertIdentifiersAbsent,
  findNodes,
  namedCalls,
  parseSourceFile,
} from "../test/tsxSource";
import test from "node:test";

import type { ThreadSkill } from "../types";
import { createProjectResourcesController } from "./useProjectResourcesController";

function deferred<T>() {
  let resolve!: (value: T) => void;
  let reject!: (reason: unknown) => void;
  const promise = new Promise<T>((resolvePromise, rejectPromise) => {
    resolve = resolvePromise;
    reject = rejectPromise;
  });
  return { promise, reject, resolve };
}

function skill(name: string) {
  return { name } as ThreadSkill;
}

function createHarness({
  listSkills = async () => [] as ThreadSkill[],
}: {
  listSkills?: (cwd: string) => Promise<ThreadSkill[]>;
} = {}) {
  const skillUpdates: ThreadSkill[][] = [[skill("existing")]];
  const errors: unknown[] = [];
  const controller = createProjectResourcesController({
    applySkills: (skills) => skillUpdates.push(skills),
    listSkills,
    reportInitialError: (error) => errors.push(error),
  });

  return { controller, errors, skillUpdates };
}

test("no cwd clears skills without starting discovery", async () => {
  let skillsCalls = 0;
  const harness = createHarness({
    listSkills: async () => {
      skillsCalls += 1;
      return [];
    },
  });

  harness.controller.setIdentity({ cwd: null, selectionKey: "thread-a" });
  await harness.controller.loadInitial();

  assert.deepEqual(harness.skillUpdates.at(-1), []);
  assert.equal(skillsCalls, 0);
});

test("same-cwd selection change immediately resets and reloads", async () => {
  const firstSkills = deferred<ThreadSkill[]>();
  const secondSkills = deferred<ThreadSkill[]>();
  const skillsRequests = [firstSkills, secondSkills];
  const harness = createHarness({
    listSkills: async () => skillsRequests.shift()!.promise,
  });

  harness.controller.setIdentity({ cwd: "/repo", selectionKey: "thread-a" });
  const firstLoad = harness.controller.loadInitial();
  harness.controller.setIdentity({ cwd: "/repo", selectionKey: "thread-b" });
  assert.deepEqual(harness.skillUpdates.at(-1), []);
  const secondLoad = harness.controller.loadInitial();

  firstSkills.resolve([skill("stale")]);
  await firstLoad;
  assert.deepEqual(harness.skillUpdates.at(-1), []);

  secondSkills.resolve([skill("fresh")]);
  await secondLoad;
  assert.equal(harness.skillUpdates.at(-1)?.[0]?.name, "fresh");
});

test("prior selection and background results are generation-fenced", async () => {
  const initialSkills = deferred<ThreadSkill[]>();
  const backgroundSkills = deferred<ThreadSkill[]>();
  const skillRequests = [initialSkills, backgroundSkills];
  const harness = createHarness({
    listSkills: async () => skillRequests.shift()!.promise,
  });

  harness.controller.setIdentity({ cwd: "/repo-a", selectionKey: "thread-a" });
  const initialLoad = harness.controller.loadInitial();
  const backgroundLoad = harness.controller.refreshSkills();
  harness.controller.setIdentity({ cwd: "/repo-b", selectionKey: "thread-b" });

  initialSkills.resolve([skill("stale-initial")]);
  backgroundSkills.resolve([skill("stale-background")]);
  await Promise.all([initialLoad, backgroundLoad]);

  assert.deepEqual(harness.skillUpdates.at(-1), []);
});

test("initial skills failure reports the error and clears skills", async () => {
  const skillsError = new Error("skills failed");
  const harness = createHarness({
    listSkills: async () => {
      throw skillsError;
    },
  });
  harness.controller.setIdentity({ cwd: "/repo", selectionKey: "thread-a" });
  await harness.controller.loadInitial();
  assert.deepEqual(harness.skillUpdates.at(-1), []);
  assert.deepEqual(harness.errors, [skillsError]);
});

test("background refresh updates skills on success and retains them on failure", async () => {
  let rejectBackground = false;
  const harness = createHarness({
    listSkills: async () => {
      if (rejectBackground) {
        throw new Error("background failed");
      }
      return [skill("refreshed")];
    },
  });
  harness.controller.setIdentity({ cwd: "/repo", selectionKey: "thread-a" });

  await harness.controller.refreshSkills();
  assert.equal(harness.skillUpdates.at(-1)?.[0]?.name, "refreshed");
  const updateCount = harness.skillUpdates.length;

  rejectBackground = true;
  await harness.controller.refreshSkills();
  assert.equal(harness.skillUpdates.length, updateCount);
  assert.equal(harness.skillUpdates.at(-1)?.[0]?.name, "refreshed");
  assert.deepEqual(harness.errors, []);
});

test("App delegates only skills and no longer exposes workflows", () => {
  const app = parseSourceFile(new URL("../App.tsx", import.meta.url));
  const controller = parseSourceFile(new URL("./useProjectResourcesController.ts", import.meta.url));

  // The shell has a single desktop subscription and one resources hook.
  const subscribeCalls = findNodes(app, ts.isCallExpression).filter(
    (call) => call.expression.getText().replace(/\s+/g, "") === "window.codexDesktop.subscribe",
  );
  assert.equal(subscribeCalls.length, 1, "one desktop event subscription");
  const hook = namedCalls(app, "useProjectResourcesController")[0];
  assert.ok(hook, "useProjectResourcesController call");
  const config = hook!.arguments[0];
  assert.ok(config && ts.isObjectLiteralExpression(config), "hook config literal");
  const configProps = new Map(
    config.properties
      .filter(ts.isPropertyAssignment)
      .map((property) => [property.name.getText(), property.initializer.getText().replace(/\s+/g, "")]),
  );
  assert.equal(configProps.get("cwd"), "selectedCloudThread?null:(selectedThread?.cwd??null)");
  assert.equal(configProps.get("selectionKey"), "selectedThreadId");

  // skills/changed only refreshes skills.
  const skillsChanged = findNodes(app, ts.isCaseClause).find(
    (clause) => clause.expression.getText() === '"skills/changed"',
  );
  assert.ok(skillsChanged, "skills/changed notification case");
  assert.equal(namedCalls(skillsChanged!, "refreshAvailableSkills").length, 1);
  assert.equal(namedCalls(skillsChanged!, "setError").length, 0);
  assertIdentifiersAbsent(skillsChanged!, ["listWorkflows"]);

  // Workflows are retired everywhere.
  assertIdentifiersAbsent(app, [
    "setAvailableSkills",
    "setAvailableWorkflows",
    "availableWorkflows",
    "listSkills",
    "listWorkflows",
  ]);
  assertIdentifiersAbsent(controller, ["listWorkflows", "availableWorkflows", "NO_WORKFLOWS"]);
  // The controller fetches skills inside a settled all() so one failure cannot
  // hide the other.
  const settled = namedCalls(controller, "allSettled")[0];
  assert.ok(settled, "Promise.allSettled in controller");
  assert.ok(
    namedCalls(controller, "listSkills").some(
      (call) => call.arguments[0]?.getText().replace(/\s+/g, "") === "requestIdentity.cwd",
    ),
    "controller lists skills for the request identity",
  );
});
