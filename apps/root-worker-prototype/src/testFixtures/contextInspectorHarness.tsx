import React, { useState } from "react";
import { createRoot } from "react-dom/client";

import { ContextInspector } from "../components/RightPanel";
import type { ThreadItem } from "../types";
import "../styles.css";

type ContextItem = Extract<ThreadItem, { type: "injectedContext" }>;

declare global {
  interface Window {
    contextInspectorHarness: {
      setItemId: (itemId: string) => void;
      snapshot: () => {
        itemId: string;
        selectedSectionIndex: number | null;
      };
    };
  }
}

function makeItem(itemId: string): ContextItem {
  return {
    type: "injectedContext",
    id: itemId,
    kind: "initialization",
    injectionReason: "initialization",
    title: "Ignored title",
    preview: "Interactive fixture",
    sections: [
      {
        id: "skills",
        label: "Skills",
        text: "exact skills",
        structured: {
          type: "skills",
          skills: [
            {
              name: "imagegen",
              description: "Create images",
              path: "/skills/imagegen/SKILL.md",
              scope: "system",
              pluginId: null,
            },
          ],
          rootAliases: ["r3"],
          totalCount: 1,
          omittedCount: 0,
          truncatedDescriptionChars: 0,
          truncatedDescriptionCount: 0,
        },
      },
      {
        id: "tools",
        label: "Tools",
        text: "exact tools",
        structured: {
          type: "tools",
          tools: [
            {
              auditJson: { provider_shape: "opaque" },
              inputSchema: {
                status: "complete",
                schema: { type: "object" },
                captured_bytes: 17,
              },
            },
          ],
        },
      },
    ],
  };
}

function Harness() {
  const [itemId, setItemId] = useState("context-1");
  const [selectedSectionIndex, setSelectedSectionIndex] = useState<
    number | null
  >(0);
  window.contextInspectorHarness = {
    setItemId,
    snapshot: () => ({ itemId, selectedSectionIndex }),
  };
  return (
    <main style={{ width: 440, height: 760 }}>
      <output data-testid="current-item-id">{itemId}</output>
      <ContextInspector
        item={makeItem(itemId)}
        selectedSectionIndex={selectedSectionIndex}
        onSelectSection={setSelectedSectionIndex}
      />
    </main>
  );
}

createRoot(document.getElementById("root")!).render(<Harness />);
