import React, { useState } from "react";
import { createRoot } from "react-dom/client";

import { useAppAnnotationController } from "../components/AppAnnotation";
import { PlusIcon } from "../components/icons";
import { MarkdownContent } from "../lib/markdown";
import { localeStore } from "../i18n";
import { UiError } from "../lib/shared";
import {
  upsertConversationAnnotationDraft,
  type AppDomAnnotationDraft,
  type ConversationAnnotationDraft,
} from "../lib/browserAnnotation";
import "../styles.css";

declare global {
  interface Window {
    appAnnotationHarness: {
      setLocale: (locale: "en" | "zh-CN") => void;
      removeAnnotation: (id: string) => void;
      consumeAnnotations: () => void;
      addCount: () => number;
      composerSnapshot: () => string;
      deferNextSend: () => void;
      deferNextAdd: () => void;
      resolveDeferredAdd: () => void;
      failNextAdd: () => void;
      failNextSend: () => void;
      lastAdded: () => AppDomAnnotationDraft | null;
      lastSent: () => AppDomAnnotationDraft | null;
      pointerDownCount: () => number;
      reopenLatest: () => void;
      rejectDeferredSend: () => void;
      sendCount: () => number;
      setCollapsed: (collapsed: boolean) => void;
      setStaleTargetVisible: (visible: boolean) => void;
      setMarkdownVersion: (version: number) => void;
      markdownLinkCalls: () => string[];
      switchThread: (threadId: string | null) => void;
    };
  }
}

let pointerDownCount = 0;
let addCount = 0;
let sendCount = 0;
let rejectNextSend = false;
let rejectNextAdd = false;
let deferredSend:
  | {
      promise: Promise<void>;
      reject: (error: Error) => void;
    }
  | null = null;
let deferNextSend = false;
let lastSent: AppDomAnnotationDraft | null = null;
let deferredAdd: { promise: Promise<void>; resolve: () => void } | null = null;
const markdownLinkCalls: string[] = [];
const longMarkdown = Array.from({ length: 40 }, (_, index) =>
  `[Conversation link ${index}](./file-${index}.md)\n\n\`\`\`js\nconst value = ${index};\n\`\`\``,
).join("\n\n");
const composer = {
  text: "Keep this composer text",
  images: [{ id: "image-1" }],
  skills: [{ name: "review", path: "/skills/review" }],
  annotations: [] as ConversationAnnotationDraft[],
};

function isAppDomAnnotationDraft(
  annotation: ConversationAnnotationDraft,
): annotation is AppDomAnnotationDraft {
  return annotation.source.type === "app_dom";
}

