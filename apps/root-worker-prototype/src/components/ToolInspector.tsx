import { useEffect, useMemo, useRef, useState } from "react";

import {
  buildToolInspectorViewModel,
  boundedInspectorText,
  formatInspectorValue,
  type InspectableToolItem,
  type ToolInspectorResult,
} from "../lib/toolInspector";
import { TerminalOutputView } from "./TerminalOutputView";

export function ToolInspectorPanel({
  item,
  onClose,
}: {
  item: InspectableToolItem;
  onClose: () => void;
}) {
  const panelRef = useRef<HTMLElement | null>(null);
  const model = useMemo(() => buildToolInspectorViewModel(item), [item]);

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
        panelRef.current?.querySelector(".tool-inspector-full-view") != null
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
          <span className="context-section-eyebrow">Tool Inspector</span>
          <h2 id="tool-inspector-title" tabIndex={-1}>
            {model.name}
          </h2>
          <div className="tool-inspector-header-meta">
            <span className={`tool-inspector-status ${statusTone(model.status)}`}>
              {model.status}
            </span>
            {model.durationMs != null ? (
              <span>{formatDuration(model.durationMs)}</span>
            ) : null}
          </div>
        </div>
      </header>
      <div className="tool-inspector-scroll">
        <InspectorValueSection
          key={`${model.id}:parameters`}
          title="Parameters"
          value={model.parameters}
          emptyCopy="No parameters"
          fullLabel="Open full parameters"
        />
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
            <OrdinaryResult key={model.id} result={model.result} />
          )}
        </section>
      </div>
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

function OrdinaryResult({ result }: { result: ToolInspectorResult }) {
  if (result.kind === "pending") {
    return (
      <div className="tool-inspector-state pending" role="status">
        <span className="tool-inspector-spinner" aria-hidden="true" />
        <strong>Waiting for result…</strong>
        <span>
          {result.partial
            ? "Partial output received; waiting for completion."
            : "No output received yet."}
        </span>
      </div>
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
        <span>No successful result was returned.</span>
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
  const formatted = formatInspectorValue(result.value);
  return (
    <>
      {result.kind === "unknown" ? (
        <p className="tool-inspector-empty-hint">Unknown result format</p>
      ) : null}
      <div className="tool-inspector-section-actions">
        <CopyButton value={formatted} label="Copy full" />
      </div>
      <BoundedValue text={formatted} fullLabel="Open full result" />
    </>
  );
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
}: {
  fullLabel: string;
  text: string;
}) {
  const [fullOpen, setFullOpen] = useState(false);
  const display = useMemo(() => boundedInspectorText(text), [text]);
  useEffect(() => {
    if (!fullOpen) {
      return;
    }
    function handleKeyDown(event: KeyboardEvent) {
      if (event.key !== "Escape" || event.defaultPrevented) {
        return;
      }
      event.preventDefault();
      event.stopPropagation();
      event.stopImmediatePropagation();
      setFullOpen(false);
    }
    window.addEventListener("keydown", handleKeyDown);
    return () => window.removeEventListener("keydown", handleKeyDown);
  }, [fullOpen]);
  return (
    <>
      <pre className="tool-inspector-value" tabIndex={0}>
        {display.preview}
      </pre>
      <div className="tool-inspector-value-footer">
        <span>
          {display.truncated
            ? `${display.visibleLines} of ${display.totalLines} lines · preview truncated`
            : `${display.totalLines} line${display.totalLines === 1 ? "" : "s"} · complete`}
        </span>
        <button type="button" onClick={() => setFullOpen(true)}>
          {fullLabel}
        </button>
      </div>
      {fullOpen ? (
        <div className="tool-inspector-full-view" role="dialog" aria-modal="true">
          <header>
            <strong>{fullLabel.replace(/^Open /, "")}</strong>
            <button
              type="button"
              aria-label="Close full value"
              onClick={() => setFullOpen(false)}
            >
              ×
            </button>
          </header>
          <pre>{text}</pre>
        </div>
      ) : null}
    </>
  );
}

function CopyButton({
  label = "Copy",
  value,
}: {
  label?: string;
  value: string;
}) {
  const [copied, setCopied] = useState(false);
  return (
    <button
      type="button"
      className="tool-inspector-copy"
      onClick={() => {
        void navigator.clipboard.writeText(value).then(() => {
          setCopied(true);
          window.setTimeout(() => setCopied(false), 1200);
        });
      }}
    >
      {copied ? "Copied" : label}
    </button>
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
  if (/fail|error|cancel|abort|timeout/.test(normalized)) {
    return "error";
  }
  if (/run|progress|pending|queue|start/.test(normalized)) {
    return "running";
  }
  return "completed";
}

function formatDuration(durationMs: number) {
  if (durationMs < 1000) {
    return `${Math.round(durationMs)} ms`;
  }
  return `${(durationMs / 1000).toFixed(durationMs < 10_000 ? 1 : 0)} s`;
}
