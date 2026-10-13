import test from "node:test";
import assert from "node:assert/strict";

import {
  buildConversationSearchResults,
  buildConversationSearchResultsAsync,
  findCaseInsensitiveTextMatches,
  getNextConversationSearchIndex,
  MAX_SEARCH_QUERY_CHARS,
  SEARCH_TEXT_CHUNK_CHARS,
} from "./conversationSearch";
import { buildConversationCells } from "./conversationCompact";
import type { ConversationCell, ConversationEntry } from "../types";

function makeEntry(
  id: string,
  text: string,
  fields: Partial<ConversationEntry> = {},
): ConversationEntry {
  return {
    id,
    kind: "message",
    author: "Codex",
    role: "agent",
    text,
    timestamp: "09:41",
    attachments: [],
    ...fields,
  };
}

function makeCell(
  id: string,
  entries: ConversationEntry[],
  kind: ConversationCell["kind"] = "message",
): ConversationCell {
  return { id, kind, entries };
}

function search(cells: ConversationCell[], query: string) {
  return buildConversationSearchResults(cells, query).results;
}

test("returns no conversation search results for blank queries", () => {
  const cells = [makeCell("cell-1", [makeEntry("entry-1", "hello world")])];

  assert.deepEqual(buildConversationSearchResults(cells, "  "), {
    results: [],
    limited: false,
    queryIssue: null,
  });
});

test("matches conversation text case-insensitively in display order", () => {
  const cells = [
    makeCell("cell-1", [makeEntry("entry-1", "Alpha beta alpha")]),
    makeCell("cell-2", [makeEntry("entry-2", "Beta")]),
  ];

  const results = search(cells, "ALPHA");

  assert.deepEqual(
    results.map((result) => ({
      cellId: result.cellId,
      entryId: result.entryId,
      source: result.source,
      start: result.start,
    })),
    [
      { cellId: "cell-1", entryId: "entry-1", source: "text", start: 0 },
      { cellId: "cell-1", entryId: "entry-1", source: "text", start: 11 },
    ],
  );
});

test("searches tool details and attachment text", () => {
  const cells = [
    makeCell(
      "tool-cell",
      [
        makeEntry("tool-1", "summary", {
          kind: "tool",
          toolName: "exec_command",
          toolStatus: "completed",
          toolDetails: "Notify On\noutput",
          attachments: [
            {
              kind: "file",
              label: "build-log.txt",
              path: "/tmp/build-log.txt",
            },
          ],
        }),
      ],
      "tool",
    ),
  ];

  assert.deepEqual(
    search(cells, "notify").map((result) => result.source),
    ["toolDetails"],
  );
  assert.deepEqual(
    search(cells, "build-log").map((result) => result.source),
    ["attachment-0-label", "attachment-0-path"],
  );
});

test("searches collapsed tool output text", () => {
  const cells = [
    makeCell(
      "tool-cell",
      [
        makeEntry("tool-1", "summary", {
          kind: "tool",
          toolName: "Command notification",
          toolStatus: "failed",
          toolOutput: {
            label: "Output",
            text: "unexpected failure line",
          },
        }),
      ],
      "tool",
    ),
  ];

  assert.deepEqual(
    search(cells, "failure").map((result) => ({
      source: result.source,
      sourceLabel: result.sourceLabel,
    })),
    [{ source: "toolOutput", sourceLabel: "Output" }],
  );
});

test("searches the start, middle, end, and chunk boundaries of multi-megabyte sources", () => {
  const startNeedle = "start-search-needle";
  const middleNeedle = "middle-search-needle";
  const boundaryNeedle = "cross-boundary-needle";
  const endNeedle = "end-search-needle";
  const boundaryPrefixLength =
    SEARCH_TEXT_CHUNK_CHARS - Math.floor(boundaryNeedle.length / 2);
  const largeOutput = `${startNeedle}${"x".repeat(
    1024 * 1024 - startNeedle.length,
  )}${middleNeedle}${"y".repeat(
    boundaryPrefixLength - middleNeedle.length,
  )}${boundaryNeedle}${"z".repeat(2 * 1024 * 1024)}${endNeedle}`;
  const cells = [
    makeCell(
      "tool-cell",
      [
        makeEntry("tool-1", "summary", {
          kind: "tool",
          toolOutput: {
            label: "Output",
            text: largeOutput,
          },
        }),
      ],
      "tool",
    ),
  ];

  for (const needle of [startNeedle, middleNeedle, boundaryNeedle, endNeedle]) {
    assert.deepEqual(
      search(cells, needle).map((result) => result.source),
      ["toolOutput"],
    );
  }
});

test("searches all inter-agent sources beyond the former source budget", () => {
  const contentParts = Array.from({ length: 2_500 }, (_, index) => ({
    type: "text" as const,
    text: index === 0 ? "near global needle" : `source ${index}`,
  }));
  contentParts.at(-1)!.text = "far global needle";
  const cells = [
    makeCell(
      "tool-cell",
      [
        makeEntry("tool-1", "summary", {
          kind: "tool",
          interAgent: {
            kind: "followup",
            direction: "outgoing",
            targetPaths: ["/root/worker"],
            primaryPath: "/root/worker",
            title: "Follow-up",
            contentParts,
          },
        }),
      ],
      "tool",
    ),
  ];

  assert.equal(search(cells, "near global").length, 1);
  assert.equal(search(cells, "far global").length, 1);
});

