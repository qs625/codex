import { useEffect, useMemo, useRef, useState } from "react";

import {
  buildToolInspectorViewModel,
  boundedInspectorText,
  formatInspectorValue,
  type InspectableToolItem,
  type ToolInspectorResult,
} from "../lib/toolInspector";
import { TerminalOutputView } from "./TerminalOutputView";
import { ZoomableImage } from "./ZoomableImage";
import {
  inspectorCode, inspectorCapturedPatch, inspectorContentParts, inspectorInputMayBeBounded,
  inspectorJavaScriptTokens, type InspectorPart,
} from "../lib/toolInspectorContent";

export function ToolInspectorPanel({
  item,
  onClose,
}: {
  item: InspectableToolItem;
  onClose: () => void;
}) {
  const panelRef = useRef<HTMLElement | null>(null);
  const model = useMemo(() => buildToolInspectorViewModel(item), [item]);
  const titleRef = useRef<HTMLHeadingElement | null>(null);
  const [nameOverflow, setNameOverflow] = useState(false);
  const [fullNameOpen, setFullNameOpen] = useState(false);
  const code = inspectorCode(item, model.parameters);
  const patch = inspectorCapturedPatch(item, model.parameters);
  const boundedInput = inspectorInputMayBeBounded(model.parameters);
  const commandParameters = model.command ? model.parameters as { command: string; cwd: string | null } : null;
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
        aria-label="Close Tool Inspector"
        onClick={onClose}
      >
        ×
      </button>
      <header className="panel-content-header tool-inspector-header">
        <div className="panel-content-copy">
          <h2 ref={titleRef} id="tool-inspector-title" tabIndex={-1}>
            {model.name}
          </h2>
          {nameOverflow ? <button type="button" onClick={() => setFullNameOpen(true)}>Full name</button> : null}
          <div className="tool-inspector-header-meta">
            <span className={`tool-inspector-status ${statusTone(model.status)}`}>
              {model.status}
            </span>
            {model.durationMs != null && !model.command ? (
              <span>{formatDuration(model.durationMs)}</span>
            ) : null}
          </div>
        </div>
      </header>
      <div className="tool-inspector-scroll">
        {commandParameters ? <section className="tool-inspector-section" aria-label="Command">
          <div className="tool-inspector-section-header"><h3>Command · Shell</h3><CopyButton value={commandParameters.command} label="Copy command" /></div>
          <BoundedValue text={commandParameters.command} fullLabel="Open full command" />
          <dl><dt>Working directory</dt><dd>{commandParameters.cwd ?? "Not recorded"}</dd></dl>
        </section> : code !== null ? (
          <section className="tool-inspector-section" aria-label="Input">
            <div className="tool-inspector-section-header"><h3>Input · JavaScript</h3><CopyButton value={code} label="Copy code" /></div>
            <BoundedValue key={`${model.id}:code`} text={code} fullLabel="Open full code" javascript />
          </section>
        ) : patch !== null ? <section className="tool-inspector-section" aria-label="Input">
          <div className="tool-inspector-section-header"><h3>Input · Captured patch</h3><CopyButton value={patch} label="Copy captured input" /></div>
          <p className="tool-inspector-empty-hint">Captured input — may be bounded. Original completeness unknown.</p>
          <BoundedValue key={`${model.id}:patch`} text={patch} fullLabel="Open captured input" mayBeBounded />
        </section> : <InspectorValueSection
          key={`${model.id}:parameters`}
          title="Input"
          value={model.parameters}
          emptyCopy="No parameters"
          fullLabel="Open full parameters"
          mayBeBounded={boundedInput}
        />}
        <section className="tool-inspector-section" aria-labelledby="tool-result-title">
          <div className="tool-inspector-section-header">
            <h3 id="tool-result-title">Result</h3>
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
        <details className="tool-inspector-audit" key={`${model.id}:audit`}>
          <summary>Raw audit · captured values · redacted</summary>
          <InspectorValueSection title="Parameters" value={model.parameters} emptyCopy="No parameters" fullLabel="Open full parameters" mayBeBounded={boundedInput} />
          <InspectorValueSection title="Recorded result" value={model.recordedResult} emptyCopy="No result" fullLabel="Open full recorded result" />
          <InspectorValueSection title="Source metadata" value={model.source} emptyCopy="No source metadata" fullLabel="Open full source metadata" />
        </details>
      </div>
      {fullNameOpen ? <FullValueDialog text={model.name} label="Full name" onClose={() => setFullNameOpen(false)} /> : null}
    </aside>
  );
}

