import { useEffect, useMemo, useRef, useState } from "react";
import { useI18n } from "../i18n/react";
import { inspectText } from "../i18n/catalogs/inspect";
import { formatNumber } from "../i18n";

import {
  buildToolInspectorViewModel,
  boundedInspectorText,
  formatInspectorValue,
  type InspectableToolItem,
  type ToolInspectorResult,
} from "../lib/toolInspector";
import { TerminalOutputView } from "./TerminalOutputView";
import { ZoomableImage } from "./ZoomableImage";
import { shouldDismissOnOutsidePointer } from "../lib/outsidePointerDismiss";
import { CheckIcon, CopyIcon, ExpandIcon } from "./icons";
import {
  inspectorCode, inspectorCapturedPatch, inspectorContentParts,
  inspectorJavaScriptTokens, type InspectorPart,
} from "../lib/toolInspectorContent";

export function ToolInspectorPanel({
  item,
  onClose,
}: {
  item: InspectableToolItem;
  onClose: () => void;
}) {
  const { t, locale } = useI18n("inspect");
  const panelRef = useRef<HTMLElement | null>(null);
  const model = useMemo(() => buildToolInspectorViewModel(item), [item, locale]);
  const titleRef = useRef<HTMLHeadingElement | null>(null);
  const [nameOverflow, setNameOverflow] = useState(false);
  const [fullNameOpen, setFullNameOpen] = useState(false);
  const onCloseRef = useRef(onClose);
  onCloseRef.current = onClose;
  const code = inspectorCode(item, model.parameters);
  const patch = inspectorCapturedPatch(item, model.parameters);
  const commandParameters = model.command ? model.parameters as { command: string; cwd: string | null } : null;
  const resultCopy = inspectorResultCopy(item, model);
  const resultCopyLabel = model.command
    ? t("copyOutput")
    : model.result.kind === "error"
      ? t("copyError")
      : t("copyFull");
  useEffect(() => {
    setFullNameOpen(false);
    const title = titleRef.current;
    if (!title) return;
    const update = () => setNameOverflow(title.scrollWidth > title.clientWidth);
    update();
    const observer = new ResizeObserver(update);
    observer.observe(title);
    return () => observer.disconnect();
  }, [model.id, model.name]);

  useEffect(() => {
    const scroll = panelRef.current?.querySelector<HTMLElement>(
      ".tool-inspector-scroll",
    );
    if (scroll) {
      scroll.scrollTop = 0;
    }
    panelRef.current?.querySelector<HTMLElement>("h2")?.focus();
  }, [item.id]);
  useEffect(() => {
    function handleKeyDown(event: KeyboardEvent) {
      if (event.key !== "Escape" || event.defaultPrevented) {
        return;
      }
      if (
        panelRef.current?.querySelector(".tool-inspector-full-view") != null ||
        document.querySelector(".image-lightbox") != null
      ) {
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
      const blocked =
        document.querySelector(".tool-inspector-full-view") != null ||
        document.querySelector(".image-lightbox") != null ||
        (target instanceof Element &&
          target.closest(
            "[data-tool-transaction-id], [data-tool-group-entry-ids], .inter-agent-message, .annotation-inspect-trigger",
          ) != null);
      if (
        !shouldDismissOnOutsidePointer({
          button: event.button,
          targetIsNode,
          panelContainsTarget,
          blocked,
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

  return (
    <aside
      ref={panelRef}
      id="tool-inspector-panel"
      className="tool-inspector-view"
      aria-labelledby="tool-inspector-title"
    >
      <button
        type="button"
        className="tool-inspector-close"
        aria-label={t("close")}
        onClick={onClose}
      >
        ×
      </button>
      <header className="panel-content-header tool-inspector-header">
        <div className="panel-content-copy">
          <div className="tool-inspector-title-row">
            <h2 ref={titleRef} id="tool-inspector-title" tabIndex={-1}>
              {model.name}
            </h2>
            {nameOverflow ? (
              <button
                type="button"
                className="tool-inspector-icon-button"
                aria-label={t("fullName")}
                title={t("fullName")}
                onClick={() => setFullNameOpen(true)}
              >
                <ExpandIcon />
              </button>
            ) : null}
            <span className={`tool-inspector-status ${statusTone(model.status)}`}>
              {statusLabel(model.status)}
            </span>
            {model.durationMs != null && !model.command ? (
              <span className="tool-inspector-duration">{formatDuration(model.durationMs)}</span>
            ) : null}
          </div>
        </div>
      </header>
      <div className="tool-inspector-scroll">
        {commandParameters ? <section className="tool-inspector-section" aria-label={t("command")}>
          <div className="tool-inspector-section-header"><h3>{t("commandShell")}</h3><CopyButton value={commandParameters.command} label={t("copyCommand")} /></div>
          <BoundedValue text={commandParameters.command} fullLabel={t("fullCommand")} />
          <dl><dt>{t("workingDirectory")}</dt><dd>{commandParameters.cwd ?? t("notRecorded")}</dd></dl>
        </section> : code !== null ? (
          <section className="tool-inspector-section" aria-label={t("input")}>
            <div className="tool-inspector-section-header"><h3>{t("inputJavaScript")}</h3><CopyButton value={code} label={t("copyCode")} /></div>
            <BoundedValue key={`${model.id}:code`} text={code} fullLabel={t("fullCode")} javascript />
          </section>
        ) : patch !== null ? <section className="tool-inspector-section" aria-label={t("input")}>
          <div className="tool-inspector-section-header"><h3>{t("capturedPatch")}</h3><CopyButton value={patch} label={t("copyCaptured")} /></div>
          <BoundedValue key={`${model.id}:patch`} text={patch} fullLabel={t("openCaptured")} />
        </section> : <InspectorValueSection
          key={`${model.id}:parameters`}
          title={t("input")}
          value={model.parameters}
          emptyCopy={t("noParameters")}
          fullLabel={t("fullParameters")}
        />}
        <section className="tool-inspector-section" aria-labelledby="tool-result-title">
          <div className="tool-inspector-section-header">
            <h3 id="tool-result-title">{t("result")}</h3>
            {resultCopy ? <CopyButton value={resultCopy} label={resultCopyLabel} /> : null}
          </div>
          {model.command ? (
            <CommandResult
              key={model.id}
              command={model.command}
            />
          ) : (
            <OrdinaryResult key={model.id} item={item} result={model.result} recordedResult={model.recordedResult} />
          )}
        </section>
      </div>
      {fullNameOpen ? <FullValueDialog text={model.name} label={t("fullName")} onClose={() => setFullNameOpen(false)} /> : null}
    </aside>
  );
}

function InspectorValueSection({
  emptyCopy,
  fullLabel,
  title,
  value,
}: {
  emptyCopy: string;
  fullLabel: string;
  title: string;
  value: unknown;
}) {
  const formatted = formatInspectorValue(value);
  const isEmptyObject =
    value != null &&
    typeof value === "object" &&
    !Array.isArray(value) &&
    Object.keys(value as Record<string, unknown>).length === 0;
  return (
    <section className="tool-inspector-section" aria-label={title}>
      <div className="tool-inspector-section-header">
        <h3>{title}</h3>
        <CopyButton value={formatted} />
      </div>
      {isEmptyObject ? (
        <p className="tool-inspector-empty-hint">{emptyCopy}</p>
      ) : null}
      <BoundedValue text={formatted} fullLabel={fullLabel} />
    </section>
  );
}

function OrdinaryResult({ item, result, recordedResult }: {
  item: InspectableToolItem; result: ToolInspectorResult; recordedResult: unknown;
}) {
  const { t } = useI18n("inspect");
  if (result.kind === "pending") {
    return (
      <>
      <div className="tool-inspector-state pending" role="status">
        <span className="tool-inspector-spinner" aria-hidden="true" />
        <strong>{t("waiting")}</strong>
        <span>
          {result.partial
            ? t("partial")
            : t("noOutputYet")}
        </span>
      </div>
      {result.partial ? <ProjectedResult item={item} value={result.value} /> : null}
      </>
    );
  }
  if (result.kind === "empty") {
    return (
      <div className="tool-inspector-state empty">
        <strong>{t("completedEmpty")}</strong>
        <span>{emptyResultCopy(result.emptyType)}</span>
      </div>
    );
  }
  if (result.kind === "error") {
    const details = formatInspectorValue(result.details);
    return (
      <div className="tool-inspector-error" role="alert">
        <strong>{t("toolFailed")}</strong>
        {result.code ? <code>{result.code}</code> : null}
        <p>{result.message}</p>
        <span>{t("noSuccess")}</span>
        {recordedResult != null ? <ProjectedResult item={item} value={recordedResult} /> : null}
        {details ? (
          <details>
            <summary>{t("technicalDetails")}</summary>
            <BoundedValue text={details} fullLabel={t("fullError")} />
          </details>
        ) : null}
      </div>
    );
  }
  return <ProjectedResult item={item} value={result.value} unknown={result.kind === "unknown"} />;
}

function ProjectedResult({ item, value, unknown = false }: {
  item: InspectableToolItem; value: unknown; unknown?: boolean;
}) {
  const { t } = useI18n("inspect");
  const parts = inspectorContentParts(item, value);
  const formatted = parts === null ? formatInspectorValue(value) : "";
  return (
    <>
      {unknown ? (
        <p className="tool-inspector-empty-hint">{t("unknownFormat")}</p>
      ) : null}
      {parts !== null && item.type === "builtinToolCall" && ["view_image", "functions.view_image"].includes(item.tool)
        && !parts.some(part => part.type === "image") ? <p className="tool-inspector-empty-hint">{t("noTypedImage")}</p> : null}
      {parts?.length === 0 ? <p className="tool-inspector-empty-hint">{t("emptyCapturedArray")}</p> : null}
      {parts !== null ? parts.map((part, index) => part.type === "image"
        ? <InspectorImage key={`${index}:${part.src}`} part={part} />
        : <div key={index}>{part.text === "" ? <p className="tool-inspector-empty-hint">{t("emptyCapturedText")}</p> : null}<BoundedValue text={part.text} fullLabel={t("fullText")} /></div>)
      : <>
      {item.type === "builtinToolCall" && /(?:^|\.)view_image$/.test(item.tool) ? <p className="tool-inspector-empty-hint">{t("noSupportedImage")}</p> : null}
      <BoundedValue text={formatted} fullLabel={t("fullResult")} />
      </>}
    </>
  );
}

/** The single copyable text for a result: the same text the Result section shows. */
function inspectorResultCopy(
  item: InspectableToolItem,
  model: ReturnType<typeof buildToolInspectorViewModel>,
): string | null {
  if (model.command) {
    return model.command.output || null;
  }
  const { result } = model;
  if (result.kind === "empty") return null;
  if (result.kind === "error") {
    return formatInspectorValue(result.details) || result.message;
  }
  const value = result.value;
  if (value === undefined) return null;
  const parts = inspectorContentParts(item, value);
  if (parts !== null) {
    const text = parts
      .filter((part): part is Extract<InspectorPart, { type: "text" }> => part.type === "text")
      .map((part) => part.text)
      .join("\n");
    return text === "" ? null : text;
  }
  return formatInspectorValue(value);
}

function InspectorImage({ part }: { part: Extract<InspectorPart, { type: "image" }> }) {
  const { t } = useI18n("inspect");
  const [failed, setFailed] = useState(false);
  const [dimensions, setDimensions] = useState("");
  const [open, setOpen] = useState(false);
  useEffect(() => {
    if (!open) return;
    const frame = requestAnimationFrame(() => document.querySelector<HTMLButtonElement>(".image-lightbox-close")?.focus());
    const handleTab = (event: KeyboardEvent) => {
      const root = document.querySelector<HTMLElement>(".image-lightbox");
      if (event.key === "Tab" && root) containModalTab(event, root);
    };
    window.addEventListener("keydown", handleTab, true);
    return () => { cancelAnimationFrame(frame); window.removeEventListener("keydown", handleTab, true); };
  }, [open]);
  return <figure className="tool-inspector-image" onLoadCapture={(event) => {
    const image = event.target;
    if (image instanceof HTMLImageElement && image.naturalWidth > 0) {
      setDimensions(`${image.naturalWidth} × ${image.naturalHeight}`);
    }
  }}>
    {failed ? <p role="status">{t("previewFailed")}</p> :
      <ZoomableImage src={part.src} alt={t("recordedImage")} onError={() => setFailed(true)}
        onOpenChange={setOpen} />}
    <figcaption>{[dimensions, part.detail, part.attachmentId].filter(Boolean).join(" · ")}</figcaption>
  </figure>;
}

function CommandResult({
  command,
}: {
  command: {
    output: string;
    exitCode: number | null;
    durationMs: number | null;
    running: boolean;
  };
}) {
  const { t } = useI18n("inspect");
  return (
    <div className="tool-command-result">
      {command.output ? (
        <TerminalOutputView
          ariaLabel={t("commandOutput")}
          text={command.output}
          variant="inspector"
        />
      ) : (
        <div className="tool-inspector-state pending" role="status">
          <strong>
            {command.running ? t("waitingCommand") : t("noCommandOutput")}
          </strong>
          <span>
            {command.running
              ? t("commandRunning")
              : t("commandEmpty")}
          </span>
        </div>
      )}
      <footer className="tool-command-footer">
        <span className={command.running ? "running" : "exited"}>
          {command.running
            ? t("running")
            : command.exitCode == null
              ? t("exited")
              : t("exitCode", { code: command.exitCode })}
        </span>
        {command.durationMs != null ? (
          <span>{formatDuration(command.durationMs)}</span>
        ) : null}
      </footer>
    </div>
  );
}

function BoundedValue({
  fullLabel,
  text,
  javascript = false,
}: {
  fullLabel: string;
  text: string;
  javascript?: boolean;
}) {
  const [fullOpen, setFullOpen] = useState(false);
  const display = useMemo(() => boundedInspectorText(text), [text]);
  const tokens = useMemo(() => javascript && !display.truncated ? inspectorJavaScriptTokens(display.preview) : null, [javascript, display.preview, display.truncated]);
  return (
    <>
      <div className="tool-inspector-value-wrap">
        <pre className="tool-inspector-value" tabIndex={0}>
          {tokens ? tokens.map((token, index) => <span key={index} className={`tool-js-${token.kind}`}>{token.text}</span>) : display.preview}
        </pre>
        <button
          type="button"
          className="tool-inspector-icon-button tool-inspector-value-expand"
          aria-label={fullLabel}
          title={fullLabel}
          onClick={() => setFullOpen(true)}
        >
          <ExpandIcon />
        </button>
      </div>
      {fullOpen ? (
        <FullValueDialog text={text} label={fullLabel.replace(/^Open /, "")} onClose={() => setFullOpen(false)} />
      ) : null}
    </>
  );
}

function FullValueDialog({ text, label, onClose }: { text: string; label: string; onClose: () => void }) {
  const { t } = useI18n("inspect");
  const dialogRef = useRef<HTMLDivElement | null>(null);
  const onCloseRef = useRef(onClose);
  onCloseRef.current = onClose;
  useEffect(() => {
    const trigger = document.activeElement;
    dialogRef.current?.querySelector<HTMLButtonElement>("button")?.focus();
    function handleKeyDown(event: KeyboardEvent) {
      if (event.key !== "Escape" || event.defaultPrevented) {
        if (event.key === "Tab" && dialogRef.current) containModalTab(event, dialogRef.current);
        return;
      }
      event.preventDefault();
      event.stopPropagation();
      event.stopImmediatePropagation();
      onCloseRef.current();
    }
    window.addEventListener("keydown", handleKeyDown, true);
    return () => {
      window.removeEventListener("keydown", handleKeyDown, true);
      if (trigger instanceof HTMLElement && trigger.isConnected) trigger.focus({ preventScroll: true });
    };
  }, []);
  return <div ref={dialogRef} className="tool-inspector-full-view" role="dialog" aria-modal="true" aria-label={label}>
    <header><strong>{label}</strong><button type="button" aria-label={t("closeFull")} onClick={onClose}>×</button></header>
    <pre tabIndex={0}>{text}</pre>
  </div>;
}

function containModalTab(event: KeyboardEvent, root: HTMLElement) {
  const elements = [...root.querySelectorAll<HTMLElement>("button:not(:disabled), [tabindex='0']")];
  const first = elements[0], last = elements.at(-1);
  if (!first || !last) return;
  if (!root.contains(document.activeElement) || (event.shiftKey && document.activeElement === first)) {
    event.preventDefault(); (event.shiftKey ? last : first).focus();
  } else if (!event.shiftKey && document.activeElement === last) {
    event.preventDefault(); first.focus();
  }
}

function CopyButton({
  label,
  value,
}: {
  label?: string;
  value: string;
}) {
  const { t } = useI18n("inspect");
  const displayLabel = label ?? t("copy");
  const [status, setStatus] = useState<"copied" | "failed" | null>(null);
  return (
    <span className="tool-inspector-copy-control">
    <button
      type="button"
      className="tool-inspector-copy tool-inspector-icon-button"
      aria-label={displayLabel}
      title={displayLabel}
      onClick={() => {
        void (async () => {
          try {
            await copyText(value);
            setStatus("copied");
          } catch {
            setStatus("failed");
          }
        })();
      }}
    >
      {status === "copied" ? <CheckIcon /> : <CopyIcon />}
    </button>
    <span className="sr-only" aria-live="polite">{status === "copied" ? t("copied", { label: displayLabel }) : status === "failed" ? t("copyFailed") : ""}</span>
    </span>
  );
}

async function copyText(value: string) {
  if (navigator.clipboard?.writeText) {
    try {
      await navigator.clipboard.writeText(value);
      return;
    } catch {
      // Fall through to execCommand for environments that reject the async
      // clipboard permission (for example a default Electron session).
    }
  }
  if (!copyTextWithExecCommand(value)) {
    throw new Error("Clipboard write failed");
  }
}

function copyTextWithExecCommand(value: string) {
  if (typeof document === "undefined") return false;
  const textarea = document.createElement("textarea");
  textarea.value = value;
  textarea.setAttribute("readonly", "");
  textarea.style.position = "fixed";
  textarea.style.opacity = "0";
  textarea.style.pointerEvents = "none";
  document.body.appendChild(textarea);
  textarea.select();
  textarea.setSelectionRange(0, textarea.value.length);
  try {
    return document.execCommand("copy");
  } catch {
    return false;
  } finally {
    textarea.remove();
  }
}

function emptyResultCopy(type: "null" | "array" | "object" | "text") {
  const t = inspectText();
  switch (type) {
    case "array":
      return t("emptyArray");
    case "object":
      return t("emptyObject");
    case "text":
      return t("emptyText");
    case "null":
      return t("emptyNull");
  }
}

function statusTone(status: string) {
  const normalized = status.toLowerCase();
  if (["failed", "error", "errored", "cancelled", "canceled", "aborted", "timedout", "timeout"].includes(normalized)) {
    return "error";
  }
  if (["running", "inprogress", "pending", "queued", "started"].includes(normalized.replace(/[_-]/g, ""))) {
    return "running";
  }
  return ["completed", "success", "succeeded"].includes(normalized) ? "completed" : "unknown";
}

function formatDuration(durationMs: number) {
  if (durationMs < 1000) {
    return `${formatNumber(Math.round(durationMs), { useGrouping: false })} ms`;
  }
  const precision = durationMs < 10_000 ? 1 : 0;
  const rounded = Number((durationMs / 1000).toFixed(precision));
  return `${formatNumber(rounded, { useGrouping: false, minimumFractionDigits: precision, maximumFractionDigits: precision })} s`;
}

function statusLabel(status: string) {
  const t = inspectText();
  switch (status.toLowerCase().replace(/[_-]/g, "")) {
    case "inprogress": return t("inProgress");
    case "pending": return t("pending");
    case "queued": return t("queued");
    case "running": return t("running");
    case "started": return t("started");
    case "completed": return t("completed");
    case "success": case "succeeded": return t("success");
    case "failed": case "error": case "errored": return t("failed");
    case "cancelled": case "canceled": return t("cancelled");
    case "aborted": return t("aborted");
    case "timedout": case "timeout": return t("timedOut");
    default: return status;
  }
}
