import {
  useCallback,
  useEffect,
  useLayoutEffect,
  useRef,
  useState,
} from "react";

import type { ThreadSkill, WorkflowSummary } from "../types";

// Workflows are retired in the UI; a stable empty list keeps downstream memo
// dependencies from churning on every render.
const NO_WORKFLOWS: WorkflowSummary[] = [];

type ProjectResourcesIdentity = {
  cwd: string | null;
  selectionKey: string | null;
};

type ProjectResourcesControllerOptions = {
  applySkills: (skills: ThreadSkill[]) => void;
  listSkills: (cwd: string) => Promise<ThreadSkill[]>;
  reportInitialError: (error: unknown) => void;
};

export function createProjectResourcesController({
  applySkills,
  listSkills,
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
    // Workflows are retired: the client no longer lists them (the server no
    // longer serves workflow runs), so only skills are loaded here.
    const skillsResult = await Promise.allSettled([
      listSkills(requestIdentity.cwd),
    ]).then(([result]) => result);
    if (!isCurrent(requestGeneration, requestIdentity)) {
      return;
    }

    if (skillsResult.status === "fulfilled") {
      applySkills(skillsResult.value);
    } else {
      applySkills([]);
      reportInitialError(skillsResult.reason);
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

export function useProjectResourcesController({
  cwd,
  onInitialError,
  selectionKey,
}: ProjectResourcesIdentity & {
  onInitialError: (error: unknown) => void;
}) {
  const [availableSkills, setAvailableSkills] = useState<ThreadSkill[]>([]);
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
      listSkills,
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
    availableWorkflows: NO_WORKFLOWS,
    refreshSkills,
  };
}
