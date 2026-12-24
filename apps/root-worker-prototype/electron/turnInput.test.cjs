const test = require("node:test");
const assert = require("node:assert/strict");

const { buildInterAgentInput, buildTurnInput } = require("./turnInput.cjs");
const { buildThreadInputRequest } = require("./sendMessageRequest.cjs");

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
        destinationThreadId: "thread-1",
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
            selectorHint:
              'main > section:nth-of-type(2) > button[aria-label="Save"]',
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
        selectorHint:
          'main > section:nth-of-type(2) > button[aria-label="Save"]',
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
            destinationThreadId: "thread-2",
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

test("turn/start JSON carries the canonical camel-case annotation destination", () => {
  const input = buildTurnInput({
    threadId: "thread-1",
    text: "",
    annotations: [
      {
        version: 1,
        id: "draft-1",
        destinationThreadId: "thread-1",
        source: {
          type: "browser_dom",
          browserTabId: "tab-1",
          annotationSessionId: "session-1",
          page: { url: "https://example.com", title: "Example" },
        },
        comment: "",
        selections: [
          {
            id: "selection-1",
            summary: "Save",
            selectorHint: "button",
            role: "button",
          },
        ],
      },
    ],
    skills: [],
    images: [],
  });
  const params = buildThreadInputRequest({ threadId: "thread-1", input }).params;
  const wire = JSON.parse(JSON.stringify(params));

  assert.equal(wire.input[0].destinationThreadId, "thread-1");
  assert.equal("destination_thread_id" in wire.input[0], false);
});

test("buildTurnInput emits text and typed App DOM annotation together", () => {
  const input = buildTurnInput({
    threadId: "self-thread",
    text: "duplicate text must not be emitted",
    annotations: [{
      version: 1,
      revision: 1,
      id: "annotation-1",
      destinationThreadId: "self-thread",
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
      destinationThreadId: "self-thread",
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

test("buildTurnInput bounds and validates App DOM ancestryHints", () => {
  const appAnnotation = {
    version: 1,
    id: "app-bounds",
    destinationThreadId: "thread-1",
    source: { type: "app_dom", surface: "morpheus_app" },
    selections: [{
      id: "selection-bounds",
      ordinal: 1,
      summary: "Assistant response",
      comment: "",
      descriptor: {
        surface: "morpheus_app",
        region: "conversation",
        tag: "article",
        role: "article",
        label: "Assistant response",
        textExcerpt: null,
        ancestryHints: "not-an-array",
      },
    }],
    comment: "",
  };
  const [nonArray] = buildTurnInput({
    threadId: "thread-1",
    text: "",
    annotations: [appAnnotation],
    skills: [],
    images: [],
  });
  assert.deepEqual(nonArray.selections[0].descriptor.ancestryHints, []);

  const [bounded] = buildTurnInput({
    threadId: "thread-1",
    text: "",
    annotations: [{
      ...appAnnotation,
      selections: [{
        ...appAnnotation.selections[0],
        descriptor: {
          ...appAnnotation.selections[0].descriptor,
          ancestryHints: ["a", "b", "c", "d", "e", "f", "x".repeat(400)],
        },
      }],
    }],
    skills: [],
    images: [],
  });
  assert.deepEqual(
    bounded.selections[0].descriptor.ancestryHints,
    ["a", "b", "c", "d", "e"],
  );

  const [longItem] = buildTurnInput({
    threadId: "thread-1",
    text: "",
    annotations: [{
      ...appAnnotation,
      selections: [{
        ...appAnnotation.selections[0],
        descriptor: {
          ...appAnnotation.selections[0].descriptor,
          ancestryHints: ["main[role=main", 7, "x".repeat(400)],
        },
      }],
    }],
    skills: [],
    images: [],
  });
  assert.deepEqual(
    longItem.selections[0].descriptor.ancestryHints,
    ["main[role=main", "", "x".repeat(320)],
  );
});

test("buildTurnInput binds multiple App and mixed annotations to the exact wire destination", () => {
  const appAnnotation = {
    version: 1,
    id: "app-1",
    destinationThreadId: "thread-1",
    source: { type: "app_dom", surface: "morpheus_app" },
    selections: [
      {
        id: "app-selection-1",
        ordinal: 1,
        summary: "Assistant response",
        comment: "",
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
    comment: "",
  };
  const browserAnnotation = {
    version: 1,
    id: "browser-1",
    destinationThreadId: "thread-1",
    source: {
      type: "browser_dom",
      browserTabId: "tab-1",
      annotationSessionId: "session-1",
      page: { url: "https://example.com", title: "Example" },
    },
    selections: [
      {
        id: "browser-selection-1",
        summary: "Save",
        selectorHint: "button",
        role: "button",
      },
    ],
    comment: "Clarify this.",
  };
  const input = buildTurnInput({
    threadId: "thread-1",
    text: "",
    annotations: [
      appAnnotation,
      { ...appAnnotation, id: "app-2" },
      browserAnnotation,
    ],
    skills: [],
    images: [],
  });

  assert.deepEqual(
    input.map((annotation) => ({
      id: annotation.id,
      sourceType: annotation.source.type,
      destination: annotation.destinationThreadId,
      hasSnakeDestination: "destination_thread_id" in annotation,
    })),
    [
      {
        id: "app-1",
        sourceType: "app_dom",
        destination: "thread-1",
        hasSnakeDestination: false,
      },
      {
        id: "app-2",
        sourceType: "app_dom",
        destination: "thread-1",
        hasSnakeDestination: false,
      },
      {
        id: "browser-1",
        sourceType: "browser_dom",
        destination: "thread-1",
        hasSnakeDestination: false,
      },
    ],
  );
  assert.equal(input[0].comment, "");
  assert.equal(input[0].selections.length, 1);
});

test("buildInterAgentInput builds the snake_case inter-agent envelope", () => {
  const input = buildInterAgentInput({
    authorPath: "/self",
    recipientPath: "/self/owner_dev",
    operation: "spawn_agent",
    content: "  do the work  ",
  });
  assert.deepEqual(input, {
    type: "inter_agent",
    author: "/self",
    recipient: "/self/owner_dev",
    operation: "spawn_agent",
    content: "do the work",
  });
});

test("buildInterAgentInput maps followup and rejects bad input", () => {
  assert.equal(
    buildInterAgentInput({
      authorPath: "/self",
      recipientPath: "/self/worker",
      operation: "followup_task",
      content: "status?",
    }).operation,
    "followup_task",
  );
  // Unknown operation degrades to "unknown" rather than throwing.
  assert.equal(
    buildInterAgentInput({
      authorPath: "/self",
      recipientPath: "/self/worker",
      operation: "bogus",
      content: "x",
    }).operation,
    "unknown",
  );
  // Relative author/recipient or empty content is a programming error.
  assert.throws(
    () => buildInterAgentInput({ authorPath: "self", recipientPath: "/self/w", operation: "followup_task", content: "x" }),
    /absolute/,
  );
  assert.throws(
    () => buildInterAgentInput({ authorPath: "/self", recipientPath: "/self/w", operation: "followup_task", content: "   " }),
    /content/,
  );
});
