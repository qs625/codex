import test from "node:test";
import assert from "node:assert/strict";

import {
  applyRunConfigOverride,
  applyRunConfigSelectionToThread,
  buildSendMessagePayload,
} from "./sendMessagePayload";
import { buildProjectAgentSidebar, findProjectByRootIdentity } from "./thread";
import type { ComposerDraft } from "./composerDraft";
import type { Thread } from "../types";

function makeThread(overrides: Partial<Thread> = {}): Thread {
  return {
    id: "thread-1",
    sessionId: "session-1",
    forkedFromId: null,
    preview: "",
    ephemeral: false,
    modelProvider: "openai",
    model: "gpt-5.5",
    reasoningEffort: "high",
    serviceTier: null,
    createdAt: 1,
    updatedAt: 1,
    lifecycleStatus: { type: "final", result: { type: "completed" } },
    path: null,
    cwd: "/tmp",
    cliVersion: "test",
    source: "appServer",
    threadSource: null,
    agentNickname: null,
    agentRole: null,
    gitInfo: null,
    name: null,
    skills: [],
    turns: [],
    ...overrides,
  };
}

test("buildSendMessagePayload includes the selected thread run config", () => {
  const draft: ComposerDraft = {
    text: "  hello  ",
    skills: [{ name: "review", path: "/skills/review" }],
    images: [
      {
        id: "image-1",
        name: "example.png",
        mimeType: "image/png",
        byteSize: 3,
        bytes: Uint8Array.from([1, 2, 3]).buffer,
        previewUrl: "blob:example",
      },
    ],
  };

  assert.deepEqual(
    buildSendMessagePayload({
      draft,
      thread: makeThread(),
      threadId: "thread-1",
    }),
    {
      threadId: "thread-1",
      model: "gpt-5.5",
      modelProvider: "openai",
      effort: "high",
      serviceTier: null,
      text: "hello",
      skills: [{ name: "review", path: "/skills/review" }],
      images: [
        {
          name: "example.png",
          mimeType: "image/png",
          bytes: draft.images[0]!.bytes,
        },
      ],
    },
  );
});

test("buildSendMessagePayload includes browser annotation input", () => {
  const browserAnnotation = {
    version: 1 as const,
    revision: 1,
    id: "draft-annotation-1",
    threadId: "thread-1",
    source: {
      type: "browser_dom" as const,
      annotationSessionId: "annotation-1",
      browserTabId: "browser-tab-1",
      page: {
        url: "https://example.com/settings",
        title: "Settings",
      },
    },
    comment: "Tighten this copy",
    createdAtMs: 1_700_000_000_000,
    selections: [
      {
        id: "selection-1",
        summary: "Save changes",
        selectorHint: "button#save",
        role: "button",
        bounds: { x: 10, y: 20, width: 120, height: 32 },
      },
    ],
  };

  assert.deepEqual(
    buildSendMessagePayload({
      draft: {
        text: "",
        skills: [],
        images: [],
        annotations: [browserAnnotation],
      },
      thread: makeThread(),
      threadId: "thread-1",
    }).annotations,
    [browserAnnotation],
  );
});

test("applyRunConfigOverride uses pending config for immediate sends", () => {
  const thread = makeThread({
    model: "gpt-5",
    reasoningEffort: "medium",
  });

  assert.deepEqual(
    buildSendMessagePayload({
      draft: {
        text: "next",
        skills: [],
        images: [],
      },
      thread: applyRunConfigOverride(thread, {
        model: "gpt-5.5",
        modelProvider: "modelhub",
        reasoningEffort: "high",
        serviceTier: "priority",
        contextWindow: 128000,
        maxContextWindow: 256000,
        autoCompactTokenLimit: 90000,
      }),
      threadId: "thread-1",
    }),
    {
      threadId: "thread-1",
      model: "gpt-5.5",
      modelProvider: "modelhub",
      effort: "high",
      serviceTier: "priority",
      text: "next",
      skills: [],
      images: [],
    },
  );
});

