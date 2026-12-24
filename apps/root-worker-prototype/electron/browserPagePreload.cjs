"use strict";

const { ipcRenderer } = require("electron");
const {
  browserAnnotationSelectorHint,
} = require("./browserAnnotationLocator.cjs");
const NATIVE_UI_CATALOG = require("../shared/nativeUiCatalog.json");

const VERSION = 1;
const COMMAND_CHANNEL = "codex:browser-page:annotation-command";
const EVENT_CHANNEL = "codex:browser-page:annotation-event";
const REVIEW_IMAGE_COMMAND_CHANNEL =
  "codex:browser-page:review-image-command";
const REVIEW_IMAGE_EVENT_CHANNEL = "codex:browser-page:review-image-event";
const REVIEW_IMAGE_MARKER = "data-morpheus-review-image";
const MAX_REVIEW_IMAGE_REQUESTS = 8;
// The main process can silently ignore a review-image request (lost binding,
// navigated document, stale generation). Expire unanswered requests so a
// sequence of ignored activations cannot pin the page at the request cap.
const REVIEW_IMAGE_REQUEST_TIMEOUT_MS = 15_000;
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
  let reviewImageGeneration = 0;
  let reviewImageEnabled = false;
  let reviewImageRequestCounter = 0;
  const reviewImageTriggers = new Map();
  const reviewImageTimers = new Map();
  let enabled = false;
  let uiLocale = "en";
  let generation = 0;
  let overlayHost = null;
  let overlayShadow = null;
  let hoverOutline = null;
  let hoverBadge = null;
  let hoverLabel = null;
  let hoveredElement = null;
  let editor = null;
  let editorError = null;
  let editorInput = null;
  let editorSelectionId = null;
  let deliveryPending = false;
  const selectedElements = new Map();
  const selectionSelectorHints = new Map();
  const overlayOutlines = new Map();
  const selectionBadges = new Map();
  const acceptedSelectionIds = new Set();
  let previewSelectionId = null;
  let selectionCounter = 0;
  let scheduledFrame = null;
  let mutationObserver = null;

  ipcRenderer.on(REVIEW_IMAGE_COMMAND_CHANNEL, (_event, command) => {
    if (
      !command ||
      command.version !== VERSION ||
      !Number.isSafeInteger(command.generation) ||
      command.generation <= 0
    ) {
      return;
    }
    if (command.type === "set-capability") {
      if (
        command.generation !== reviewImageGeneration ||
        command.enabled !== true
      ) {
        clearReviewImageRequests();
      }
      reviewImageGeneration = command.generation;
      reviewImageEnabled = command.enabled === true;
      return;
    }
    if (command.generation !== reviewImageGeneration) {
      return;
    }
    const trigger = reviewImageTriggers.get(command.requestId);
    if (command.type === "restore-focus") {
      clearReviewImageRequest(command.requestId);
      trigger?.focus({ preventScroll: true });
      return;
    }
    if (command.type === "rejected") {
      clearReviewImageRequest(command.requestId);
      trigger?.setAttribute("data-morpheus-review-image-error", command.code);
      trigger?.dispatchEvent(
        new CustomEvent("morpheus-review-image-rejected", {
          detail: { code: command.code },
        }),
      );
    }
  });

  document.addEventListener("click", handleReviewImageActivation, true);
  document.addEventListener("keydown", handleReviewImageActivation, true);
  window.addEventListener(
    "pagehide",
    () => {
      reviewImageEnabled = false;
      clearReviewImageRequests();
    },
    { once: true },
  );

  ipcRenderer.on(COMMAND_CHANNEL, (_event, command) => {
    if (
      !command ||
      command.version !== VERSION ||
      !Number.isSafeInteger(command.generation) ||
      command.generation <= 0
    ) {
      return;
    }
    if (command.type === "set-locale") {
      if (command.generation === generation) applyUiLocale(command.locale);
      return;
    }
    if (command.type === "selection-state") {
      if (command.generation !== generation || !enabled) {
        return;
      }
      const retained = new Set(command.retainedSelectionIds ?? []);
      acceptedSelectionIds.clear();
      for (const selectionId of command.acceptedSelectionIds ?? []) {
        if (retained.has(selectionId)) {
          acceptedSelectionIds.add(selectionId);
        }
      }
      const nextPreviewSelectionId = command.previewSelectionId ?? null;
      const previewChanged = editorSelectionId !== nextPreviewSelectionId;
      if (previewChanged) {
        closeEditor();
      }
      for (const selection of command.restoredSelections ?? []) {
        if (selectedElements.has(selection.id)) continue;
        const element = resolveRestoredSelectionElement(selection);
        if (element) {
          selectedElements.set(selection.id, element);
          selectionSelectorHints.set(selection.id, selection.selectorHint);
        }
      }
      for (const selectionId of selectedElements.keys()) {
        if (!retained.has(selectionId)) {
          selectedElements.delete(selectionId);
          selectionSelectorHints.delete(selectionId);
          overlayOutlines.get(selectionId)?.remove();
          overlayOutlines.delete(selectionId);
          selectionBadges.get(selectionId)?.remove();
          selectionBadges.delete(selectionId);
        }
      }
      if (command.error) {
        setEditorError(command.error);
      }
      deliveryPending = false;
      setEditorActionsDisabled(false);
      if (command.error && editorInput) {
        editorInput.focus();
      }
      previewSelectionId = nextPreviewSelectionId;
      const restoredEditorSelection = (command.restoredSelections ?? []).find(
        (selection) => selection.id === previewSelectionId,
      );
      const restoredEditorElement = previewSelectionId
        ? selectedElements.get(previewSelectionId)
        : null;
      if (
        restoredEditorSelection &&
        restoredEditorElement &&
        editorSelectionId !== previewSelectionId
      ) {
        openEditor(previewSelectionId, restoredEditorElement);
        editorInput.value = restoredEditorSelection.comment ?? "";
      }
      scheduleOverlayUpdate();
      return;
    }
    if (command.type !== "set-mode" || typeof command.enabled !== "boolean") {
      return;
    }
    applyUiLocale(command.locale);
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

  function handleReviewImageActivation(event) {
    if (
      !reviewImageEnabled ||
      event.isTrusted !== true ||
      !(event.target instanceof Element) ||
      (event.type === "keydown" &&
        event.key !== "Enter" &&
        event.key !== " ")
    ) {
      return;
    }
    const trigger = event.target.closest(`[${REVIEW_IMAGE_MARKER}]`);
    if (!(trigger instanceof HTMLElement)) {
      return;
    }
    event.preventDefault();
    event.stopImmediatePropagation();
    if (reviewImageTriggers.size >= MAX_REVIEW_IMAGE_REQUESTS) {
      trigger.setAttribute(
        "data-morpheus-review-image-error",
        "request-limit",
      );
      trigger.dispatchEvent(
        new CustomEvent("morpheus-review-image-rejected", {
          detail: { code: "request-limit" },
        }),
      );
      return;
    }
    if (reviewImageRequestCounter >= Number.MAX_SAFE_INTEGER) {
      reviewImageRequestCounter = 0;
    }
    const requestId = `${reviewImageGeneration}:${++reviewImageRequestCounter}`;
    reviewImageTriggers.set(requestId, trigger);
    scheduleReviewImageTimeout(requestId);
    const image =
      trigger instanceof HTMLImageElement
        ? trigger
        : trigger.querySelector("img");
    ipcRenderer.send(REVIEW_IMAGE_EVENT_CHANNEL, {
      version: VERSION,
      type: "open",
      generation: reviewImageGeneration,
      requestId,
      relativeRef: trigger.getAttribute(REVIEW_IMAGE_MARKER) ?? "",
      alt:
        trigger.getAttribute("aria-label") ??
        image?.getAttribute("alt") ??
        "",
      caption: trigger.getAttribute("data-caption"),
      source: trigger.getAttribute("data-source"),
    });
  }

  function scheduleReviewImageTimeout(requestId) {
    if (typeof setTimeout !== "function") {
      return;
    }
    const timer = setTimeout(() => {
      reviewImageTimers.delete(requestId);
      // Release the slot quietly: the request was never answered, so the page
      // UI must stay eligible to retry instead of being marked rejected.
      reviewImageTriggers.delete(requestId);
    }, REVIEW_IMAGE_REQUEST_TIMEOUT_MS);
    reviewImageTimers.set(requestId, timer);
  }

  function clearReviewImageRequest(requestId) {
    reviewImageTriggers.delete(requestId);
    const timer = reviewImageTimers.get(requestId);
    if (timer !== undefined) {
      reviewImageTimers.delete(requestId);
      if (typeof clearTimeout === "function") {
        clearTimeout(timer);
      }
    }
  }

  function clearReviewImageRequests() {
    reviewImageTriggers.clear();
    if (typeof clearTimeout === "function") {
      for (const timer of reviewImageTimers.values()) {
        clearTimeout(timer);
      }
    }
    reviewImageTimers.clear();
  }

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
    if (deliveryPending) {
      return;
    }
    const selectionId = `${generation}:${++selectionCounter}`;
    if (
      editorSelectionId &&
      !acceptedSelectionIds.has(editorSelectionId)
    ) {
      removeSelection(editorSelectionId);
    }
    closeEditor();
    selectedElements.set(selectionId, event.target);
    const selectorHint = browserAnnotationSelectorHint(event.target, {
      document,
      overlayHost,
    });
    if (!selectorHint) {
      selectedElements.delete(selectionId);
      failAnnotation("selector-failed");
      return;
    }
    selectionSelectorHints.set(selectionId, selectorHint);
    previewSelectionId = selectionId;
    hoveredElement = null;
    updateOverlay();
    openEditor(selectionId, event.target);
    sendEvent({
      type: "editing",
      selectionId,
      selectorHint,
      element: describeElement(event.target),
    });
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

  function resolveRestoredSelectionElement(selection) {
    let candidates = [];
    try {
      candidates = [...document.querySelectorAll(selection.selectorHint)];
    } catch {}
    if (candidates.length === 0) {
      const tag = selection.selectorHint.match(
        /(?:^|>\s*)([a-z][a-z0-9-]*)[^>]*$/i,
      )?.[1];
      try {
        candidates = [...document.querySelectorAll(tag || "*")];
      } catch {
        return null;
      }
    }
    const target = selection.bounds;
    return (
      candidates
        .filter((candidate) => !overlayHost?.contains(candidate))
        .map((candidate) => {
          const rect = candidate.getBoundingClientRect();
          const distance =
            Math.abs(rect.x - target.x) +
            Math.abs(rect.y - target.y) +
            Math.abs(rect.width - target.width) +
            Math.abs(rect.height - target.height);
          return { candidate, distance };
        })
        .sort((left, right) => left.distance - right.distance)[0]?.candidate ??
      null
    );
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
      border: "2px solid #2563eb",
      background: "rgba(37, 99, 235, 0.04)",
    });
    hoverBadge = createBadge();
    hoverLabel = document.createElement("div");
    Object.assign(hoverLabel.style, {
      display: "none",
      position: "fixed",
      maxWidth: "240px",
      overflow: "hidden",
      padding: "3px 6px",
      borderRadius: "4px",
      background: "#202124",
      color: "#ffffff",
      font: "500 11px/1.3 -apple-system, BlinkMacSystemFont, sans-serif",
      pointerEvents: "none",
      textOverflow: "ellipsis",
      whiteSpace: "nowrap",
    });
    overlayShadow?.appendChild(hoverLabel);
  }

  function openEditor(selectionId, element) {
    editor?.remove();
    editorSelectionId = selectionId;
    editor = document.createElement("form");
    editor.setAttribute("aria-label", NATIVE_UI_CATALOG[uiLocale].browserComment);
    editor.setAttribute("lang", uiLocale);
    Object.assign(editor.style, {
      boxSizing: "border-box",
      display: "flex",
      flexDirection: "column",
      gap: "8px",
      position: "fixed",
      width: "min(340px, calc(100vw - 24px))",
      padding: "12px",
      pointerEvents: "auto",
      border: "1px solid rgba(255, 255, 255, 0.14)",
      borderRadius: "9px",
      background: "#202124",
      color: "#f8fafc",
      boxShadow: "0 12px 30px rgba(15, 23, 42, 0.32)",
      font: "13px/1.4 -apple-system, BlinkMacSystemFont, sans-serif",
    });

    const arrow = document.createElement("div");
    Object.assign(arrow.style, {
      position: "absolute",
      top: "-8px",
      left: "14px",
      width: "16px",
      height: "16px",
      background: "#202124",
      transform: "rotate(45deg)",
    });

    const summary = document.createElement("div");
    summary.textContent = `${element.localName || element.tagName.toLowerCase()} · ${elementSummary(element)}`;
    Object.assign(summary.style, {
      overflow: "hidden",
      color: "#e2e8f0",
      fontSize: "12px",
      textOverflow: "ellipsis",
      whiteSpace: "nowrap",
    });

    editorInput = document.createElement("textarea");
    editorInput.setAttribute("aria-label", NATIVE_UI_CATALOG[uiLocale].annotationComment);
    editorInput.setAttribute("maxlength", String(MAX_COMMENT_LENGTH));
    editorInput.setAttribute("placeholder", NATIVE_UI_CATALOG[uiLocale].placeholder);
    Object.assign(editorInput.style, {
      boxSizing: "border-box",
      width: "100%",
      minHeight: "72px",
      resize: "vertical",
      padding: "7px 8px",
      border: "1px solid rgba(255, 255, 255, 0.22)",
      borderRadius: "6px",
      color: "#f8fafc",
      background: "#292a2d",
      font: "13px/1.4 -apple-system, BlinkMacSystemFont, sans-serif",
    });

    editorError = document.createElement("div");
    editorError.setAttribute("role", "alert");
    Object.assign(editorError.style, {
      display: "none",
      color: "#fca5a5",
      fontSize: "11px",
    });

    const actions = document.createElement("div");
    Object.assign(actions.style, {
      display: "flex",
      justifyContent: "flex-end",
      gap: "6px",
    });
    const cancelButton = editorButton("cancel", false);
    cancelButton.setAttribute("type", "button");
    cancelButton.addEventListener("click", cancelAnnotation);
    const promptButton = editorButton("addPrompt", false);
    promptButton.setAttribute("type", "button");
    promptButton.addEventListener("click", () => submitEditor("prompt"));
    const sendButton = editorButton("sendNow", true);
    sendButton.setAttribute("type", "submit");
    editor.appendChild(arrow);
    editor.appendChild(summary);
    editor.appendChild(editorInput);
    editor.appendChild(editorError);
    actions.appendChild(cancelButton);
    actions.appendChild(promptButton);
    actions.appendChild(sendButton);
    editor.appendChild(actions);
    editor.addEventListener("submit", handleEditorSubmit);
    overlayShadow?.appendChild(editor);
    updateEditorPosition();
    editorInput.focus();
  }

  function editorButton(key, primary) {
    const button = document.createElement("button");
    button.textContent = NATIVE_UI_CATALOG[uiLocale][key];
    button.setAttribute("data-annotation-label", key);
    Object.assign(button.style, {
      padding: "5px 8px",
      border: primary
        ? "1px solid #2563eb"
        : "1px solid rgba(255, 255, 255, 0.28)",
      borderRadius: "6px",
      color: "#ffffff",
      background: primary ? "#2563eb" : "transparent",
      font: "600 12px/1.3 -apple-system, BlinkMacSystemFont, sans-serif",
      cursor: "pointer",
    });
    return button;
  }

  function applyUiLocale(locale) {
    if (locale !== "en" && locale !== "zh-CN") return;
    uiLocale = locale;
    if (!editor) return;
    const labels = NATIVE_UI_CATALOG[uiLocale];
    editor.setAttribute("aria-label", labels.browserComment);
    editor.setAttribute("lang", uiLocale);
    editorInput?.setAttribute("aria-label", labels.annotationComment);
    editorInput?.setAttribute("placeholder", labels.placeholder);
    for (const button of editor.querySelectorAll("[data-annotation-label]")) {
      button.textContent = labels[button.getAttribute("data-annotation-label")];
    }
  }

  function handleEditorSubmit(event) {
    event.preventDefault();
    event.stopImmediatePropagation();
    submitEditor("send");
  }

  function submitEditor(action) {
    if (deliveryPending) {
      return;
    }
    const selectionId = editorSelectionId;
    const element = selectionId ? selectedElements.get(selectionId) : null;
    const selectorHint = selectionId
      ? selectionSelectorHints.get(selectionId)
      : null;
    const comment = bounded(
      editorInput?.value?.trim() ?? "",
      MAX_COMMENT_LENGTH,
    );
    if (!selectionId || !element || !selectorHint) {
      editorInput?.focus();
      return;
    }
    deliveryPending = true;
    setEditorError("");
    setEditorActionsDisabled(true);
    try {
      sendEvent({
        type: "selected",
        action,
        selectionId,
        selectorHint,
        element: describeElement(element),
        comment,
      });
    } catch {
      failAnnotation("descriptor-failed");
    }
  }

  function setEditorActionsDisabled(disabled) {
    const actions = editor?.children?.[4];
    for (const button of actions?.children ?? []) {
      button.disabled = disabled;
      button.style.opacity = disabled ? "0.55" : "1";
      button.style.cursor = disabled ? "default" : "pointer";
    }
  }

  function setEditorError(message) {
    if (!editorError) {
      return;
    }
    editorError.textContent = bounded(message, MAX_TEXT_LENGTH);
    editorError.style.display = message ? "block" : "none";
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

  function createBadge() {
    const badge = document.createElement("div");
    badge.textContent = "1";
    Object.assign(badge.style, {
      display: "none",
      position: "fixed",
      width: "20px",
      height: "20px",
      borderRadius: "999px",
      background: "#2563eb",
      color: "#ffffff",
      font: "600 11px/20px -apple-system, BlinkMacSystemFont, sans-serif",
      pointerEvents: "none",
      textAlign: "center",
    });
    overlayShadow?.appendChild(badge);
    return badge;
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

  function badgeForSelection(selectionId) {
    const existing = selectionBadges.get(selectionId);
    if (existing) {
      return existing;
    }
    const badge = createBadge();
    selectionBadges.set(selectionId, badge);
    return badge;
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
    let ordinal = 0;
    for (const [selectionId, element] of selectedElements) {
      ordinal += 1;
      const outline = outlineForSelection(selectionId);
      const badge = badgeForSelection(selectionId);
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
      badge.textContent = String(ordinal);
      Object.assign(badge.style, {
        display: rect.width > 0 && rect.height > 0 ? "block" : "none",
        left: `${rect.x - 10}px`,
        top: `${rect.y - 10}px`,
      });
    }
    updateEditorPosition();
  }

  function updateHoverOverlay() {
    if (!hoverOutline || !hoverBadge || !hoverLabel) {
      return;
    }
    if (!enabled || !hoveredElement?.isConnected) {
      hoverOutline.style.display = "none";
      hoverBadge.style.display = "none";
      hoverLabel.style.display = "none";
      return;
    }
    const rect = hoveredElement.getBoundingClientRect();
    let ordinal = 1;
    let matchedSelection = false;
    for (const element of selectedElements.values()) {
      if (element === hoveredElement) {
        matchedSelection = true;
        break;
      }
      ordinal += 1;
    }
    if (!matchedSelection) {
      const replacesCurrentPreview =
        editorSelectionId &&
        !acceptedSelectionIds.has(editorSelectionId) &&
        selectedElements.has(editorSelectionId);
      ordinal = selectedElements.size + (replacesCurrentPreview ? 0 : 1);
    }
    hoverBadge.textContent = String(ordinal);
    Object.assign(hoverOutline.style, {
      display: rect.width > 0 && rect.height > 0 ? "block" : "none",
      left: `${rect.x}px`,
      top: `${rect.y}px`,
      width: `${rect.width}px`,
      height: `${rect.height}px`,
    });
    Object.assign(hoverBadge.style, {
      display: rect.width > 0 && rect.height > 0 ? "block" : "none",
      left: `${rect.x - 10}px`,
      top: `${rect.y - 10}px`,
    });
    hoverLabel.textContent = `${hoveredElement.localName || hoveredElement.tagName.toLowerCase()}.${bounded(hoveredElement.getAttribute("class") ?? "", 80)}`;
    Object.assign(hoverLabel.style, {
      display: rect.width > 0 && rect.height > 0 ? "block" : "none",
      left: `${Math.max(4, rect.x)}px`,
      top: `${Math.max(4, rect.y - 25)}px`,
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

  function closeEditor() {
    previewSelectionId = null;
    editor?.remove();
    editor = null;
    editorError = null;
    editorInput = null;
    editorSelectionId = null;
    deliveryPending = false;
  }

  function removeSelection(selectionId) {
    selectedElements.delete(selectionId);
    selectionSelectorHints.delete(selectionId);
    acceptedSelectionIds.delete(selectionId);
    overlayOutlines.get(selectionId)?.remove();
    overlayOutlines.delete(selectionId);
    selectionBadges.get(selectionId)?.remove();
    selectionBadges.delete(selectionId);
  }

  function clearSelection() {
    for (const selectionId of [...selectedElements.keys()]) {
      removeSelection(selectionId);
    }
    closeEditor();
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
    hoverBadge = null;
    hoverLabel = null;
    selectionBadges.clear();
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