function InspectorValueSection({
  emptyCopy,
  fullLabel,
  title,
  value,
  mayBeBounded = false,
}: {
  emptyCopy: string;
  fullLabel: string;
  title: string;
  value: unknown;
  mayBeBounded?: boolean;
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
      {mayBeBounded ? <p className="tool-inspector-empty-hint">Captured input — may be bounded. Original completeness unknown.</p> : null}
      <BoundedValue text={formatted} fullLabel={fullLabel} mayBeBounded={mayBeBounded} />
    </section>
  );
}

function OrdinaryResult({ item, result, recordedResult }: {
  item: InspectableToolItem; result: ToolInspectorResult; recordedResult: unknown;
}) {
  if (result.kind === "pending") {
    return (
      <>
      <div className="tool-inspector-state pending" role="status">
        <span className="tool-inspector-spinner" aria-hidden="true" />
        <strong>Waiting for result…</strong>
        <span>
          {result.partial
            ? "Partial — waiting for completion"
            : "No output received yet."}
        </span>
      </div>
      {result.partial ? <ProjectedResult item={item} value={result.value} /> : null}
      </>
    );
  }
  if (result.kind === "empty") {
    return (
      <div className="tool-inspector-state empty">
        <strong>Completed with no result</strong>
        <span>{emptyResultCopy(result.emptyType)}</span>
      </div>
    );
  }
  if (result.kind === "error") {
    const details = formatInspectorValue(result.details);
    return (
      <div className="tool-inspector-error" role="alert">
        <strong>Tool failed</strong>
        {result.code ? <code>{result.code}</code> : null}
        <p>{result.message}</p>
        <span>No successful completion was recorded.</span>
        {recordedResult != null ? <ProjectedResult item={item} value={recordedResult} /> : null}
        {details ? (
          <details>
            <summary>Technical details</summary>
            <BoundedValue text={details} fullLabel="Open full error" />
          </details>
        ) : null}
        <CopyButton value={details || result.message} label="Copy error" />
      </div>
    );
  }
  return <ProjectedResult item={item} value={result.value} unknown={result.kind === "unknown"} />;
}

function ProjectedResult({ item, value, unknown = false }: {
  item: InspectableToolItem; value: unknown; unknown?: boolean;
}) {
  const parts = inspectorContentParts(item, value);
  const formatted = formatInspectorValue(value);
  return (
    <>
      {unknown ? (
        <p className="tool-inspector-empty-hint">Unknown result format</p>
      ) : null}
      {parts !== null && item.type === "builtinToolCall" && ["view_image", "functions.view_image"].includes(item.tool)
        && !parts.some(part => part.type === "image") ? <p className="tool-inspector-empty-hint">No typed image content was recorded.</p> : null}
      {parts?.length === 0 ? <p className="tool-inspector-empty-hint">Captured content is an empty array ([]).</p> : null}
      {parts !== null ? parts.map((part, index) => part.type === "image"
        ? <InspectorImage key={`${index}:${part.src}`} part={part} />
        : <div key={index}>{part.text === "" ? <p className="tool-inspector-empty-hint">Captured content is an empty string.</p> : null}<CopyButton value={part.text} label="Copy text" /><BoundedValue text={part.text} fullLabel="Open full text" /></div>)
      : <>
      {item.type === "builtinToolCall" && /(?:^|\.)view_image$/.test(item.tool) ? <p className="tool-inspector-empty-hint">No supported typed image content was recorded. Input paths are audit values.</p> : null}
      <div className="tool-inspector-section-actions">
        <CopyButton value={formatted} label="Copy full" />
      </div>
      <BoundedValue text={formatted} fullLabel="Open full result" />
      </>}
    </>
  );
}