test("normalizes source text in bounded chunks instead of full-source lowercase copies", () => {
  const text = `${"A".repeat(3 * 1024 * 1024)}Needle`;
  let largestNormalizedChunk = 0;
  let normalizedChars = 0;

  const matches = [
    ...findCaseInsensitiveTextMatches(text, "needle", (value) => {
      largestNormalizedChunk = Math.max(largestNormalizedChunk, value.length);
      normalizedChars += value.length;
      return value.toLocaleLowerCase();
    }),
  ];

  assert.deepEqual(matches, [
    { start: text.length - "Needle".length, end: text.length },
  ]);
  assert.ok(
    largestNormalizedChunk <= SEARCH_TEXT_CHUNK_CHARS + "needle".length + 3,
  );
  assert.ok(largestNormalizedChunk < text.length);
  assert.ok(normalizedChars > text.length);
});

test("preserves Unicode case-insensitive matching", () => {
  const cells = [
    makeCell("cell-1", [
      makeEntry("entry-1", `prefix ÄPFEL ${"x".repeat(20_000)} CAFÉ suffix`),
    ]),
  ];

  assert.equal(search(cells, "äpfel").length, 1);
  assert.equal(search(cells, "café").length, 1);
});

test("preserves final sigma semantics with length expansion in the same window", () => {
  const cells = [
    makeCell("cell-1", [makeEntry("entry-1", "İ prefix ΟΣ suffix")]),
  ];

  assert.equal(search(cells, "ος").length, 1);
  assert.equal(search(cells, "ς").length, 1);
});

test("preserves final sigma context when sigma begins a search chunk", () => {
  const text = `${"x".repeat(SEARCH_TEXT_CHUNK_CHARS - 1)}ΟΣ suffix`;
  const cells = [makeCell("cell-1", [makeEntry("entry-1", text)])];

  assert.equal(search(cells, "ς").length, 1);
});

test("preserves final sigma after a case-ignorable grapheme prepend", () => {
  const text = `Α\u0600Σ suffix`;
  const matches = [...findCaseInsensitiveTextMatches(text, "ς")];

  assert.deepEqual(matches, [{ start: 2, end: 3 }]);
});

test("preserves Turkish decomposed dotted-I contextual casing", () => {
  const text = "aaa I\u0307 zzz";
  const matches = [
    ...findCaseInsensitiveTextMatches(text, "i", undefined, "tr"),
  ];

  assert.deepEqual(matches, [{ start: 4, end: 6 }]);
});

test("keeps windows bounded for a multi-megabyte combining sequence", () => {
  const needle = "needle-after-combining-sequence";
  const text = `I${"\u0301".repeat(3 * 1024 * 1024)}${needle}`;
  let largestWindow = 0;

  const matches = [
    ...findCaseInsensitiveTextMatches(text, needle, (window) => {
      largestWindow = Math.max(largestWindow, window.length);
    }),
  ];

  assert.deepEqual(matches, [
    { start: text.length - needle.length, end: text.length },
  ]);
  assert.ok(largestWindow <= SEARCH_TEXT_CHUNK_CHARS + needle.length + 3);
});

test("preserves Lithuanian More_Above contextual casing", () => {
  const text = "prefix I\u0301 suffix";
  const normalizedQuery = "I\u0301".toLocaleLowerCase("lt");
  const matches = [
    ...findCaseInsensitiveTextMatches(text, normalizedQuery, undefined, "lt"),
  ];

  assert.deepEqual(matches, [{ start: 7, end: 9 }]);
});

test("async search yields and aborts stale scans before completion", async () => {
  const cells = [
    makeCell("cell-1", [
      makeEntry("entry-1", "x".repeat(SEARCH_TEXT_CHUNK_CHARS * 32)),
    ]),
  ];
  const controller = new AbortController();
  let yields = 0;

  await assert.rejects(
    buildConversationSearchResultsAsync(cells, "missing", {
      signal: controller.signal,
      yieldControl: async () => {
        yields += 1;
        controller.abort();
      },
    }),
    { name: "AbortError" },
  );
  assert.equal(yields, 1);
});

test("async search can abort a multi-megabyte contextual lookaround", async () => {
  const cells = [
    makeCell("cell-1", [
      makeEntry("entry-1", `AΣ${"\u0301".repeat(3 * 1024 * 1024)} suffix`),
    ]),
  ];
  const controller = new AbortController();
  let yields = 0;

  await assert.rejects(
    buildConversationSearchResultsAsync(cells, "ς", {
      signal: controller.signal,
      yieldControl: async () => {
        yields += 1;
        controller.abort();
      },
    }),
    { name: "AbortError" },
  );
  assert.equal(yields, 1);
});

