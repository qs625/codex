const assert = require("node:assert/strict");
const fs = require("node:fs");
const os = require("node:os");
const path = require("node:path");
const test = require("node:test");

const {
  createModelCacheWatcher,
  isModelCacheFileName,
} = require("./modelCacheWatch.cjs");

function fakeWatcher() {
  let listener = null;
  let closed = false;
  return {
    watch(_directory, _options, nextListener) {
      listener = nextListener;
      return {
        close() {
          closed = true;
        },
        on() {},
      };
    },
    emit(filename) {
      listener?.("change", filename);
    },
    isClosed: () => closed,
  };
}

function fakeDirectoryFs({ signature = "models_cache.json:1:2" } = {}) {
  const fake = fakeWatcher();
  let current = signature;
  return {
    ...fake,
    promises: {
      async readdir() {
        return current === null ? [] : ["models_cache.json"];
      },
      async stat() {
        const [, mtimeMs, size] = String(current).split(":");
        return { mtimeMs: Number(mtimeMs), size: Number(size) };
      },
    },
    setSignature(next) {
      current = next;
    },
  };
}

function delay(ms) {
  return new Promise((resolve) => setTimeout(resolve, ms));
}

async function waitFor(predicate, timeoutMs = 2_000) {
  const deadline = Date.now() + timeoutMs;
  while (Date.now() < deadline) {
    if (predicate()) {
      return;
    }
    await delay(10);
  }
  assert.fail("condition was not met before timeout");
}

test("recognizes the OpenAI and provider-scoped model cache files only", () => {
  for (const name of [
    "models_cache.json",
    "models_cache.deepseek.json",
    "models_cache.ark-2.json",
    "models_cache.my_provider.json",
  ]) {
    assert.equal(isModelCacheFileName(name), true, name);
  }
  for (const name of [
    "models_cache.json.bak",
    "models_cache..json",
    "models_cache.deep/seek.json",
    "other.json",
    null,
  ]) {
    assert.equal(isModelCacheFileName(name), false, String(name));
  }
});

test("coalesces cache writes into one refresh signal", async () => {
  const fake = fakeWatcher();
  let changes = 0;
  const watcher = createModelCacheWatcher({
    directory: "/tmp/models",
    fs: fake,
    debounceMs: 10,
    quietMs: 0,
    onChanged: () => {
      changes += 1;
    },
  });

  fake.emit("models_cache.json");
  fake.emit("models_cache.deepseek.json");
  fake.emit("models_cache.ark.json");
  await delay(30);
  assert.equal(changes, 1);

  fake.emit("unrelated.json");
  await delay(30);
  assert.equal(changes, 1);

  watcher.close();
  assert.equal(fake.isClosed(), true);
  fake.emit("models_cache.json");
  await delay(30);
  assert.equal(changes, 1);
});

test("a provider cache write cannot affect another provider's file", async () => {
  const fake = fakeWatcher();
  const changed = [];
  const watcher = createModelCacheWatcher({
    directory: "/tmp/models",
    fs: fake,
    debounceMs: 5,
    quietMs: 0,
    onChanged: () => changed.push("refresh"),
  });

  fake.emit("models_cache.deepseek.json");
  await delay(20);
  assert.deepEqual(changed, ["refresh"]);
  // The signal is provider-agnostic: no cache path or provider name is copied
  // to the renderer, so app-server remains the only catalog authority.
  assert.equal(watcher.directory, path.resolve("/tmp/models"));

  watcher.close();
});

test("defers writes inside the echo window instead of dropping them", async () => {
  const fake = fakeWatcher();
  let changes = 0;
  let now = 0;
  const timers = new Map();
  let nextTimerId = 0;
  const scheduleTimeout = (callback, delay) => {
    const timer = { id: ++nextTimerId, callback, at: now + delay };
    timers.set(timer.id, timer);
    return timer;
  };
  const cancelTimeout = (timer) => {
    if (timer) {
      timers.delete(timer.id);
    }
  };
  const advance = async (ms) => {
    const target = now + ms;
    while (true) {
      const due = [...timers.values()]
        .filter((timer) => timer.at <= target)
        .sort((left, right) => left.at - right.at || left.id - right.id)[0];
      if (!due) {
        break;
      }
      timers.delete(due.id);
      now = due.at;
      due.callback();
      await Promise.resolve();
      await Promise.resolve();
    }
    now = target;
  };
  const watcher = createModelCacheWatcher({
    directory: "/tmp/models",
    fs: fake,
    debounceMs: 5,
    quietMs: 40,
    now: () => now,
    setTimeout: scheduleTimeout,
    clearTimeout: cancelTimeout,
    onChanged: () => {
      changes += 1;
    },
  });

  fake.emit("models_cache.json");
  await advance(5);
  assert.equal(changes, 1);
  // A write inside the echo window is deferred, not lost.
  fake.emit("models_cache.json");
  await advance(5);
  assert.equal(changes, 1);
  await advance(40);
  assert.equal(changes, 2);

  watcher.close();
});

