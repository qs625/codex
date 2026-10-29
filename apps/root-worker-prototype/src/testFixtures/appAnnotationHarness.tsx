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
      restoreTarget: () => void;
      saveCount: () => number;
      savedThreadId: () => string | null;
    };
  }
}

let pointerDownCount = 0;
const saved: ConversationAnnotationDraft[] = [];

function Harness() {
  const [targetVisible, setTargetVisible] = useState(true);
  const [, setSavedRevision] = useState(0);
  window.appAnnotationHarness = {
    pointerDownCount: () => pointerDownCount,
    removeTarget: () => setTargetVisible(false),
    restoreTarget: () => setTargetVisible(true),
    saveCount: () => saved.length,
    savedThreadId: () => saved.at(-1)?.threadId ?? null,
  };
  return (
    <main>
      <header data-testid="app-header">
        <AppAnnotation
          threadId="thread-1"
          onSave={(draft) => {
            saved.push(draft);
            setSavedRevision((value) => value + 1);
          }}
          reopenRequest={null}
        />
        <button
          className="browser-annotation-toggle"
          data-testid="browser-annotation-toggle-reference"
          type="button"
        >
          Browser Annotate
        </button>
      </header>
      <section data-testid="conversation">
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
        {saved.length > 0 ? (
          <div data-testid="composer-annotation-card">
            {saved.at(-1)?.comment}
          </div>
        ) : null}
      </section>
    </main>
  );
}

createRoot(document.getElementById("root")!).render(<Harness />);
