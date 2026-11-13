import type { GenerationUsageSnapshot } from "../types";
import { getTranslator, formatNumber as localizedNumber } from "../i18n";
import "../i18n/catalogs/usage";

export type GenerationSampleDisplay = {
  samples: string | null;
  total: string | null;
  state: "measured" | "partial" | "empty" | "unknown" | "unknownTotal" | "unavailable";
};

export function buildGenerationUsageDisplay(value: GenerationUsageSnapshot | undefined) {
  const t = getTranslator("usage");
  const unknown = {
    ttft: "—", output: "—", status: t("unknown"), counts: null,
    ttftStatus: t("unknown"), outputStatus: t("unknown"),
    ttftPartial: false, outputPartial: false,
    ttftCoverage: t("unknownSamples", { samples: "0", count: 0 }), outputCoverage: t("unknownSamples", { samples: "0", count: 0 }),
    ttftSamples: { samples: null, total: null, state: "unknown" } as GenerationSampleDisplay,
    outputSamples: { samples: null, total: null, state: "unknown" } as GenerationSampleDisplay,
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
  const parsedCompleted = parse(value.completedAttempts, maxCount);
  const completed = parsedCompleted ?? 0n;
  const ttft = parse(value.ttftSamples, maxCount);
  const ttftTime = parse(value.ttftTotalMicros, maxTotal);
  const rate = value.generationRate;
  const rateCompleted = rate ? parse(rate.completedAttempts, maxCount) : 0n;
  const output = rate ? parse(rate.samples, maxCount) : 0n;
  const outputTokens = rate ? parse(rate.outputTokens, maxTotal) : 0n;
  const outputTime = rate ? parse(rate.totalMicros, maxTotal) : 0n;
  const ttftInvalid = parsedCompleted == null || value.ttftUnavailable || ttft == null || ttftTime == null || ttft > completed
    || (ttft === 0n && ttftTime !== 0n);
  const outputInvalid = rate?.unavailable || rateCompleted == null || output == null || outputTokens == null || outputTime == null
    || output > (rateCompleted ?? 0n)
    || (output === 0n ? outputTokens !== 0n || outputTime !== 0n : outputTime === 0n);
  const unknownCoverage = value.incomplete || value.unknownHistory;
  const status = (samples: bigint | null, invalid: boolean) => invalid ? t("unavailable") : samples === 0n
    ? completed === 0n && !unknownCoverage ? t("noSamples") : t("unknown")
    : unknownCoverage || samples !== completed ? t("partial") : t("measured");
  const coverage = (samples: string) => unknownCoverage ? t("unknownSamples", { samples, count: Number(samples) })
    : completed === 0n ? t("noCandidates") : t("candidates", { samples, completed: value.completedAttempts });
  const ttftStatus = status(ttft, ttftInvalid);
  const outputStatus = !rate ? t("unknown") : outputInvalid ? t("unavailable")
    : output === 0n ? t("noSamples")
    : output === rateCompleted ? t("measured") : t("partial");
  return {
    ttft: !ttftInvalid && ttft != null && ttft > 0n ? formatLatency(Number(ttftTime) / Number(ttft)) : "—",
    output: !outputInvalid && output != null && output > 0n ? t("tokensPerSecond", { value: formatNumber(Number(outputTokens) * 1_000_000 / Number(outputTime)) }) : "—",
    status: ttftInvalid || outputInvalid ? t("unavailable")
      : unknownCoverage || ttft !== completed || output !== rateCompleted ? t("partial") : completed === 0n ? t("noSamples") : t("measured"),
    ttftStatus, outputStatus,
    ttftPartial: !ttftInvalid && ttft != null && ttft > 0n && (unknownCoverage || ttft !== completed),
    outputPartial: !outputInvalid && output != null && output > 0n && output !== rateCompleted,
    ttftCoverage: ttftInvalid ? t("unavailableAggregate") : coverage(value.ttftSamples),
    outputCoverage: !rate ? t("unknown") : outputInvalid ? t("unavailableAggregate")
      : t("generationRateCoverage", { samples: output?.toString() ?? "0", completed: rateCompleted?.toString() ?? "0" }),
    counts: { completed: value.completedAttempts, ttft: value.ttftSamples, output: output?.toString() ?? "0",
      ttftMicros: value.ttftTotalMicros, outputMicros: outputTime?.toString() ?? "0", tokens: outputTokens?.toString() ?? "0" },
    ttftSamples: sampleDisplay(ttft, unknownCoverage ? null : parsedCompleted, Boolean(ttftInvalid)),
    outputSamples: !rate ? unknown.outputSamples : sampleDisplay(output, rateCompleted, Boolean(outputInvalid)),
    pending: value.pending,
  };
}

function sampleDisplay(samples: bigint | null, total: bigint | null, invalid: boolean): GenerationSampleDisplay {
  if (invalid) return { samples: null, total: null, state: "unavailable" };
  return {
    samples: samples?.toString() ?? null, total: total?.toString() ?? null,
    state: total == null ? "unknownTotal" : total === 0n ? "empty"
      : samples === total ? "measured" : "partial",
  };
}

function formatLatency(micros: number) {
  const t = getTranslator("usage");
  return micros >= 1_000_000
    ? t("seconds", { value: formatNumber(micros / 1_000_000) })
    : t("milliseconds", { value: formatNumber(micros / 1_000) });
}

function formatNumber(value: number) {
  const compact = (divisor: number, unit: string) =>
    `${localizedNumber(value / divisor, { maximumSignificantDigits: 3 })}${unit}`;
  if (value >= 1e15) return value.toExponential(2);
  if (value >= 1e12) return compact(1e12, "T");
  if (value >= 1e9) return compact(1e9, "G");
  if (value >= 1e6) return compact(1e6, "M");
  if (value >= 1e3) return compact(1e3, "K");
  return localizedNumber(value, { maximumFractionDigits: value >= 100 ? 0 : 1 });
}
