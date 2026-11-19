"use strict";

const fs = require("node:fs/promises");
const { constants } = require("node:fs");
const path = require("node:path");
const { randomUUID } = require("node:crypto");

const PREFIX = "[morpheus] stream-output ";
const CLIENT_PREFIX = "[morpheus] client-layout ";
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
  try {
    const handle = await io.open(path.join(directory, "renderer-output-trace.flag"),
      constants.O_RDONLY | (constants.O_NONBLOCK ?? 0) | (constants.O_NOFOLLOW ?? 0));
    try {
      const stat = await handle.stat();
      if (!stat.isFile() || stat.size !== 1) return null;
      const flag = Buffer.alloc(2);
      const { bytesRead } = await handle.read(flag, 0, flag.length, 0);
      if (bytesRead !== 1 || flag[0] !== 49) return null;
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
    if (records >= LIMIT_RECORDS - 1 || bytes + Buffer.byteLength(line) > LIMIT_BYTES - truncationBytes) {
      failed = true;
      batches.clear();
      enqueue(truncationLine, true);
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
      if (failed || records >= LIMIT_RECORDS || typeof details.message !== "string" ||
        details.message.length > 512) return;
      const prefix = details.message.startsWith(PREFIX) ? PREFIX :
        details.message.startsWith(CLIENT_PREFIX) ? CLIENT_PREFIX : null;
      if (!prefix) return;
      try {
        if (!details.frame || details.frame !== contents.mainFrame) return;
        const url = new URL(details.frame.url);
        if (url.searchParams.get("rendererOutputTrace") !== "1") return;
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
  attach.recordThreadRead = () => {
    if (!failed) append({ operation: "thread_read_count", threadReads: ++threadReads });
  };
  return attach;
}

module.exports = { createRendererOutputCapture };
