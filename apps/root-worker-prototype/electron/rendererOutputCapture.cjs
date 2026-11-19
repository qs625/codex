"use strict";

const fs = require("node:fs/promises");
const { constants } = require("node:fs");
const path = require("node:path");
const { randomUUID } = require("node:crypto");

const PREFIX = "[morpheus] stream-output ";
const CLIENT_PREFIX = "[morpheus] client-layout ";
const SUMMARY_PREFIX = "[morpheus] stream-summary ";
const SUMMARY_BYTES = 2048;
const thresholds = [256, 512, 1024, 2048, 4096, 8192, 16384, 32768];
const reasons = new Set(["complete", "interrupted", "continuity", "reconciled", "missing_completion", "missing_layout"]);
const exact = (value, keys) => value !== null && typeof value === "object" && !Array.isArray(value) &&
  Object.keys(value).length === keys.length && keys.every((key) => Object.hasOwn(value, key));
const count = (value) => Number.isSafeInteger(value) && value >= 0 && value <= 0x1fffffe8;
const clock = (value) => Number.isFinite(value) && value >= 0 && value <= 600000;
const point = (value) => Array.isArray(value) && value.length === 2 && count(value[0]) && clock(value[1]);
function summaryLine(value) {
  if (!exact(value, ["reason", "sourceComplete", "finalCommitObserved", "ingressCount", "ingressLength",
    "appliedCount", "appliedLength", "firstIngress", "lastIngress", "completion", "firstLayout",
    "lastLayout", "finalLayout", "checkpoints"]) || !reasons.has(value.reason) ||
    typeof value.sourceComplete !== "boolean" || typeof value.finalCommitObserved !== "boolean" ||
    ![value.ingressCount, value.ingressLength, value.appliedCount, value.appliedLength].every(count) ||
    value.appliedCount > value.ingressCount || value.appliedLength > value.ingressLength ||
    ![value.firstIngress, value.lastIngress].every((v) => v === null || clock(v)) ||
    ![value.completion, value.firstLayout, value.lastLayout, value.finalLayout].every((v) => v === null || point(v)) ||
    !Array.isArray(value.checkpoints) || value.checkpoints.length !== thresholds.length) return null;
  const { firstIngress, lastIngress, completion, firstLayout, lastLayout, finalLayout } = value;
  if ((firstIngress === null) !== (value.ingressCount === 0) ||
    (firstIngress === null) !== (lastIngress === null) || firstIngress > lastIngress ||
    (completion && lastIngress !== null && completion[1] < lastIngress) ||
    Boolean(firstLayout) !== Boolean(lastLayout) || (firstLayout && firstLayout[1] > lastLayout[1]) ||
    value.finalCommitObserved !== Boolean(finalLayout) ||
    (finalLayout && (!completion || !firstLayout || finalLayout[0] !== completion[0] ||
      finalLayout[1] < firstLayout[1] || finalLayout[1] > lastLayout[1] || finalLayout[1] > completion[1] + 5000)) ||
    (value.sourceComplete && (!completion || completion[0] !== value.ingressLength ||
      value.ingressCount !== value.appliedCount || value.ingressLength !== value.appliedLength)) ||
    (value.reason === "complete" && (!value.sourceComplete || !finalLayout))) return null;
  const previous = [null, null];
  for (const [index, pair] of value.checkpoints.entries()) {
    if (!Array.isArray(pair) || pair.length !== 2) return null;
    for (let i = 0; i < 2; i++) {
      const p = pair[i];
      if (p === null) {
        previous[i] = false;
        continue;
      }
      if (!point(p) || p[0] < thresholds[index] || previous[i] === false ||
        (previous[i] && (p[0] < previous[i][0] || p[1] < previous[i][1])) ||
        (i === 0 && (firstIngress === null || p[0] > value.ingressLength ||
          p[1] < firstIngress || p[1] > lastIngress)) ||
        (i === 1 && (!firstLayout || p[1] < firstLayout[1] || p[1] > lastLayout[1]))) return null;
      previous[i] = p;
    }
  }
  const line = JSON.stringify({ operation: "stream_output", boundary: "item_summary", ...value }) + "\n";
  return Buffer.byteLength(line) <= SUMMARY_BYTES ? line : null;
}
const layoutFields = ["elapsedMs", "mergeNormalizeMs", "projectionMs", "turnCount", "turnItemCount", "cellCount"];
const LIMIT_RECORDS = 256;
const LIMIT_BYTES = 40 * 1024;
const MAX_PENDING_ITEMS = 32;
const MAX_BATCH_DELTAS = 32;
const truncationLine = '{"operation":"stream_output","boundary":"capture_truncated"}\n';
const truncationBytes = Buffer.byteLength(truncationLine);
const boundaries = new Set(["delta_ingress", "completion_ingress", "visible_layout_commit"]);

