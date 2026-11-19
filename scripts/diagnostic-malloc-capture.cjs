"use strict";

// Importable only: live invocation belongs to PM. Never prints raw tool output.
const fs = require("node:fs");
const crypto = require("node:crypto");
const { spawn } = require("node:child_process");

const BYTE_CAP = 8 * 1024 * 1024;
const TIME_CAP_MS = 30_000;

function parseLiveReport(text) {
  const lines = text.split(/\r?\n/);
  const version = /^malloc_history Report Version:\s+(\d+\.\d+)$/.exec(lines[0]);
  const separator = lines.indexOf("----");
  const images = lines.indexOf("Binary Images:");
  const unknown = { groupSectionParsed: false, allocationCoverageComplete: false,
    reason: "unsupported-or-incomplete-report" };
  if (!version || version[1] !== "2.0" || separator < 1 || images <= separator ||
      !lines.slice(images + 1).some((line) => /^\s+0x[0-9a-f]+ -\s+0x[0-9a-f]+ /i.test(line)) ||
      lines.slice(images + 1).some((line) => line.trim() &&
        !/^\s+0x[0-9a-f]+ -\s+0x[0-9a-f]+ /i.test(line))) {
    return unknown;
  }
  let reportedBytes = 0;
  let reportedCalls = 0;
  let groups = 0;
  let mallocOriginEvidenceBytes = 0;
  let vmOriginEvidenceBytes = 0;
  let unclassifiedBytes = 0;
  for (const line of lines.slice(separator + 1, images)) {
    if (!line.trim()) continue;
    const group = /^(\d+) calls? for (\d+) bytes: (.+)$/.exec(line);
    if (!group) return unknown;
    const calls = Number(group[1]);
    const bytes = Number(group[2]);
    const frames = group[3].split(" | ").map((frame) => frame.trim());
    if (!Number.isSafeInteger(calls) || calls < 1 || !Number.isSafeInteger(bytes) ||
        bytes < 0 || !frames.length || frames.some((frame) => !frame) ||
        frames.some((frame) => !/^0x[0-9a-f]+ \([^)]*\) .+/i.test(frame))) return unknown;
    reportedBytes += bytes;
    reportedCalls += calls;
    if (!Number.isSafeInteger(reportedBytes) || !Number.isSafeInteger(reportedCalls)) return unknown;
    groups++;
    const malloc = frames.some((frame) => /\) (_malloc|malloc|calloc|realloc|_malloc_zone_malloc_instrumented_or_legacy)(?:\s|$)/.test(frame));
    const vm = frames.some((frame) => /\) (mmap|mach_vm_allocate|vm_allocate)(?:\s|$)/.test(frame));
    if (malloc && !vm) mallocOriginEvidenceBytes += bytes;
    else if (vm && !malloc) vmOriginEvidenceBytes += bytes;
    else unclassifiedBytes += bytes;
  }
  if (!groups) return unknown;
  return {
    groupSectionParsed: true, reportVersion: version[1], reportedBytes, reportedCalls, groups,
    mallocOriginEvidenceBytes, vmOriginEvidenceBytes, unclassifiedBytes,
    // This is report syntax/accounting, not allocator completeness or current ownership.
    allocationCoverageComplete: false, ownerAdmissionComplete: false,
    metadataAndImagesInterpreted: false,
    unknownPossibleDisplayBytes: reportedBytes,
  };
}

function parseCapture({ complete, stdoutBytes, stderrBytes, exitCode, stopReason, rawText }) {
  if (!complete || exitCode !== 0 || stopReason) {
    return { status: "STOP", reason: stopReason ?? "incomplete", stdoutBytes, stderrBytes };
  }
  return {
    status: "UNKNOWN",
    reason: "owner-admission-not-certified",
    stdoutBytes,
    stderrBytes,
    toolCompleted: true,
    allocationCoverageComplete: false,
    ...(typeof rawText === "string" ? parseLiveReport(rawText) : { groupSectionParsed: false }),
  };
}

