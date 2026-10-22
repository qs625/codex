"use strict";

const { ipcRenderer } = require("electron");

const VERSION = 1;
const COMMAND_CHANNEL = "codex:browser-page:annotation-command";
const EVENT_CHANNEL = "codex:browser-page:annotation-event";
const MAX_URL_LENGTH = 2_048;
const MAX_NAME_LENGTH = 256;
const MAX_TEXT_LENGTH = 512;
const MAX_COMMENT_LENGTH = 1_200;
const MAX_ATTRIBUTE_LENGTH = 512;
const ALLOWED_ATTRIBUTES = [
  "alt",
  "aria-label",
  "class",
  "id",
  "name",
  "role",
  "title",
  "type",
];

if (window.top === window) {
  let enabled = false;
  let generation = 0;
  let overlayHost = null;
  let overlayShadow = null;
  let hoverOutline = null;
  let hoveredElement = null;
  let editor = null;
  let editorInput = null;
  let editorSelectionId = null;
  const selectedElements = new Map();
  const overlayOutlines = new Map();
  let previewSelectionId = null;
  let selectionCounter = 0;
  let scheduledFrame = null;
  let mutationObserver = null;

  ipcRenderer.on(COMMAND_CHANNEL, (_event, command) => {
    if (
      !command ||
      command.version !== VERSION ||
      !Number.isSafeInteger(command.generation) ||
      command.generation <= 0
    ) {
      return;
    }
    if (command.type === "selection-state") {
      if (command.generation !== generation || !enabled) {
        return;
      }
      const retained = new Set(command.retainedSelectionIds ?? []);
      for (const selectionId of selectedElements.keys()) {
        if (!retained.has(selectionId)) {
          selectedElements.delete(selectionId);
          overlayOutlines.get(selectionId)?.remove();
          overlayOutlines.delete(selectionId);
        }
      }
      previewSelectionId = command.previewSelectionId ?? null;
      scheduleOverlayUpdate();
      return;
    }
    if (command.type !== "set-mode" || typeof command.enabled !== "boolean") {
      return;
    }
    disableAnnotation();
    generation = command.generation;
    enabled = command.enabled;
    if (command.enabled) {
      ensureOverlay();
      document.addEventListener("mouseover", handleMouseOver, true);
      document.addEventListener("mouseout", handleMouseOut, true);
      document.addEventListener("click", handleClick, true);
      document.addEventListener("keydown", handleKeyDown, true);
      window.addEventListener("scroll", scheduleOverlayUpdate, true);
      window.addEventListener("resize", scheduleOverlayUpdate, true);
      mutationObserver = new MutationObserver(scheduleOverlayUpdate);
      mutationObserver.observe(document.documentElement, {
        childList: true,
        subtree: true,
      });
      sendEvent({ type: "ready" });
    }
  });

  window.addEventListener("pagehide", disableAnnotation, { once: true });

  function handleMouseOver(event) {
    if (
      !enabled ||
      !(event.target instanceof Element) ||
      overlayHost?.contains(event.target)
    ) {
      return;
    }
    hoveredElement = event.target;
    updateHoverOverlay();
  }

  function handleMouseOut(event) {
    if (event.target !== hoveredElement) {
      return;
    }
    if (
      event.relatedTarget instanceof Element &&
      hoveredElement.contains(event.relatedTarget)
    ) {
      return;
    }
    hoveredElement = null;
    updateHoverOverlay();
  }

  function handleClick(event) {
    if (!enabled || !(event.target instanceof Element)) {
      return;
    }
    if (overlayHost?.contains(event.target)) {
      return;
    }
    event.preventDefault();
    event.stopImmediatePropagation();
    const selectionId = `${generation}:${++selectionCounter}`;
    clearSelection();
    selectedElements.set(selectionId, event.target);
    previewSelectionId = selectionId;
    hoveredElement = null;
    updateOverlay();
    openEditor(selectionId, event.target);
  }

  function handleKeyDown(event) {
    if (!enabled || event.key !== "Escape") {
      return;
    }
    event.preventDefault();
    event.stopImmediatePropagation();
    cancelAnnotation();
  }

  function describeElement(element) {
    const attributes = {};
    for (const name of ALLOWED_ATTRIBUTES) {
      if (element.hasAttribute(name)) {
        attributes[name] = bounded(
          element.getAttribute(name) ?? "",
          MAX_ATTRIBUTE_LENGTH,
        );
      }
    }
    const rect = element.getBoundingClientRect();
    const name =
      element.getAttribute("aria-label") ||
      element.getAttribute("alt") ||
      element.getAttribute("title") ||
      null;
    return {
      tag: bounded(element.localName || element.tagName || "", MAX_NAME_LENGTH),
      role: nullableBounded(element.getAttribute("role"), MAX_NAME_LENGTH),
      name: nullableBounded(name, MAX_NAME_LENGTH),
      text: nullableBounded(
        normalizeWhitespace(element.innerText || element.textContent || ""),
        MAX_TEXT_LENGTH,
      ),
      attributes,
      rect: {
        x: rect.x,
        y: rect.y,
        width: rect.width,
        height: rect.height,
      },
    };
  }

  function ensureOverlay() {
    if (overlayHost?.isConnected) {
      return;
    }
    overlayHost = document.createElement("div");
    overlayHost.setAttribute("data-morpheus-browser-annotation", "");
    Object.assign(overlayHost.style, {
      all: "initial",
      position: "fixed",
      inset: "0",
      pointerEvents: "none",
      zIndex: "2147483647",
    });
    overlayShadow = overlayHost.attachShadow({ mode: "closed" });
    (document.documentElement || document).appendChild(overlayHost);
    hoverOutline = createOutline({
      border: "2px dashed #0f766e",
      background: "rgba(13, 148, 136, 0.08)",
    });
  }

  function openEditor(selectionId, element) {
    editor?.remove();
    editorSelectionId = selectionId;
    editor = document.createElement("form");
    editor.setAttribute("aria-label", "Browser annotation comment");
    Object.assign(editor.style, {
      boxSizing: "border-box",
      display: "flex",
      flexDirection: "column",
      gap: "8px",
      position: "fixed",
      width: "min(320px, calc(100vw - 24px))",
      padding: "10px",
      pointerEvents: "auto",
      border: "1px solid rgba(15, 118, 110, 0.55)",
      borderRadius: "8px",
      background: "#ffffff",
      color: "#17211f",
      boxShadow: "0 10px 28px rgba(15, 23, 42, 0.22)",
      font: "13px/1.4 -apple-system, BlinkMacSystemFont, sans-serif",
    });

    const summary = document.createElement("div");
    summary.textContent = elementSummary(element);
    Object.assign(summary.style, {
      overflow: "hidden",
      color: "#475569",
      fontSize: "12px",
      textOverflow: "ellipsis",
      whiteSpace: "nowrap",
    });

    editorInput = document.createElement("textarea");
    editorInput.setAttribute("aria-label", "Annotation comment");
    editorInput.setAttribute("maxlength", String(MAX_COMMENT_LENGTH));
    editorInput.setAttribute("placeholder", "Add a comment…");
    Object.assign(editorInput.style, {
      boxSizing: "border-box",
      width: "100%",
      minHeight: "72px",
      resize: "vertical",
      padding: "7px 8px",
      border: "1px solid #cbd5e1",
      borderRadius: "6px",
      color: "#17211f",
      background: "#ffffff",
      font: "13px/1.4 -apple-system, BlinkMacSystemFont, sans-serif",
    });

    const actions = document.createElement("div");
    Object.assign(actions.style, {
      display: "flex",
      justifyContent: "flex-end",
      gap: "6px",
    });
    const cancelButton = editorButton("Cancel", false);
    cancelButton.setAttribute("type", "button");
    cancelButton.addEventListener("click", cancelAnnotation);
    const confirmButton = editorButton("Add comment", true);
    confirmButton.setAttribute("type", "submit");
    actions.appendChild(cancelButton);
    actions.appendChild(confirmButton);
    editor.appendChild(summary);
    editor.appendChild(editorInput);
    editor.appendChild(actions);
    editor.addEventListener("submit", handleEditorSubmit);
    overlayShadow?.appendChild(editor);
    updateEditorPosition();
    editorInput.focus();
  }

  function editorButton(label, primary) {
    const button = document.createElement("button");
    button.textContent = label;
    Object.assign(button.style, {
      padding: "5px 8px",
      border: primary ? "1px solid #0f766e" : "1px solid #cbd5e1",
      borderRadius: "6px",
      color: primary ? "#ffffff" : "#334155",
      background: primary ? "#0f766e" : "#ffffff",
      font: "600 12px/1.3 -apple-system, BlinkMacSystemFont, sans-serif",
      cursor: "pointer",
    });
    return button;
  }

  function handleEditorSubmit(event) {
    event.preventDefault();
    event.stopImmediatePropagation();
    const selectionId = editorSelectionId;
    const element = selectionId ? selectedElements.get(selectionId) : null;
    const comment = bounded(
      editorInput?.value?.trim() ?? "",
      MAX_COMMENT_LENGTH,
    );
    if (!selectionId || !element || !comment) {
      editorInput?.focus();
      return;
    }
    try {
      sendEvent({
        type: "selected",
        selectionId,
        element: describeElement(element),
        comment,
      });
      editor?.remove();
      editor = null;
      editorInput = null;
      editorSelectionId = null;
    } catch {
      failAnnotation("descriptor-failed");
    }
  }

  function elementSummary(element) {
    const descriptor = describeElement(element);
    return bounded(
      descriptor.name || descriptor.text || `<${descriptor.tag}>`,
      160,
    );
  }

  function createOutline({ border, background }) {
    const outline = document.createElement("div");
    Object.assign(outline.style, {
      boxSizing: "border-box",
      display: "none",
      position: "fixed",
      pointerEvents: "none",
      border,
      borderRadius: "3px",
      background,
    });
    overlayShadow?.appendChild(outline);
    return outline;
  }

  function outlineForSelection(selectionId) {
    const existing = overlayOutlines.get(selectionId);
    if (existing) {
      return existing;
    }
    const outline = createOutline({
      border: "2px solid #2563eb",
      background: "rgba(37, 99, 235, 0.08)",
    });
    overlayOutlines.set(selectionId, outline);
    return outline;
  }

  function scheduleOverlayUpdate() {
    if (scheduledFrame !== null) {
      return;
    }
    scheduledFrame = requestAnimationFrame(() => {
      scheduledFrame = null;
      updateOverlay();
    });
  }

  function updateOverlay() {
    updateHoverOverlay();
    for (const [selectionId, element] of selectedElements) {
      const outline = outlineForSelection(selectionId);
      if (!element.isConnected) {
        failAnnotation("selection-stale");
        return;
      }
      const rect = element.getBoundingClientRect();
      Object.assign(outline.style, {
        display: rect.width > 0 && rect.height > 0 ? "block" : "none",
        left: `${rect.x}px`,
        top: `${rect.y}px`,
        width: `${rect.width}px`,
        height: `${rect.height}px`,
        opacity:
          previewSelectionId == null || previewSelectionId === selectionId
            ? "1"
            : "0.45",
      });
    }
    updateEditorPosition();
  }

  function updateHoverOverlay() {
    if (!hoverOutline) {
      return;
    }
    if (!enabled || !hoveredElement?.isConnected) {
      hoverOutline.style.display = "none";
      return;
    }
    const rect = hoveredElement.getBoundingClientRect();
    Object.assign(hoverOutline.style, {
      display: rect.width > 0 && rect.height > 0 ? "block" : "none",
      left: `${rect.x}px`,
      top: `${rect.y}px`,
      width: `${rect.width}px`,
      height: `${rect.height}px`,
    });
  }

  function updateEditorPosition() {
    if (!editor || !editorSelectionId) {
      return;
    }
    const element = selectedElements.get(editorSelectionId);
    if (!element?.isConnected) {
      failAnnotation("selection-stale");
      return;
    }
    const rect = element.getBoundingClientRect();
    const editorRect = editor.getBoundingClientRect();
    const viewportWidth =
      Number(window.innerWidth) || document.documentElement?.clientWidth || 0;
    const viewportHeight =
      Number(window.innerHeight) || document.documentElement?.clientHeight || 0;
    const width =
      editorRect.width || Math.min(320, Math.max(0, viewportWidth - 24));
    const height = editorRect.height || 150;
    const left = Math.max(
      12,
      Math.min(rect.x, Math.max(12, viewportWidth - width - 12)),
    );
    const below = rect.y + rect.height + 8;
    const top =
      below + height <= viewportHeight - 12
        ? below
        : Math.max(12, rect.y - height - 8);
    Object.assign(editor.style, {
      left: `${left}px`,
      top: `${top}px`,
    });
  }

  function clearSelection() {
    selectedElements.clear();
    for (const outline of overlayOutlines.values()) {
      outline.remove();
    }
    overlayOutlines.clear();
    previewSelectionId = null;
    editor?.remove();
    editor = null;
    editorInput = null;
    editorSelectionId = null;
  }

  function cancelAnnotation() {
    disableAnnotation();
    sendEvent({ type: "cancelled" });
  }

  function failAnnotation(code) {
    disableAnnotation();
    sendEvent({ type: "error", code });
  }

  function disableAnnotation() {
    enabled = false;
    hoveredElement = null;
    clearSelection();
    document.removeEventListener("mouseover", handleMouseOver, true);
    document.removeEventListener("mouseout", handleMouseOut, true);
    document.removeEventListener("click", handleClick, true);
    document.removeEventListener("keydown", handleKeyDown, true);
    window.removeEventListener("scroll", scheduleOverlayUpdate, true);
    window.removeEventListener("resize", scheduleOverlayUpdate, true);
    mutationObserver?.disconnect();
    mutationObserver = null;
    if (scheduledFrame !== null) {
      cancelAnimationFrame(scheduledFrame);
      scheduledFrame = null;
    }
    overlayHost?.remove();
    overlayHost = null;
    overlayShadow = null;
    hoverOutline = null;
  }

  function sendEvent(payload) {
    if (generation <= 0) {
      return;
    }
    ipcRenderer.send(EVENT_CHANNEL, {
      version: VERSION,
      generation,
      url: bounded(window.location.href, MAX_URL_LENGTH),
      ...payload,
    });
  }

  function normalizeWhitespace(value) {
    return String(value).replace(/\s+/g, " ").trim();
  }

  function nullableBounded(value, maxLength) {
    return value ? bounded(value, maxLength) : null;
  }

  function bounded(value, maxLength) {
    return String(value).slice(0, maxLength);
  }
}