function Harness() {
  const [reopenRequest, setReopenRequest] = useState<{
    annotation: ConversationAnnotationDraft;
    token: number;
  } | null>(null);
  const [, rerender] = useState(0);
  const [collapsed, setCollapsed] = useState(false);
  const [staleTargetVisible, setStaleTargetVisible] = useState(true);
  const [threadId, setThreadId] = useState<string | null>("thread-1");
  const [markdownVersion, setMarkdownVersion] = useState(0);
  const [confirmedConsumption, setConfirmedConsumption] = useState<{
    annotations: AppDomAnnotationDraft[];
    token: number;
  } | null>(null);

  const latestAppAnnotation =
    [...composer.annotations].reverse().find((annotation): annotation is AppDomAnnotationDraft =>
      isAppDomAnnotationDraft(annotation) && annotation.threadId === threadId) ?? null;
  const appAnnotation = useAppAnnotationController({
    threadId,
    threadPath: "/self",
    draftAnnotations: composer.annotations.filter((annotation) => annotation.threadId === threadId),
    onAddToPrompt: async (draft) => {
      if (deferredAdd) await deferredAdd.promise;
      if (rejectNextAdd) {
        rejectNextAdd = false;
        throw new UiError("Synthetic add failure", () =>
          localeStore.getSnapshot().locale === "zh-CN" ? "模拟添加失败" : "Synthetic add failure");
      }
      addCount += 1;
      composer.annotations = upsertConversationAnnotationDraft(
        composer.annotations,
        draft,
      );
      rerender((value) => value + 1);
    },
    onSendNow: async (draft) => {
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
    },
    reopenRequest,
    confirmedConsumption,
  });

  window.appAnnotationHarness = {
    removeAnnotation: (id) => {
      composer.annotations = composer.annotations.filter((annotation) => annotation.id !== id);
      rerender((value) => value + 1);
    },
    consumeAnnotations: () => {
      const annotations = composer.annotations.filter((annotation): annotation is AppDomAnnotationDraft =>
        isAppDomAnnotationDraft(annotation) && annotation.threadId === threadId);
      composer.annotations = composer.annotations.filter((annotation) => annotation.threadId !== threadId);
      setConfirmedConsumption((current) => ({ annotations, token: (current?.token ?? 0) + 1 }));
    },
    setLocale: (locale) => { localeStore.setPreference(locale); },
    addCount: () => addCount,
    composerSnapshot: () => JSON.stringify(composer),
    deferNextSend: () => {
      deferNextSend = true;
    },
    deferNextAdd: () => {
      let resolve!: () => void;
      const promise = new Promise<void>((done) => { resolve = done; });
      deferredAdd = { promise, resolve };
    },
    resolveDeferredAdd: () => {
      deferredAdd?.resolve();
      deferredAdd = null;
    },
    failNextAdd: () => {
      rejectNextAdd = true;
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
    setStaleTargetVisible,
    setMarkdownVersion,
    markdownLinkCalls: () => markdownLinkCalls,
    switchThread: setThreadId,
  };

  return (
    <main>
      <aside className={`sidebar ${collapsed ? "test-collapsed" : ""}`}>
        <div className="sidebar-global-chrome" data-testid="sidebar-global-chrome">
          <div className="sidebar-window-drag-strip" aria-hidden="true" />
          <div className="sidebar-global-actions" data-testid="sidebar-global-actions">
            {appAnnotation.action}
          </div>
        </div>
        <div
          className="sidebar-section-header sidebar-tree-header"
          data-testid="projects-header"
        >
          <div className="sidebar-tab-list" role="tablist" aria-label="Agent sources">
            <button type="button" role="tab" aria-selected="true" className="sidebar-tab selected">Local</button>
            <button type="button" role="tab" aria-selected="false" className="sidebar-tab">Cloud</button>
          </div>
          <div className="sidebar-actions" data-testid="sidebar-actions">
            <button
              type="button"
              className="sidebar-action-button project-create-button"
              aria-label="New thread"
              title="New thread"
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
        <button
          data-testid="business-target-1"
          onPointerDown={() => {
            pointerDownCount += 1;
          }}
          type="button"
        >
          Business target 1
        </button>
        {[2, 3, 4].map((target) => (
          <button
            key={`${threadId ?? "no-thread"}-${target}`}
            data-testid={`business-target-${target}`}
            onPointerDown={() => {
              pointerDownCount += 1;
            }}
            type="button"
          >
            Business target {target}
          </button>
        ))}
        <button
          data-testid="business-target-edge"
          onPointerDown={() => {
            pointerDownCount += 1;
          }}
          style={{ position: "fixed", right: 4, bottom: 24 }}
          type="button"
        >
          Edge target
        </button>
        {staleTargetVisible ? (
          <button
            data-testid="business-target-stale"
            onPointerDown={() => {
              pointerDownCount += 1;
            }}
            type="button"
          >
            Stale target
          </button>
        ) : null}
        <footer className="composer-shell" data-testid="composer-shell">
          <div className="composer-input-shell">
            <textarea
              className="composer-input"
              aria-label="Composer"
              value={composer.text}
              readOnly
            />
          </div>
        </footer>
        {composer.annotations.map((annotation) => (
          <div key={annotation.id} data-testid="composer-annotation-card">
            {isAppDomAnnotationDraft(annotation)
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
        <div data-testid="long-markdown">
          <MarkdownContent
            text={longMarkdown}
            linkTabIndex={markdownVersion}
            onOpenLocalFile={(target) => markdownLinkCalls.push(`${markdownVersion}:${target}`)}
          />
        </div>
        <div data-testid="config-source-markdown">
          <MarkdownContent readOnlySource text={"[Read source](https://example.com)\n\n![Source image](https://example.com/image.png)\n\n```toml\nmodel = \"raw\"\n```"} />
        </div>
        <iframe
          title="Isolated Browser target"
          style={{ width: "100%", maxWidth: "100%", boxSizing: "border-box" }}
          srcDoc="<button>Browser page target</button>"
        />
      </section>
      {appAnnotation.overlays}
    </main>
  );
}

createRoot(document.getElementById("root")!).render(<Harness />);