async function captureMalloc({ pid, rawPath, spawnProcess = spawn,
  byteCap = BYTE_CAP, timeCapMs = TIME_CAP_MS,
  signalGroup = (group, signal) => process.kill(-group, signal),
  writeRaw = fs.writeSync }) {
  if (!Number.isSafeInteger(pid) || pid <= 1 || !rawPath ||
      !Number.isInteger(byteCap) || byteCap < 1 || byteCap > BYTE_CAP ||
      !Number.isInteger(timeCapMs) || timeCapMs < 1 || timeCapMs > TIME_CAP_MS) {
    throw new Error("Invalid bounded capture input");
  }
  // Exclusive creation: never truncate existing evidence or follow a symlink.
  const fd = fs.openSync(rawPath, "wx+", 0o600);
  const rawHash = crypto.createHash("sha256");
  let child;
  let stdoutBytes = 0;
  let stderrBytes = 0;
  let stopReason;
  let timer;
  let killTimer;
  let finishTimer;
  let exitCode = null;
  let leaderExited = false;
  let closed = false;
  let spawnFailed = false;
  let finish;
  const signals = [];
  const stop = (reason) => {
    if (stopReason) return;
    stopReason ??= reason;
    // Never signal after exit/close: that PGID could already have been reused.
    if (child?.pid && !leaderExited && !closed) {
      try { signalGroup(child.pid, "SIGTERM"); signals.push("SIGTERM"); } catch {}
      killTimer = setTimeout(() => {
        if (!leaderExited && !closed) {
          try { signalGroup(child.pid, "SIGKILL"); signals.push("SIGKILL"); } catch {}
        }
      }, 250);
    }
    finishTimer = setTimeout(() => finish?.(), 750);
  };
  try {
    child = spawnProcess("/usr/bin/malloc_history", [String(pid), "-allBySize"], {
      shell: false, detached: true, stdio: ["ignore", "pipe", "pipe"],
    });
    await new Promise((resolve) => {
      let finished = false;
      finish = () => {
        if (!finished) { finished = true; resolve(); }
      };
      timer = setTimeout(() => {
        stop("time-cap");
      }, timeCapMs);
      const consume = (chunk, stderr) => {
        if (stopReason) return;
        const remaining = byteCap - stdoutBytes - stderrBytes;
        const accepted = chunk.subarray(0, remaining);
        try {
          let offset = 0;
          while (offset < accepted.length) {
            const written = writeRaw(fd, accepted, offset, accepted.length - offset);
            if (written <= 0) throw new Error("short raw write");
            offset += written;
          }
          rawHash.update(accepted);
        } catch { stop("raw-write-error"); return; }
        if (stderr) stderrBytes += accepted.length;
        else stdoutBytes += accepted.length;
        if (chunk.length > remaining) stop("byte-cap");
      };
      child.stdout.on("data", (chunk) => consume(chunk, false));
      child.stderr.on("data", (chunk) => consume(chunk, true));
      child.on("exit", (code) => { leaderExited = true; exitCode = code; });
      child.on("error", () => {
        spawnFailed = true;
        stop("spawn-error");
        if (!child.pid) finish();
      });
      child.on("close", (code) => {
        closed = true;
        leaderExited = true;
        exitCode = code;
        finish();
      });
    });
    if (exitCode !== 0) stopReason ??= "nonzero-or-missing-exit";
    const cleanupUnknown = !closed && !(spawnFailed && !child.pid);
    let rawText;
    if (closed && exitCode === 0 && !stopReason) {
      try {
        const expectedSize = stdoutBytes + stderrBytes;
        const checkRaw = () => {
          const stat = fs.fstatSync(fd);
          const named = fs.lstatSync(rawPath);
          if (!named.isFile() || named.dev !== stat.dev || named.ino !== stat.ino ||
              stat.size !== expectedSize || stat.size > byteCap) {
            throw new Error("raw identity or size changed");
          }
        };
        checkRaw();
        const buffer = Buffer.alloc(expectedSize);
        let offset = 0;
        while (offset < expectedSize) {
          const count = fs.readSync(fd, buffer, offset, expectedSize - offset, offset);
          if (count <= 0) throw new Error("raw incomplete");
          offset += count;
        }
        checkRaw();
        if (crypto.createHash("sha256").update(buffer).digest("hex") !== rawHash.digest("hex")) {
          throw new Error("raw bytes changed");
        }
        rawText = buffer.toString("utf8");
      }
      catch { stopReason = "raw-read-error"; }
    }
    return { ...parseCapture({
      complete: closed && exitCode === 0 && !stopReason,
      stdoutBytes, stderrBytes, exitCode, stopReason,
      rawText,
    }), leaderReaped: leaderExited, pipesClosed: closed, cleanupUnknown, signals,
      // No post-reap PGID probing or claim that signals prove group retirement.
      groupRetirementProven: false };
  } finally {
    clearTimeout(timer);
    clearTimeout(killTimer);
    clearTimeout(finishTimer);
    child?.stdout?.destroy();
    child?.stderr?.destroy();
    fs.closeSync(fd);
  }
}

module.exports = { captureMalloc, parseCapture, parseLiveReport, BYTE_CAP, TIME_CAP_MS };
