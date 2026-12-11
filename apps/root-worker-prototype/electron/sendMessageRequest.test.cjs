const test = require("node:test");
const assert = require("node:assert/strict");

const {
  buildSteerRequest,
  buildThreadInputRequest,
} = require("./sendMessageRequest.cjs");

test("active-turn app annotation stays typed through the IPC request boundary", () => {
  const request = buildSteerRequest({
    threadId: "thread-1",
    expectedTurnId: "turn-1",
    text: "",
    annotations: [
      {
        version: 1,
        id: "annotation-1",
        destinationThreadId: "thread-1",
        source: {
          type: "app_dom",
          surface: "morpheus_app",
        },
        comment: "Keep this annotation typed.",
        selections: [{
          id: "selection-1",
          ordinal: 1,
          summary: "User message",
          comment: "Keep this annotation typed.",
          descriptor: {
            surface: "morpheus_app",
            region: "conversation",
            tag: "article",
            role: "article",
            label: "User message",
            textExcerpt: null,
            ancestryHints: [],
          },
        }],
      },
    ],
    skills: [],
    images: [],
  });

  assert.deepEqual(request, {
    method: "turn/steer",
    params: {
      threadId: "thread-1",
      expectedTurnId: "turn-1",
      input: [
        {
          type: "conversationAnnotation",
          id: "annotation-1",
          destinationThreadId: "thread-1",
          source: {
            type: "app_dom",
            surface: "morpheus_app",
          },
          comment: "Keep this annotation typed.",
          selections: [{
            type: "app_dom",
            id: "selection-1",
            ordinal: 1,
            summary: "User message",
            comment: "Keep this annotation typed.",
            descriptor: {
              surface: "morpheus_app",
              region: "conversation",
              tag: "article",
              role: "article",
              label: "User message",
              textExcerpt: null,
              ancestryHints: [],
            },
          }],
        },
      ],
    },
  });
});

test("queueForNextTurn is forwarded and omitted when unset", () => {
  const queued = buildSteerRequest({
    threadId: "thread-1",
    expectedTurnId: "turn-1",
    queueForNextTurn: true,
    text: "queued while retrying",
    skills: [],
    images: [],
  });
  assert.equal(queued.params.queueForNextTurn, true);

  const plain = buildSteerRequest({
    threadId: "thread-1",
    expectedTurnId: "turn-1",
    text: "steer",
    skills: [],
    images: [],
  });
  assert.equal(Object.hasOwn(plain.params, "queueForNextTurn"), false);
});

test("inter-agent input uses turn-agnostic thread/input", () => {
  const request = buildThreadInputRequest({
    threadId: "thread-9",
    text: "  status?  ",
  });

  assert.equal(request.method, "thread/input");
  assert.deepEqual(request.params, {
    threadId: "thread-9",
    input: [{ type: "text", text: "status?", text_elements: [] }],
  });
});
