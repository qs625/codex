const fs = require("node:fs");
const path = require("node:path");

const PACKAGED_COMPACT_PROMPT_RELATIVE_PATH = path.join(
  "default-config",
  "compact",
  "COMPACT.md",
);
const PACKAGED_CONFIG_RELATIVE_PATH = path.join("default-config", "config.toml");
const HOME_COMPACT_PROMPT_RELATIVE_PATH = path.join("compact", "COMPACT.md");
const SOURCE_COMPACT_PROMPT_RELATIVE_PATH = path.join(
  "codex-rs",
  "thread-service",
  "templates",
  "compact",
  "prompt.md",
);

function ensureMorpheusHomeDefaults(morpheusHome, options = {}) {
  const mkdirSync = options.mkdirSync ?? fs.mkdirSync;
  const existsSync = options.existsSync ?? fs.existsSync;
  const readFileSync = options.readFileSync ?? fs.readFileSync;
  const writeFileSync = options.writeFileSync ?? fs.writeFileSync;
  mkdirSync(morpheusHome, { recursive: true });
  const configResult = ensureMorpheusConfigDefault(morpheusHome, {
    ...options,
    existsSync,
    mkdirSync,
    readFileSync,
    writeFileSync,
  });

  const compactPromptPath = path.join(
    morpheusHome,
    HOME_COMPACT_PROMPT_RELATIVE_PATH,
  );
  mkdirSync(path.dirname(compactPromptPath), { recursive: true });
  if (existsSync(compactPromptPath)) {
    return {
      ...configResult,
      compactPromptPath,
      seededCompactPrompt: false,
      compactPromptSeedPath: null,
    };
  }

  const seedPath = findDefaultCompactPromptSeedPath(options);
  if (!seedPath) {
    options.warn?.(
      `Default compact prompt seed was not found; ${compactPromptPath} was not created.`,
    );
    return {
      ...configResult,
      compactPromptPath,
      seededCompactPrompt: false,
      compactPromptSeedPath: null,
    };
  }

  const content = readFileSync(seedPath, "utf8");
  writeFileSync(compactPromptPath, content);
  return {
    ...configResult,
    compactPromptPath,
    seededCompactPrompt: true,
    compactPromptSeedPath: seedPath,
  };
}

function ensureMorpheusConfigDefault(morpheusHome, options = {}) {
  const mkdirSync = options.mkdirSync ?? fs.mkdirSync;
  const existsSync = options.existsSync ?? fs.existsSync;
  const readFileSync = options.readFileSync ?? fs.readFileSync;
  const writeFileSync = options.writeFileSync ?? fs.writeFileSync;
  const configPath = path.join(morpheusHome, "config.toml");
  if (existsSync(configPath)) {
    return {
      configPath,
      seededConfig: false,
      configSeedPath: null,
    };
  }
  const seedPath = findDefaultConfigSeedPath(options);
  if (!seedPath) {
    return {
      configPath,
      seededConfig: false,
      configSeedPath: null,
    };
  }
  mkdirSync(path.dirname(configPath), { recursive: true });
  writeFileSync(configPath, readFileSync(seedPath, "utf8"));
  return {
    configPath,
    seededConfig: true,
    configSeedPath: seedPath,
  };
}

function findDefaultConfigSeedPath(options = {}) {
  const existsSync = options.existsSync ?? fs.existsSync;
  const explicitSeedPath = options.defaultConfigSeedPath;
  if (explicitSeedPath && existsSync(explicitSeedPath)) {
    return explicitSeedPath;
  }
  const resourcesPath = options.resourcesPath ?? currentResourcesPath();
  if (!resourcesPath) {
    return null;
  }
  const packagedSeedPath = path.join(resourcesPath, PACKAGED_CONFIG_RELATIVE_PATH);
  return existsSync(packagedSeedPath) ? packagedSeedPath : null;
}

function findDefaultCompactPromptSeedPath(options = {}) {
  const existsSync = options.existsSync ?? fs.existsSync;
  const explicitSeedPath = options.defaultCompactPromptSeedPath;
  if (explicitSeedPath && existsSync(explicitSeedPath)) {
    return explicitSeedPath;
  }

  const resourcesPath = options.resourcesPath ?? currentResourcesPath();
  if (resourcesPath) {
    const packagedSeedPath = path.join(
      resourcesPath,
      PACKAGED_COMPACT_PROMPT_RELATIVE_PATH,
    );
    if (existsSync(packagedSeedPath)) {
      return packagedSeedPath;
    }
  }

  return findSourceCompactPromptSeedPath(options);
}

function findSourceCompactPromptSeedPath(options = {}) {
  const existsSync = options.existsSync ?? fs.existsSync;
  const startDir = options.startDir ?? __dirname;
  for (
    let current = startDir;
    current !== path.dirname(current);
    current = path.dirname(current)
  ) {
    const candidate = path.join(current, SOURCE_COMPACT_PROMPT_RELATIVE_PATH);
    if (existsSync(candidate)) {
      return candidate;
    }
  }
  return null;
}

function currentResourcesPath() {
  return typeof process.resourcesPath === "string"
    ? process.resourcesPath
    : null;
}

module.exports = {
  ensureMorpheusHomeDefaults,
  findDefaultCompactPromptSeedPath,
  findDefaultConfigSeedPath,
};