async function createRendererOutputCapture(home, io = fs) {
  const directory = path.join(home, "diagnostics");
  let mode;
  try {
    const handle = await io.open(path.join(directory, "renderer-output-trace.flag"),
      constants.O_RDONLY | (constants.O_NONBLOCK ?? 0) | (constants.O_NOFOLLOW ?? 0));
    try {
      const stat = await handle.stat();
      if (!stat.isFile() || stat.size !== 1) return null;
      const flag = Buffer.alloc(2);
      const { bytesRead } = await handle.read(flag, 0, flag.length, 0);
      if (bytesRead !== 1 || (flag[0] !== 49 && flag[0] !== 50)) return null;
      mode = flag[0] === 50 ? "2" : "1";
    } finally {
      await handle.close();
    }
  } catch {
    return null;
  }

  const file = path.join(directory, `renderer-output-${randomUUID()}.jsonl`);
  let records = 0;
  let bytes = 0;
  let failed = false;
  let writeFailed = false;
  let grantedContents;
  let summaryAccepted = false;
  let writer;
  let pending = Promise.resolve();
  const batches = new Map();
  function enqueue(line, close = false) {
    const first = records++ === 0;
    bytes += Buffer.byteLength(line);
    pending = pending.then(async () => {
      if (writeFailed) return;
      if (first) writer = await io.open(file, "ax", 0o600);
      await writer.writeFile(line);
      if (close) await writer.close();
    }).catch(async () => {
      failed = true;
      writeFailed = true;
      batches.clear();
      await writer?.close().catch(() => {});
    });
  }
  function append(record) {
    if (failed) return;
    const line = JSON.stringify(record) + "\n";
    if (records >= LIMIT_RECORDS - (mode === "2" ? 2 : 1) ||
      bytes + Buffer.byteLength(line) > LIMIT_BYTES - truncationBytes - (mode === "2" ? SUMMARY_BYTES : 0)) {
      failed = true;
      batches.clear();
      enqueue(truncationLine, mode === "1");
      return;
    }
    enqueue(line);
  }
  function flush(key) {
    const batch = batches.get(key);
    if (!batch) return;
    batches.delete(key);
    append(batch);
  }
  let threadReads = 0;
  const attach = (contents, entryUrl) => {
    const webContentsId = contents.id;
    let documentOrdinal = 0;
    const flushContents = () => {
      for (const [key, batch] of batches) {
        if (batch.webContentsId === webContentsId) flush(key);
      }
    };
    contents.once("destroyed", flushContents);
    contents.on("did-frame-navigate", (_event, _url, _code, _status, isMainFrame) => {
      if (isMainFrame) {
        flushContents();
        documentOrdinal++;
      }
    });
    contents.on("console-message", (details) => {
      if (mode === "2" && !writeFailed && !summaryAccepted && contents === grantedContents &&
        documentOrdinal === 1 && details.frame && details.frame === contents.mainFrame &&
        typeof details.message === "string" && details.message.startsWith(SUMMARY_PREFIX) &&
        details.message.length <= SUMMARY_PREFIX.length + SUMMARY_BYTES) {
        try {
          const url = new URL(details.frame.url);
          if (url.searchParams.get("rendererOutputTrace") !== "2") return;
          url.search = "";
          url.hash = "";
          if (url.href !== entryUrl) return;
          const line = summaryLine(JSON.parse(details.message.slice(SUMMARY_PREFIX.length)));
          if (line) {
            summaryAccepted = true;
            enqueue(line, failed);
          }
        } catch { /* Ignore malformed diagnostics. */ }
        return;
      }
      if (failed || records >= LIMIT_RECORDS || typeof details.message !== "string" ||
        details.message.length > 512) return;
      const prefix = details.message.startsWith(PREFIX) ? PREFIX :
        details.message.startsWith(CLIENT_PREFIX) ? CLIENT_PREFIX : null;
      if (!prefix) return;
      try {
        if (!details.frame || details.frame !== contents.mainFrame) return;
        const url = new URL(details.frame.url);
        if (url.searchParams.get("rendererOutputTrace") !== mode || (mode === "2" &&
          (prefix !== CLIENT_PREFIX || contents !== grantedContents || documentOrdinal !== 1))) return;
        url.search = "";
        url.hash = "";
        if (url.href !== entryUrl) return;
        const value = JSON.parse(details.message.slice(prefix.length));
        if (prefix === CLIENT_PREFIX) {
          if (!value || !["switch", "snapshot"].includes(value.operation) ||
            Object.keys(value).length !== layoutFields.length + 1 ||
            !layoutFields.every((key) => Object.hasOwn(value, key) &&
              (value[key] === null || (Number.isFinite(value[key]) && value[key] >= 0)))) return;
          append({
            operation: value.operation, boundary: "react_layout_commit", threadReads,
            ...Object.fromEntries(layoutFields.map((key) => [key, value[key]])),
          });
          return;
        }
        if (!value || Object.keys(value).length !== 5 || value.operation !== "stream_output" ||
          !boundaries.has(value.boundary) || typeof value.itemId !== "string" ||
          !/^[A-Za-z0-9_-]{1,128}$/.test(value.itemId) ||
          !Number.isSafeInteger(value.textLength) || value.textLength < 0 ||
          value.textLength > 0x1fffffe8 ||
          !Number.isFinite(value.monotonicMs) || value.monotonicMs < 0 ||
          value.monotonicMs > Number.MAX_SAFE_INTEGER) return;
        const record = {
          webContentsId,
          documentOrdinal,
          operation: value.operation,
          boundary: value.boundary,
          itemId: value.itemId,
          textLength: value.textLength,
          monotonicMs: value.monotonicMs,
        };
        const key = `${record.webContentsId}:${record.itemId}`;
        if (record.boundary !== "delta_ingress") {
          flush(key);
          append(record);
          return;
        }
        let batch = batches.get(key);
        if (batch && record.monotonicMs < batch.lastMonotonicMs) {
          flush(key);
          batch = undefined;
        }
        if (!batch) {
          if (batches.size >= MAX_PENDING_ITEMS) flush(batches.keys().next().value);
          if (failed) return;
          batch = {
            webContentsId, documentOrdinal, operation: record.operation,
            boundary: "delta_batch", itemId: record.itemId, deltaCount: 0,
            textLength: 0, firstMonotonicMs: record.monotonicMs,
            lastMonotonicMs: record.monotonicMs, maxInterDeltaMs: 0,
          };
          batches.set(key, batch);
        }
        batch.deltaCount++;
        batch.textLength += record.textLength;
        batch.maxInterDeltaMs = Math.max(batch.maxInterDeltaMs, record.monotonicMs - batch.lastMonotonicMs);
        batch.lastMonotonicMs = record.monotonicMs;
        if (batch.deltaCount >= MAX_BATCH_DELTAS) flush(key);
      } catch {
        // Malformed or stale renderer diagnostics must not affect the window.
      }
    });
    return () => pending;
  };
  attach.entryMode = (contents, initialPrimary) => {
    if (mode === "1") return mode;
    if (!initialPrimary || grantedContents) return undefined;
    grantedContents = contents;
    return mode;
  };
  attach.recordThreadRead = () => {
    if (!failed) append({ operation: "thread_read_count", threadReads: ++threadReads });
  };
  return attach;
}

module.exports = { createRendererOutputCapture };
