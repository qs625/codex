const test = require("node:test");
const assert = require("node:assert/strict");
const fs = require("node:fs/promises");
const os = require("node:os");
const path = require("node:path");
const { execFileSync } = require("node:child_process");
const { previewWorkspaceResource, readBoundedResourceText } = require("./workspaceResourcePreview.cjs");
const context = { threadId: "A", cwd: "/work/A", cwdIdentity: "1:2", filesystem: "local", unavailableReason: null };
const payload = { request: { threadId: "A", scope: "thread" }, context, section: "skills", path: "/skills/one/SKILL.md" };
const snapshot = () => ({
  context, skills: { sources: [{ path: payload.path }], unavailableReason: null },
  instructions: { sources: [{ path: "/instructions/one.md" }], unavailableReason: null },
});

test("only rediscovered section members in the exact owner context reach the local reader", async () => {
  for (const changed of [
    { path: "/private/secret" }, { section: "config" }, { section: "instructions" },
    { context: { ...context, cwdIdentity: "old" } },
    { request: { ...payload.request, threadId: "B" } },
  ]) {
    let reads = 0;
    await assert.rejects(previewWorkspaceResource({ ...payload, ...changed }, {
      discover: async () => snapshot(), read: async () => { reads++; return "secret"; },
    }), /Resource preview is unavailable/);
    assert.equal(reads, 0);
  }
  let calls = 0;
  const result = await previewWorkspaceResource(payload, {
    discover: async () => { calls++; return snapshot(); }, read: async () => "# Skill",
  });
  assert.deepEqual(result, { path: payload.path, content: "# Skill" });
  assert.equal(calls, 2);
});

test("remote/unknown and changed-after-read context do not publish content; User scope stays User-only", async () => {
  const remote = { ...context, filesystem: null, unavailableReason: "Remote context unavailable" };
  await assert.rejects(previewWorkspaceResource({ ...payload, context: remote }, {
    discover: async () => ({ ...snapshot(), context: remote }), read: async () => { throw Error("must not read"); },
  }), /Resource preview is unavailable/);
  let calls = 0;
  await assert.rejects(previewWorkspaceResource(payload, {
    discover: async () => ({ ...snapshot(), context: ++calls === 1 ? context : { ...context, cwdIdentity: "changed" } }),
    read: async () => "do not expose",
  }), /Resource preview is unavailable/);
  const userContext = { threadId: null, cwd: null, cwdIdentity: null, filesystem: null, unavailableReason: "No thread selected" };
  const user = { ...payload, context: userContext, request: { threadId: null, scope: "user" } };
  assert.equal((await previewWorkspaceResource(user, {
    discover: async () => ({ ...snapshot(), context: userContext }), read: async () => "User source",
  })).content, "User source");
  await assert.rejects(previewWorkspaceResource({ ...user, path: "/project/skills/source" }, {
    discover: async () => ({ ...snapshot(), context: userContext }), read: async () => "wrong",
  }), /Resource preview is unavailable/);
  await assert.rejects(previewWorkspaceResource(payload, {
    discover: async () => { throw Error("token=private-value"); }, read: async () => "",
  }), (error) => !error.message.includes("private-value"));
});

test("original local preview text branch bounds bytes, rejects symlinks, binary and invalid UTF8", async () => {
  const directory = await fs.mkdtemp(path.join(os.tmpdir(), "config-resource-"));
  const root = await fs.realpath(directory);
  try {
    const file = path.join(root, "source#literal.md");
    await fs.writeFile(file, "hello");
    assert.equal(await readBoundedResourceText(file, 5), "hello");
    await assert.rejects(readBoundedResourceText(file, 4));
    await fs.writeFile(file, Buffer.from([0xff, 0xff]));
    await assert.rejects(readBoundedResourceText(file, 5));
    await fs.writeFile(file, Buffer.from([65, 0, 66]));
    await assert.rejects(readBoundedResourceText(file, 5));
    await fs.writeFile(file, "safe");
    const link = path.join(root, "link.md");
    await fs.symlink(file, link);
    await assert.rejects(readBoundedResourceText(link, 5));
    const parentLink = path.join(root, "alias");
    await fs.symlink(root, parentLink);
    await assert.rejects(readBoundedResourceText(path.join(parentLink, "source#literal.md"), 5));
  } finally { await fs.rm(directory, { recursive: true, force: true }); }
});

test("FIFO preview rejects within a bound without waiting for a writer", { skip: process.platform === "win32" }, async () => {
  const directory = await fs.mkdtemp(path.join(os.tmpdir(), "config-resource-fifo-"));
  try {
    const fifo = path.join(await fs.realpath(directory), "source.md");
    execFileSync("mkfifo", [fifo]);
    // Isolate the reader so a regression cannot leave blocked libuv workers
    // keeping the test process alive after the deadline.
    execFileSync(process.execPath, ["-e", `
      const { readBoundedResourceText } = require(process.argv[1]);
      readBoundedResourceText(process.argv[2]).then(
        () => process.exit(1),
        () => process.exit(0),
      );
    `, require.resolve("./workspaceResourcePreview.cjs"), fifo], { timeout: 2000 });
  } finally { await fs.rm(directory, { recursive: true, force: true }); }
});
