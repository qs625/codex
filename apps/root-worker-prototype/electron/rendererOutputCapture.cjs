"use strict";

const fs = require("node:fs/promises");
const { constants } = require("node:fs");
const path = require("node:path");
const { randomUUID } = require("node:crypto");

const PREFIX = "[morpheus] stream-output ";
const LIMIT_RECORDS = 256;
const LIMIT_BYTES = 40 * 1024;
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
  return (contents, entryUrl) => {
    contents.on("console-message", (details) => {
      if (failed || records >= LIMIT_RECORDS || typeof details.message !== "string" ||
        details.message.length > 512 || !details.message.startsWith(PREFIX)) return;
      try {
        if (!details.frame || details.frame !== contents.mainFrame) return;
        const url = new URL(details.frame.url);
        if (url.searchParams.get("rendererOutputTrace") !== "1") return;
        url.search = "";
        url.hash = "";
        if (url.href !== entryUrl) return;
        const value = JSON.parse(details.message.slice(PREFIX.length));
        if (!value || Object.keys(value).length !== 5 || value.operation !== "stream_output" ||
          !boundaries.has(value.boundary) || typeof value.itemId !== "string" ||
          !/^[A-Za-z0-9_-]{1,128}$/.test(value.itemId) ||
          !Number.isSafeInteger(value.textLength) || value.textLength < 0 ||
          value.textLength > 0x1fffffe8 ||
          !Number.isFinite(value.monotonicMs) || value.monotonicMs < 0 ||
          value.monotonicMs > Number.MAX_SAFE_INTEGER) return;
        const line = JSON.stringify({
          webContentsId: contents.id,
          operation: value.operation,
          boundary: value.boundary,
          itemId: value.itemId,
          textLength: value.textLength,
          monotonicMs: value.monotonicMs,
        }) + "\n";
        const size = Buffer.byteLength(line);
        if (bytes + size > LIMIT_BYTES) {
          failed = true;
          pending = pending.then(() => writer?.close()).catch(() => {});
          return;
        }
        const first = records++ === 0;
        bytes += size;
        const capped = records === LIMIT_RECORDS;
        pending = pending.then(async () => {
          if (writeFailed) return;
          if (first) writer = await io.open(file, "ax", 0o600);
          await writer.writeFile(line);
          if (capped) await writer.close();
        }).catch(async () => {
          failed = true;
          writeFailed = true;
          await writer?.close().catch(() => {});
        });
      } catch {
        // Malformed or stale renderer diagnostics must not affect the window.
      }
    });
    return () => pending;
  };
}

module.exports = { createRendererOutputCapture };
