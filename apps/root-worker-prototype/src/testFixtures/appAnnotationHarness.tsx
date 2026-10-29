import React, { useState } from "react";
import { createRoot } from "react-dom/client";

import { AppAnnotation } from "../components/AppAnnotation";
import { PlusIcon } from "../components/icons";
import {
  upsertConversationAnnotationDraft,
  type AppDomAnnotationDraft,
  type ConversationAnnotationDraft,
} from "../lib/browserAnnotation";
import "../styles.css";

declare global {
  interface Window {
    appAnnotationHarness: {
      addCount: () => number;
      composerSnapshot: () => string;
      deferNextSend: () => void;
      failNextSend: () => void;
      lastAdded: () => AppDomAnnotationDraft | null;
      lastSent: () => AppDomAnnotationDraft | null;
      pointerDownCount: () => number;
      reopenLatest: () => void;
      rejectDeferredSend: () => void;
      sendCount: () => number;
      setCollapsed: (collapsed: boolean) => void;
    };
  }
}

let pointerDownCount = 0;
let addCount = 0;
let sendCount = 0;
let rejectNextSend = false;
let deferredSend:
  | {
      promise: Promise<void>;
      reject: (error: Error) => void;
    }
  | null = null;
let deferNextSend = false;
let lastSent: AppDomAnnotationDraft | null = null;
const composer = {
  text: "Keep this composer text",
  images: [{ id: "image-1" }],
  skills: [{ name: "review", path: "/skills/review" }],
  annotations: [] as ConversationAnnotationDraft[],
};

function Harness() {
  const [reopenRequest, setReopenRequest] = useState<{
    annotation: ConversationAnnotationDraft;
    token: number;
  } | null>(null);
  const [, rerender] = useState(0);
  const [collapsed, setCollapsed] = useState(false);

  const latestAppAnnotation =
    [...composer.annotations]
      .reverse()
      .find(
        (annotation): annotation is AppDomAnnotationDraft =>
          annotation.source.type === "app_dom",
      ) ?? null;

  window.appAnnotationHarness = {
    addCount: () => addCount,
    composerSnapshot: () => JSON.stringify(composer),
    deferNextSend: () => {
      deferNextSend = true;
    },
    failNextSend: () => {
      rejectNextSend = true;
    },
    lastAdded: () => latestAppAnnotation,
    lastSent: () => lastSent,
    pointerDownCount: () => pointerDownCount,
    reopenLatest: () => {
      if (!latestAppAnnotation) return;
      setReopenRequest((current) => ({
        annotation: latestAppAnnotation,
        token: (current?.token ?? 0) + 1,
      }));
    },
    rejectDeferredSend: () => {
      deferredSend?.reject(new Error("Synthetic deferred send failure"));
      deferredSend = null;
    },
    sendCount: () => sendCount,
    setCollapsed,
  };

  return (
    <main>
      <aside className={`sidebar ${collapsed ? "test-collapsed" : ""}`}>
        <div
          className="sidebar-section-header project-list-header"
          data-testid="projects-header"
        >
          <div className="section-heading">
            <h2>Projects</h2>
            <span>1 project</span>
          </div>
          <div className="sidebar-actions" data-testid="sidebar-actions">
            <AppAnnotation
              threadId="thread-1"
              onAddToPrompt={(draft) => {
                addCount += 1;
                composer.annotations = upsertConversationAnnotationDraft(
                  composer.annotations,
                  draft,
                );
                rerender((value) => value + 1);
              }}
              onSendNow={async (draft) => {
                sendCount += 1;
                lastSent = draft;
                if (deferNextSend) {
                  deferNextSend = false;
                  let reject!: (error: Error) => void;
                  const promise = new Promise<void>((_resolve, rejectPromise) => {
                    reject = rejectPromise;
                  });
                  deferredSend = { promise, reject };
                  await promise;
                  return;
                }
                if (rejectNextSend) {
                  rejectNextSend = false;
                  throw new Error("Synthetic send failure");
                }
              }}
              reopenRequest={reopenRequest}
            />
            <button
              type="button"
              className="sidebar-action-button project-create-button"
              aria-label="New project or chat"
              title="New project or chat"
            >
              <PlusIcon />
            </button>
          </div>
        </div>
        <button type="button" data-testid="first-project">
          First project
        </button>
      </aside>
      <section data-testid="conversation">
        {[1, 2, 3, 4].map((target) => (
          <button
            key={target}
            data-testid={`business-target-${target}`}
            onPointerDown={() => {
              pointerDownCount += 1;
            }}
            type="button"
          >
            Business target {target}
          </button>
        ))}
        {composer.annotations.map((annotation) => (
          <div key={annotation.id} data-testid="composer-annotation-card">
            {annotation.source.type === "app_dom"
              ? annotation.selections
                  .map(
                    (selection) =>
                      `#${selection.ordinal} ${selection.comment}`,
                  )
                  .join(" · ")
              : annotation.selections
                  .map((selection) => selection.summary)
                  .join(" · ")}
          </div>
        ))}
      </section>
    </main>
  );
}

createRoot(document.getElementById("root")!).render(<Harness />);
