import type { CacheUsageSnapshot } from "../types";

export type CacheUsageDisplay = {
  label: string;
  title: string;
  explanation: string;
  coverage: string;
  counts: { input: string; cached: string; uncached: string } | null;
  scope: string;
};

const integer = (value: string) =>
  /^(0|[1-9][0-9]*)$/.test(value) ? BigInt(value) : null;
const countLabel = (value: bigint) => value.toLocaleString("en-US");

export function buildCacheUsageDisplay(
  snapshot: CacheUsageSnapshot | null | undefined,
): CacheUsageDisplay {
  const reported = snapshot ? integer(snapshot.reportedRequests) : null;
  const ended = snapshot?.endedRequests != null
    ? integer(snapshot.endedRequests)
    : null;
  const coverage = reported == null
    ? "Request coverage unknown"
    : ended == null
      ? `${countLabel(reported)} reported · total request scope unknown`
      : `${countLabel(reported)} of ${countLabel(ended)} ended requests reported`;
  const unknown = {
    label: "Unknown",
    title: "Usage incomplete",
    explanation: "A complete cache ratio is not available for this compact epoch.",
    coverage,
    counts: null,
    scope: "Since compact",
  };
  if (!snapshot) {
    return { ...unknown, explanation: "This history has no confirmed cache usage facts." };
  }
  const result = snapshot.result;
  // Overall coverage and the confirmed reported subset are separate facts.
  const partial = result.status !== "known" && result.status !== "empty" && result.status !== "not_applicable"
    && !(result.status === "unavailable" && result.reason === "overflow")
    ? snapshot.reportedUsage : null;
  if (partial) {
    const display = ratioDisplay(partial.inputTokens, partial.cachedInputTokens, coverage, true);
    if (display) return display;
  }
  switch (result.status) {
    case "empty":
      return {
        label: "—",
        title: "No reported requests yet",
        explanation: "Confirmed usage will appear after a request ends.",
        coverage,
        counts: null,
        scope: "Since compact",
      };
    case "not_applicable":
      return {
        label: "Unknown",
        title: "No positive reported input",
        explanation: "Confirmed input is zero, so a cache ratio cannot be calculated.",
        coverage,
        counts: null,
        scope: "Reported requests",
      };
    case "unknown":
      return {
        ...unknown,
        explanation: result.reason === "unproven_transport"
          ? "The provider transport does not expose the complete ended-request scope."
          : result.reason === "missing_usage"
            ? "One or more ended requests did not report complete cache usage."
            : result.reason === "legacy"
              ? "This history has no confirmed cache usage facts."
              : "The request scope could not be confirmed closed.",
      };
    case "unavailable":
      return {
        label: "Unknown",
        title: "Usage unavailable",
        explanation: result.reason === "overflow"
          ? "Reported token totals exceed the supported range."
          : "Reported cache counts are invalid.",
        coverage,
        counts: null,
        scope: "Since compact",
      };
    case "known": {
      return ratioDisplay(result.inputTokens, result.cachedInputTokens, coverage, false)
        ?? { ...unknown, label: "Unknown", title: "Invalid cache counts" };
    }
  }
}

function ratioDisplay(inputTokens: string, cachedInputTokens: string, coverage: string, partial: boolean): CacheUsageDisplay | null {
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
    scope: partial ? "Reported requests" : "Since compact",
    title: partial ? "Reported-request cache usage" : "Cache usage since compact",
    explanation: partial
      ? "Cache read ÷ input for valid reported requests since compact. This is not the overall request or billing cache rate. Missing and invalid pairs are excluded; output tokens are excluded."
      : "Cache read ÷ complete input. Output tokens are excluded.",
    coverage,
    counts: {
      input: countLabel(input),
      cached: countLabel(cached),
      uncached: countLabel(input - cached),
    },
  };
}
