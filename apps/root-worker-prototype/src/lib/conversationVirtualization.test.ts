import test from "node:test";
import assert from "node:assert/strict";

import {
  buildConversationVirtualLayout,
  clampConversationScrollTopForLayout,
  CONVERSATION_ROW_GAP,
  estimateConversationCellHeight,
  findConversationWindow,
} from "./conversationVirtualization";
import { buildConversationCells } from "./conversationCompact";
import type { ConversationCell } from "../types";

function makeMessageCell(
  id: string,
  text: string,
  attachmentCount = 0,
): ConversationCell {
  return {
    id,
    kind: "message",
    entries: [
      {
        id,
        kind: "message",
        author: "You",
        role: "user",
        text,
        timestamp: "09:41",
        attachments: Array.from({ length: attachmentCount }, (_, index) => ({
          kind: "file" as const,
          label: `file-${index}`,
        })),
      },
    ],
  };
}

test("uses measured heights when available and keeps row gaps in layout", () => {
  const cells = [
    makeMessageCell("first", "short"),
    makeMessageCell("second", "short"),
    makeMessageCell("third", "short"),
  ];
  const measuredHeights = new Map<string, number>([["second", 240]]);

  const layout = buildConversationVirtualLayout(cells, measuredHeights);

  assert.equal(layout.offsets[0], 0);
  assert.equal(
    layout.offsets[1],
    estimateConversationCellHeight(cells[0]) + CONVERSATION_ROW_GAP,
  );
  assert.equal(
    layout.offsets[2],
    layout.offsets[1] + 240 + CONVERSATION_ROW_GAP,
  );
});

test("expands message estimates when attachments are present", () => {
  const plainCell = makeMessageCell("plain", "hello");
  const attachmentCell = makeMessageCell("attachment", "hello", 2);

  assert.ok(
    estimateConversationCellHeight(attachmentCell) >
      estimateConversationCellHeight(plainCell),
  );
});

test("ordinary collapsed tool estimates do not scale with hidden details", () => {
  const cell: ConversationCell = {
    id: "collapsed", kind: "tool",
    entries: [{
      id: "command", kind: "tool", author: "Agent", role: "agent",
      text: "Command", timestamp: "09:41", attachments: [],
      toolName: "exec_command", toolStatus: "completed", toolDetails: "short",
    }],
  };
  const large: ConversationCell = {
    ...cell,
    entries: [{ ...cell.entries[0], toolDetails: "hidden details\n".repeat(200) }],
  };
  assert.equal(estimateConversationCellHeight(large), estimateConversationCellHeight(cell));
  const measured = buildConversationVirtualLayout([large], new Map([["collapsed", 4500]]));
  assert.equal(measured.totalHeight, 4500, "expanded DOM measurements remain authoritative");
});

test("reserves bounded height for inter-agent image content", () => {
  const plainCell: ConversationCell = {
    id: "plain-tool",
    kind: "tool",
    entries: [
      {
        id: "plain-tool",
        kind: "tool",
        author: "Root",
        role: "system",
        text: "follow-up",
        timestamp: "09:41",
        attachments: [],
        interAgent: {
          kind: "followup",
          direction: "outgoing",
          targetPaths: ["/root/worker"],
          primaryPath: "/root/worker",
          title: "Follow-up",
          contentParts: [{ type: "text", text: "inspect this" }],
        },
      },
    ],
  };
  const imageCell: ConversationCell = {
    ...plainCell,
    id: "image-tool",
    entries: [
      {
        ...plainCell.entries[0]!,
        id: "image-tool",
        interAgent: {
          ...plainCell.entries[0]!.interAgent!,
          contentParts: [
            { type: "text", text: "inspect this" },
            {
              type: "image_ref",
              attachmentId: "image-1",
              imageUrl: "data:image/png;base64,cG5n",
            },
          ],
        },
      },
    ],
  };

  assert.ok(
    estimateConversationCellHeight(imageCell) >
      estimateConversationCellHeight(plainCell),
  );
});

test("compact row height stays stable for legacy embedded summaries", () => {
  const shortCompactCell: ConversationCell = {
    id: "compact-short",
    kind: "compact",
    entries: [
      {
        id: "compact-short",
        kind: "compact",
        author: "Root",
        role: "system",
        text: "compacted",
        timestamp: "09:41",
        attachments: [],
        compactSummary: "Short compact summary.",
      },
    ],
  };
  const longCompactCell: ConversationCell = {
    id: "compact-long",
    kind: "compact",
    entries: [
      {
        ...shortCompactCell.entries[0]!,
        id: "compact-long",
        compactSummary: `${"summary line\n".repeat(400)}UNBOUNDED_SENTINEL`,
      },
    ],
  };

  const shortHeight = estimateConversationCellHeight(shortCompactCell);
  const longHeight = estimateConversationCellHeight(longCompactCell);

  assert.equal(shortHeight, 156);
  assert.equal(longHeight, shortHeight);
});

