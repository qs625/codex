"use strict";

const { ipcRenderer } = require("electron");

const VERSION = 1;
const COMMAND_CHANNEL = "codex:browser-page:annotation-command";
const EVENT_CHANNEL = "codex:browser-page:annotation-event";
const MAX_URL_LENGTH = 2_048;
const MAX_NAME_LENGTH = 256;
const MAX_TEXT_LENGTH = 512;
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
    if (
      command.type !== "set-mode" ||
      typeof command.enabled !== "boolean"
    ) {
      return;
    }
    enabled = command.enabled;
    generation = command.generation;
    if (enabled) {
      ensureOverlay();
      document.addEventListener("click", handleClick, true);
      window.addEventListener("scroll", scheduleOverlayUpdate, true);
      window.addEventListener("resize", scheduleOverlayUpdate, true);
      mutationObserver = new MutationObserver(scheduleOverlayUpdate);
      mutationObserver.observe(document.documentElement, {
        childList: true,
        subtree: true,
      });
    } else {
      disableAnnotation();
    }
    sendEvent({ type: "ready" });
  });

  window.addEventListener("pagehide", disableAnnotation, { once: true });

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
    selectedElements.set(selectionId, event.target);
    previewSelectionId = selectionId;
    updateOverlay();
    try {
      sendEvent({
        type: "selected",
        selectionId,
        element: describeElement(event.target),
      });
    } catch {
      sendEvent({ type: "error", code: "descriptor-failed" });
    }
  }

  function describeElement(element) {
    const attributes = {};
    for (const name of ALLOWED_ATTRIBUTES) {
      if (element.hasAttribute(name)) {
        attributes[name] = bounded(element.getAttribute(name) ?? "", MAX_ATTRIBUTE_LENGTH);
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
  }

  function outlineForSelection(selectionId) {
    const existing = overlayOutlines.get(selectionId);
    if (existing) {
      return existing;
    }
    const outline = document.createElement("div");
    Object.assign(outline.style, {
      boxSizing: "border-box",
      display: "none",
      position: "fixed",
      pointerEvents: "none",
      border: "2px solid #2563eb",
      borderRadius: "3px",
      background: "rgba(37, 99, 235, 0.08)",
    });
    overlayShadow?.appendChild(outline);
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
    for (const [selectionId, element] of selectedElements) {
      const outline = outlineForSelection(selectionId);
      if (!element.isConnected) {
        outline.style.display = "none";
        continue;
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
  }

  function disableAnnotation() {
    enabled = false;
    selectedElements.clear();
    overlayOutlines.clear();
    previewSelectionId = null;
    document.removeEventListener("click", handleClick, true);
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
