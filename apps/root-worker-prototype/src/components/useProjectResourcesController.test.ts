import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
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
  const appSource = readFileSync(
    new URL("../App.tsx", import.meta.url),
    "utf8",
  );
  const controllerSource = readFileSync(
    new URL("./useProjectResourcesController.ts", import.meta.url),
    "utf8",
  );
  const skillsChangedCase = appSource.slice(
    appSource.indexOf('case "skills/changed": {'),
    appSource.indexOf('case "thread/identity/updated": {'),
  );

  assert.equal(
    appSource.match(/window\.codexDesktop\.subscribe\(/g)?.length,
    1,
  );
  assert.match(
    appSource,
    /useProjectResourcesController\(\{[\s\S]*cwd: selectedCloudThread \? null : \(selectedThread\?\.cwd \?\? null\),[\s\S]*selectionKey: selectedThreadId/,
  );
  assert.match(skillsChangedCase, /refreshAvailableSkills\(\)/);
  assert.doesNotMatch(skillsChangedCase, /listWorkflows|setError/);
  assert.doesNotMatch(appSource, /setAvailableSkills|setAvailableWorkflows|availableWorkflows/);
  assert.doesNotMatch(appSource, /listSkills\(|listWorkflows\(/);
  // Workflows are retired: the controller no longer requests them at all.
  assert.doesNotMatch(controllerSource, /listWorkflows|availableWorkflows|NO_WORKFLOWS/);
  assert.match(
    controllerSource,
    /Promise\.allSettled\([\s\S]*listSkills\(requestIdentity\.cwd\)/,
  );
});
