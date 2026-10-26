const test = require("node:test");
const assert = require("node:assert/strict");

const { LspFileTarget: FileTargetOwner } = require("./fileTarget.cjs");
const { LspFileTarget, LspManager } = require("./manager.cjs");

const TEST_ADAPTER = {
  id: "test",
  serverLabel: "Test Language Server",
  commands: [{ command: "test-lsp", args: [] }],
  languageIdForFile() {
    return "testlang";
  },
};

test("manager preserves the file target export from its dedicated owner", () => {
  assert.equal(LspFileTarget, FileTargetOwner);
});

function createManager({
  adapter = TEST_ADAPTER,
  adapterForFile = () => adapter,
  commandAvailable = true,
  execFileAsync = null,
  rootResolution = { workspaceRoot: "/workspace", reason: null },
  clientStatus = { phase: "ready", detail: "Ready" },
  definitionLocations = [
    { path: "/workspace/src/target.test", line: 3, column: 5 },
  ],
  readText = "source text",
} = {}) {
  const calls = {
    clientFactory: [],
    clientInitialize: 0,
    clientDefinition: [],
    execFile: [],
    readFile: [],
  };
  let client;

  const manager = new LspManager({
    adapterForFile,
    resolveWorkspaceRoot: async () => rootResolution,
    readFile: async (filePath, encoding) => {
      calls.readFile.push({ filePath, encoding });
      return readText;
    },
    execFileAsync:
      execFileAsync ??
      (async (command, args, options) => {
        calls.execFile.push({ command, args, options });
        if (!commandAvailable) {
          throw new Error("missing command");
        }
        return { stdout: "" };
      }),
    buildExecOptions: () => ({ env: { PATH: "/bin" } }),
    clientFactory: (params) => {
      calls.clientFactory.push(params);
      client = {
        getStatus() {
          return clientStatus;
        },
        initialize() {
          calls.clientInitialize += 1;
          return Promise.resolve();
        },
        async definition(args) {
          calls.clientDefinition.push(args);
          return definitionLocations;
        },
      };
      return client;
    },
  });

  return { calls, client: () => client, manager };
}

test("describeFile projects no-adapter files without command or client work", async () => {
  const { calls, manager } = createManager({ adapter: null });

  assert.deepEqual(await manager.describeFile("/workspace/README.md"), {
    enabled: false,
    languageId: null,
    lspStatus: {
      phase: "plain",
      detail: "No language server is configured for this file type.",
    },
    serverLabel: null,
    workspaceRoot: null,
    reason: "No LSP adapter is configured for this file type.",
  });
  assert.deepEqual(calls.execFile, []);
  assert.deepEqual(calls.clientFactory, []);
});

test("status projects command-unavailable target without starting a client", async () => {
  const { calls, manager } = createManager({ commandAvailable: false });

  assert.deepEqual(await manager.status("/workspace/src/main.test"), {
    enabled: false,
    lspStatus: {
      phase: "unavailable",
      detail: "Test Language Server is not available on PATH.",
    },
    reason: "Test Language Server is not available on PATH.",
    workspaceRoot: "/workspace",
  });
  assert.equal(calls.execFile.length, 1);
  assert.deepEqual(calls.clientFactory, []);
  assert.deepEqual(calls.readFile, []);
});

test("describeFile projects missing workspace root without probing commands", async () => {
  const { calls, manager } = createManager({
    rootResolution: {
      workspaceRoot: null,
      reason: "No project markers found.",
    },
  });

  assert.deepEqual(await manager.describeFile("/loose/main.test"), {
    enabled: false,
    languageId: "testlang",
    lspStatus: {
      phase: "plain",
      detail: "No project markers found.",
    },
    serverLabel: "Test Language Server",
    workspaceRoot: null,
    reason: "No project markers found.",
  });
  assert.deepEqual(calls.execFile, []);
  assert.deepEqual(calls.clientFactory, []);
});

