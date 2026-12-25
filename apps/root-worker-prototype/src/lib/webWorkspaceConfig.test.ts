import test from "node:test";
import assert from "node:assert/strict";

import {
  MAX_WORKSPACE_RESOURCE_BYTES,
  WEB_WORKSPACE_NO_THREAD_MESSAGE,
  WEB_WORKSPACE_UNSUPPORTED_MESSAGE,
  decodeWorkspaceResource,
  previewWorkspaceResource,
  webWorkspaceError,
  workspaceConfigThreadId,
} from "./webWorkspaceConfig";

const CONTEXT = {
  threadId: "thread-1",
  cwd: "/work",
  cwdIdentity: "1:2",
  filesystem: "local",
  unavailableReason: null,
};

function snapshot(context = CONTEXT) {
  return {
    context,
    skills: { sources: [{ path: "/work/skills/one/SKILL.md" }], unavailableReason: null },
    instructions: { sources: [{ path: "/work/instructions/one.md" }], unavailableReason: null },
  };
}

const PAYLOAD = {
  request: { threadId: "thread-1", scope: "thread" },
  context: CONTEXT,
  section: "skills",
  path: "/work/skills/one/SKILL.md",
};

test("decodeWorkspaceResource bounds bytes and rejects binary or invalid UTF-8", () => {
  assert.equal(decodeWorkspaceResource(Buffer.from("ok").toString("base64"), 2), "ok");
  assert.throws(
    () => decodeWorkspaceResource(Buffer.from("long").toString("base64"), 2),
    /Resource preview is unavailable/,
  );
  assert.throws(
    () => decodeWorkspaceResource(Buffer.from([65, 0, 66]).toString("base64"), 10),
    /Resource preview is unavailable/,
  );
  assert.throws(() => decodeWorkspaceResource(undefined, 10), /Resource preview is unavailable/);
  assert.equal(
    decodeWorkspaceResource(Buffer.from("x".repeat(MAX_WORKSPACE_RESOURCE_BYTES)).toString("base64")),
    "x".repeat(MAX_WORKSPACE_RESOURCE_BYTES),
  );
});

test("previewWorkspaceResource only reads rediscovered section members in the exact context", async () => {
  let reads = 0;
  const result = await previewWorkspaceResource(PAYLOAD, {
    discover: async () => snapshot(),
    read: async () => {
      reads += 1;
      return "# Skill";
    },
  });
  assert.deepEqual(result, { path: PAYLOAD.path, content: "# Skill" });
  assert.equal(reads, 1);

  for (const changed of [
    { path: "/private/secret" },
    { section: "config" },
    { context: { ...CONTEXT, cwdIdentity: "old" } },
    { request: { ...PAYLOAD.request, threadId: "other" } },
    { path: "relative/path.md" },
  ]) {
    let reads = 0;
    await assert.rejects(
      previewWorkspaceResource({ ...PAYLOAD, ...changed }, {
        discover: async () => snapshot(),
        read: async () => {
          reads += 1;
          return "secret";
        },
      }),
      /Resource preview is unavailable/,
    );
    assert.equal(reads, 0, JSON.stringify(changed));
  }
});

test("previewWorkspaceResource rejects a context that changes after the read", async () => {
  let calls = 0;
  await assert.rejects(
    previewWorkspaceResource(PAYLOAD, {
      discover: async () =>
        ++calls === 1 ? snapshot() : snapshot({ ...CONTEXT, cwdIdentity: "changed" }),
      read: async () => "do not expose",
    }),
    /Resource preview is unavailable/,
  );
});

test("webWorkspaceError maps method-not-found to the unsupported sandbox message", () => {
  const error = new Error("remote app-server request failed (-32601): Method not found") as Error & {
    rpcCode?: number;
    rpcMessage?: string;
  };
  error.rpcCode = -32601;
  error.rpcMessage = "Method not found";
  const mapped = webWorkspaceError(error);
  assert.equal(mapped.message, WEB_WORKSPACE_UNSUPPORTED_MESSAGE);
  assert.equal(mapped.workspaceRemote, true);
  // A generic failure keeps its message but is tagged as remote.
  const other = webWorkspaceError(new Error("socket closed"));
  assert.equal(other.message, "socket closed");
  assert.equal(other.workspaceRemote, true);
});

test("workspaceConfigThreadId reads the thread id from read or write payloads", () => {
  assert.equal(workspaceConfigThreadId({ threadId: " thread-1 " }), "thread-1");
  assert.equal(workspaceConfigThreadId({ context: { threadId: "thread-2" } }), "thread-2");
  assert.throws(() => workspaceConfigThreadId({ scope: "user" }), new RegExp(WEB_WORKSPACE_NO_THREAD_MESSAGE));
  assert.throws(() => workspaceConfigThreadId(null), /Select a cloud agent/);
});
