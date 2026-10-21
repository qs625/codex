import React, { useMemo, useRef, useState } from "react";
import { createRoot } from "react-dom/client";

import { ToolRow } from "../components/Conversation";
import { ConversationVirtualList } from "../components/ConversationVirtualList";
import { buildConversationState } from "../lib/conversation";
import { filterConversationCellsForDisplay } from "../lib/conversationPresentation";
import { normalizeThreadSnapshot } from "../lib/thread";
import type { Thread } from "../types";
import "../styles.css";

const TRANSPARENT_PNG =
  "data:image/png;base64,iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAADUlEQVQIHWP4z8DwHwAFgAI/ScL5WQAAAABJRU5ErkJggg==";
const LONG_FOLLOW_UP = Array.from(
  { length: 36 },
  (_, index) =>
    `Detailed follow-up paragraph ${index + 1} verifies that collapsed cards remain easy to scan while expanded cards preserve the complete original message.`,
).join("\n\n");
const REAL_SHAPE_INITIALIZATION_TOOLS = Array.from(
  { length: 57 },
  (_, index) => ({
    type: index === 56 ? "custom" : "function",
    name: `tool_${index + 1}`,
    description: `Tool ${index + 1}`,
    parameters: {
      type: "object",
      properties: { city: { type: "string" } },
    },
  }),
);

function makeRealShapeThread(): Thread {
  return {
    id: "real-shape-thread",
    sessionId: "real-shape-session",
    forkedFromId: null,
    preview: "",
    ephemeral: false,
    modelProvider: "openai",
    model: "gpt-test",
    reasoningEffort: null,
    createdAt: 1,
    updatedAt: 2,
    lifecycleStatus: { type: "active", activeFlags: [] },
    path: null,
    cwd: "/tmp",
    cliVersion: "test",
    source: "cli",
    threadSource: null,
    agentNickname: null,
    agentRole: null,
    gitInfo: null,
    name: null,
    skills: [],
    turns: [
      {
        id: "auto-compact-0",
        itemsView: "full",
        status: "completed",
        error: null,
        startedAt: null,
        completedAt: null,
        durationMs: null,
        items: [
          {
            type: "injectedContext",
            id: "real-shape-tools",
            kind: "initializationTools",
            title: "Initialization Tools",
            preview: "57 tool specifications captured at initialization",
            sections: [
              {
                label: "Tools",
                text: JSON.stringify(REAL_SHAPE_INITIALIZATION_TOOLS),
              },
            ],
          },
        ],
      },
      {
        id: "committed-compact-turn",
        itemsView: "full",
        status: "completed",
        error: null,
        startedAt: 2,
        completedAt: 2,
        durationMs: 0,
        items: [
          { type: "contextCompaction", id: "real-shape-compact" },
          {
            type: "agentMessage",
            id: "real-shape-compact:summary",
            text: "Compacted summary",
            phase: null,
            memoryCitation: null,
          },
          {
            type: "injectedContext",
            id: "real-shape-init-context",
            title: "Init Context",
            preview: "post-compact context",
            sections: Array.from({ length: 9 }, (_, index) => ({
              label: `Context ${index + 1}`,
              text: `Post-compact context ${index + 1}`,
            })),
          },
        ],
      },
    ],
  };
}

