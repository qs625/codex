const assert = require("node:assert/strict");
const test = require("node:test");

const {
  findAppAnnotationAcknowledgementInThread,
} = require("./appAnnotationHistory.cjs");

const record = {
  requestId: "request-1",
  destinationPath: "/self",
  selfThreadId: "self-thread",
  payload: { selections: [{ id: "selection-1" }] },
};

test("typed App annotation positive match returns a real turn acknowledgement", () => {
  const result = findAppAnnotationAcknowledgementInThread(
    record,
    {
      id: "self-thread",
      turns: [
        {
          id: "turn-1",
          status: "completed",
          items: [
            {
              type: "userMessage",
              content: [
                {
                  type: "appAnnotation",
                  requestId: "request-1",
                  destinationPath: "/self",
                },
              ],
            },
          ],
        },
      ],
    },
    "2026-10-29T08:00:00.000Z",
  );
  assert.equal(result.ackId, "turn-1");
  assert.equal(result.requestId, "request-1");
});

test("typed accepted input without completion remains unresolved", () => {
  assert.equal(
    findAppAnnotationAcknowledgementInThread(
      record,
      {
        id: "self-thread",
        turns: [
          {
            id: "turn-accepted",
            status: "inProgress",
            items: [
              {
                type: "userMessage",
                content: [
                  {
                    type: "appAnnotation",
                    requestId: "request-1",
                    destinationPath: "/self",
                  },
                ],
              },
            ],
          },
        ],
      },
      "2026-10-29T08:00:00.000Z",
    ),
    null,
  );
});

test("history absence is unresolved rather than negative evidence", () => {
  assert.equal(
    findAppAnnotationAcknowledgementInThread(
      record,
      { id: "self-thread", turns: [] },
      "2026-10-29T08:00:00.000Z",
    ),
    null,
  );
});

test("wrong-thread and invalid target reconciliation are rejected", () => {
  assert.throws(
    () =>
      findAppAnnotationAcknowledgementInThread(
        record,
        { id: "other-thread", turns: [] },
        "2026-10-29T08:00:00.000Z",
      ),
    /not bound to exact \/self/,
  );
  assert.throws(
    () =>
      findAppAnnotationAcknowledgementInThread(
        { ...record, destinationPath: "/other" },
        { id: "self-thread", turns: [] },
        "2026-10-29T08:00:00.000Z",
      ),
    /identity is invalid/,
  );
});