test("context row has a stable bounded initial estimate", () => {
  const contextCell: ConversationCell = {
    id: "context-1",
    kind: "context",
    entries: [
      {
        id: "context-1",
        kind: "context",
        author: "Root",
        role: "system",
        text: "Restored",
        timestamp: "09:41",
        attachments: [],
        injectedContext: {
          title: "Init Context",
          preview: "Restored",
          sections: [{ label: "Skills", text: "exact" }],
        },
      },
    ],
  };

  assert.equal(estimateConversationCellHeight(contextCell), 132);
});

test("context section entries are estimated as separate rows", () => {
  const firstCell: ConversationCell = {
    id: "ctx-section-0",
    kind: "tool",
    entries: [
      {
        id: "ctx-section-0",
        kind: "tool",
        author: "Root",
        role: "system",
        text: "Persisted project instructions",
        timestamp: "09:41",
        attachments: [],
        toolName: "Init Context · AGENTS.md",
        toolStatus: "completed",
        toolDetails: "AGENTS.md\nPersisted project instructions",
        toolCategory: "context",
      },
    ],
  };
  const secondCell: ConversationCell = {
    id: "ctx-section-1",
    kind: "tool",
    entries: [
      {
        id: "ctx-section-1",
        kind: "tool",
        author: "Root",
        role: "system",
        text: "<cwd>/workspace</cwd>",
        timestamp: "09:41",
        attachments: [],
        toolName: "Init Context · Environment",
        toolStatus: "completed",
        toolDetails: "Environment\n<cwd>/workspace</cwd>",
        toolCategory: "context",
      },
    ],
  };
  const layout = buildConversationVirtualLayout(
    [firstCell, secondCell],
    new Map(),
  );

  assert.equal(
    layout.offsets[1],
    estimateConversationCellHeight(firstCell) + CONVERSATION_ROW_GAP,
  );
});

test("finds a stable virtualized window with overscan", () => {
  const cells = Array.from({ length: 6 }, (_, index) =>
    makeMessageCell(`cell-${index}`, `row ${index}`),
  );
  const layout = buildConversationVirtualLayout(
    cells,
    new Map(cells.map((cell, index) => [cell.id, 120 + index * 10])),
  );

  const window = findConversationWindow(layout, 170, 150, 50);

  assert.deepEqual(window, {
    startIndex: 0,
    endIndex: 3,
  });
});

test("clamps stale recovered scroll offsets to the current compact tail", () => {
  const cells = [
    {
      id: "compact-1",
      kind: "compact" as const,
      entries: [
        {
          id: "compact-1",
          kind: "compact" as const,
          author: "Root",
          role: "system" as const,
          text: "Conversation summarized",
          timestamp: "09:41",
          attachments: [],
          compactSummary: null,
        },
      ],
    },
    makeMessageCell("live-user", "current live tail"),
  ];
  const layout = buildConversationVirtualLayout(
    cells,
    new Map([
      ["compact-1", 160],
      ["live-user", 120],
    ]),
  );

  assert.equal(clampConversationScrollTopForLayout(layout, 14_897.5, 827), 0);
  assert.deepEqual(findConversationWindow(layout, 14_897.5, 827), {
    startIndex: 0,
    endIndex: 2,
  });
});

test("virtual layout preserves the backend-projected compact sequence", () => {
  const cells = buildConversationCells([
    {
      id: "compact-1",
      kind: "compact",
      author: "Root",
      role: "system",
      text: "Conversation summarized",
      timestamp: "09:42",
      attachments: [],
      turnId: "turn-compact",
      compactSummary: null,
    },
    {
      ...makeMessageCell("compact-1:summary", "compact summary").entries[0]!,
      role: "agent",
      turnId: "turn-compact",
    },
    {
      ...makeMessageCell("post-compact", "visible after compact").entries[0]!,
      role: "agent",
      turnId: "turn-compact",
    },
  ]);
  const layout = buildConversationVirtualLayout(cells, new Map());

  assert.deepEqual(
    cells.map((cell) => cell.id),
    ["compact-1", "compact-1:summary", "post-compact"],
  );
  assert.equal(layout.offsets[0], 0);
  assert.equal(layout.offsets.length, 3);
});
