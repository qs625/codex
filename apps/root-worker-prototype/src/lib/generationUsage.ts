import type { GenerationUsageSnapshot } from "../types";

export function buildGenerationUsageDisplay(value: GenerationUsageSnapshot | undefined) {
  const unknown = {
    ttft: "—", output: "—", status: "Unknown", counts: null,
    ttftStatus: "Unknown", outputStatus: "Unknown",
    ttftCoverage: "0 samples · Unknown coverage", outputCoverage: "0 samples · Unknown coverage",
    explanation: "No measured completed Responses attempts are available. Historical timing is not reconstructed.",
    pending: false,
  };
  if (!value) return unknown;
  const maxCount = (1n << 64n) - 1n;
  const maxTotal = (1n << 128n) - 1n;
  const parse = (field: string, max: bigint) => {
    if (typeof field !== "string" || !/^(0|[1-9]\d*)$/.test(field) || field.length > 39) return null;
    const number = BigInt(field);
    return number <= max ? number : null;
  };
  const completed = parse(value.completedAttempts, maxCount);
  if (completed == null) return unknown;
  const ttft = parse(value.ttftSamples, maxCount);
  const ttftTime = parse(value.ttftTotalMicros, maxTotal);
  const output = parse(value.outputSamples, maxCount);
  const outputTokens = parse(value.outputTokens, maxTotal);
  const outputTime = parse(value.outputTotalMicros, maxTotal);
  const ttftInvalid = value.ttftUnavailable || ttft == null || ttftTime == null || ttft > completed
    || (ttft === 0n && ttftTime !== 0n);
  const outputInvalid = value.outputUnavailable || output == null || outputTokens == null || outputTime == null
    || output > completed || (!ttftInvalid && ttft != null && output > ttft)
    || (output === 0n ? outputTokens !== 0n || outputTime !== 0n : outputTime === 0n);
  const unknownCoverage = value.incomplete || value.unknownHistory;
  const status = (samples: bigint | null, invalid: boolean) => invalid ? "Unavailable" : samples === 0n
    ? completed === 0n && !unknownCoverage ? "No samples" : "Unknown"
    : unknownCoverage || samples !== completed ? "Partial" : "Measured";
  const coverage = (samples: string) => unknownCoverage ? `${samples} samples · Unknown coverage`
    : completed === 0n ? "0 samples · No completed candidates" : `${samples}/${value.completedAttempts} completed candidates`;
  const ttftStatus = status(ttft, ttftInvalid);
  const outputStatus = status(output, outputInvalid);
  return {
    ttft: !ttftInvalid && ttft != null && ttft > 0n ? formatLatency(Number(ttftTime) / Number(ttft)) : "—",
    output: !outputInvalid && output != null && output > 0n ? `${formatNumber(Number(outputTokens) * 1_000_000 / Number(outputTime))} tok/s` : "—",
    status: ttftInvalid || outputInvalid ? "Unavailable"
      : unknownCoverage || ttft !== completed || output !== completed ? "Partial" : completed === 0n ? "No samples" : "Measured",
    ttftStatus, outputStatus,
    ttftCoverage: ttftInvalid ? "Unavailable aggregate" : coverage(value.ttftSamples),
    outputCoverage: outputInvalid ? "Unavailable aggregate" : coverage(value.outputSamples),
    counts: { completed: value.completedAttempts, ttft: value.ttftSamples, output: value.outputSamples,
      ttftMicros: value.ttftTotalMicros, outputMicros: value.outputTotalMicros, tokens: value.outputTokens },
    explanation: "Measured completed attempts only. Missing, ineligible or unfinished observations are excluded; physical request coverage is unknown. Unavailable aggregates are not shown.",
    pending: value.pending,
  };
}

function formatLatency(micros: number) {
  return micros >= 1_000_000
    ? `${formatNumber(micros / 1_000_000)} s`
    : `${formatNumber(micros / 1_000)} ms`;
}

function formatNumber(value: number) {
  const compact = (divisor: number, unit: string) =>
    `${new Intl.NumberFormat("en", { maximumSignificantDigits: 3 }).format(value / divisor)}${unit}`;
  if (value >= 1e15) return value.toExponential(2);
  if (value >= 1e12) return compact(1e12, "T");
  if (value >= 1e9) return compact(1e9, "G");
  if (value >= 1e6) return compact(1e6, "M");
  if (value >= 1e3) return compact(1e3, "K");
  return new Intl.NumberFormat("en", { maximumFractionDigits: value >= 100 ? 0 : 1 }).format(value);
}
