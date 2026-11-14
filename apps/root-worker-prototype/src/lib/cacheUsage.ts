import type { CacheUsageSnapshot } from "../types";
import { getTranslator, localeStore } from "../i18n";
import "../i18n/catalogs/usage";

export type CacheUsageDisplay = {
  label: string;
  title: string;
  explanation: string;
  coverage: string;
  counts: { input: string; cached: string; uncached: string } | null;
  scope: string;
  scopeKind: "reported" | "compact";
};

const integer = (value: string) =>
  /^(0|[1-9][0-9]*)$/.test(value) ? BigInt(value) : null;

export function buildCacheUsageDisplay(
  snapshot: CacheUsageSnapshot | null | undefined,
): CacheUsageDisplay {
  let formatter: Intl.NumberFormat | undefined;
  const countLabel = (value: bigint) => {
    if (formatter) return formatter.format(value);
    const next = new Intl.NumberFormat(localeStore.getSnapshot().locale);
    const label = next.format(value);
    formatter = next;
    return label;
  };
  const t = getTranslator("usage");
  const reported = snapshot ? integer(snapshot.reportedRequests) : null;
  const ended = snapshot?.endedRequests != null
    ? integer(snapshot.endedRequests)
    : null;
  const coverage = reported == null
    ? t("coverageUnknown")
    : ended == null
      ? t("reportedUnknown", { reported: countLabel(reported) })
      : t("reported", { reported: countLabel(reported), ended: countLabel(ended) });
  const unknown = {
    label: t("unknown"),
    title: t("incomplete"),
    explanation: t("incomplete"),
    coverage,
    counts: null,
    scope: t("sinceCompact"),
    scopeKind: "compact" as const,
  };
  if (!snapshot) {
    return { ...unknown, explanation: t("noHistory") };
  }
  const result = snapshot.result;
  // Overall coverage and the confirmed reported subset are separate facts.
  const partial = result.status !== "known" && result.status !== "empty" && result.status !== "not_applicable"
    && !(result.status === "unavailable" && result.reason === "overflow")
    ? snapshot.reportedUsage : null;
  if (partial) {
    const display = ratioDisplay(partial.inputTokens, partial.cachedInputTokens, coverage, true, countLabel);
    if (display) return display;
  }
  switch (result.status) {
    case "empty":
      return {
        label: "—",
        title: t("noRequests"),
        explanation: t("noRequests"),
        coverage,
        counts: null,
        scope: t("sinceCompact"),
        scopeKind: "compact",
      };
    case "not_applicable":
      return {
        label: t("unknown"),
        title: t("noPositiveInput"),
        explanation: t("noInput"),
        coverage,
        counts: null,
        scope: t("reportedRequests"),
        scopeKind: "reported",
      };
    case "unknown":
      return {
        ...unknown,
        explanation: result.reason === "unproven_transport"
          ? t("coverageUnknown")
          : result.reason === "missing_usage"
            ? t("missing")
            : result.reason === "legacy"
              ? t("noHistory")
              : t("coverageUnknown"),
      };
    case "unavailable":
      return {
        label: t("unknown"),
        title: t("notAvailable"),
        explanation: result.reason === "overflow"
          ? t("outOfRange")
          : t("invalid"),
        coverage,
        counts: null,
        scope: t("sinceCompact"),
        scopeKind: "compact",
      };
    case "known": {
      return ratioDisplay(result.inputTokens, result.cachedInputTokens, coverage, false, countLabel)
        ?? { ...unknown, label: t("unknown"), title: t("invalidCache") };
    }
  }
}

function ratioDisplay(inputTokens: string, cachedInputTokens: string, coverage: string, partial: boolean, countLabel: (value: bigint) => string): CacheUsageDisplay | null {
  const t = getTranslator("usage");
  const input = integer(inputTokens);
  const cached = integer(cachedInputTokens);
  if (input == null || cached == null || input <= 0n || cached > input) return null;
  const tenths = (cached * 1000n + input / 2n) / input;
  const label = cached === 0n ? "0%"
    : cached === input ? "100%"
      : tenths === 0n ? "<0.1%"
        : tenths >= 1000n ? ">99.9%"
          : `${tenths / 10n}.${tenths % 10n}%`;
  return {
    label,
    scope: partial ? t("reportedRequests") : t("sinceCompact"),
    scopeKind: partial ? "reported" : "compact",
    title: partial ? t("reportedCacheTitle") : t("cacheTitle"),
    explanation: partial ? t("partialReported") : t("sinceCompact"),
    coverage,
    counts: {
      input: countLabel(input),
      cached: countLabel(cached),
      uncached: countLabel(input - cached),
    },
  };
}
