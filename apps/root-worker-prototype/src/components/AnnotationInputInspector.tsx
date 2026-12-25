import "../i18n/catalogs/conversation";
import { useI18n } from "../i18n/react";
import { useEffect, useRef } from "react";
import { shouldDismissOnOutsidePointer } from "../lib/outsidePointerDismiss";

import type { ConversationEntry } from "../types";

export function AnnotationInputInspector({
  entry,
  onClose,
}: {
  entry: ConversationEntry;
  onClose: () => void;
}) {
  const { t: tConversation } = useI18n("conversation");
  const panelRef = useRef<HTMLElement | null>(null);
  const onCloseRef = useRef(onClose);
  onCloseRef.current = onClose;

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
  useEffect(() => {
    function handleOutsidePointer(event: PointerEvent) {
      const target = event.target;
      const targetIsNode = target instanceof Node;
      const panelContainsTarget =
        targetIsNode && panelRef.current?.contains(target) === true;
      if (
        !shouldDismissOnOutsidePointer({
          button: event.button,
          targetIsNode,
          panelContainsTarget,
          blocked: false,
        })
      ) {
        return;
      }
      onCloseRef.current();
    }
    document.addEventListener("pointerdown", handleOutsidePointer, true);
    return () =>
      document.removeEventListener("pointerdown", handleOutsidePointer, true);
  }, []);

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
        className="annotation-inspector-close"
        aria-label={tConversation("closeAnnotationInspector")}
        onClick={onClose}
      >
        ×
      </button>
      <header className="panel-content-header tool-inspector-header">
        <div className="panel-content-copy">
          <span className="context-section-eyebrow">{tConversation("inputInspector")}</span>
          <h2 id="tool-inspector-title" tabIndex={-1}>
            {tConversation("annotationInput")}
          </h2>
        </div>
      </header>
      <div className="tool-inspector-scroll">
        <section className="tool-inspector-section">
          <div className="tool-inspector-section-header">
            <h3>{tConversation("structuredInput")}</h3>
          </div>
          <pre className="tool-inspector-value" tabIndex={0}>
            {entry.structuredUserInput == null
              ? "null"
              : JSON.stringify(entry.structuredUserInput, null, 2)}
          </pre>
        </section>
        <section className="tool-inspector-section">
          <div className="tool-inspector-section-header">
            <h3>{tConversation("modelInput")}</h3>
          </div>
          {modelInput == null ? (
            <div className="tool-inspector-state empty" role="status">
              <p>{tConversation("historicalUnavailable")}</p>
            </div>
          ) : (
            <pre className="tool-inspector-value" tabIndex={0}>
              {modelInput.join("\n")}
            </pre>
          )}
        </section>
        <p className="tool-inspector-empty-hint">
          {tConversation("displayNotInput")}
        </p>
      </div>
    </aside>
  );
}