function InspectorImage({ part }: { part: Extract<InspectorPart, { type: "image" }> }) {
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
    {failed ? <p role="status">Preview could not load</p> :
      <ZoomableImage src={part.src} alt="Recorded tool image" onError={() => setFailed(true)}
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
  return (
    <div className="tool-command-result">
      <div className="tool-inspector-section-actions">
        <CopyButton value={command.output} label="Copy output" />
      </div>
      {command.output ? (
        <TerminalOutputView
          ariaLabel="Tool command output"
          text={command.output}
          variant="inspector"
        />
      ) : (
        <div className="tool-inspector-state pending" role="status">
          <strong>
            {command.running ? "Waiting for command output…" : "No command output"}
          </strong>
          <span>
            {command.running
              ? "The command is still running."
              : "The command completed without stdout or stderr."}
          </span>
        </div>
      )}
      <footer className="tool-command-footer">
        <span className={command.running ? "running" : "exited"}>
          {command.running
            ? "Running"
            : command.exitCode == null
              ? "Exited"
              : `Exited ${command.exitCode}`}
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
  mayBeBounded = false,
}: {
  fullLabel: string;
  text: string;
  javascript?: boolean;
  mayBeBounded?: boolean;
}) {
  const [fullOpen, setFullOpen] = useState(false);
  const display = useMemo(() => boundedInspectorText(text), [text]);
  const tokens = useMemo(() => javascript && !display.truncated ? inspectorJavaScriptTokens(display.preview) : null, [javascript, display.preview, display.truncated]);
  return (
    <>
      <pre className="tool-inspector-value" tabIndex={0}>
        {tokens ? tokens.map((token, index) => <span key={index} className={`tool-js-${token.kind}`}>{token.text}</span>) : display.preview}
      </pre>
      <div className="tool-inspector-value-footer">
        <span>
          {display.truncated
            ? `${display.visibleLines} of ${display.totalLines} lines · preview truncated`
            : `${display.totalLines} line${display.totalLines === 1 ? "" : "s"} · ${mayBeBounded ? "captured input, completeness unknown" : "available captured value"}`}
        </span>
        <button type="button" onClick={() => setFullOpen(true)}>
          {fullLabel}
        </button>
      </div>
      {fullOpen ? (
        <FullValueDialog text={text} label={fullLabel.replace(/^Open /, "")} onClose={() => setFullOpen(false)} />
      ) : null}
    </>
  );
}

function FullValueDialog({ text, label, onClose }: { text: string; label: string; onClose: () => void }) {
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
    <header><strong>{label}</strong><button type="button" aria-label="Close full value" onClick={onClose}>×</button></header>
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
  label = "Copy",
  value,
}: {
  label?: string;
  value: string;
}) {
  const [status, setStatus] = useState("");
  return (
    <span className="tool-inspector-copy-control">
    <button
      type="button"
      className="tool-inspector-copy"
      onClick={() => {
        void (async () => {
          try {
            await navigator.clipboard.writeText(value);
            setStatus(`${label} copied`);
          } catch {
            setStatus("Copy failed");
          }
        })();
      }}
    >
      {label}
    </button>
    <span className="sr-only" aria-live="polite">{status}</span>
    </span>
  );
}

function emptyResultCopy(type: "null" | "array" | "object" | "text") {
  switch (type) {
    case "array":
      return "The typed result is an empty array ([]).";
    case "object":
      return "The typed result is an empty object ({}).";
    case "text":
      return "The typed result is an empty string.";
    case "null":
      return "The typed result is null or contains no content.";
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
    return `${Math.round(durationMs)} ms`;
  }
  return `${(durationMs / 1000).toFixed(durationMs < 10_000 ? 1 : 0)} s`;
}