test("definition resolves one file target and reuses the cached client", async () => {
  const { calls, manager } = createManager();

  const response = await manager.definition({
    filePath: "/workspace/src/main.test",
    line: 10,
    column: 4,
  });

  assert.deepEqual(response, {
    enabled: true,
    locations: [{ path: "/workspace/src/target.test", line: 3, column: 5 }],
    reason: null,
  });
  assert.equal(calls.execFile.length, 1);
  assert.equal(calls.clientFactory.length, 1);
  assert.deepEqual(calls.readFile, [
    { filePath: "/workspace/src/main.test", encoding: "utf8" },
  ]);
  assert.deepEqual(calls.clientDefinition, [
    {
      filePath: "/workspace/src/main.test",
      line: 10,
      column: 4,
      text: "source text",
    },
  ]);

  assert.deepEqual(await manager.status("/workspace/src/main.test"), {
    enabled: true,
    lspStatus: { phase: "ready", detail: "Ready" },
    reason: null,
    workspaceRoot: "/workspace",
  });
  assert.equal(calls.clientFactory.length, 1);
  assert.equal(calls.clientInitialize, 1);
});

function resolvedCommandAdapter({
  id = "resolved",
  args = ["--stdio"],
  cwd,
  resolveArgs = ["test-lsp"],
} = {}) {
  return {
    ...TEST_ADAPTER,
    id,
    commands: [
      {
        command: "test-lsp",
        args,
        cwd,
        resolveCommand: {
          command: "resolver",
          args: resolveArgs,
        },
      },
    ],
  };
}

test("resolveCommand success is reused while its client remains active", async () => {
  const adapter = resolvedCommandAdapter();
  const { calls, manager } = createManager({
    adapter,
    execFileAsync: async (command, args, options) => {
      calls.execFile.push({ command, args, options });
      return { stdout: "/resolved/test-lsp\n" };
    },
  });

  await manager.describeFile("/workspace/src/main.test");
  for (let index = 0; index < 5; index += 1) {
    await manager.status("/workspace/src/main.test");
  }

  assert.equal(calls.execFile.length, 1);
  assert.equal(calls.clientFactory.length, 1);
  assert.equal(
    calls.clientFactory[0].commandSpec.command,
    "/resolved/test-lsp",
  );
});

test("matching client exit refreshes a successful resolved command", async () => {
  const adapter = resolvedCommandAdapter();
  const resolvedPaths = ["/resolved/path-a", "/resolved/path-b"];
  const { calls, manager } = createManager({
    adapter,
    execFileAsync: async (command, args, options) => {
      calls.execFile.push({ command, args, options });
      return { stdout: `${resolvedPaths.shift()}\n` };
    },
  });

  await manager.describeFile("/workspace/src/main.test");
  assert.equal(calls.clientFactory[0].commandSpec.command, "/resolved/path-a");

  calls.clientFactory[0].onExit();
  await manager.status("/workspace/src/main.test");

  assert.equal(calls.execFile.length, 2);
  assert.equal(calls.clientFactory.length, 2);
  assert.equal(calls.clientFactory[1].commandSpec.command, "/resolved/path-b");
});

test("resolveCommand rejection retries until a success can be cached", async () => {
  const adapter = resolvedCommandAdapter();
  let attempt = 0;
  const { calls, manager } = createManager({
    adapter,
    execFileAsync: async (command, args, options) => {
      calls.execFile.push({ command, args, options });
      attempt += 1;
      if (attempt === 1) {
        throw new Error("resolver failed");
      }
      return { stdout: "/resolved/test-lsp\n" };
    },
  });

  assert.equal(
    (await manager.status("/workspace/src/main.test")).enabled,
    false,
  );
  assert.equal(
    (await manager.status("/workspace/src/main.test")).enabled,
    true,
  );
  assert.equal(
    (await manager.status("/workspace/src/main.test")).enabled,
    true,
  );
  assert.equal(calls.execFile.length, 2);
});

test("resolveCommand empty output retries until a success can be cached", async () => {
  const adapter = resolvedCommandAdapter();
  let attempt = 0;
  const { calls, manager } = createManager({
    adapter,
    execFileAsync: async (command, args, options) => {
      calls.execFile.push({ command, args, options });
      attempt += 1;
      return {
        stdout: attempt === 1 ? " \n" : "/resolved/test-lsp\n",
      };
    },
  });

  assert.equal(
    (await manager.status("/workspace/src/main.test")).enabled,
    false,
  );
  assert.equal(
    (await manager.status("/workspace/src/main.test")).enabled,
    true,
  );
  assert.equal(
    (await manager.status("/workspace/src/main.test")).enabled,
    true,
  );
  assert.equal(calls.execFile.length, 2);
});

