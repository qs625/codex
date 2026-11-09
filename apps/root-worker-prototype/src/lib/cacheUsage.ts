import type { CacheUsageSnapshot } from "../types";

export type CacheUsageDisplay = {
  label: string;
  title: string;
  explanation: string;
  coverage: string;
  counts: { input: string; cached: string; uncached: string } | null;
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
  };
  if (!snapshot) {
    return { ...unknown, explanation: "This history has no confirmed cache usage facts." };
  }
  const result = snapshot.result;
  switch (result.status) {
    case "empty":
      return {
        label: "—",
        title: "No reported requests yet",
        explanation: "Confirmed usage will appear after a request ends.",
        coverage,
        counts: null,
      };
    case "not_applicable":
      return {
        label: "N/A",
        title: "Not applicable",
        explanation: "Confirmed input is zero, so a cache ratio cannot be calculated.",
        coverage,
        counts: null,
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
        label: "Unavailable",
        title: "Usage unavailable",
        explanation: result.reason === "overflow"
          ? "Reported token totals exceed the supported range."
          : "Reported cache counts are invalid.",
        coverage,
        counts: null,
      };
    case "known": {
      const input = integer(result.inputTokens);
      const cached = integer(result.cachedInputTokens);
      if (input == null || cached == null || input <= 0n || cached > input) {
        return { ...unknown, label: "Unavailable", title: "Invalid cache counts" };
      }
      const tenths = (cached * 1000n + input / 2n) / input;
      const label = cached === 0n ? "0%"
        : cached === input ? "100%"
          : tenths === 0n ? "<0.1%"
            : tenths >= 1000n ? ">99.9%"
              : `${tenths / 10n}.${tenths % 10n}%`;
      return {
        label,
        title: "Cache usage since compact",
        explanation: "Cache read ÷ complete input. Output tokens are excluded.",
        coverage,
        counts: {
          input: countLabel(input),
          cached: countLabel(cached),
          uncached: countLabel(input - cached),
        },
      };
    }
  }
}
