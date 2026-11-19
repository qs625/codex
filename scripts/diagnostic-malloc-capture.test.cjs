"use strict";
const test = require("node:test");
const assert = require("node:assert/strict");
const fs = require("node:fs");
const os = require("node:os");
const path = require("node:path");
const { EventEmitter } = require("node:events");
const { PassThrough } = require("node:stream");
const { captureMalloc: realCapture, parseCapture, parseLiveReport } = require("./diagnostic-malloc-capture.cjs");
const captureMalloc = (options) => realCapture({
  signalGroup: (pid) => assert.equal(pid, 900000001),
  ...options,
});
// Sanitized from the observed toy syntax; synthetic addresses, modules, header.
const toyReport = `malloc_history Report Version:  2.0
Process: synthetic
----

1 call for 1064960 bytes: 0x1 (fixture) main fixture.c:12 | 0x2 (malloc) malloc

1 call for 5120 bytes: 0x1 (fixture) main fixture.c:16 | 0x2 (libc) puts | 0x3 (malloc) _malloc

Binary Images:
       0x1 -        0xffff +fixture (0) <synthetic>
`;
test("observed report grammar sums each stack group once without owner inference", () => {
  const parsed = parseLiveReport(toyReport);
  assert.equal(parsed.groupSectionParsed, true);
  assert.equal(parsed.reportedBytes, 1070080);
  assert.equal(parsed.mallocOriginEvidenceBytes, 1070080);
  assert.equal(parsed.reportedCalls, 2);
  assert.equal(parsed.groups, 2);
  assert.equal(parsed.allocationCoverageComplete, false);
  assert.equal(parsed.unknownPossibleDisplayBytes, 1070080);
});
test("unsupported/truncated syntax cannot produce a numeric partial total", () => {
  for (const text of [
    toyReport.slice(0, toyReport.indexOf("Binary Images:")),
    toyReport.replace("1 call for 5120 bytes:", "unsupported group:"),
    toyReport.replace("2.0", "99.0"),
    toyReport + "unexpected footer\n",
    toyReport.replace("0x2 (malloc) malloc", "0x2 (malloc) malloc | "),
    toyReport.replace("0x1 (fixture) main fixture.c:12", " | 0x1 (fixture) main fixture.c:12"),
    toyReport.replace(" | 0x2 (malloc) malloc", " |  | 0x2 (malloc) malloc"),
    toyReport.replace("1064960", "9007199254740992"),
  ]) {
    const result = parseLiveReport(text);
    assert.equal(result.groupSectionParsed, false);
    assert.equal(result.reportedBytes, undefined);
  }
  assert.equal(parseCapture({ complete: false, exitCode: 0, rawText: toyReport }).status, "STOP");
});
test("VM and mixed origins stay separate from malloc evidence", () => {
  const vm = toyReport.replace(") malloc", ") mmap");
  const parsed = parseLiveReport(vm);
  assert.equal(parsed.vmOriginEvidenceBytes, 1064960);
  assert.equal(parsed.mallocOriginEvidenceBytes, 5120);
  const mixed = parseLiveReport(toyReport.replace(") malloc", ") mmap | 0x4 (malloc) malloc"));
  assert.equal(mixed.unclassifiedBytes, 1064960);
});
test("expanded or replaced raw evidence is rejected before numeric parsing", async (t) => {
  for (const change of ["expand", "replace", "same-size-mutation"]) {
    const rawPath = fixture(t);
    const result = await captureMalloc({ pid: 123, rawPath, byteCap: 1024,
      spawnProcess: mockSpawn((child) => {
        child.stdout.write(toyReport);
        if (change === "expand") fs.appendFileSync(rawPath, Buffer.alloc(2048));
        else if (change === "replace") {
          fs.renameSync(rawPath, `${rawPath}.original`);
          fs.writeFileSync(rawPath, toyReport);
        } else fs.writeFileSync(rawPath, toyReport.replace("1064960", "1064961"));
        child.emit("close", 0);
      }) });
    assert.equal(result.status, "STOP");
    assert.equal(result.reason, "raw-read-error");
    assert.equal(result.reportedBytes, undefined);
  }
});

