import { useEffect, useId, useLayoutEffect, useMemo, useRef, useState, type RefObject } from "react";
import { buildCacheUsageDisplay } from "../lib/cacheUsage";
import { buildGenerationUsageDisplay, type GenerationSampleDisplay } from "../lib/generationUsage";
import { buildComposerContextUsage } from "../lib/contextUsage";
import type { Thread } from "../types";
import { useI18n } from "../i18n/react";
import "../i18n/catalogs/usage";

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
  const { t, locale } = useI18n("usage");
  const context = useMemo(
    () => buildComposerContextUsage(thread, modelContextWindowOverride),
    [thread, modelContextWindowOverride, locale],
  );
  const cache = buildCacheUsageDisplay(thread?.cacheUsage);
  const cacheResult = thread?.cacheUsage?.result;
  const cacheStatus = cache.counts
    ? cache.scopeKind === "reported" ? t("partialReported") : t("sinceCompact")
    : !cacheResult ? t("noHistory")
      : cacheResult.status === "empty" ? t("noRequests")
        : cacheResult.status === "not_applicable" ? t("noInput")
          : cacheResult.status === "unavailable" ? cacheResult.reason === "overflow"
            ? t("outOfRange") : t("invalid")
            : cacheResult.status === "unknown" ? cacheResult.reason === "legacy"
              ? t("noHistory") : cacheResult.reason === "missing_usage"
                ? t("missing") : t("coverageUnknown")
              : t("invalid");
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
  const sampleLabel = (sample: GenerationSampleDisplay) => {
    if (sample.state === "unavailable") return t("unavailable");
    const ratio = t("sampleRatio", { samples: sample.samples ?? "—", total: sample.total ?? "—" });
    const state = sample.state === "empty" ? t("emptySamples")
      : sample.state === "unknown" ? t("unknown")
        : sample.state === "unknownTotal" ? t("unknownCoverageShort") : "";
    return state ? `${ratio} · ${state}` : ratio;
  };
  const ttftSamples = sampleLabel(generation.ttftSamples);
  const outputSamples = sampleLabel(generation.outputSamples);
  const generationDescription = t("generationDescription", { ...generation, ttftCoverage: ttftSamples, outputCoverage: outputSamples });
  const closeRef = useRef<HTMLButtonElement>(null);
  const bodyRef = useRef<HTMLDivElement>(null);
  const [position, setPosition] = useState<Position | null>(null);
  const [spaceReason, setSpaceReason] = useState<"" | "space" | "generation">("");
  const spaceMessage = spaceReason === "generation" ? generationDescription
    : spaceReason === "space" ? t("moreSpace") : "";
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
      setSpaceReason("space");
      return;
    }
    setSpaceReason("");
    setPosition(next);
    onOpenChange(panel);
  }

  function showGeneration() {
    const next = measure("generation");
    setSpaceReason(next ? "" : "generation");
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
        setSpaceReason(open === "generation" ? "generation" : "space");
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
  const compactAtLabel = context.compactTriggerTokens != null
    ? t("compactAt", { tokens: tokens(context.compactTriggerTokens) })
    : null;
  const contextTitle = spaceMessage || (compactAtLabel
    ? `${t("contextEstimate")} · ${compactAtLabel}`
    : t("contextEstimate"));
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
        title={contextTitle} onClick={() => toggle("context")}>
        <span><span className="composer-context-name">{t("context")}</span><span className="composer-context-short-name">{t("contextShort")}</span> <strong>{contextLabel}</strong></span>
        <span className={`composer-context-track ${context.percent == null ? "is-unknown" : ""}`} aria-hidden="true">
          {context.percent != null ? (
            <span className={`composer-context-fill ${context.categories.length === 0 ? "is-unclassified" : ""}`}
              style={{ width: `${context.fillPercent}%` }}>
              {context.categories.map((category) => (
                <i key={category.id} style={{ flex: `${category.fraction} 1 0`, background: category.color }}
                  title={t("categoryEstimate", { label: category.label, percent: ((context.percent ?? 0) * category.fraction).toFixed(1) })} />
              ))}
            </span>
          ) : null}
          {context.compactMarkerPercent != null ? (
            <span className="composer-context-compact-marker"
              style={{ left: `${context.compactMarkerPercent}%` }} aria-hidden="true" />
          ) : null}
        </span>
        <span className="composer-context-counts">
          {context.usedTokens == null ? t("unknown") : `${tokens(context.usedTokens)} / ${tokens(context.windowTokens)}`}
        </span>
      </button>
      <button ref={cacheRef} type="button" className="composer-cache-trigger"
        aria-expanded={open === "cache"} aria-haspopup="dialog"
        title={spaceMessage || t("cacheHint")} onClick={() => toggle("cache")}>
        {t("cache")} <strong aria-live="polite">{cache.label}</strong>
        <span className="composer-usage-scope">{cache.scope}</span>
      </button>
      <button ref={generationRef} type="button" className="composer-generation-trigger"
        aria-expanded={open === "generation"}
        aria-describedby={open === "generation" && position ? generationId : generationDescriptionId}
        aria-label={t("generationLabel", { ...generation })}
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
        <span>{t("generationRateShort")} <strong>{generation.output}</strong></span>
        {generation.ttftPartial || generation.outputPartial ? <small>{t("partial")}</small> : null}
      </button>
      </div>
      <span id={generationDescriptionId} className="sr-only">{generationDescription}</span>
      <span className="sr-only" role="status">{spaceMessage}</span>
      {open && position ? (
        <section className={`composer-usage-popover${open === "generation" ? " composer-generation-popover" : ""}`} style={position} role={open === "generation" ? "tooltip" : "dialog"}
          onMouseEnter={cancelHoverClose}
          id={open === "generation" ? generationId : undefined}
          aria-label={open === "generation" ? t("generationDetails")
            : open === "cache" ? t("cacheDetails") : t("contextDetails")}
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
            <strong>{open === "cache" ? t("cacheScope", { scope: cache.scope }) : t("sinceCompact")}</strong>
            {open === "cache" ? <button ref={closeRef} type="button" aria-label={t("close")} onClick={() => close(true)}>
              {t("close")}
            </button> : null}
          </header> : null}
          <div className="composer-usage-popover-body" ref={bodyRef} tabIndex={open === "generation" ? undefined : 0}>
            {open === "generation" ? (
              <>
                <dl className="composer-generation-metrics">
                  <div>
                    <dt>TTFT</dt>
                    <dd><span className="composer-generation-value">{generation.ttft}</span>
                      <small>{ttftSamples}</small></dd>
                  </div>
                  <div>
                    <dt>{t("generationRateName")}</dt>
                    <dd><span className="composer-generation-value">{generation.output}</span>
                      <small>{outputSamples}</small></dd>
                  </div>
                </dl>
                {generation.pending ? <p>{t("updating")}</p> : null}
              </>
            ) : open === "cache" ? (
              <>
                <h3>{cache.title}</h3>
                {cache.counts ? <dl>
                  <dt>{t("cacheRead")}</dt><dd>{cache.counts.cached}</dd>
                  <dt>{cache.scopeKind === "reported" ? t("reportedInput") : t("completeInput")}</dt><dd>{cache.counts.input}</dd>
                  <dt>{t("uncachedInput")}</dt><dd>{cache.counts.uncached}</dd>
                  <dt>{t("ratio")}</dt><dd>{cache.label}</dd>
                </dl> : null}
                <p>{cacheStatus}</p>
                <p>{cache.coverage}</p>
              </>
            ) : (
              <>
                {context.categories.length > 0 ? <ul className="composer-context-legend">
                  {context.categories.map((category) => (
                    <li key={category.id}>
                      <i style={{ background: category.color }} />
                      <span>{category.label}</span>
                      <span>{context.percent == null ? t("ofMix", { percent: (category.fraction * 100).toFixed(1) })
                        : `${(category.fraction * context.percent).toFixed(1)}%`}</span>
                    </li>
                  ))}
                </ul> : null}
                {!context.toolsMetadataKnown ? <small>{t("metadataUnavailable")}</small> : null}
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
