const assert = require("node:assert/strict");
const fs = require("node:fs");
const path = require("node:path");
const test = require("node:test");

const {
  createLocalDirectoryWatch,
  createLocalDirectoryWatchCoordinator,
} = require("./localDirectoryWatch.cjs");

test("local directory watch debounces recursive changes and closes cleanly", async () => {
  let listener;
  let closed = false;
  const changes = [];
  const rootPath = path.resolve("workspace");
  const watch = createLocalDirectoryWatch({
    debounceMs: 5,
    rootPath,
    watchDirectory(target, options, nextListener) {
      assert.equal(target, rootPath);
      assert.deepEqual(options, { persistent: false, recursive: true });
      listener = nextListener;
      return {
        close() {
          closed = true;
        },
      };
    },
    onChange(paths) {
      changes.push(paths);
    },
  });

  listener("rename", "src/old.ts");
  listener("rename", Buffer.from("src/new.ts"));
  await new Promise((resolve) => setTimeout(resolve, 15));
  assert.deepEqual(changes, [
    [
      path.resolve(rootPath, "src/old.ts"),
      path.resolve(rootPath, "src/new.ts"),
    ],
  ]);

  listener("change", "README.md");
  watch.close();
  await new Promise((resolve) => setTimeout(resolve, 15));
  assert.equal(closed, true);
  assert.equal(changes.length, 1);
});

test("main binds one watch to each renderer and disposes it", () => {
  const mainSource = fs.readFileSync(path.join(__dirname, "main.cjs"), "utf8");
  assert.match(
    mainSource,
    /ipcMain\.handle\("codex:fileTree:watch"[\s\S]*localDirectoryWatchCoordinator\.start\([\s\S]*createLocalDirectoryWatch\([\s\S]*sender\.send\("codex:fileTree:change"/,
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