function fixture(t) {
  const dir = fs.mkdtempSync(path.join(os.tmpdir(), "malloc-mock-"));
  t.after(() => fs.rmSync(dir, { recursive: true, force: true }));
  return path.join(dir, "raw");
}
function mockSpawn(callback, fixtureOptions = {}) {
  return (file, args, spawnOptions) => {
    assert.equal(file, "/usr/bin/malloc_history");
    assert.deepEqual(args, ["123", "-allBySize"]);
    assert.equal(spawnOptions.shell, false);
    assert.equal(spawnOptions.detached, true);
    const child = new EventEmitter();
    child.pid = fixtureOptions.spawnError ? undefined : 900000001;
    child.stdout = new PassThrough();
    child.stderr = new PassThrough();
    setImmediate(() => callback(child));
    return child;
  };
}
test("bounded capture keeps raw private and never certifies mock grammar", async (t) => {
  const rawPath = fixture(t);
  const result = await captureMalloc({ pid: 123, rawPath, spawnProcess: mockSpawn((child) => {
    child.stdout.write("private stack");
    child.emit("close", 0);
  }) });
  assert.equal(result.status, "UNKNOWN");
  assert.equal(result.allocationCoverageComplete, false);
  assert.equal(fs.statSync(rawPath).mode & 0o777, 0o600);
  assert.equal(fs.readFileSync(rawPath, "utf8"), "private stack");
  await assert.rejects(captureMalloc({ pid: 123, rawPath }), /EEXIST/);
});
test("byte cap stops without parsing a truncated result", async (t) => {
  const rawPath = fixture(t);
  const result = await captureMalloc({ pid: 123, rawPath, byteCap: 3,
    spawnProcess: mockSpawn((child) => {
      child.stdout.write("12345");
      child.emit("close", 0);
    }) });
  assert.equal(result.status, "STOP");
  assert.equal(result.reason, "byte-cap");
  assert.equal(fs.statSync(rawPath).size, 3);
});
test("time cap returns with pipes left open", async (t) => {
  const signals = [];
  const result = await captureMalloc({ pid: 123, rawPath: fixture(t), timeCapMs: 5,
    signalGroup: (pid, signal) => { assert.equal(pid, 900000001); signals.push(signal); },
    spawnProcess: mockSpawn(() => {}) });
  assert.equal(result.reason, "time-cap");
  assert.deepEqual(signals, ["SIGTERM", "SIGKILL"]);
  assert.equal(result.cleanupUnknown, true);
  assert.equal(result.leaderReaped, false);
});
test("nonzero or incomplete collection cannot become complete coverage", () => {
  for (const input of [
    { complete: false, exitCode: 0 },
    { complete: true, exitCode: 1 },
    { complete: true, exitCode: 0, stopReason: "byte-cap" },
  ]) assert.equal(parseCapture(input).status, "STOP");
});
test("normal and nonzero close never signal a retired leader", async (t) => {
  for (const code of [0, 2]) {
    const result = await captureMalloc({ pid: 123, rawPath: fixture(t),
      signalGroup: () => assert.fail("must not signal after close"),
      spawnProcess: mockSpawn((child) => child.emit("close", code)) });
    assert.equal(result.cleanupUnknown, false);
    assert.equal(result.leaderReaped, true);
    assert.equal(result.status, code ? "STOP" : "UNKNOWN");
  }
});
test("TERM can close leader before KILL; signal dispatch alone proves nothing", async (t) => {
  let child;
  const signals = [];
  const result = await captureMalloc({ pid: 123, rawPath: fixture(t), timeCapMs: 5,
    spawnProcess: mockSpawn((value) => { child = value; }),
    signalGroup: (_pid, signal) => {
      signals.push(signal);
      setImmediate(() => child.emit("close", null));
    } });
  assert.deepEqual(signals, ["SIGTERM"]);
  assert.equal(result.cleanupUnknown, false);
  assert.equal(result.groupRetirementProven, false);
});
test("leader exit with inherited pipes open reports unknown without post-exit signal", async (t) => {
  const result = await captureMalloc({ pid: 123, rawPath: fixture(t), timeCapMs: 5,
    spawnProcess: mockSpawn((child) => child.emit("exit", 0)),
    signalGroup: () => assert.fail("post-exit PGID unsafe") });
  assert.equal(result.leaderReaped, true);
  assert.equal(result.pipesClosed, false);
  assert.equal(result.cleanupUnknown, true);
});
test("spawn error and write failure stop without certifying capture", async (t) => {
  const spawnError = await captureMalloc({ pid: 123, rawPath: fixture(t),
    spawnProcess: mockSpawn((child) => child.emit("error", new Error("mock")), { spawnError: true }) });
  assert.equal(spawnError.reason, "spawn-error");
  assert.equal(spawnError.cleanupUnknown, false);
  const writeFailure = await captureMalloc({ pid: 123, rawPath: fixture(t),
    writeRaw: () => { throw new Error("mock disk full"); },
    spawnProcess: mockSpawn((child) => {
      child.stdout.write("x");
      child.emit("close", null);
    }) });
  assert.equal(writeFailure.reason, "raw-write-error");
  assert.equal(writeFailure.status, "STOP");
});
