const assert = require("node:assert/strict");
const fs = require("node:fs");
const path = require("node:path");
const test = require("node:test");

const {
  createBackendDirectoryWatchManager,
  createLocalDirectoryWatchCoordinator,
  nextDirectoryWatchConnectedState,
  shouldReconnectDirectoryWatches,
} = require("./localDirectoryWatch.cjs");

test("backend directory watch registers each directory and routes changes", async () => {
  const watched = [];
  const unwatched = [];
  const changes = [];
  const manager = createBackendDirectoryWatchManager({
    request: async (method, params) => {
      if (method === "fs/watch") {
        watched.push(params);
        return { path: params.path };
      }
      if (method === "fs/unwatch") {
        unwatched.push(params.watchId);
        return {};
      }
      throw new Error(`unexpected ${method}`);
    },
  });
  const rootPath = path.resolve("workspace");
  const watch = manager.createWatch({
    rootPath,
    watchId: "watch-1",
    onChanged: (paths) => changes.push(paths),
  });

  await watch.addDirectory(path.join(rootPath, "src"));
  await watch.addDirectory(path.join(rootPath, "src"));

  assert.deepEqual(
    watched.map((entry) => entry.path),
    [rootPath, path.join(rootPath, "src")],
  );
  assert.equal(
    manager.handleNotification({
      watchId: `watch-1::${rootPath}`,
      changedPaths: [path.join(rootPath, "README.md")],
    }),
    true,
  );
  assert.deepEqual(changes, [[path.join(rootPath, "README.md")]]);
  assert.equal(
    manager.handleNotification({ watchId: "unknown", changedPaths: [] }),
    false,
  );

  await watch.close();
  assert.deepEqual(unwatched.sort(), [
    `watch-1::${rootPath}`,
    `watch-1::${path.join(rootPath, "src")}`,
  ].sort());
});

test("backend directory watch reports registration errors", async () => {
  const errors = [];
  const manager = createBackendDirectoryWatchManager({
    request: async () => {
      throw new Error("offline");
    },
  });
  manager.createWatch({
    rootPath: path.resolve("workspace"),
    watchId: "watch-2",
    onChanged: () => {},
    onError: (error) => errors.push(error.message),
  });
  await new Promise((resolve) => setTimeout(resolve, 0));
  assert.deepEqual(errors, ["offline"]);
});

test("backend directory watch keeps the root when a nested registration fails", async () => {
  const errors = [];
  const watched = [];
  const manager = createBackendDirectoryWatchManager({
    request: async (method, params) => {
      if (method === "fs/watch") {
        if (params.path.endsWith("gone")) {
          throw new Error("missing");
        }
        watched.push(params.path);
        return { path: params.path };
      }
      return {};
    },
  });
  const rootPath = path.resolve("workspace");
  const watch = manager.createWatch({
    rootPath,
    watchId: "watch-3",
    onChanged: () => {},
    onError: (error) => errors.push(error.message),
  });
  await watch.addDirectory(path.join(rootPath, "gone"));
  await watch.addDirectory(path.join(rootPath, "src"));

  assert.deepEqual(errors, []);
  assert.deepEqual(watched, [rootPath, path.join(rootPath, "src")]);
});

test("backend directory watch re-registers known directories after reconnect", async () => {
  const registered = [];
  const manager = createBackendDirectoryWatchManager({
    request: async (method, params) => {
      if (method === "fs/watch") {
        registered.push(params.path);
      }
      return {};
    },
  });
  const rootPath = path.resolve("workspace");
  const watch = manager.createWatch({
    rootPath,
    watchId: "watch-4",
    onChanged: () => {},
  });
  await watch.addDirectory(path.join(rootPath, "src"));
  registered.length = 0;

  await manager.reconnect();

  assert.deepEqual(registered.sort(), [
    rootPath,
    path.join(rootPath, "src"),
  ].sort());
  assert.equal(
    manager.handleNotification({
      watchId: `watch-4::${rootPath}`,
      changedPaths: [path.join(rootPath, "README.md")],
    }),
    true,
  );
});

test("backend directory watch treats duplicate registration as success", async () => {
  let attempt = 0;
  const manager = createBackendDirectoryWatchManager({
    request: async (method) => {
      if (method === "fs/watch") {
        attempt += 1;
        if (attempt > 1) {
          throw new Error("app-server request failed: watchId already exists: x");
        }
      }
      return {};
    },
  });
  const rootPath = path.resolve("workspace");
  const watch = manager.createWatch({
    rootPath,
    watchId: "watch-5",
    onChanged: () => {},
  });
  await watch.addDirectory(path.join(rootPath, "src"));
  await manager.reconnect();

  assert.equal(
    manager.handleNotification({
      watchId: `watch-5::${path.join(rootPath, "src")}`,
      changedPaths: [],
    }),
    true,
  );
});