function InterAgentCardHarness() {
  const [isOpen, setIsOpen] = useState(false);
  const [toggleCount, setToggleCount] = useState(0);
  const [isGroupOpen, setIsGroupOpen] = useState(false);
  const [groupToggleCount, setGroupToggleCount] = useState(0);
  const [selectedGroupEntryId, setSelectedGroupEntryId] = useState<
    string | null
  >(null);
  const [initializationToolsOpen, setInitializationToolsOpen] = useState(false);
  const realShapeScrollRef = useRef<HTMLDivElement>(null);
  const realShapeCells = useMemo(
    () =>
      filterConversationCellsForDisplay(
        buildConversationState(normalizeThreadSnapshot(makeRealShapeThread()))
          .cells,
      ),
    [],
  );
  const initializationToolsJson = JSON.stringify([
    {
      type: "function",
      name: "weather",
      parameters: {
        type: "object",
        properties: { city: { type: "string" } },
      },
    },
  ]);

  return (
    <main style={{ width: 720, padding: 24 }}>
      <ToolRow
        entries={[
          {
            id: "browser-image",
            kind: "tool",
            author: "root",
            role: "system",
            text: "Sent follow-up.",
            timestamp: "09:42",
            attachments: [],
            toolName: "followup task",
            toolStatus: "completed",
            toolDetails: "Tool\nfollowup_task",
            toolCategory: "multiAgent",
            interAgent: {
              kind: "followup",
              direction: "outgoing",
              senderPath: "/root",
              targetPaths: ["/root/worker"],
              primaryPath: "/root/worker",
              title: "You -> @/root/worker",
              body: null,
              contentParts: [
                {
                  type: "text",
                  text: "Inspect the attached image before reading the detailed instructions.",
                },
                {
                  type: "image_ref",
                  attachmentId: "image-1",
                  imageUrl: TRANSPARENT_PNG,
                },
                {
                  type: "text",
                  text: LONG_FOLLOW_UP,
                },
              ],
              status: "completed",
              chips: [],
            },
          },
        ]}
        isOpen={isOpen}
        onToggleOpen={(open) => {
          setToggleCount((count) => count + 1);
          setIsOpen(open);
        }}
      />
      <output data-testid="toggle-count">{toggleCount}</output>
      <ToolRow
        entries={[
          {
            id: "browser-group-one",
            kind: "tool",
            author: "root",
            role: "system",
            text: "Sent follow-up.",
            timestamp: "09:43",
            attachments: [],
            toolName: "followup task",
            toolStatus: "completed",
            toolDetails: "Tool\nfollowup_task",
            toolCategory: "multiAgent",
            interAgent: {
              kind: "followup",
              direction: "outgoing",
              senderPath: "/root",
              targetPaths: ["/root/worker-one"],
              primaryPath: "/root/worker-one",
              title: "You -> @/root/worker-one",
              body: null,
              contentParts: [{ type: "text", text: LONG_FOLLOW_UP }],
              status: "completed",
              chips: [],
            },
          },
          {
            id: "browser-group-two",
            kind: "tool",
            author: "root",
            role: "system",
            text: "Sent follow-up.",
            timestamp: "09:44",
            attachments: [],
            toolName: "followup task",
            toolStatus: "completed",
            toolDetails: "Tool\nfollowup_task",
            toolCategory: "multiAgent",
            interAgent: {
              kind: "followup",
              direction: "outgoing",
              senderPath: "/root",
              targetPaths: ["/root/worker-two"],
              primaryPath: "/root/worker-two",
              title: "You -> @/root/worker-two",
              body: null,
              contentParts: [
                { type: "text", text: "A short grouped follow-up." },
              ],
              status: "completed",
              chips: [],
            },
          },
        ]}
        isOpen={isGroupOpen}
        selectedEntryId={selectedGroupEntryId}
        onSelectEntry={setSelectedGroupEntryId}
        onToggleOpen={(open) => {
          setGroupToggleCount((count) => count + 1);
          setIsGroupOpen(open);
        }}
      />
      <output data-testid="group-toggle-count">{groupToggleCount}</output>
      <section id="initialization-tools-test-root">
        <ToolRow
          entries={[
            {
              id: "initialization-tools-browser",
              kind: "tool",
              author: "system",
              role: "system",
              text: "Initialization tools",
              timestamp: "09:41",
              attachments: [],
              toolName: "Initialization Tools · Tools",
              toolStatus: "completed",
              toolDetails: `Tools\n${initializationToolsJson}`,
              toolCategory: "context",
              initializationToolsJson,
            },
          ]}
          isOpen={initializationToolsOpen}
          onToggleOpen={setInitializationToolsOpen}
        />
      </section>
      <section id="real-shape-conversation-root">
        <div
          ref={realShapeScrollRef}
          className="conversation-scroll"
          style={{ height: 420, overflow: "auto" }}
        >
          <ConversationVirtualList
            cells={realShapeCells}
            conversationKey="real-shape-thread"
            containerRef={realShapeScrollRef}
            focusedItem={null}
            onOpenLocalFile={() => {}}
            onOpenArtifactUrl={() => {}}
            searchCurrentCellId={null}
            searchMatchCellIds={new Set()}
          />
        </div>
      </section>
    </main>
  );
}

const root = document.getElementById("root");
if (!root) {
  throw new Error("Missing inter-agent card harness root.");
}
createRoot(root).render(<InterAgentCardHarness />);
