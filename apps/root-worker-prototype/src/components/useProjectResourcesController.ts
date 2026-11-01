import {
  useCallback,
  useEffect,
  useLayoutEffect,
  useRef,
  useState,
} from "react";

import type { ThreadSkill, WorkflowSummary } from "../types";

type ProjectResourcesIdentity = {
  cwd: string | null;
  selectionKey: string | null;
};

type ProjectResourcesControllerOptions = {
  applySkills: (skills: ThreadSkill[]) => void;
  applyWorkflows: (workflows: WorkflowSummary[]) => void;
  listSkills: (cwd: string) => Promise<ThreadSkill[]>;
  listWorkflows: (cwd: string) => Promise<WorkflowSummary[]>;
  reportInitialError: (error: unknown) => void;
};

export function createProjectResourcesController({
  applySkills,
  applyWorkflows,
  listSkills,
  listWorkflows,
  reportInitialError,
}: ProjectResourcesControllerOptions) {
  let generation = 0;
  let identity: ProjectResourcesIdentity = {
    cwd: null,
    selectionKey: null,
  };

  function isCurrent(
    requestGeneration: number,
    requestIdentity: ProjectResourcesIdentity,
  ) {
    return (
      generation === requestGeneration &&
      identity.cwd === requestIdentity.cwd &&
      identity.selectionKey === requestIdentity.selectionKey
    );
  }

  function setIdentity(nextIdentity: ProjectResourcesIdentity) {
    generation += 1;
    identity = nextIdentity;
    applySkills([]);
    applyWorkflows([]);
  }

  async function loadInitial() {
    const requestCwd = identity.cwd;
    if (!requestCwd) {
      return;
    }
    const requestGeneration = generation;
    const requestIdentity = {
      cwd: requestCwd,
      selectionKey: identity.selectionKey,
    };
    const [skillsResult, workflowsResult] = await Promise.allSettled([
      listSkills(requestIdentity.cwd),
      listWorkflows(requestIdentity.cwd),
    ]);
    if (!isCurrent(requestGeneration, requestIdentity)) {
      return;
    }

    if (skillsResult.status === "fulfilled") {
      applySkills(skillsResult.value);
    } else {
      applySkills([]);
      reportInitialError(skillsResult.reason);
    }

    if (workflowsResult.status === "fulfilled") {
      applyWorkflows(workflowsResult.value);
    } else {
      applyWorkflows([]);
      reportInitialError(workflowsResult.reason);
    }
  }

  async function refreshSkills() {
    const requestCwd = identity.cwd;
    if (!requestCwd) {
      return;
    }
    const requestGeneration = generation;
    const requestIdentity = {
      cwd: requestCwd,
      selectionKey: identity.selectionKey,
    };
    try {
      const skills = await listSkills(requestIdentity.cwd);
      if (isCurrent(requestGeneration, requestIdentity)) {
        applySkills(skills);
      }
    } catch {
      // Background refresh is best-effort and retains the current list.
    }
  }

  function dispose() {
    generation += 1;
    identity = { cwd: null, selectionKey: null };
  }

  return {
    dispose,
    loadInitial,
    refreshSkills,
    setIdentity,
  };
}

async function listSkills(cwd: string) {
  const payload = (await window.codexDesktop.listSkills(cwd)) as {
    skills: ThreadSkill[];
  };
  return payload.skills;
}

async function listWorkflows(cwd: string) {
  const payload = (await window.codexDesktop.listWorkflows(cwd)) as {
    workflows: WorkflowSummary[];
  };
  return payload.workflows;
}

export function useProjectResourcesController({
  cwd,
  onInitialError,
  selectionKey,
}: ProjectResourcesIdentity & {
  onInitialError: (error: unknown) => void;
}) {
  const [availableSkills, setAvailableSkills] = useState<ThreadSkill[]>([]);
  const [availableWorkflows, setAvailableWorkflows] = useState<
    WorkflowSummary[]
  >([]);
  const onInitialErrorRef = useRef(onInitialError);
  const controllerRef = useRef<ReturnType<
    typeof createProjectResourcesController
  > | null>(null);

  useLayoutEffect(() => {
    onInitialErrorRef.current = onInitialError;
  }, [onInitialError]);

  if (!controllerRef.current) {
    controllerRef.current = createProjectResourcesController({
      applySkills: setAvailableSkills,
      applyWorkflows: setAvailableWorkflows,
      listSkills,
      listWorkflows,
      reportInitialError: (error) => onInitialErrorRef.current(error),
    });
  }
  const controller = controllerRef.current;

  useLayoutEffect(() => {
    controller.setIdentity({ cwd, selectionKey });
  }, [controller, cwd, selectionKey]);

  useEffect(() => {
    void controller.loadInitial();
  }, [controller, cwd, selectionKey]);

  useEffect(() => () => controller.dispose(), [controller]);

  const refreshSkills = useCallback(
    () => controller.refreshSkills(),
    [controller],
  );

  return {
    availableSkills,
    availableWorkflows,
    refreshSkills,
  };
}
