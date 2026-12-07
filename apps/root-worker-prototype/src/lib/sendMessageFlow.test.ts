import test from "node:test";
import assert from "node:assert/strict";

import {
  beginThreadMessageSubmission,
  createThreadMessageSubmissionGate,
  submitThreadMessage,
  type SendMessagePayload,
} from "./sendMessageFlow";
import {
  consumeSubmittedComposerDraft,
  type ComposerDraft,
  type ComposerDraftsByThreadId,
} from "./composerDraft";
import type { Thread, Turn } from "../types";

function makeDraft(): ComposerDraft {
  return {
    text: "  continue  ",
    skills: [],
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
}

test("file reading stays inside the pending gate and uses the captured snapshot/thread", async () => {
  const gate = createThreadMessageSubmissionGate();
  let resolveRead!: (bytes: ArrayBuffer) => void;
  const pendingRead = new Promise<ArrayBuffer>((resolve) => { resolveRead = resolve; });
  const file = {
    size: 1,
    slice: () => new Blob(["x"]),
    arrayBuffer: () => pendingRead,
  } as unknown as File;
  const draft: ComposerDraft = {
    text: "", skills: [], images: [],
    files: [{ id: "file-1", name: "same.txt", byteSize: 1, file }],
  };
  const attempt = beginThreadMessageSubmission(gate, draft);
  assert.ok(attempt);
  const sent: SendMessagePayload[] = [];
  const consumed: string[] = [];
  const completion = submitThreadMessage({
    attempt, thread: makeThread(), threadId: "captured-thread", submissionGate: gate,
    sendMessage: async (payload) => { sent.push(payload); return {}; },
    applyTurn: () => {},
    consumeDraft: (threadId, snapshot) => {
      assert.equal(snapshot, draft);
      consumed.push(threadId);
    },
  });
  assert.equal(beginThreadMessageSubmission(gate, draft), null);
  assert.equal(sent.length, 0);
  resolveRead(new TextEncoder().encode("x").buffer);
  assert.equal(await completion, true);
  assert.equal(sent[0].threadId, "captured-thread");
  assert.equal(sent[0].files?.[0].name, "same.txt");
  assert.deepEqual(consumed, ["captured-thread"]);
});

test("one invalid file prevents IPC, preserves the draft, and releases its submission gate", async () => {
  const gate = createThreadMessageSubmissionGate();
  const good = new File(["good"], "good.txt");
  const bad = new File([Uint8Array.from([0xff])], "bad.bin");
  const draft: ComposerDraft = {
    text: "keep", skills: [], images: [],
    files: [good, bad].map((file, i) => ({ id: String(i), name: file.name, byteSize: file.size, file })),
  };
  const attempt = beginThreadMessageSubmission(gate, draft);
  assert.ok(attempt);
  let calls = 0;
  await assert.rejects(submitThreadMessage({
    attempt, thread: makeThread(), threadId: "a", submissionGate: gate,
    sendMessage: async () => { calls++; return {}; },
    applyTurn: () => { calls++; },
    consumeDraft: () => { calls++; },
  }), /bad.bin/);
  assert.equal(calls, 0);
  assert.equal(draft.text, "keep");
  assert.equal(draft.files?.length, 2);
  assert.ok(beginThreadMessageSubmission(gate, draft));
});

function makeThread(): Thread {
  return {
    id: "cp-http-api-root",
    sessionId: "session-1",
    forkedFromId: null,
    preview: "",
    ephemeral: false,
    modelProvider: "openai",
    model: "gpt-5",
    reasoningEffort: "high",
    createdAt: 1,
    updatedAt: 1,
    lifecycleStatus: { type: "final", result: { type: "completed" } },
    path: null,
    cwd: "/work/project",
    cliVersion: "test",
    source: "appServer",
    threadSource: null,
    agentNickname: null,
    agentRole: null,
    agentPath: "/cp_http_api",
    gitInfo: null,
    name: null,
    skills: [],
    turns: [],
  };
}

function makeTurn(): Turn {
  return {
    id: "turn-1",
    items: [],
    itemsView: "notLoaded",
    status: "inProgress",
    error: null,
    startedAt: null,
    completedAt: null,
    durationMs: null,
  };
}

function makeAnnotationDraft(
  sourceType: "browser_dom" | "app_dom" = "browser_dom",
): ComposerDraft {
  const shared = {
    version: 1 as const,
    revision: 1,
    id: `annotation-${sourceType}`,
    threadId: "cp-http-api-root",
    comment: "Clarify this.",
    createdAtMs: 1,
  };
  return {
    text: "",
    skills: [],
    images: [],
    annotations: [
      sourceType === "browser_dom"
        ? {
            ...shared,
            source: {
              type: "browser_dom",
              annotationSessionId: "session-1",
              browserTabId: "tab-1",
              page: { url: "https://example.com", title: "Example" },
            },
            selections: [
              {
                id: "selection-1",
                summary: "Save",
                selectorHint: "button",
                role: "button",
                bounds: { x: 0, y: 0, width: 10, height: 10 },
              },
            ],
          }
        : {
            ...shared,
            source: { type: "app_dom", surface: "morpheus_app" },
            selections: [
              {
                id: "selection-1",
                ordinal: 1,
                summary: "Assistant response",
                comment: "Clarify this.",
                descriptor: {
                  surface: "morpheus_app",
                  region: "conversation",
                  tag: "article",
                  role: "article",
                  label: "Assistant response",
                  textExcerpt: null,
                  ancestryHints: [],
                },
              },
            ],
          },
    ],
  };
}

test("submitThreadMessage sends to the selected thread without subscribing", async () => {
  const calls: string[] = [];
  const sentPayloads: SendMessagePayload[] = [];
  const appliedTurns: Array<{ threadId: string; turn: Turn }> = [];
  const revokedImages: string[] = [];
  const clearedDrafts: string[] = [];
  const turn = makeTurn();
  const submissionGate = createThreadMessageSubmissionGate();
  const draft = makeDraft();
  const attempt = beginThreadMessageSubmission(submissionGate, draft);
  assert.ok(attempt);

  const result = await submitThreadMessage({
    attempt,
    thread: makeThread(),
    threadId: "cp-http-api-root",
    submissionGate,
    sendMessage: async (payload) => {
      calls.push(`send:${payload.threadId}`);
      sentPayloads.push(payload);
      return { turn };
    },
    applyTurn: (threadId, responseTurn) => {
      calls.push(`apply:${threadId}:${responseTurn.id}`);
      appliedTurns.push({ threadId, turn: responseTurn });
    },
    consumeDraft: (threadId, submittedDraft) => {
      for (const image of submittedDraft.images) {
        calls.push(`revoke:${image.id}`);
        revokedImages.push(image.id);
      }
      calls.push(`clear:${threadId}`);
      clearedDrafts.push(threadId);
    },
  });

  assert.equal(result, true);
  assert.deepEqual(calls, [
    "send:cp-http-api-root",
    "apply:cp-http-api-root:turn-1",
    "revoke:image-1",
    "clear:cp-http-api-root",
  ]);
  assert.equal(sentPayloads[0]?.threadId, "cp-http-api-root");
  assert.equal(sentPayloads[0]?.text, "continue");
  assert.equal(appliedTurns[0]?.turn, turn);
  assert.deepEqual(revokedImages, ["image-1"]);
  assert.deepEqual(clearedDrafts, ["cp-http-api-root"]);
});

test("submitThreadMessage forwards queueForNextTurn to the IPC payload", async () => {
  const submissionGate = createThreadMessageSubmissionGate();
  const draft = makeDraft();
  const attempt = beginThreadMessageSubmission(submissionGate, draft);
  assert.ok(attempt);
  const sentPayloads: SendMessagePayload[] = [];

  await submitThreadMessage({
    attempt,
    thread: makeThread(),
    threadId: "cp-http-api-root",
    submissionGate,
    sendMessage: async (payload) => {
      sentPayloads.push(payload);
      return {};
    },
    applyTurn: () => {},
    consumeDraft: () => {},
    queueForNextTurn: true,
  });

  assert.equal(sentPayloads[0]?.queueForNextTurn, true);
});

test("submitThreadMessage leaves draft and images intact when send fails", async () => {
  const calls: string[] = [];
  const submissionGate = createThreadMessageSubmissionGate();
  const draft = makeDraft();
  const attempt = beginThreadMessageSubmission(submissionGate, draft);
  assert.ok(attempt);

  await assert.rejects(
    submitThreadMessage({
      attempt,
      thread: makeThread(),
      threadId: "cp-http-api-root",
      submissionGate,
      sendMessage: async () => {
        calls.push("send");
        throw new Error("send failed");
      },
      applyTurn: () => calls.push("apply"),
      consumeDraft: () => calls.push("consume"),
    }),
    /send failed/,
  );

  assert.deepEqual(calls, ["send"]);
});

test("annotation submission clears only after confirmed send success and survives failure", async () => {
  for (const sourceType of ["browser_dom", "app_dom"] as const) {
    const successfulDraft = makeAnnotationDraft(sourceType);
    const successfulGate = createThreadMessageSubmissionGate();
    const successfulAttempt = beginThreadMessageSubmission(
      successfulGate,
      successfulDraft,
    );
    assert.ok(successfulAttempt);
    let consumed = false;
    await submitThreadMessage({
      attempt: successfulAttempt,
      thread: makeThread(),
      threadId: "cp-http-api-root",
      submissionGate: successfulGate,
      sendMessage: async (payload) => {
        assert.deepEqual(
          payload.annotations?.map((annotation) => ({
            destinationThreadId: annotation.destinationThreadId,
            sourceType: annotation.source.type,
          })),
          [{ destinationThreadId: "cp-http-api-root", sourceType }],
        );
        return {};
      },
      applyTurn: () => {},
      consumeDraft: () => {
        consumed = true;
      },
    });
    assert.equal(consumed, true);

    const failedDraft = makeAnnotationDraft(sourceType);
    const failedGate = createThreadMessageSubmissionGate();
    const failedAttempt = beginThreadMessageSubmission(
      failedGate,
      failedDraft,
    );
    assert.ok(failedAttempt);
    consumed = false;
    await assert.rejects(
      submitThreadMessage({
        attempt: failedAttempt,
        thread: makeThread(),
        threadId: "cp-http-api-root",
        submissionGate: failedGate,
        sendMessage: async () => {
          throw new Error("turn/start rejected");
        },
        applyTurn: () => {},
        consumeDraft: () => {
          consumed = true;
        },
      }),
      /turn\/start rejected/,
    );
    assert.equal(consumed, false);
    assert.ok(beginThreadMessageSubmission(failedGate, failedDraft));
  }
});

test("submitThreadMessage owns one pending attempt across repeated submit triggers", async () => {
  const gate = createThreadMessageSubmissionGate();
  const draft = makeDraft();
  const calls: string[] = [];
  const sendState: {
    resolve: ((response: { turn?: Turn | null }) => void) | null;
  } = { resolve: null };
  const pendingSend = new Promise<{ turn?: Turn | null }>((resolve) => {
    sendState.resolve = resolve;
  });
  const attempt = beginThreadMessageSubmission(gate, draft);
  assert.ok(attempt);
  const args = {
    attempt,
    thread: makeThread(),
    threadId: "cp-http-api-root",
    submissionGate: gate,
    sendMessage: async () => {
      calls.push("send");
      return pendingSend;
    },
    applyTurn: () => calls.push("apply"),
    consumeDraft: () => calls.push("consume"),
  };

  const keyboardAttempt = submitThreadMessage(args);
  const buttonAttempt = beginThreadMessageSubmission(gate, draft);

  await Promise.resolve();
  assert.deepEqual(calls, ["send"]);
  assert.equal(buttonAttempt, null);

  assert.ok(sendState.resolve);
  sendState.resolve({});
  assert.equal(await keyboardAttempt, true);
  assert.deepEqual(calls, ["send", "consume"]);

  assert.equal(beginThreadMessageSubmission(gate, draft), null);
  assert.deepEqual(calls, ["send", "consume"]);
});

test("a rejected duplicate does not settle the accepted submission UI policy", async () => {
  const gate = createThreadMessageSubmissionGate();
  const draft = makeDraft();
  let isSending = false;
  let error: string | null = "existing error";
  const sendState: {
    resolve: ((response: { turn?: Turn | null }) => void) | null;
  } = { resolve: null };
  const pendingSend = new Promise<{ turn?: Turn | null }>((resolve) => {
    sendState.resolve = resolve;
  });
  const startSubmission = () => {
    const attempt = beginThreadMessageSubmission(gate, draft);
    if (!attempt) {
      return null;
    }
    isSending = true;
    error = null;
    return submitThreadMessage({
      attempt,
      thread: makeThread(),
      threadId: "cp-http-api-root",
      submissionGate: gate,
      sendMessage: () => pendingSend,
      applyTurn: () => {},
      consumeDraft: () => {},
    }).finally(() => {
      isSending = false;
    });
  };

  const firstSubmission = startSubmission();
  assert.ok(firstSubmission);
  error = "transport still pending";

  assert.equal(startSubmission(), null);
  assert.equal(isSending, true);
  assert.equal(error, "transport still pending");

  assert.ok(sendState.resolve);
  sendState.resolve({});
  assert.equal(await firstSubmission, true);
  assert.equal(isSending, false);
});

test("submitThreadMessage releases a rejected attempt for retry", async () => {
  const gate = createThreadMessageSubmissionGate();
  const draft = makeDraft();
  let sendCount = 0;
  const sendMessage = async () => {
    sendCount += 1;
    if (sendCount === 1) {
      throw new Error("send failed");
    }
    return {};
  };
  const submit = () => {
    const attempt = beginThreadMessageSubmission(gate, draft);
    assert.ok(attempt);
    return submitThreadMessage({
      attempt,
      thread: makeThread(),
      threadId: "cp-http-api-root",
      submissionGate: gate,
      sendMessage,
      applyTurn: () => {},
      consumeDraft: () => {},
    });
  };

  await assert.rejects(submit(), /send failed/);
  assert.equal(await submit(), true);
  assert.equal(sendCount, 2);
});

test("submitThreadMessage consumes an equivalent new draft reference after acceptance", async () => {
  const gate = createThreadMessageSubmissionGate();
  const submittedDraft = makeDraft();
  let drafts: ComposerDraftsByThreadId = {
    "cp-http-api-root": submittedDraft,
  };
  const sendState: {
    resolve: ((response: { turn?: Turn | null }) => void) | null;
  } = { resolve: null };
  const pendingSend = new Promise<{ turn?: Turn | null }>((resolve) => {
    sendState.resolve = resolve;
  });
  const attempt = beginThreadMessageSubmission(gate, submittedDraft);
  assert.ok(attempt);
  const submission = submitThreadMessage({
    attempt,
    thread: makeThread(),
    threadId: "cp-http-api-root",
    submissionGate: gate,
    sendMessage: () => pendingSend,
    applyTurn: () => {},
    consumeDraft: (threadId, draft) => {
      drafts = consumeSubmittedComposerDraft(drafts, threadId, draft)
        .draftsByThreadId;
    },
  });

  drafts = {
    "cp-http-api-root": {
      text: submittedDraft.text,
      skills: [...submittedDraft.skills],
      images: [...submittedDraft.images],
    },
  };
  assert.ok(sendState.resolve);
  sendState.resolve({});

  assert.equal(await submission, true);
  assert.equal(drafts["cp-http-api-root"], undefined);
});

test("submitThreadMessage preserves content appended while the request is pending", async () => {
  const gate = createThreadMessageSubmissionGate();
  const submittedDraft = makeDraft();
  const addedImage = {
    ...submittedDraft.images[0]!,
    id: "image-2",
    previewUrl: "blob:added",
  };
  let drafts: ComposerDraftsByThreadId = {
    "cp-http-api-root": submittedDraft,
  };
  const sendState: {
    resolve: ((response: { turn?: Turn | null }) => void) | null;
  } = { resolve: null };
  const pendingSend = new Promise<{ turn?: Turn | null }>((resolve) => {
    sendState.resolve = resolve;
  });
  const attempt = beginThreadMessageSubmission(gate, submittedDraft);
  assert.ok(attempt);
  const submission = submitThreadMessage({
    attempt,
    thread: makeThread(),
    threadId: "cp-http-api-root",
    submissionGate: gate,
    sendMessage: () => pendingSend,
    applyTurn: () => {},
    consumeDraft: (threadId, draft) => {
      drafts = consumeSubmittedComposerDraft(drafts, threadId, draft)
        .draftsByThreadId;
    },
  });

  const newerDraft = {
    text: `${submittedDraft.text} keep typing`,
    skills: submittedDraft.skills,
    images: [...submittedDraft.images, addedImage],
  };
  drafts = { "cp-http-api-root": newerDraft };
  assert.ok(sendState.resolve);
  sendState.resolve({});

  assert.equal(await submission, true);
  assert.deepEqual(drafts["cp-http-api-root"], {
    text: " keep typing",
    skills: [],
    images: [addedImage],
  });
  const nextAttempt = beginThreadMessageSubmission(
    gate,
    drafts["cp-http-api-root"]!,
  );
  assert.ok(nextAttempt);
});

test("submitThreadMessage keeps accepted ownership when local cleanup fails", async () => {
  const gate = createThreadMessageSubmissionGate();
  const draft = makeDraft();
  const attempt = beginThreadMessageSubmission(gate, draft);
  assert.ok(attempt);

  await assert.rejects(
    submitThreadMessage({
      attempt,
      thread: makeThread(),
      threadId: "cp-http-api-root",
      submissionGate: gate,
      sendMessage: async () => ({}),
      applyTurn: () => {},
      consumeDraft: () => {
        throw new Error("cleanup failed");
      },
    }),
    /cleanup failed/,
  );

  assert.equal(beginThreadMessageSubmission(gate, draft), null);
});

test("submitThreadMessage allows intentional same-text drafts as new attempts", async () => {
  const gate = createThreadMessageSubmissionGate();
  const sentPayloads: SendMessagePayload[] = [];
  const submit = (draft: ComposerDraft) => {
    const attempt = beginThreadMessageSubmission(gate, draft);
    assert.ok(attempt);
    return submitThreadMessage({
      attempt,
      thread: makeThread(),
      threadId: "cp-http-api-root",
      submissionGate: gate,
      sendMessage: async (payload) => {
        sentPayloads.push(payload);
        return {};
      },
      applyTurn: () => {},
      consumeDraft: () => {},
    });
  };

  assert.equal(await submit(makeDraft()), true);
  assert.equal(await submit(makeDraft()), true);
  assert.deepEqual(
    sentPayloads.map((payload) => payload.text),
    ["continue", "continue"],
  );
});
