import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import test from "node:test";

import type { ThreadSkill, WorkflowSummary } from "../types";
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

function workflow(id: string) {
  return { id } as WorkflowSummary;
}

function createHarness({
  listSkills = async () => [] as ThreadSkill[],
  listWorkflows = async () => [] as WorkflowSummary[],
}: {
  listSkills?: (cwd: string) => Promise<ThreadSkill[]>;
  listWorkflows?: (cwd: string) => Promise<WorkflowSummary[]>;
} = {}) {
  const skillUpdates: ThreadSkill[][] = [[skill("existing")]];
  const workflowUpdates: WorkflowSummary[][] = [[workflow("existing")]];
  const errors: unknown[] = [];
  const controller = createProjectResourcesController({
    applySkills: (skills) => skillUpdates.push(skills),
    applyWorkflows: (workflows) => workflowUpdates.push(workflows),
    listSkills,
    listWorkflows,
    reportInitialError: (error) => errors.push(error),
  });

  return {
    controller,
    errors,
    skillUpdates,
    workflowUpdates,
  };
}

test("no cwd clears resources without starting discovery", async () => {
  let skillsCalls = 0;
  let workflowCalls = 0;
  const harness = createHarness({
    listSkills: async () => {
      skillsCalls += 1;
      return [];
    },
    listWorkflows: async () => {
      workflowCalls += 1;
      return [];
    },
  });

  harness.controller.setIdentity({ cwd: null, selectionKey: "thread-a" });
  await harness.controller.loadInitial();

  assert.deepEqual(harness.skillUpdates.at(-1), []);
  assert.deepEqual(harness.workflowUpdates.at(-1), []);
  assert.equal(skillsCalls, 0);
  assert.equal(workflowCalls, 0);
});

test("same-cwd selection change immediately resets and reloads", async () => {
  const firstSkills = deferred<ThreadSkill[]>();
  const firstWorkflows = deferred<WorkflowSummary[]>();
  const secondSkills = deferred<ThreadSkill[]>();
  const secondWorkflows = deferred<WorkflowSummary[]>();
  const skillsRequests = [firstSkills, secondSkills];
  const workflowRequests = [firstWorkflows, secondWorkflows];
  const harness = createHarness({
    listSkills: async () => skillsRequests.shift()!.promise,
    listWorkflows: async () => workflowRequests.shift()!.promise,
  });

  harness.controller.setIdentity({ cwd: "/repo", selectionKey: "thread-a" });
  const firstLoad = harness.controller.loadInitial();
  harness.controller.setIdentity({ cwd: "/repo", selectionKey: "thread-b" });
  assert.deepEqual(harness.skillUpdates.at(-1), []);
  assert.deepEqual(harness.workflowUpdates.at(-1), []);
  const secondLoad = harness.controller.loadInitial();

  firstSkills.resolve([skill("stale")]);
  firstWorkflows.resolve([workflow("stale")]);
  await firstLoad;
  assert.deepEqual(harness.skillUpdates.at(-1), []);
  assert.deepEqual(harness.workflowUpdates.at(-1), []);

  secondSkills.resolve([skill("fresh")]);
  secondWorkflows.resolve([workflow("fresh")]);
  await secondLoad;
  assert.equal(harness.skillUpdates.at(-1)?.[0]?.name, "fresh");
  assert.equal(harness.workflowUpdates.at(-1)?.[0]?.id, "fresh");
});

test("prior selection normal and background results are generation-fenced", async () => {
  const initialSkills = deferred<ThreadSkill[]>();
  const initialWorkflows = deferred<WorkflowSummary[]>();
  const backgroundSkills = deferred<ThreadSkill[]>();
  const skillRequests = [initialSkills, backgroundSkills];
  const harness = createHarness({
    listSkills: async () => skillRequests.shift()!.promise,
    listWorkflows: async () => initialWorkflows.promise,
  });

  harness.controller.setIdentity({ cwd: "/repo-a", selectionKey: "thread-a" });
  const initialLoad = harness.controller.loadInitial();
  const backgroundLoad = harness.controller.refreshSkills();
  harness.controller.setIdentity({ cwd: "/repo-b", selectionKey: "thread-b" });

  initialSkills.resolve([skill("stale-initial")]);
  initialWorkflows.resolve([workflow("stale-initial")]);
  backgroundSkills.resolve([skill("stale-background")]);
  await Promise.all([initialLoad, backgroundLoad]);

  assert.deepEqual(harness.skillUpdates.at(-1), []);
  assert.deepEqual(harness.workflowUpdates.at(-1), []);
});

test("initial skills and workflows settle independently on partial failure", async () => {
  const skillsError = new Error("skills failed");
  const skillsFailure = createHarness({
    listSkills: async () => {
      throw skillsError;
    },
    listWorkflows: async () => [workflow("workflow-ok")],
  });
  skillsFailure.controller.setIdentity({
    cwd: "/repo",
    selectionKey: "thread-a",
  });
  await skillsFailure.controller.loadInitial();
  assert.deepEqual(skillsFailure.skillUpdates.at(-1), []);
  assert.equal(skillsFailure.workflowUpdates.at(-1)?.[0]?.id, "workflow-ok");
  assert.deepEqual(skillsFailure.errors, [skillsError]);

  const workflowError = new Error("workflows failed");
  const workflowFailure = createHarness({
    listSkills: async () => [skill("skill-ok")],
    listWorkflows: async () => {
      throw workflowError;
    },
  });
  workflowFailure.controller.setIdentity({
    cwd: "/repo",
    selectionKey: "thread-a",
  });
  await workflowFailure.controller.loadInitial();
  assert.equal(workflowFailure.skillUpdates.at(-1)?.[0]?.name, "skill-ok");
  assert.deepEqual(workflowFailure.workflowUpdates.at(-1), []);
  assert.deepEqual(workflowFailure.errors, [workflowError]);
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

test("App keeps one global subscription and delegates only skills refresh", () => {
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
    appSource.indexOf('case "workflow/run/updated": {'),
  );

  assert.equal(
    appSource.match(/window\.codexDesktop\.subscribe\(/g)?.length,
    1,
  );
  assert.match(
    appSource,
    /useProjectResourcesController\(\{[\s\S]*cwd: selectedThread\?\.cwd \?\? null,[\s\S]*selectionKey: selectedThreadId/,
  );
  assert.match(skillsChangedCase, /refreshAvailableSkills\(\)/);
  assert.doesNotMatch(skillsChangedCase, /workflow|listWorkflows|setError/);
  assert.doesNotMatch(appSource, /setAvailableSkills|setAvailableWorkflows/);
  assert.doesNotMatch(appSource, /listSkills\(|listWorkflows\(/);
  assert.match(
    controllerSource,
    /Promise\.allSettled\([\s\S]*listSkills\(requestIdentity\.cwd\),[\s\S]*listWorkflows\(requestIdentity\.cwd\)/,
  );
});
