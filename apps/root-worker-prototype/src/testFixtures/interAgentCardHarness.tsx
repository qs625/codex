import React, { useState } from "react";
import { createRoot } from "react-dom/client";

import { ToolRow } from "../components/Conversation";
import "../styles.css";

const TRANSPARENT_PNG =
  "data:image/png;base64,iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAADUlEQVQIHWP4z8DwHwAFgAI/ScL5WQAAAABJRU5ErkJggg==";

function InterAgentCardHarness() {
  const [isOpen, setIsOpen] = useState(false);
  const [toggleCount, setToggleCount] = useState(0);

  return (
    <main>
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
                  type: "image_ref",
                  attachmentId: "image-1",
                  imageUrl: TRANSPARENT_PNG,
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
    </main>
  );
}

const root = document.getElementById("root");
if (!root) {
  throw new Error("Missing inter-agent card harness root.");
}
createRoot(root).render(<InterAgentCardHarness />);