test("async search returns the same successful result as sync search", async () => {
  const cells = [
    makeCell("cell-1", [
      makeEntry(
        "entry-1",
        `${"x".repeat(SEARCH_TEXT_CHUNK_CHARS * 9)} async needle`,
      ),
    ]),
  ];
  let yields = 0;

  const asyncResult = await buildConversationSearchResultsAsync(
    cells,
    "async needle",
    {
      yieldControl: async () => {
        yields += 1;
      },
    },
  );

  assert.deepEqual(
    asyncResult,
    buildConversationSearchResults(cells, "async needle"),
  );
  assert.ok(yields >= 1);
});

test("returns a typed query issue instead of silently truncating long queries", () => {
  const response = buildConversationSearchResults(
    [makeCell("cell-1", [makeEntry("entry-1", "needle")])],
    "x".repeat(MAX_SEARCH_QUERY_CHARS + 1),
  );

  assert.deepEqual(response, {
    results: [],
    limited: false,
    queryIssue: {
      type: "too_long",
      maxChars: MAX_SEARCH_QUERY_CHARS,
    },
  });
});

test("marks capped result sets as limited while narrower queries remain complete", () => {
  const cells = [
    makeCell(
      "cell-1",
      Array.from({ length: 2_001 }, (_, index) =>
        makeEntry(
          `entry-${index}`,
          index === 2_000 ? "common target-after-cap" : `common ${index}`,
        ),
      ),
    ),
  ];

  const broad = buildConversationSearchResults(cells, "common");
  assert.equal(broad.results.length, 2_000);
  assert.equal(broad.limited, true);
  assert.deepEqual(
    search(cells, "target-after-cap").map((result) => result.entryId),
    ["entry-2000"],
  );
});

test("searches inter-agent text without indexing image payloads", () => {
  const cells = [
    makeCell(
      "tool-cell",
      [
        makeEntry("tool-1", "follow-up", {
          kind: "tool",
          interAgent: {
            kind: "followup",
            direction: "outgoing",
            targetPaths: ["/root/worker"],
            primaryPath: "/root/worker",
            title: "Follow-up",
            contentParts: [
              { type: "text", text: "searchable instruction" },
              {
                type: "image_ref",
                attachmentId: "image-1",
                imageUrl: "data:image/png;base64,SECRET_PAYLOAD",
              },
            ],
          },
        }),
      ],
      "tool",
    ),
  ];

  assert.deepEqual(
    search(cells, "searchable").map((result) => result.source),
    ["inter-agent-content-0"],
  );
  assert.deepEqual(
    search(cells, "image-1").map((result) => result.source),
    ["inter-agent-image-1"],
  );
  assert.deepEqual(search(cells, "SECRET_PAYLOAD"), []);
});

test("keeps same text in different thread item entries as separate results", () => {
  const cells = [
    makeCell("cell-1", [makeEntry("entry-1", "repeat")]),
    makeCell("cell-2", [makeEntry("entry-2", "repeat")]),
  ];

  const results = search(cells, "repeat");

  assert.deepEqual(
    results.map((result) => [result.cellId, result.entryId]),
    [
      ["cell-1", "entry-1"],
      ["cell-2", "entry-2"],
    ],
  );
});

test("does not search hidden archived compact body text", () => {
  const archivedEntry = makeEntry("archived-1", "archived needle");
  const cells = [
    makeCell(
      "compact-1",
      [
        makeEntry("compact-entry", "current", {
          kind: "compact",
          archivedCells: [makeCell("archived-cell", [archivedEntry])],
        }),
      ],
      "compact",
    ),
  ];

  assert.deepEqual(search(cells, "needle"), []);
  assert.deepEqual(
    search(cells, "current").map((result) => ({
      entryId: result.entryId,
      source: result.source,
    })),
    [{ entryId: "compact-entry", source: "text" }],
  );
});

test("search follows the backend-projected compact timeline", () => {
  const cells = buildConversationCells([
    makeEntry("compact-1", "Conversation summarized", {
      kind: "compact",
      role: "system",
      turnId: "turn-compact",
      compactSummary: "current compact summary",
    }),
    makeEntry("compact-1:summary", "current compact summary", {
      turnId: "turn-compact",
    }),
    makeEntry("post-compact", "visible compact needle", {
      turnId: "turn-compact",
    }),
  ]);

  assert.deepEqual(
    cells.map((cell) => cell.id),
    ["compact-1", "compact-1:summary", "post-compact"],
  );
  assert.deepEqual(
    search(cells, "current compact summary").map((result) => [
      result.cellId,
      result.source,
    ]),
    [["compact-1:summary", "text"]],
  );
  assert.deepEqual(
    search(cells, "visible compact needle").map((result) => result.cellId),
    ["post-compact"],
  );
});

test("wraps conversation search navigation indexes", () => {
  assert.equal(getNextConversationSearchIndex(0, 3, 1), 1);
  assert.equal(getNextConversationSearchIndex(2, 3, 1), 0);
  assert.equal(getNextConversationSearchIndex(0, 3, -1), 2);
  assert.equal(getNextConversationSearchIndex(1, 0, 1), 0);
});