test("resolveCommand cache keys preserve distinct launch specs", async () => {
  const firstSpec = resolvedCommandAdapter({
    args: ["--first"],
    cwd: "/first",
  }).commands[0];
  const secondSpec = resolvedCommandAdapter({
    args: ["--second"],
    cwd: "/second",
  }).commands[0];
  const { calls, manager } = createManager({
    execFileAsync: async (command, args, options) => {
      calls.execFile.push({ command, args, options });
      return { stdout: "/resolved/shared\n" };
    },
  });

  const first = await manager.resolveCommandSpec(firstSpec);
  const second = await manager.resolveCommandSpec(secondSpec);

  assert.equal(calls.execFile.length, 2);
  assert.deepEqual(
    { command: first.command, args: first.args, cwd: first.cwd },
    { command: "/resolved/shared", args: ["--first"], cwd: "/first" },
  );
  assert.deepEqual(
    { command: second.command, args: second.args, cwd: second.cwd },
    { command: "/resolved/shared", args: ["--second"], cwd: "/second" },
  );
});

test("stale client exit does not clear its replacement command cache", async () => {
  const adapter = {
    ...resolvedCommandAdapter(),
  };
  const resolvedPaths = ["/resolved/path-a", "/resolved/path-b"];
  const { calls, manager } = createManager({
    adapter,
    execFileAsync: async (command, args, options) => {
      calls.execFile.push({ command, args, options });
      return { stdout: `${resolvedPaths.shift()}\n` };
    },
  });

  await manager.describeFile("/workspace/src/main.test");
  const staleExit = calls.clientFactory[0].onExit;
  staleExit();
  await manager.status("/workspace/src/main.test");
  assert.equal(calls.execFile.length, 2);
  assert.equal(calls.clientFactory.length, 2);

  staleExit();
  await manager.status("/workspace/src/main.test");

  assert.equal(calls.execFile.length, 2);
  assert.equal(calls.clientFactory.length, 2);
  assert.equal(calls.clientFactory[1].commandSpec.command, "/resolved/path-b");
});

test("concurrent resolveCommand misses remain independent", async () => {
  const commandSpec = resolvedCommandAdapter().commands[0];
  const resolvers = [];
  const { calls, manager } = createManager({
    execFileAsync: (command, args, options) => {
      calls.execFile.push({ command, args, options });
      return new Promise((resolve) => {
        resolvers.push(resolve);
      });
    },
  });

  const first = manager.resolveCommandSpec(commandSpec);
  const second = manager.resolveCommandSpec(commandSpec);
  assert.equal(calls.execFile.length, 2);

  resolvers[0]({ stdout: "/resolved/first\n" });
  resolvers[1]({ stdout: "/resolved/second\n" });
  assert.equal((await first).command, "/resolved/first");
  assert.equal((await second).command, "/resolved/second");
  assert.equal(
    (await manager.resolveCommandSpec(commandSpec)).command,
    "/resolved/second",
  );
  assert.equal(calls.execFile.length, 2);
});

test("client exit preserves unrelated resolved command caches", async () => {
  const firstAdapter = resolvedCommandAdapter({ id: "first" });
  const secondAdapter = resolvedCommandAdapter({
    id: "second",
    args: ["--second"],
  });
  const { calls, manager } = createManager({
    adapterForFile: (filePath) =>
      filePath.includes("first") ? firstAdapter : secondAdapter,
    execFileAsync: async (command, args, options) => {
      calls.execFile.push({ command, args, options });
      return {
        stdout: args.includes("test-lsp")
          ? `/resolved/${calls.execFile.length}\n`
          : "",
      };
    },
  });

  await manager.status("/workspace/first.test");
  await manager.status("/workspace/second.test");
  assert.equal(calls.execFile.length, 2);

  calls.clientFactory[0].onExit();
  await manager.status("/workspace/second.test");
  assert.equal(calls.execFile.length, 2);
});
