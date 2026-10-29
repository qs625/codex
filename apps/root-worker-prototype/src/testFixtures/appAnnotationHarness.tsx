import React, { useState } from "react";
import { createRoot } from "react-dom/client";

import { AppAnnotation } from "../components/AppAnnotation";
import type { ConversationAnnotationDraft } from "../lib/browserAnnotation";
import "../styles.css";

declare global {
  interface Window {
    appAnnotationHarness: {
      pointerDownCount: () => number;
      removeTarget: () => void;
      saveCount: () => number;
      savedThreadId: () => string | null;
    };
  }
}

let pointerDownCount = 0;
const saved: ConversationAnnotationDraft[] = [];

function Harness() {
  const [targetVisible, setTargetVisible] = useState(true);
  window.appAnnotationHarness = {
    pointerDownCount: () => pointerDownCount,
    removeTarget: () => setTargetVisible(false),
    saveCount: () => saved.length,
    savedThreadId: () => saved.at(-1)?.threadId ?? null,
  };
  return (
    <main>
      <AppAnnotation
        threadId="thread-1"
        onSave={(draft) => saved.push(draft)}
        reopenRequest={null}
      />
      {targetVisible ? (
        <button
          data-testid="business-target"
          onPointerDown={() => {
            pointerDownCount += 1;
          }}
          type="button"
        >
          Business action
        </button>
      ) : null}
    </main>
  );
}

createRoot(document.getElementById("root")!).render(<Harness />);
