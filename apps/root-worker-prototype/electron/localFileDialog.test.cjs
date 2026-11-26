const assert = require("node:assert/strict");
const test = require("node:test");

const { selectLocalFileWithDialog } = require("./localFileDialog.cjs");

function fakeDialog(result) {
  const calls = [];
  return {
    calls,
    dialog: {
      showOpenDialog(window, options) {
        calls.push({ window, options });
        return Promise.resolve(result);
      },
    },
  };
}

test("selecting a file returns its path and asks for a single open file", async () => {
  const { calls, dialog } = fakeDialog({
    canceled: false,
    filePaths: ["/Users/me/notes.md"],
  });
  const window = { id: 1 };
  const result = await selectLocalFileWithDialog({
    dialog,
    window,
    defaultPath: "/Users/me/project",
    fallbackPath: "/fallback",
  });

  assert.deepEqual(result, { path: "/Users/me/notes.md" });
  assert.equal(calls.length, 1);
  assert.equal(calls[0].window, window);
  assert.deepEqual(calls[0].options.properties, ["openFile", "dontAddToRecent"]);
  assert.equal(calls[0].options.defaultPath, "/Users/me/project");
});

test("cancelling the dialog returns a null path instead of throwing", async () => {
  for (const result of [
    { canceled: true, filePaths: [] },
    { canceled: false, filePaths: [] },
    null,
  ]) {
    const { dialog } = fakeDialog(result);
    assert.deepEqual(
      await selectLocalFileWithDialog({
        dialog,
        window: null,
        defaultPath: null,
        fallbackPath: "/fallback",
      }),
      { path: null },
    );
  }
});

test("the picker falls back to the workspace path when no start path is given", async () => {
  for (const defaultPath of [undefined, "", "   "]) {
    const { calls, dialog } = fakeDialog({ canceled: true, filePaths: [] });
    await selectLocalFileWithDialog({
      dialog,
      window: null,
      defaultPath,
      fallbackPath: "/fallback",
    });
    assert.equal(calls[0].options.defaultPath, "/fallback");
  }
});
