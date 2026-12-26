import { useState } from "react";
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
  const [inspectedEntryId, setInspectedEntryId] = useState("");
  const [inspectCount, setInspectCount] = useState(0);
  const [navigatedThreadId, setNavigatedThreadId] = useState("");
  const [navigatedAgentPath, setNavigatedAgentPath] = useState("");
  const [openedLink, setOpenedLink] = useState("");
  return (
    <main
      style={{
        width: "100%",
        maxWidth: 720,
        padding: 24,
        boxSizing: "border-box",
      }}
    >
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
              agentThreadId: "thread-worker",
              targetPaths: ["/self/owner_dev_2"],
              primaryPath: "/self/owner_dev_2",
              title: "@owner_dev_2",
              body: null,
              contentParts: [
                {
                  type: "text",
                  text: "Inspect the [linked evidence](https://example.com/evidence) and attached image before reading the detailed instructions.",
                },
                {
                  type: "image_ref",
                  attachmentId: "image-1",
                  imageUrl: TRANSPARENT_PNG,
                },
                {
                  type: "image_ref",
                  attachmentId: "missing-image",
                  imageUrl: null,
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
        onInspectEntry={(entryId) => {
          setInspectCount((count) => count + 1);
          setInspectedEntryId(entryId);
        }}
        onNavigateToAgent={(threadId, agentPath) => {
          setNavigatedThreadId(threadId);
          setNavigatedAgentPath(agentPath);
        }}
        onOpenUserLink={(url) => setOpenedLink(url)}
      />
      <output data-testid="toggle-count">{toggleCount}</output>
      <output data-testid="inspected-entry">{inspectedEntryId}</output>
      <output data-testid="inspect-count">{inspectCount}</output>
      <output data-testid="navigated-thread">{navigatedThreadId}</output>
      <output data-testid="navigated-agent-path">{navigatedAgentPath}</output>
      <output data-testid="opened-link">{openedLink}</output>
    </main>
  );
}

const root = document.getElementById("root");
if (!root) {
  throw new Error("Missing inter-agent card harness root.");
}
createRoot(root).render(<InterAgentCardHarness />);
