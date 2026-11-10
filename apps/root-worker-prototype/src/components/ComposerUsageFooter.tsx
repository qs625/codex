import { useEffect, useId, useLayoutEffect, useMemo, useRef, useState, type RefObject } from "react";
import { buildCacheUsageDisplay } from "../lib/cacheUsage";
import { buildGenerationUsageDisplay } from "../lib/generationUsage";
import { buildComposerContextUsage } from "../lib/contextUsage";
import type { Thread } from "../types";

type UsagePanel = "context" | "cache" | "generation";
type Position = { left: number; bottom: number; width: number; maxHeight: number };

export function ComposerUsageFooter({
  thread,
  modelContextWindowOverride,
  shellRef,
  open,
  onOpenChange,
}: {
  thread: Thread | null;
  modelContextWindowOverride?: number | null;
  shellRef: RefObject<HTMLElement | null>;
  open: UsagePanel | null;
  onOpenChange: (panel: UsagePanel | null) => void;
}) {
  const context = useMemo(
    () => buildComposerContextUsage(thread, modelContextWindowOverride),
    [thread, modelContextWindowOverride],
  );
  const cache = buildCacheUsageDisplay(thread?.cacheUsage);
  const generation = buildGenerationUsageDisplay(thread?.cacheUsage?.generation);
  const footerRef = useRef<HTMLDivElement>(null);
  const contextRef = useRef<HTMLButtonElement>(null);
  const cacheRef = useRef<HTMLButtonElement>(null);
  const generationRef = useRef<HTMLButtonElement>(null);
  const generationPinned = useRef(false);
  const hoverClose = useRef<ReturnType<typeof setTimeout> | null>(null);
  function cancelHoverClose() {
    if (hoverClose.current !== null) clearTimeout(hoverClose.current);
    hoverClose.current = null;
  }
  const generationId = useId();
  const generationDescriptionId = `${generationId}-description`;
  const generationDescription = `Since compact averages. TTFT ${generation.ttft}, ${generation.ttftStatus}: ${generation.ttftCoverage}. Out ${generation.output}, ${generation.outputStatus}: ${generation.outputCoverage}. TTFT measures first nonempty observed text, reasoning or tool arguments after native request invocation. Out measures provider tokens per observed output-phase second; network, transport retries and completion tail may be included.`;
  const closeRef = useRef<HTMLButtonElement>(null);
  const bodyRef = useRef<HTMLDivElement>(null);
  const [position, setPosition] = useState<Position | null>(null);
  const [spaceMessage, setSpaceMessage] = useState("");
  const [footerWidth, setFooterWidth] = useState(0);
  const trigger = (panel: UsagePanel) => panel === "context" ? contextRef.current
    : panel === "cache" ? cacheRef.current : generationRef.current;

  function measure(panel: UsagePanel): Position | null {
    const shell = shellRef.current?.getBoundingClientRect();
    const anchor = trigger(panel)?.getBoundingClientRect();
    if (!shell || !anchor) return null;
    const maxHeight = Math.min(240, anchor.top - shell.top - 8);
    const width = Math.min(panel === "generation" ? 294 : 354, shell.width - 28);
    if (panel === "generation" && width < 180) return null;
    if (maxHeight < 112) {
      if (panel !== "generation") return null;
      const availableLeft = anchor.left - shell.left - 8;
      const sideWidth = Math.min(294, availableLeft - 14);
      const sideHeight = Math.min(240, shell.height - 16);
      if (sideWidth < 180 || sideHeight < 112) return null;
      return { width: sideWidth, maxHeight: sideHeight, left: availableLeft - sideWidth,
        bottom: Math.max(8, shell.bottom - anchor.bottom) };
    }
    return {
      width,
      maxHeight,
      left: Math.max(14, Math.min(
        panel !== "context" ? anchor.right - shell.left - width : anchor.left - shell.left,
        shell.width - width - 14,
      )),
      bottom: shell.bottom - anchor.top + 8,
    };
  }

  function close(restoreFocus: boolean) {
    const previous = open;
    generationPinned.current = false;
    onOpenChange(null);
    if (restoreFocus && previous) trigger(previous)?.focus();
  }

  function toggle(panel: UsagePanel) {
    generationPinned.current = false;
    if (open === panel) {
      close(true);
      return;
    }
    const next = measure(panel);
    if (!next) {
      setSpaceMessage("Increase the available pane height to open usage details.");
      return;
    }
    setSpaceMessage("");
    setPosition(next);
    onOpenChange(panel);
  }

  function showGeneration() {
    const next = measure("generation");
    setSpaceMessage(next ? "" : generationDescription);
    setPosition(next);
    onOpenChange(next ? "generation" : null);
    return next !== null;
  }

  useLayoutEffect(() => {
    const footer = footerRef.current;
    if (!footer) return;
    const update = () => setFooterWidth(footer.getBoundingClientRect().width);
    const observer = new ResizeObserver(update);
    observer.observe(footer);
    update();
    return () => observer.disconnect();
  }, []);

  useLayoutEffect(() => {
    if (!open) return;
    const update = () => {
      const next = measure(open);
      if (next) setPosition(next);
      else {
        setSpaceMessage(open === "generation" ? generationDescription : "Increase the available pane height to open usage details.");
        close(open !== "generation");
      }
    };
    update();
    if (open === "context") bodyRef.current?.focus();
    else if (open === "cache") closeRef.current?.focus();
    const observer = new ResizeObserver(update);
    if (shellRef.current) observer.observe(shellRef.current);
    if (footerRef.current) observer.observe(footerRef.current);
    window.addEventListener("resize", update);
    return () => {
      observer.disconnect();
      window.removeEventListener("resize", update);
    };
  }, [open]);

  useEffect(() => {
    if (open !== "generation") generationPinned.current = false;
    return cancelHoverClose;
  }, [open]);

  useEffect(() => {
    if (open !== "generation") return;
    const escape = (event: KeyboardEvent) => {
      if (event.key === "Escape") { event.preventDefault(); event.stopPropagation(); close(false); }
    };
    document.addEventListener("keydown", escape);
    return () => document.removeEventListener("keydown", escape);
  }, [open]);

  useEffect(() => {
    if (!open) return;
    const outside = (event: PointerEvent) => {
      if (event.target instanceof Node && !footerRef.current?.contains(event.target)) {
        const focusable = event.target instanceof Element
          && event.target.closest('button, a[href], input, textarea, select, [tabindex], [contenteditable="true"]');
        close(false);
        if (open === "context" && !focusable) {
          // Let the pointer's native focus action finish first. Only restore
          // an otherwise empty focus, never take it from another control.
          requestAnimationFrame(() => {
            if (document.activeElement === document.body) trigger("context")?.focus();
          });
        }
      }
    };
    document.addEventListener("pointerdown", outside);
    return () => document.removeEventListener("pointerdown", outside);
  }, [open]);

  const contextLabel = context.percent == null ? "—" : `${Math.round(context.percent * 10) / 10}%`;
  return (
    <div className="composer-usage-footer" ref={footerRef}
      data-compact={footerWidth > 0 && footerWidth < 620}
      data-small={footerWidth > 0 && footerWidth < 390}
      onMouseEnter={cancelHoverClose}
      onMouseLeave={() => {
        cancelHoverClose();
        if (open === "generation" && !generationPinned.current && document.activeElement !== generationRef.current) {
          hoverClose.current = setTimeout(() => {
            hoverClose.current = null;
            if (!generationPinned.current && document.activeElement !== generationRef.current) close(false);
          }, 200);
        }
      }}>
      <div className="composer-usage-readings">
      <button ref={contextRef} type="button" className="composer-context-trigger"
        aria-expanded={open === "context"} aria-haspopup="dialog"
        title={spaceMessage || "Context window estimate"} onClick={() => toggle("context")}>
        <span><span className="composer-context-name">Context</span><span className="composer-context-short-name">Ctx</span> <strong>{contextLabel}</strong></span>
        <span className={`composer-context-track ${context.percent == null ? "is-unknown" : ""}`} aria-hidden="true">
          {context.percent != null ? (
            <span className={`composer-context-fill ${context.categories.length === 0 ? "is-unclassified" : ""}`}
              style={{ width: `${context.fillPercent}%` }}>
              {context.categories.map((category) => (
                <i key={category.id} style={{ flex: `${category.fraction} 1 0`, background: category.color }}
                  title={`${category.label}: estimated ${((context.percent ?? 0) * category.fraction).toFixed(1)}% of window`} />
              ))}
            </span>
          ) : null}
        </span>
        <span className="composer-context-counts">
          {context.usedTokens == null ? "Unknown" : `${tokens(context.usedTokens)} / ${tokens(context.windowTokens)}`}
        </span>
      </button>
      <button ref={cacheRef} type="button" className="composer-cache-trigger"
        aria-expanded={open === "cache"} aria-haspopup="dialog"
        title={spaceMessage || "Confirmed cache usage since compact"} onClick={() => toggle("cache")}>
        Cache <strong aria-live="polite">{cache.label}</strong>
        <span className="composer-usage-scope">{cache.scope}</span>
      </button>
      <button ref={generationRef} type="button" className="composer-generation-trigger"
        aria-expanded={open === "generation"}
        aria-describedby={open === "generation" && position ? generationId : generationDescriptionId}
        aria-label={`Since compact averages. TTFT ${generation.ttft}, ${generation.ttftStatus}; Out ${generation.output}, ${generation.outputStatus}`}
        onFocus={showGeneration}
        onBlur={() => { if (!generationPinned.current && open === "generation") close(false); }}
        onMouseEnter={() => { if (!open || open === "generation") showGeneration(); }}
        onClick={() => {
          if (generationPinned.current) close(false);
          else generationPinned.current = showGeneration();
        }}
        onKeyDown={(event) => {
          if (open === "generation" && (event.key === "ArrowDown" || event.key === "ArrowUp")) {
            event.preventDefault();
            bodyRef.current?.scrollBy({ top: event.key === "ArrowDown" ? 72 : -72 });
          }
        }}>
        <span aria-live="polite">TTFT <strong>{generation.ttft}</strong></span>
        <span>Out <strong>{generation.output}</strong></span>
        {generation.ttftStatus === "Partial" || generation.outputStatus === "Partial" ? <small>Partial</small> : null}
      </button>
      </div>
      <span id={generationDescriptionId} className="sr-only">{generationDescription}</span>
      <span className="sr-only" role="status">{spaceMessage}</span>
      {open && position ? (
        <section className="composer-usage-popover" style={position} role={open === "generation" ? "tooltip" : "dialog"}
          onMouseEnter={cancelHoverClose}
          id={open === "generation" ? generationId : undefined}
          aria-label={open === "generation" ? "Generation metrics details"
            : open === "cache" ? "Cache usage details" : "Context window details"}
          onKeyDown={(event) => {
            if (event.key === "Escape") {
              event.preventDefault();
              event.stopPropagation();
              close(true);
            }
            if (event.key === "Tab" && open !== "generation") {
              if (open === "context") {
                event.preventDefault();
                bodyRef.current?.focus();
                return;
              }
              event.preventDefault();
              if (document.activeElement === closeRef.current) bodyRef.current?.focus();
              else closeRef.current?.focus();
            }
          }}>
          {open !== "context" ? <header>
            <strong>{open === "cache" ? `Cache · ${cache.scope}` : "Since compact averages"}</strong>
            {open === "cache" ? <button ref={closeRef} type="button" aria-label="Close" onClick={() => close(true)}>
              Close
            </button> : null}
          </header> : null}
          <div className="composer-usage-popover-body" ref={bodyRef} tabIndex={open === "generation" ? undefined : 0}>
            {open === "generation" ? (
              <>
                <h3>Measured completed attempts</h3>
                <dl>
                  <dt>TTFT · mean</dt><dd>{generation.ttft}</dd>
                  <dt>Out · duration weighted</dt><dd>{generation.output}</dd>
                  <dt>TTFT coverage</dt><dd>{generation.ttftCoverage}</dd>
                  <dt>Out coverage</dt><dd>{generation.outputCoverage}</dd>
                </dl>
                <p>{generation.explanation}</p>
                {generation.pending ? <p>The turn observation scope is open. Unfinished samples are excluded; the last settled values remain.</p> : null}
                <p>TTFT: native request invocation to first nonempty text, reasoning or tool-argument output. Network and hidden transport retry time may be included; prior failed explicit attempts are excluded.</p>
                <p>Out: Σ provider output tokens / Σ first-output-to-Completed seconds. Only complete text/tool-argument streams with explicit zero reasoning qualify. Includes the first chunk and completion tail, network, scheduling and existing backpressure; this is not server decode speed.</p>
                {generation.counts ? <small>
                  Exact measured totals: TTFT {generation.counts.ttftMicros} µs;
                  output {generation.counts.tokens} tokens / {generation.counts.outputMicros} µs.
                </small> : null}
              </>
            ) : open === "cache" ? (
              <>
                <h3>{cache.title}</h3>
                {cache.counts ? <dl>
                  <dt>Cache read</dt><dd>{cache.counts.cached}</dd>
                  <dt>{cache.scope === "Reported requests" ? "Reported input" : "Complete input"}</dt><dd>{cache.counts.input}</dd>
                  <dt>Uncached input</dt><dd>{cache.counts.uncached}</dd>
                  <dt>Ratio</dt><dd>{cache.label}</dd>
                </dl> : null}
                <p>{cache.explanation}</p>
                <p>{cache.coverage}</p>
                <small>Confirmed ended-request snapshot as of the last update. In-flight requests are not included.</small>
              </>
            ) : (
              <>
                {context.categories.length > 0 ? <ul className="composer-context-legend">
                  {context.categories.map((category) => (
                    <li key={category.id}>
                      <i style={{ background: category.color }} />
                      <span title={category.description}>{category.label}</span>
                      <span>{context.percent == null ? `${(category.fraction * 100).toFixed(1)}% of mix`
                        : `${(category.fraction * context.percent).toFixed(1)}%`}</span>
                    </li>
                  ))}
                </ul> : null}
                {!context.toolsMetadataKnown ? <small>Tool metadata is unobserved and excluded from the registered definitions category. Percentages are estimates.</small> : null}
              </>
            )}
          </div>
        </section>
      ) : null}
    </div>
  );
}

function tokens(value: number | null) {
  if (value == null) return "—";
  if (value >= 1_000_000) return `${Math.round(value / 100_000) / 10}M`;
  if (value >= 1_000) return `${Math.round(value / 100) / 10}K`;
  return String(value);
}
