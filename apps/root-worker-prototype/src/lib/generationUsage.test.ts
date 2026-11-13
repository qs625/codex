import assert from "node:assert/strict";
import test from "node:test";
import { buildGenerationUsageDisplay } from "./generationUsage";
import type { GenerationUsageSnapshot } from "../types";

const measured: GenerationUsageSnapshot = {
  completedAttempts: "78", ttftSamples: "78", ttftTotalMicros: "178534123",
  outputSamples: "0", outputTokens: "0", outputTotalMicros: "0",
  incomplete: false, unknownHistory: false, ttftUnavailable: false, outputUnavailable: false, pending: false,
  generationRate: { completedAttempts: "2", samples: "2", outputTokens: "100", totalMicros: "400000", unavailable: false },
};

test("new generation rate is duration weighted and independent of legacy Out/TTFT", () => {
  const display = buildGenerationUsageDisplay(measured);
  assert.equal(display.ttft, "2.3 s");
  assert.equal(display.output, "250 tok/s");
  assert.equal(display.outputStatus, "Measured");
  assert.match(display.outputCoverage, /2\/2 normal completed/);
  const noTiming = buildGenerationUsageDisplay({ ...measured, ttftSamples: "0", ttftTotalMicros: "0" });
  assert.equal(noTiming.ttft, "—");
  assert.equal(noTiming.output, "250 tok/s");
});

test("legacy telebot snapshot never relabels old Out totals and new samples start empty", () => {
  const { generationRate: _, ...legacy } = measured;
  const display = buildGenerationUsageDisplay({ ...legacy, outputSamples: "78", outputTokens: "99999", outputTotalMicros: "1" });
  assert.equal(display.output, "—");
  assert.equal(display.outputStatus, "Unknown");
  assert.equal(display.outputCoverage, "Unknown");
  assert.equal(display.ttft, "2.3 s");
  assert.deepEqual(display.outputSamples, { samples: null, total: null, state: "unknown" });
});

test("sample projections preserve separate denominators, unknown totals and exact counts", () => {
  const display = buildGenerationUsageDisplay({ ...measured,
    completedAttempts: "20", ttftSamples: "18",
    generationRate: { ...measured.generationRate!, completedAttempts: "10", samples: "7" } });
  assert.deepEqual(display.ttftSamples, { samples: "18", total: "20", state: "partial" });
  assert.deepEqual(display.outputSamples, { samples: "7", total: "10", state: "partial" });
  for (const flag of ["unknownHistory", "incomplete"] as const) {
    const historical = buildGenerationUsageDisplay({ ...measured, [flag]: true, pending: true });
    assert.deepEqual(historical.ttftSamples, { samples: "78", total: null, state: "unknownTotal" });
    assert.deepEqual(historical.outputSamples, { samples: "2", total: "2", state: "measured" });
    assert.equal(historical.ttft, "2.3 s"); assert.equal(historical.pending, true);
  }
  const empty = buildGenerationUsageDisplay({ ...measured, completedAttempts: "0", ttftSamples: "0", ttftTotalMicros: "0",
    generationRate: { completedAttempts: "0", samples: "0", outputTokens: "0", totalMicros: "0", unavailable: false } });
  assert.deepEqual(empty.ttftSamples, { samples: "0", total: "0", state: "empty" });
  assert.deepEqual(empty.outputSamples, empty.ttftSamples);
  assert.deepEqual(buildGenerationUsageDisplay(undefined).ttftSamples, { samples: null, total: null, state: "unknown" });
  const invalid = buildGenerationUsageDisplay({ ...measured, completedAttempts: "bad",
    generationRate: { ...measured.generationRate!, completedAttempts: "bad" } });
  assert.deepEqual(invalid.ttftSamples, { samples: null, total: null, state: "unavailable" });
  assert.deepEqual(invalid.outputSamples, invalid.ttftSamples);
});

test("zero output is valid while missing samples remain absent", () => {
  const zero = buildGenerationUsageDisplay({ ...measured,
    generationRate: { ...measured.generationRate!, outputTokens: "0" } });
  assert.equal(zero.output, "0 tok/s");
  const missing = buildGenerationUsageDisplay({ ...measured,
    generationRate: { completedAttempts: "3", samples: "0", outputTokens: "0", totalMicros: "0", unavailable: false } });
  assert.equal(missing.output, "—");
  assert.match(missing.outputCoverage, /0\/3/);
});

test("pending and historical coverage do not erase measured new generation facts", () => {
  const display = buildGenerationUsageDisplay({ ...measured, incomplete: true, unknownHistory: true, pending: true,
    generationRate: { ...measured.generationRate!, completedAttempts: "3" } });
  assert.equal(display.ttftCoverage, "78 samples · Unknown coverage");
  assert.equal(display.output, "250 tok/s");
  assert.equal(display.outputStatus, "Partial");
  assert.match(display.outputCoverage, /2\/3/);
  assert.equal(display.pending, true);
});

test("malformed or overflowed new aggregate cannot fall back to legacy Out", () => {
  for (const change of [
    { totalMicros: "0" }, { samples: "3" }, { unavailable: true },
    { outputTokens: "-1" }, { totalMicros: "340282366920938463463374607431768211456" },
  ]) {
    const display = buildGenerationUsageDisplay({ ...measured,
      generationRate: { ...measured.generationRate!, ...change } });
    assert.equal(display.output, "—");
    assert.equal(display.outputStatus, "Unavailable");
    assert.equal(display.ttft, "2.3 s");
  }
  assert.equal(buildGenerationUsageDisplay({ ...measured, ttftUnavailable: true }).output, "250 tok/s");
  assert.equal(buildGenerationUsageDisplay({ ...measured, completedAttempts: "bad" }).output, "250 tok/s");
});
