const fs = require("node:fs/promises");
const fsSync = require("node:fs");
const { execFile } = require("node:child_process");
const { promisify } = require("node:util");

const { adapterForFile } = require("./adapters.cjs");
const { LspClient } = require("./client.cjs");
const { LspFileTarget } = require("./fileTarget.cjs");
const { buildDesktopEnvironment } = require("../environment.cjs");
const { resolveWorkspaceRoot } = require("./workspaceRoots.cjs");

const execFileAsync = promisify(execFile);

class LspManager {
  constructor(options = {}) {
    this.clients = new Map();
    this.commandChecks = new Map();
    this.resolvedCommandSpecs = new Map();
    this.adapterForFile = options.adapterForFile ?? adapterForFile;
    this.resolveWorkspaceRoot =
      options.resolveWorkspaceRoot ?? resolveWorkspaceRoot;
    this.readFile = options.readFile ?? fs.readFile;
    this.execFileAsync = options.execFileAsync ?? execFileAsync;
    this.buildExecOptions = options.buildExecOptions ?? buildLspExecOptions;
    this.clientFactory =
      options.clientFactory ??
      (({ adapter, commandSpec, onExit, workspaceRoot }) =>
        new LspClient({
          adapter,
          commandSpec,
          onExit,
          workspaceRoot,
        }));
  }

  async describeFile(filePath) {
    const target = await this.resolveFileTarget(filePath);
    if (!target.enabled) {
      return target.toFileDescription();
    }

    const client = this.clientFor(target);
    void client.initialize().catch(() => {});
    return target.toFileDescription(client.getStatus());
  }

  async definition({ column, filePath, line }) {
    const target = await this.resolveFileTarget(filePath);
    if (!target.enabled) {
      return target.toDefinitionResponse();
    }

    const client = this.clientFor(target);
    const text = await this.readFile(filePath, "utf8");
    const locations = await client.definition({ column, filePath, line, text });

    return target.toDefinitionResponse(locations);
  }

  async status(filePath) {
    const target = await this.resolveFileTarget(filePath);
    if (!target.enabled) {
      return target.toStatusResponse();
    }

    const client = this.clientFor(target);
    void client.initialize().catch(() => {});
    return target.toStatusResponse(client.getStatus());
  }

  async resolveFileTarget(filePath) {
    const adapter = this.adapterForFile(filePath);
    if (!adapter) {
      return LspFileTarget.unavailable({
        filePath,
        languageId: null,
        lspStatus: {
          phase: "plain",
          detail: "No language server is configured for this file type.",
        },
        reason: "No LSP adapter is configured for this file type.",
        serverLabel: null,
        workspaceRoot: null,
      });
    }

    const languageId = adapter.languageIdForFile(filePath);
    const rootResolution = await this.resolveWorkspaceRoot(adapter, filePath);
    if (!rootResolution.workspaceRoot) {
      return LspFileTarget.unavailable({
        filePath,
        languageId,
        lspStatus: {
          phase: "plain",
          detail: rootResolution.reason,
        },
        reason: rootResolution.reason,
        serverLabel: adapter.serverLabel,
        workspaceRoot: null,
      });
    }

    const commandSpec = await this.findCommand(adapter);
    if (!commandSpec) {
      const reason = `${adapter.serverLabel} is not available on PATH.`;
      return LspFileTarget.unavailable({
        filePath,
        languageId,
        lspStatus: {
          phase: "unavailable",
          detail: reason,
        },
        reason,
        serverLabel: adapter.serverLabel,
        workspaceRoot: rootResolution.workspaceRoot,
      });
    }

    return LspFileTarget.available({
      adapter,
      commandSpec,
      filePath,
      languageId,
      serverLabel: adapter.serverLabel,
      workspaceRoot: rootResolution.workspaceRoot,
    });
  }

  clientFor(target) {
    const cacheKey = target.clientCacheKey();
    const existingClient = this.clients.get(cacheKey);
    if (existingClient) {
      return existingClient;
    }

    const client = this.clientFactory({
      adapter: target.adapter,
      commandSpec: target.commandSpec,
      onExit: () => {
        if (this.clients.get(cacheKey) === client) {
          this.clients.delete(cacheKey);
          for (const commandSpec of target.adapter.commands) {
            this.resolvedCommandSpecs.delete(commandSpec);
          }
        }
      },
      workspaceRoot: target.workspaceRoot,
    });
    this.clients.set(cacheKey, client);
    return client;
  }

  async findCommand(adapter) {
    for (const commandSpec of adapter.commands) {
      const resolvedCommandSpec = await this.resolveCommandSpec(commandSpec);
      if (resolvedCommandSpec) {
        return resolvedCommandSpec;
      }
    }
    return null;
  }

  async resolveCommandSpec(commandSpec) {
    if (commandSpec.resolveCommand) {
      const cachedCommandSpec = this.resolvedCommandSpecs.get(commandSpec);
      if (cachedCommandSpec) {
        return cachedCommandSpec;
      }

      try {
        const { stdout } = await this.execFileAsync(
          commandSpec.resolveCommand.command,
          commandSpec.resolveCommand.args,
          this.buildExecOptions(),
        );
        const resolvedPath = stdout.trim();
        if (!resolvedPath) {
          return null;
        }

        const resolvedCommandSpec = {
          ...commandSpec,
          command: resolvedPath,
        };
        this.resolvedCommandSpecs.set(commandSpec, resolvedCommandSpec);
        return resolvedCommandSpec;
      } catch {
        return null;
      }
    }

    const isAvailable = await this.commandAvailable(commandSpec);
    return isAvailable ? commandSpec : null;
  }

  async commandAvailable(commandSpec) {
    if (commandSpec.availability?.type === "file") {
      const paths = commandSpec.availability.paths ?? [
        commandSpec.availability.path,
      ];
      return paths.some(
        (candidatePath) => candidatePath && fsSync.existsSync(candidatePath),
      );
    }

    if (!this.commandChecks.has(commandSpec.command)) {
      this.commandChecks.set(
        commandSpec.command,
        this.execFileAsync(
          "which",
          [commandSpec.command],
          this.buildExecOptions(),
        )
          .then(() => true)
          .catch(() => false),
      );
    }

    return this.commandChecks.get(commandSpec.command);
  }
}

module.exports = {
  LspManager,
  LspFileTarget,
  buildLspExecOptions,
};

function buildLspExecOptions(baseEnv = process.env, environmentOptions = {}) {
  return {
    env: buildDesktopEnvironment(baseEnv, environmentOptions),
  };
}
