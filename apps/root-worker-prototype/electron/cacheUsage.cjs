// Decode the backend fact without deriving coverage or coercing decimal counts.
function normalizeThreadCacheUsage(usage) {
  if (!usage || typeof usage !== "object") return null;
  const count = (value) => typeof value === "string" && /^(0|[1-9][0-9]*)$/.test(value);
  if (
    typeof usage.epochId !== "string" ||
    !count(usage.reportedRequests) ||
    !(usage.endedRequests === null || count(usage.endedRequests)) ||
    !usage.result || typeof usage.result !== "object"
  ) return null;
  const result = usage.result;
  switch (result.status) {
    case "empty":
    case "not_applicable":
      break;
    case "known":
      if (!count(result.inputTokens) || !count(result.cachedInputTokens)) return null;
      break;
    case "unknown":
      if (!["legacy", "missing_usage", "unproven_transport", "unclosed_scope"].includes(result.reason)) return null;
      break;
    case "unavailable":
      if (!["invalid_counts", "overflow"].includes(result.reason)) return null;
      break;
    default:
      return null;
  }
  return usage;
}

module.exports = { normalizeThreadCacheUsage };