test("buildSendMessagePayload uses the latest run config even while active", () => {
  assert.deepEqual(
    buildSendMessagePayload({
      draft: {
        text: "next",
        skills: [],
        images: [],
      },
      thread: makeThread({
        lifecycleStatus: { type: "active", activeFlags: ["running"] },
        model: "gpt-5.6",
        modelProvider: "modelhub",
        reasoningEffort: "medium",
        serviceTier: "priority",
      }),
      threadId: "thread-1",
    }),
    {
      threadId: "thread-1",
      model: "gpt-5.6",
      modelProvider: "modelhub",
      effort: "medium",
      serviceTier: "priority",
      text: "next",
      skills: [],
      images: [],
    },
  );
});

test("applyRunConfigOverride preserves explicit provider-neutral selection", () => {
  const thread = makeThread({
    model: "gpt-5",
    modelProvider: "openai",
    reasoningEffort: "medium",
  });

  assert.deepEqual(
    buildSendMessagePayload({
      draft: {
        text: "next",
        skills: [],
        images: [],
      },
      thread: applyRunConfigOverride(thread, {
        model: "gpt-5.6",
        modelProvider: null,
        reasoningEffort: "high",
        serviceTier: null,
        contextWindow: 128000,
        maxContextWindow: 256000,
        autoCompactTokenLimit: 90000,
      }),
      threadId: "thread-1",
    }),
    {
      threadId: "thread-1",
      model: "gpt-5.6",
      modelProvider: null,
      effort: "high",
      serviceTier: null,
      text: "next",
      skills: [],
      images: [],
    },
  );
});

test("applyRunConfigSelectionToThread keeps null model provider explicit", () => {
  assert.equal(
    applyRunConfigSelectionToThread(
      makeThread({
        model: "gpt-5",
        modelProvider: "openai",
        reasoningEffort: "medium",
      }),
      {
        model: "gpt-5.6",
        modelProvider: null,
        reasoningEffort: "high",
        serviceTier: null,
      },
    ).modelProvider,
    null,
  );
});

test("buildSendMessagePayload preserves inherited run config as null overrides", () => {
  assert.deepEqual(
    buildSendMessagePayload({
      draft: {
        text: "next",
        skills: [],
        images: [],
      },
      thread: makeThread({
        model: null,
        reasoningEffort: null,
      }),
      threadId: "thread-1",
    }),
    {
      threadId: "thread-1",
      model: null,
      modelProvider: "openai",
      effort: null,
      serviceTier: null,
      text: "next",
      skills: [],
      images: [],
    },
  );
});

test("buildSendMessagePayload omits an unknown service tier", () => {
  const thread = makeThread();
  delete thread.serviceTier;

  const payload = buildSendMessagePayload({
    draft: {
      text: "next",
      skills: [],
      images: [],
    },
    thread,
    threadId: "thread-1",
  });

  assert.equal(Object.hasOwn(payload, "serviceTier"), false);
});

test("buildSendMessagePayload targets the selected cp_http_api project root", () => {
  const cpHttpApiRoot = makeThread({
    id: "cp-http-api-root",
    cwd: "/work/project",
    agentPath: "/cp_http_api",
  });
  const workspaceRoot = makeThread({
    id: "workspace-root",
    cwd: "/work/project",
    agentPath: null,
  });
  const otherRoot = makeThread({
    id: "other-root",
    cwd: "/work/project",
    agentPath: "/other_api",
  });
  const sidebar = buildProjectAgentSidebar([
    cpHttpApiRoot,
    workspaceRoot,
    otherRoot,
  ]);
  const project = findProjectByRootIdentity(
    sidebar.projects,
    "/work/project",
    "/cp_http_api",
  );

  assert.equal(project?.tree.threadId, "cp-http-api-root");
  assert.equal(
    buildSendMessagePayload({
      draft: {
        text: "continue",
        skills: [],
        images: [],
      },
      thread: cpHttpApiRoot,
      threadId: project!.tree.threadId,
    }).threadId,
    "cp-http-api-root",
  );
});
