const test = require("node:test");
const assert = require("node:assert/strict");

const {
  buildTurnInput,
  readTurnStartResponse,
} = require("./turnInput.cjs");

test("buildTurnInput uses app-server image url field", () => {
  const input = buildTurnInput({
    text: "  describe this  ",
    skills: [
      { name: "alpha", path: "/tmp/alpha" },
      { name: "", path: "/tmp/ignored" },
    ],
    images: [
      {
        name: "example.png",
        mimeType: "image/png",
        bytes: Uint8Array.from([0, 0, 0]).buffer,
      },
      { name: "ignored.png", mimeType: "", bytes: null },
    ],
  });

  assert.deepEqual(input, [
    {
      type: "skill",
      name: "alpha",
      path: "/tmp/alpha",
    },
    {
      type: "text",
      text: "describe this",
      text_elements: [],
    },
    {
      type: "image",
      url: "data:image/png;base64,AAAA",
    },
  ]);
});

test("buildTurnInput emits one bounded structured browser annotation", () => {
  const input = buildTurnInput({
    threadId: "thread-1",
    text: "",
    annotations: [
      {
        version: 1,
        id: "draft-1",
        threadId: "thread-1",
        source: {
          type: "browser_dom",
          browserTabId: "tab-1",
          annotationSessionId: "session-1",
          page: {
            url: `https://example.com/${"u".repeat(3_000)}`,
            title: "Dashboard",
          },
        },
        comment: "Make this clearer.",
        selections: [
          {
            id: "selection-1",
            summary: "Conversion chart",
            selectorHint: "section#conversion.chart",
            role: "region",
            bounds: { x: 1, y: 2, width: 3, height: 4 },
          },
        ],
      },
    ],
    skills: [],
    images: [],
  });

  assert.equal(input.length, 1);
  assert.deepEqual(input[0], {
    type: "conversationAnnotation",
    id: "draft-1",
    destinationThreadId: "thread-1",
    source: {
      type: "browser_dom",
      annotationSessionId: "session-1",
      browserTabId: "tab-1",
      pageUrl: `https://example.com/${"u".repeat(2_028)}`,
      pageTitle: "Dashboard",
    },
    comment: "Make this clearer.",
    selections: [
      {
        type: "browser_dom",
        id: "selection-1",
        summary: "Conversion chart",
        selectorHint: "section#conversion.chart",
        role: "region",
      },
    ],
  });
});

test("buildTurnInput rejects annotations for another thread", () => {
  assert.throws(
    () =>
      buildTurnInput({
        threadId: "thread-1",
        text: "",
        annotations: [
          {
            version: 1,
            threadId: "thread-2",
            source: {
              type: "browser_dom",
              browserTabId: "tab-1",
              annotationSessionId: "session-1",
              page: { url: "https://example.com", title: "Example" },
            },
            comment: "",
            selections: [],
          },
        ],
      }),
    /does not match the destination thread/,
  );
});

test("buildTurnInput emits text and typed App DOM annotation together", () => {
  const input = buildTurnInput({
    threadId: "self-thread",
    text: "duplicate text must not be emitted",
    annotations: [{
      version: 1,
      revision: 1,
      id: "annotation-1",
      threadId: "self-thread",
      source: { type: "app_dom", surface: "morpheus_app" },
      selections: [{
        id: "selection-1",
        ordinal: 3,
        summary: "Assistant response",
        comment: "Increase the spacing.",
        descriptor: {
          surface: "morpheus_app",
          region: "conversation",
          tag: "article",
          role: "article",
          label: "Assistant response",
          textExcerpt: null,
          ancestryHints: ["main[role=main"],
        },
      }],
      comment: "Increase the spacing.",
    }],
    skills: [],
    images: [],
  });

  assert.deepEqual(input, [
    {
      type: "text",
      text: "duplicate text must not be emitted",
      text_elements: [],
    },
    {
      type: "conversationAnnotation",
      id: "annotation-1",
      destinationThreadId: "self-thread",
      source: { type: "app_dom", surface: "morpheus_app" },
      selections: [{
        type: "app_dom",
        id: "selection-1",
        ordinal: 3,
        summary: "Assistant response",
        comment: "Increase the spacing.",
        descriptor: {
          surface: "morpheus_app",
          region: "conversation",
          tag: "article",
          role: "article",
          label: "Assistant response",
          textExcerpt: null,
          ancestryHints: ["main[role=main"],
        },
      }],
      comment: "Increase the spacing.",
    },
  ]);
});

test("buildTurnInput safely defaults legacy App DOM selection identity fields", () => {
  const [annotation] = buildTurnInput({
    threadId: "self-thread",
    text: "",
    annotations: [{
      version: 1,
      revision: 1,
      id: "legacy-annotation",
      threadId: "self-thread",
      source: { type: "app_dom", surface: "morpheus_app" },
      selections: [{
        id: "legacy-selection",
        summary: "Legacy target",
        descriptor: {
          surface: "morpheus_app",
          region: "conversation",
          tag: "article",
          role: null,
          label: "Legacy target",
          textExcerpt: null,
          ancestryHints: [],
        },
      }],
      comment: "Legacy batch comment",
    }],
    skills: [],
    images: [],
  });

  assert.equal(annotation.selections[0].ordinal, 0);
  assert.equal(annotation.selections[0].comment, "");
});

test("readTurnStartResponse unwraps the real turn/start response shape", () => {
  const turn = { id: "turn-1", status: "completed" };
  assert.equal(readTurnStartResponse({ turn }), turn);
  assert.throws(
    () => readTurnStartResponse(turn),
    /turn\/start response must include a turn/,
  );
});
