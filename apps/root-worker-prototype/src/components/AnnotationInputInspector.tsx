import { useEffect, useRef } from "react";

import type { ConversationEntry } from "../types";

export function AnnotationInputInspector({
  entry,
  onClose,
}: {
  entry: ConversationEntry;
  onClose: () => void;
}) {
  const panelRef = useRef<HTMLElement | null>(null);

  useEffect(() => {
    const scroll = panelRef.current?.querySelector<HTMLElement>(
      ".tool-inspector-scroll",
    );
    if (scroll) {
      scroll.scrollTop = 0;
    }
    panelRef.current?.querySelector<HTMLElement>("h2")?.focus();
  }, [entry.id]);

  useEffect(() => {
    function handleKeyDown(event: KeyboardEvent) {
      if (event.key !== "Escape" || event.defaultPrevented) {
        return;
      }
      event.preventDefault();
      event.stopPropagation();
      event.stopImmediatePropagation();
      onClose();
    }
    window.addEventListener("keydown", handleKeyDown);
    return () => window.removeEventListener("keydown", handleKeyDown);
  }, [onClose]);

  const modelInput =
    entry.modelInputContent?.map((content) =>
      content.type === "input_text"
        ? content.text
        : JSON.stringify(content, null, 2),
    ) ?? null;

  return (
    <aside
      ref={panelRef}
      id="tool-inspector-panel"
      className="tool-inspector-view annotation-input-inspector"
      aria-labelledby="tool-inspector-title"
    >
      <button
        type="button"
        className="tool-inspector-close"
        aria-label="Close Annotation Input Inspector"
        onClick={onClose}
      >
        ×
      </button>
      <header className="panel-content-header tool-inspector-header">
        <div className="panel-content-copy">
          <span className="context-section-eyebrow">Input Inspector</span>
          <h2 id="tool-inspector-title" tabIndex={-1}>
            Annotation input
          </h2>
        </div>
      </header>
      <div className="tool-inspector-scroll">
        <section className="tool-inspector-section">
          <div className="tool-inspector-section-header">
            <h3>Structured user input</h3>
          </div>
          <pre className="tool-inspector-value" tabIndex={0}>
            {entry.structuredUserInput == null
              ? "null"
              : JSON.stringify(entry.structuredUserInput, null, 2)}
          </pre>
        </section>
        <section className="tool-inspector-section">
          <div className="tool-inspector-section-header">
            <h3>Model input</h3>
          </div>
          {modelInput == null ? (
            <div className="tool-inspector-state empty" role="status">
              <p>Unavailable for this historical item.</p>
            </div>
          ) : (
            <pre className="tool-inspector-value" tabIndex={0}>
              {modelInput.join("\n")}
            </pre>
          )}
        </section>
        <p className="tool-inspector-empty-hint">
          Display projection is not input.
        </p>
      </div>
    </aside>
  );
}