test("backend directory watch retries directories that failed during reconnect", async () => {
  let failNext = false;
  const registered = [];
  const manager = createBackendDirectoryWatchManager({
    request: async (method, params) => {
      if (method === "fs/watch") {
        if (failNext) {
          throw new Error("connection lost");
        }
        registered.push(params.path);
      }
      return {};
    },
  });
  const rootPath = path.resolve("workspace");
  const srcPath = path.join(rootPath, "src");
  const watch = manager.createWatch({
    rootPath,
    watchId: "watch-6",
    onChanged: () => {},
  });
  await watch.addDirectory(srcPath);

  failNext = true;
  registered.length = 0;
  await manager.reconnect();
  assert.deepEqual(registered, []);

  failNext = false;
  await manager.reconnect();
  assert.deepEqual(registered.sort(), [rootPath, srcPath].sort());
  assert.equal(
    manager.handleNotification({
      watchId: `watch-6::${srcPath}`,
      changedPaths: [],
    }),
    true,
  );
});

test("main binds one watch to each renderer and disposes it", () => {
  assert.equal(shouldReconnectDirectoryWatches(false, { connected: true }), true);
  assert.equal(
    shouldReconnectDirectoryWatches(false, { connected: true, restarting: true }),
    false,
  );
  assert.equal(shouldReconnectDirectoryWatches(true, { connected: true }), false);
  assert.equal(shouldReconnectDirectoryWatches(false, { connected: false }), false);
  assert.equal(
    nextDirectoryWatchConnectedState({ connected: true, restarting: true }),
    false,
  );
  assert.equal(nextDirectoryWatchConnectedState({ connected: true }), true);
  assert.equal(nextDirectoryWatchConnectedState({ connected: false }), false);

  const mainSource = fs.readFileSync(path.join(__dirname, "main.cjs"), "utf8");
  assert.match(
    mainSource,
    /ipcMain\.handle\("codex:fileTree:watch"[\s\S]*localDirectoryWatchCoordinator\.start\([\s\S]*backendDirectoryWatchManager\.createWatch\([\s\S]*sender\.send\("codex:fileTree:change"/,
  );
  assert.match(
    mainSource,
    /ipcMain\.handle\("codex:fileTree:watch"[\s\S]*ensureLocalDirectoryWatchOwner\(sender\)/,
  );
  assert.match(
    mainSource,
    /function ensureLocalDirectoryWatchOwner\(webContents\)[\s\S]*const handleDestroyed = \(\) => stopLocalDirectoryWatch\(webContentsId\);[\s\S]*webContents\.once\("destroyed", handleDestroyed\)/,
  );
  assert.match(
    mainSource,
    /ipcMain\.handle\("codex:fileTree:unwatch"[\s\S]*localDirectoryWatchCoordinator\.stop\(event\.sender\.id, watchId\)/,
  );
});

test("only the latest asynchronous watch start can install", async () => {
  const coordinator = createLocalDirectoryWatchCoordinator();
  const resolvers = new Map();
  const closed = [];
  const resolveRootPath = (target) =>
    new Promise((resolve) => resolvers.set(target, resolve));
  const createWatch = (rootPath) => ({
    watchId: rootPath,
    watch: {
      close() {
        closed.push(rootPath);
      },
    },
  });

  const oldStart = coordinator.start({
    ownerId: 7,
    target: "/old",
    resolveRootPath,
    createWatch,
  });
  const newStart = coordinator.start({
    ownerId: 7,
    target: "/new",
    resolveRootPath,
    createWatch,
  });
  resolvers.get("/new")("/new");
  assert.deepEqual(await newStart, { rootPath: "/new", watchId: "/new" });
  resolvers.get("/old")("/old");
  assert.equal(await oldStart, null);
  assert.equal(coordinator.isActive(7, "/new"), true);
  assert.deepEqual(closed, []);

  coordinator.dispose(7);
  assert.deepEqual(closed, ["/new"]);
});

test("backend directory watch shares one in-flight registration per directory", async () => {
  const requests = [];
  let release;
  const gate = new Promise((resolve) => {
    release = resolve;
  });
  const manager = createBackendDirectoryWatchManager({
    request: async (method, params) => {
      requests.push(params.path);
      await gate;
      return {};
    },
  });
  const rootPath = path.resolve("workspace");
  const srcPath = path.join(rootPath, "src");
  const watch = manager.createWatch({
    rootPath,
    watchId: "watch-shared",
    onChanged: () => {},
  });
  // Root registration is in flight; a second addDirectory for the same path
  // must reuse it rather than issue a duplicate fs/watch.
  const first = watch.addDirectory(rootPath);
  const second = watch.addDirectory(rootPath);
  release();
  await Promise.all([first, second, watch.addDirectory(srcPath)]);
  assert.deepEqual(requests, [rootPath, srcPath]);
  await watch.close();
});

test("backend directory watch releases an in-flight registration after close", async () => {
  const unwatched = [];
  let release;
  const gate = new Promise((resolve) => {
    release = resolve;
  });
  const manager = createBackendDirectoryWatchManager({
    request: async (method, params) => {
      if (method === "fs/watch") {
        await gate;
        return {};
      }
      if (method === "fs/unwatch") {
        unwatched.push(params.watchId);
        return {};
      }
      throw new Error(`unexpected ${method}`);
    },
  });
  const rootPath = path.resolve("workspace");
  const watch = manager.createWatch({
    rootPath,
    watchId: "watch-close",
    onChanged: () => {},
  });
  const closing = watch.close();
  release();
  await closing;
  await new Promise((resolve) => setTimeout(resolve, 0));
  assert.deepEqual(unwatched, [`watch-close::${rootPath}`]);
});
