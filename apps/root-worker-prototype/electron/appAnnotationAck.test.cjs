const assert = require("node:assert/strict");
const test = require("node:test");

const {
  findAppAnnotationAcknowledgementInThread,
} = require("./appAnnotationAck.cjs");

function record() {
  return {
    requestId: "request-1",
    destinationPath: "/self",
    selfThreadId: "self-thread",
    payload: {
      annotations: [{ id: "one" }, { id: "two" }],
    },
  };
}

function thread(content) {
  return {
    id: "self-thread",
    turns: [
      {
        id: "turn-1",
        status: "completed",
        items: [{ type: "userMessage", content }],
      },
    ],
  };
}

test("ack requires every annotation id from the exact request", () => {
  assert.equal(
    findAppAnnotationAcknowledgementInThread(
      record(),
      thread([
        {
          type: "appAnnotation",
          requestId: "request-1",
          annotationId: "one",
        },
      ]),
      "2026-10-29T00:00:00.000Z",
    ),
    null,
  );
  const acknowledgement = findAppAnnotationAcknowledgementInThread(
    record(),
    thread([
      {
        type: "appAnnotation",
        requestId: "request-1",
        annotationId: "one",
      },
      {
        type: "appAnnotation",
        requestId: "request-1",
        annotationId: "two",
      },
    ]),
    "2026-10-29T00:00:00.000Z",
  );
  assert.equal(acknowledgement.annotationCount, 2);
});

test("ack rejects duplicate expected ids", () => {
  const duplicate = record();
  duplicate.payload.annotations[1].id = "one";
  assert.throws(
    () =>
      findAppAnnotationAcknowledgementInThread(
        duplicate,
        thread([]),
        "2026-10-29T00:00:00.000Z",
      ),
    /payload is invalid/,
  );
});
