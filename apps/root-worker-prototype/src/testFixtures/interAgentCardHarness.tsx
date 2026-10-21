import React, { useState } from "react";
import { createRoot } from "react-dom/client";

import { ToolRow } from "../components/Conversation";
import "../styles.css";

const TRANSPARENT_PNG =
  "data:image/png;base64,iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAADUlEQVQIHWP4z8DwHwAFgAI/ScL5WQAAAABJRU5ErkJggg==";
const LONG_FOLLOW_UP = Array.from(
  { length: 36 },
  (_, index) =>
    `Detailed follow-up paragraph ${index + 1} verifies that collapsed cards remain easy to scan while expanded cards preserve the complete original message.`,
).join("\n\n");

function InterAgentCardHarness() {
  const [isOpen, setIsOpen] = useState(false);
  const [toggleCount, setToggleCount] = useState(0);
  const [isGroupOpen, setIsGroupOpen] = useState(false);
  const [groupToggleCount, setGroupToggleCount] = useState(0);
  const [selectedGroupEntryId, setSelectedGroupEntryId] = useState<
    string | null
  >(null);
  const [initializationToolsOpen, setInitializationToolsOpen] = useState(false);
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
    </main>
  );
}

const root = document.getElementById("root");
if (!root) {
  throw new Error("Missing inter-agent card harness root.");
}
createRoot(root).render(<InterAgentCardHarness />);
