import test from "node:test";
import assert from "node:assert/strict";

import {
  buildConversationSearchResults,
  getNextConversationSearchIndex,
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

test("returns no conversation search results for blank queries", () => {
  const cells = [makeCell("cell-1", [makeEntry("entry-1", "hello world")])];

  assert.deepEqual(buildConversationSearchResults(cells, "  "), []);
});

test("matches conversation text case-insensitively in display order", () => {
  const cells = [
    makeCell("cell-1", [makeEntry("entry-1", "Alpha beta alpha")]),
    makeCell("cell-2", [makeEntry("entry-2", "Beta")]),
  ];

  const results = buildConversationSearchResults(cells, "ALPHA");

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
    buildConversationSearchResults(cells, "notify").map(
      (result) => result.source,
    ),
    ["toolDetails"],
  );
  assert.deepEqual(
    buildConversationSearchResults(cells, "build-log").map(
      (result) => result.source,
    ),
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
    buildConversationSearchResults(cells, "failure").map((result) => ({
      source: result.source,
      sourceLabel: result.sourceLabel,
    })),
    [{ source: "toolOutput", sourceLabel: "Output" }],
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
    buildConversationSearchResults(cells, "searchable").map(
      (result) => result.source,
    ),
    ["inter-agent-content-0"],
  );
  assert.deepEqual(
    buildConversationSearchResults(cells, "image-1").map(
      (result) => result.source,
    ),
    ["inter-agent-image-1"],
  );
  assert.deepEqual(buildConversationSearchResults(cells, "SECRET_PAYLOAD"), []);
});

test("keeps same text in different thread item entries as separate results", () => {
  const cells = [
    makeCell("cell-1", [makeEntry("entry-1", "repeat")]),
    makeCell("cell-2", [makeEntry("entry-2", "repeat")]),
  ];

  const results = buildConversationSearchResults(cells, "repeat");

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

  assert.deepEqual(buildConversationSearchResults(cells, "needle"), []);
  assert.deepEqual(
    buildConversationSearchResults(cells, "current").map((result) => ({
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
    buildConversationSearchResults(cells, "current compact summary").map(
      (result) => [result.cellId, result.source],
    ),
    [["compact-1:summary", "text"]],
  );
  assert.deepEqual(
    buildConversationSearchResults(cells, "visible compact needle").map(
      (result) => result.cellId,
    ),
    ["post-compact"],
  );
});

test("wraps conversation search navigation indexes", () => {
  assert.equal(getNextConversationSearchIndex(0, 3, 1), 1);
  assert.equal(getNextConversationSearchIndex(2, 3, 1), 0);
  assert.equal(getNextConversationSearchIndex(0, 3, -1), 2);
  assert.equal(getNextConversationSearchIndex(1, 0, 1), 0);
});
