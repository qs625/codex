const fs = require("node:fs");
const path = require("node:path");
const { resolvePrototypeMorpheusHome } = require("./workspace.cjs");

const SELF_PROJECT_ID = "/self";
const SELF_PROJECT_FILE_NAME = "self-project.json";

function selfProjectPath(env = process.env) {
  return path.join(resolvePrototypeMorpheusHome(env), SELF_PROJECT_FILE_NAME);
}

function resolveFsOptions(options = {}) {
  return {
    readFileSync: options.readFileSync ?? fs.readFileSync,
    writeFileSync: options.writeFileSync ?? fs.writeFileSync,
    mkdirSync: options.mkdirSync ?? fs.mkdirSync,
    existsSync: options.existsSync ?? fs.existsSync,
  };
}

function hasSelfProjectIdentity(project) {
  return project.id === SELF_PROJECT_ID && project.path === SELF_PROJECT_ID;
}

function isManagedSelfProject(project) {
  return hasSelfProjectIdentity(project) && project.managedBy === "morpheus";
}

function ensureSelfProjectSync(env = process.env, workspace, options = {}) {
  if (typeof workspace !== "string" || !workspace.trim()) {
    throw new Error("self project requires a source workspace path");
  }
  const projectPath = selfProjectPath(env);
  const { readFileSync, writeFileSync, mkdirSync, existsSync } =
    resolveFsOptions(options);
  const existing = readExistingSelfProject(projectPath, {
    existsSync,
    readFileSync,
  });
  const project = {
    ...existing,
    id: SELF_PROJECT_ID,
    path: SELF_PROJECT_ID,
    workspace: workspace.trim(),
    hidden: true,
    system: true,
    managedBy: "morpheus",
  };

  mkdirSync(path.dirname(projectPath), { recursive: true });
  writeFileSync(projectPath, `${JSON.stringify(project, null, 2)}\n`);
  return project;
}

function readExistingSelfProject(projectPath, options = {}) {
  const existsSync = options.existsSync ?? fs.existsSync;
  if (!existsSync(projectPath)) {
    return {};
  }
  const readFileSync = options.readFileSync ?? fs.readFileSync;
  try {
    const value = JSON.parse(readFileSync(projectPath, "utf8"));
    return value && typeof value === "object" && !Array.isArray(value)
      ? value
      : {};
  } catch {
    return {};
  }
}

// Read the managed self project's workspace synchronously. Returns null when
// there is no self-project file or it is not the managed `/self` project, so
// callers can skip self-scoped work (e.g. the task-board path migration).
function readSelfProjectWorkspaceSync(env = process.env, options = {}) {
  const project = readExistingSelfProject(selfProjectPath(env), options);
  if (
    !hasSelfProjectIdentity(project) ||
    typeof project.workspace !== "string" ||
    !project.workspace.trim()
  ) {
    return null;
  }
  return project.workspace.trim();
}

function removeSelfProjectIfManagedSync(env = process.env, options = {}) {
  const projectPath = selfProjectPath(env);
  const project = readExistingSelfProject(projectPath, options);
  if (!isManagedSelfProject(project)) {
    return false;
  }
  const unlinkSync = options.unlinkSync ?? fs.unlinkSync;
  unlinkSync(projectPath);
  return true;
}

function recordSystemSelfThreadIdSync(env = process.env, threadId, options = {}) {
  const normalizedThreadId =
    typeof threadId === "string" && threadId.trim() ? threadId.trim() : null;
  if (!normalizedThreadId) {
    throw new Error("system self thread id is required");
  }
  const projectPath = selfProjectPath(env);
  const { readFileSync, writeFileSync } = resolveFsOptions(options);
  const project = readExistingSelfProject(projectPath, { readFileSync });
  if (!isManagedSelfProject(project)) {
    throw new Error("managed system self project is unavailable");
  }
  const updated = { ...project, systemThreadId: normalizedThreadId };
  writeFileSync(projectPath, `${JSON.stringify(updated, null, 2)}\n`);
  return updated;
}

module.exports = {
  SELF_PROJECT_ID,
  ensureSelfProjectSync,
  readSelfProjectWorkspaceSync,
  recordSystemSelfThreadIdSync,
  removeSelfProjectIfManagedSync,
  selfProjectPath,
};
