import assert from "node:assert/strict";
import test from "node:test";
import { buildGenerationUsageDisplay } from "./generationUsage";
import type { GenerationUsageSnapshot } from "../types";

const measured: GenerationUsageSnapshot = {
  completedAttempts: "2", ttftSamples: "2", ttftTotalMicros: "40000",
  outputSamples: "2", outputTokens: "100", outputTotalMicros: "400000",
  incomplete: false, unknownHistory: false, ttftUnavailable: false, outputUnavailable: false, pending: false,
};

test("generation metrics use separate sample mean and duration-weighted output totals", () => {
  const display = buildGenerationUsageDisplay(measured);
  assert.equal(display.ttft, "20 ms");
  assert.equal(display.output, "250 tok/s");
  assert.equal(display.counts?.ttft, "2");
  assert.equal(display.counts?.output, "2");
});

test("generation missing, known empty, and eligible zero output remain distinct", () => {
  assert.equal(buildGenerationUsageDisplay(undefined).status, "Unknown");
  const empty = buildGenerationUsageDisplay({ ...measured, completedAttempts: "0",
    ttftSamples: "0", ttftTotalMicros: "0", outputSamples: "0", outputTokens: "0", outputTotalMicros: "0" });
  assert.equal(empty.status, "No samples");
  assert.equal(empty.output, "—");
  const zero = buildGenerationUsageDisplay({ ...measured, outputTokens: "0" });
  assert.equal(zero.output, "0 tok/s");
  assert.equal(zero.ttft, "20 ms");
});

test("generation pending preserves values and partial denominators stay independent", () => {
  const display = buildGenerationUsageDisplay({ ...measured, pending: true, outputSamples: "1",
    incomplete: true, unknownHistory: true });
  assert.equal(display.ttft, "20 ms");
  assert.equal(display.output, "250 tok/s");
  assert.equal(display.status, "Partial");
  assert.equal(display.counts?.ttft, "2");
  assert.equal(display.counts?.output, "1");
  assert.equal(display.pending, true);
  assert.equal(display.ttftCoverage, "2 samples · Unknown coverage");
  assert.equal(display.outputCoverage, "1 samples · Unknown coverage");
});

test("generation metric coverage is independent when only output is ineligible", () => {
  const display = buildGenerationUsageDisplay({ ...measured, outputSamples: "0",
    outputTokens: "0", outputTotalMicros: "0" });
  assert.equal(display.ttftStatus, "Measured");
  assert.equal(display.outputStatus, "Unknown");
  assert.equal(display.ttftCoverage, "2/2 completed candidates");
  assert.equal(display.outputCoverage, "0/2 completed candidates");
});

test("generation invalid counts, zero phase and overflow never become a displayed zero", () => {
  for (const change of [
    { outputTotalMicros: "0" }, { ttftSamples: "3" },
    { outputUnavailable: true }, { outputSamples: "0" },
  ]) {
    const display = buildGenerationUsageDisplay({ ...measured, ...change });
    assert.equal(display.status, "Unavailable");
    if ("ttftSamples" in change) {
      assert.equal(display.ttft, "—");
      assert.equal(display.output, "250 tok/s");
    } else assert.equal(display.output, "—");
  }
});

test("generation overflow is independent for TTFT and output aggregates", () => {
  const output = buildGenerationUsageDisplay({ ...measured, ttftUnavailable: true });
  assert.equal(output.ttft, "—");
  assert.equal(output.output, "250 tok/s");
  const ttft = buildGenerationUsageDisplay({ ...measured, outputUnavailable: true });
  assert.equal(ttft.ttft, "20 ms");
  assert.equal(ttft.output, "—");
});

test("generation compact formatting retains zeros in large values", () => {
  assert.equal(buildGenerationUsageDisplay({ ...measured,
    outputTokens: "100000", outputTotalMicros: "1000000" }).output, "100K tok/s");
});