test("missing cache directory degrades without throwing", async () => {
  const watcher = createModelCacheWatcher({
    directory: "/tmp/does-not-exist-morpheus-models",
    fs: {
      watch() {
        const error = new Error("ENOENT");
        error.code = "ENOENT";
        throw error;
      },
    },
    retryMs: 10_000,
    onChanged: () => assert.fail("must not signal without a watch"),
  });
  assert.equal(watcher.isActive(), false);
  watcher.close();
});

test("a real cache file write triggers one live refresh signal", async () => {
  const directory = fs.mkdtempSync(path.join(os.tmpdir(), "morpheus-model-watch-"));
  let changes = 0;
  const watcher = createModelCacheWatcher({
    directory,
    debounceMs: 20,
    quietMs: 0,
    retryMs: 10_000,
    onChanged: () => {
      changes += 1;
    },
  });
  try {
    fs.writeFileSync(path.join(directory, "unrelated.json"), "{}");
    await delay(80);
    assert.equal(changes, 0, "unrelated files must not refresh the model list");

    fs.writeFileSync(
      path.join(directory, "models_cache.json"),
      JSON.stringify({ models: [] }),
    );
    await waitFor(() => changes === 1);
    assert.equal(changes, 1, "an external cache write must trigger one refresh");

    fs.writeFileSync(
      path.join(directory, "models_cache.deepseek.json"),
      JSON.stringify({ models: [] }),
    );
    await waitFor(() => changes === 2);
    assert.equal(changes, 2, "each provider cache change is its own refresh signal");
  } finally {
    watcher.close();
    fs.rmSync(directory, { recursive: true, force: true });
  }
});

test("null filename events only refresh when the cache files actually changed", async () => {
  const fake = fakeDirectoryFs();
  let changes = 0;
  const watcher = createModelCacheWatcher({
    directory: "/tmp/models",
    fs: fake,
    debounceMs: 5,
    quietMs: 0,
    onChanged: () => {
      changes += 1;
    },
  });

  // High-churn ~/.morpheus writes (logs, SQLite WAL) surface as null filenames.
  fake.emit(null);
  await delay(30);
  assert.equal(changes, 1, "first null event establishes the cache baseline");

  fake.emit(null);
  await delay(30);
  assert.equal(changes, 1, "unchanged cache files must not refresh");

  fake.setSignature("models_cache.json:2:9");
  fake.emit(null);
  await delay(30);
  assert.equal(changes, 2, "a real cache write must still refresh");

  watcher.close();
});

test("null filename falls back to refreshing when the cache cannot be statted", async () => {
  const fake = fakeWatcher();
  let changes = 0;
  const watcher = createModelCacheWatcher({
    directory: "/tmp/models",
    fs: fake,
    debounceMs: 5,
    quietMs: 0,
    onChanged: () => {
      changes += 1;
    },
  });

  fake.emit(null);
  await delay(30);
  assert.equal(changes, 1);

  watcher.close();
});

test("a named write followed by a null event does not refresh twice", async () => {
  const fake = fakeDirectoryFs();
  let changes = 0;
  const watcher = createModelCacheWatcher({
    directory: "/tmp/models",
    fs: fake,
    debounceMs: 5,
    quietMs: 0,
    onChanged: () => {
      changes += 1;
    },
  });

  fake.emit("models_cache.json");
  await waitFor(() => changes === 1);
  // The filesystem reports the same write once more without a filename.
  fake.emit(null);
  await delay(30);
  assert.equal(changes, 1);

  watcher.close();
});

test("a null event racing the named write's signature sync still refreshes once", async () => {
  const fake = fakeDirectoryFs();
  let changes = 0;
  const watcher = createModelCacheWatcher({
    directory: "/tmp/models",
    fs: fake,
    debounceMs: 5,
    quietMs: 0,
    onChanged: () => {
      changes += 1;
    },
  });

  // The named event starts an async signature read; the duplicate null event
  // lands before that read resolves.
  fake.emit("models_cache.json");
  fake.emit(null);
  await delay(40);
  assert.equal(changes, 1);

  watcher.close();
});
