import { useEffect, useId, useLayoutEffect, useMemo, useRef, useState, type RefObject } from "react";
import { buildCacheUsageDisplay } from "../lib/cacheUsage";
import { buildGenerationUsageDisplay, type GenerationSampleDisplay } from "../lib/generationUsage";
import { buildComposerContextUsage } from "../lib/contextUsage";
import type { Thread } from "../types";
import { useI18n } from "../i18n/react";
import { formatCompactTokenCount } from "../lib/shared";
import { ContextCategorySwatch } from "./ui";
import { createResizeFrameCoalescer } from "./usePanelResizeController";
import "../i18n/catalogs/usage";

type UsagePanel = "context" | "cache" | "generation";
type Position = { left: number; bottom: number; width: number; maxHeight: number };
const HOVER_OPEN_DELAY_MS = 60;
const HOVER_CLOSE_DELAY_MS = 160;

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
  const generation = buildGenerationUsageDisplay(thread?.cacheUsage?.generation);
  const footerRef = useRef<HTMLDivElement>(null);
  const contextRef = useRef<HTMLButtonElement>(null);
  const cacheRef = useRef<HTMLButtonElement>(null);
  const generationRef = useRef<HTMLButtonElement>(null);
  const hoverOpen = useRef<ReturnType<typeof setTimeout> | null>(null);
  const hoverClose = useRef<ReturnType<typeof setTimeout> | null>(null);
  function cancelHoverOpen() {
    if (hoverOpen.current !== null) clearTimeout(hoverOpen.current);
    hoverOpen.current = null;
  }
  function cancelHoverClose() {
    if (hoverClose.current !== null) clearTimeout(hoverClose.current);
    hoverClose.current = null;
  }
  const generationId = useId();
  const generationDescriptionId = `${generationId}-description`;
  const popoverId = `${generationId}-popover`;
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
  const [position, setPosition] = useState<Position | null>(null);
  const [spaceReason, setSpaceReason] = useState<"" | "space" | "generation">("");
  const spaceMessage = spaceReason === "generation" ? generationDescription
    : spaceReason === "space" ? t("moreSpace") : "";
  const [footerWidth, setFooterWidth] = useState(0);
  const trigger = (panel: UsagePanel) => panel === "context" ? contextRef.current
    : panel === "cache" ? cacheRef.current : generationRef.current;
  // Only panels with concrete values open; the popups carry no titles or
  // explanatory copy, so a panel without values would render an empty box.
  const panelHasContent = (panel: UsagePanel) => panel === "cache" ? cache.counts !== null
    : panel === "context" ? context.categories.length > 0 : true;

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

  function close() {
    cancelHoverOpen();
    onOpenChange(null);
  }

  function show(panel: UsagePanel) {
    if (!panelHasContent(panel)) {
      setSpaceReason("");
      onOpenChange(null);
      return;
    }
    const next = measure(panel);
    if (!next) {
      setSpaceReason(panel === "generation" ? "generation" : "space");
      setPosition(null);
      onOpenChange(null);
      return;
    }
    setSpaceReason("");
    setPosition(next);
    onOpenChange(panel);
  }

  function scheduleHoverOpen(panel: UsagePanel) {
    cancelHoverClose();
    cancelHoverOpen();
    hoverOpen.current = setTimeout(() => {
      hoverOpen.current = null;
      show(panel);
    }, HOVER_OPEN_DELAY_MS);
  }

  function scheduleHoverClose() {
    cancelHoverClose();
    hoverClose.current = setTimeout(() => {
      hoverClose.current = null;
      close();
    }, HOVER_CLOSE_DELAY_MS);
  }

  useLayoutEffect(() => {
    const footer = footerRef.current;
    if (!footer) return;
    const measure = () => {
      const next = footer.getBoundingClientRect().width;
      setFooterWidth((current) => (current === next ? current : next));
    };
    const coalescer = createResizeFrameCoalescer({
      requestFrame: (callback) => window.requestAnimationFrame(callback),
      cancelFrame: (frameId) => window.cancelAnimationFrame(frameId),
      apply: measure,
    });
    const observer = new ResizeObserver(coalescer.schedule);
    observer.observe(footer);
    measure();
    return () => {
      observer.disconnect();
      coalescer.cancel();
    };
  }, []);

  useLayoutEffect(() => {
    if (!open) return;
    const apply = () => {
      const next = measure(open);
      if (next) setPosition(next);
      else {
        setSpaceReason(open === "generation" ? "generation" : "space");
        onOpenChange(null);
      }
    };
    const coalescer = createResizeFrameCoalescer({
      requestFrame: (callback) => window.requestAnimationFrame(callback),
      cancelFrame: (frameId) => window.cancelAnimationFrame(frameId),
      apply,
    });
    apply();
    const observer = new ResizeObserver(coalescer.schedule);
    if (shellRef.current) observer.observe(shellRef.current);
    if (footerRef.current) observer.observe(footerRef.current);
    window.addEventListener("resize", coalescer.schedule);
    return () => {
      observer.disconnect();
      window.removeEventListener("resize", coalescer.schedule);
      coalescer.cancel();
    };
  }, [open]);

  useEffect(() => {
    if (!open) return;
    const escape = (event: KeyboardEvent) => {
      if (event.key === "Escape") { event.preventDefault(); event.stopPropagation(); close(); }
    };
    document.addEventListener("keydown", escape);
    return () => document.removeEventListener("keydown", escape);
  }, [open]);

  useEffect(() => () => { cancelHoverOpen(); cancelHoverClose(); }, []);

  useEffect(() => {
    if (!open) return;
    const outside = (event: PointerEvent) => {
      if (event.target instanceof Node && !footerRef.current?.contains(event.target)) close();
    };
    document.addEventListener("pointerdown", outside);
    return () => document.removeEventListener("pointerdown", outside);
  }, [open]);

  const contextLabel = context.percent == null ? "—" : `${Math.round(context.percent * 10) / 10}%`;
  const compactAtLabel = context.compactTriggerTokens != null
    ? t("compactAt", { tokens: tokens(context.compactTriggerTokens) })
    : null;
  // A panel whose values disappeared while it was open (e.g. cache counts
  // invalidated) must not keep an empty popup on screen.
  const shown = open && position && panelHasContent(open) ? open : null;
  const popoverPosition = position ?? undefined;
  const contextTitle = spaceMessage || (compactAtLabel
    ? `${t("contextEstimate")} · ${compactAtLabel}`
    : t("contextEstimate"));
  return (
    <div className="composer-usage-footer" ref={footerRef}
      data-compact={footerWidth > 0 && footerWidth < 620}
      data-small={footerWidth > 0 && footerWidth < 390}
      onMouseEnter={cancelHoverClose}
      onMouseLeave={() => {
        cancelHoverOpen();
        scheduleHoverClose();
      }}
      onBlur={(event) => {
        if (!event.currentTarget.contains(event.relatedTarget as Node | null)) close();
      }}>
      <div className="composer-usage-readings">
      <button ref={contextRef} type="button" className="composer-context-trigger"
        aria-expanded={shown === "context"}
        aria-describedby={shown === "context" ? popoverId : undefined}
        title={contextTitle}
        onMouseEnter={() => scheduleHoverOpen("context")}
        onFocus={() => { cancelHoverOpen(); cancelHoverClose(); show("context"); }}
        onClick={() => show("context")}>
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
        aria-expanded={shown === "cache"}
        aria-describedby={shown === "cache" ? popoverId : undefined}
        onMouseEnter={() => scheduleHoverOpen("cache")}
        onFocus={() => { cancelHoverOpen(); cancelHoverClose(); show("cache"); }}
        onClick={() => show("cache")}>
        {t("cache")} <strong aria-live="polite">{cache.label}</strong>
      </button>
      <button ref={generationRef} type="button" className="composer-generation-trigger"
        aria-expanded={shown === "generation"}
        aria-describedby={shown === "generation" ? popoverId : generationDescriptionId}
        aria-label={t("generationLabel", { ...generation })}
        onMouseEnter={() => scheduleHoverOpen("generation")}
        onFocus={() => { cancelHoverOpen(); cancelHoverClose(); show("generation"); }}
        onClick={() => show("generation")}>
        <span aria-live="polite">TTFT <strong>{generation.ttft}</strong></span>
        <span>{t("generationRateShort")} <strong>{generation.output}</strong></span>
      </button>
      </div>
      <span id={generationDescriptionId} className="sr-only">{generationDescription}</span>
      <span className="sr-only" role="status">{spaceMessage}</span>
      {shown ? (
        <section className={`composer-usage-popover${shown === "generation" ? " composer-generation-popover" : ""}`} style={popoverPosition} role={shown === "generation" ? "tooltip" : "dialog"}
          onMouseEnter={cancelHoverClose}
          id={popoverId}
          aria-label={shown === "generation" ? t("generationDetails")
            : shown === "cache" ? t("cacheDetails") : t("contextDetails")}
          onKeyDown={(event) => {
            if (event.key === "Escape") {
              event.preventDefault();
              event.stopPropagation();
              close();
            }
          }}>
          <div className="composer-usage-popover-body">
            {shown === "generation" ? (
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
            ) : shown === "cache" && cache.counts ? (
              <dl>
                <dt>{t("cacheRead")}</dt><dd>{cache.counts.cached}</dd>
                <dt>{cache.scopeKind === "reported" ? t("reportedInput") : t("completeInput")}</dt><dd>{cache.counts.input}</dd>
                <dt>{t("uncachedInput")}</dt><dd>{cache.counts.uncached}</dd>
                <dt>{t("ratio")}</dt><dd>{cache.label}</dd>
              </dl>
            ) : (
              <ul className="composer-context-legend">
                {context.categories.map((category) => (
                  <li key={category.id}>
                    <ContextCategorySwatch color={category.color} size="sm" />
                    <span>{category.label}</span>
                    <span>{context.percent == null ? t("ofMix", { percent: (category.fraction * 100).toFixed(1) })
                      : `${(category.fraction * context.percent).toFixed(1)}%`}</span>
                  </li>
                ))}
              </ul>
            )}
          </div>
        </section>
      ) : null}
    </div>
  );
}

function tokens(value: number | null) {
  if (value == null) return "—";
  return formatCompactTokenCount(value);
}
