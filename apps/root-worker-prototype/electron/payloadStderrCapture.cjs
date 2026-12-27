"use strict";

// Bounded, redacted on-disk diagnostics for the packaged payload.
//
// A packaged payload has no terminal: fd 1/2 point at /dev/null, so an
// app-server crash (Rust panic on stderr) would otherwise vanish and the only
// trace is Launcher's "payload exited unexpectedly: exit status: 1". This
// module captures owned-child stderr, Electron main's key console.error calls
// and payload lifecycle events into `$MORPHEUS_HOME`:
//   - logs/payload-stderr.log (+ .1): rotated at MAX_LOG_BYTES, 2 files max
//   - diagnostics/payload-lifecycle.jsonl (+ .1): append-only, 1 MiB cap
//
// Every write is asynchronous and bounded by a small in-memory queue; any
// filesystem failure disables the writer silently so diagnostics can never
// break or slow the app.

const fs = require("node:fs");
const path = require("node:path");

const MAX_LOG_BYTES = 8 * 1024 * 1024;
const MAX_LIFECYCLE_BYTES = 1024 * 1024;
const MAX_QUEUE_ENTRIES = 256;
/// One stderr chunk can be large; cap each recorded chunk so a single write
/// cannot blow the file budget or block the event loop.
const MAX_CHUNK_CHARS = 64 * 1024;

// Aligned with electron/acp/acpClient.cjs SECRET_PATTERNS (Bearer, named
// token/authorization fields, x-api-key, *_TOKEN / *_API_KEY / *_SECRET).
const SECRET_PATTERNS = [
  /Bearer\s+[A-Za-z0-9._~+/=-]+/gi,
  /("?(?:token|authorization|adminToken|accessToken|refreshToken)"?\s*[:=]\s*"?)[^"\s,}]+/gi,
  /("?x-api-key"?\s*[:=]\s*"?)[^"\s,}]+/gi,
  /(\b[A-Z][A-Z0-9_]*(?:TOKEN|API_KEY|SECRET)\s*[:=]\s*"?)[^"\s,}]+/g,
];

function redactSecrets(value, secrets = []) {
  let text = typeof value === "string" ? value : String(value ?? "");
  for (const secret of secrets) {
    if (typeof secret !== "string" || !secret) continue;
    text = text.split(secret).join("[REDACTED]");
  }
  for (const pattern of SECRET_PATTERNS) {
    text = text.replace(pattern, (match, prefix) =>
      prefix ? `${prefix}[REDACTED]` : "Bearer [REDACTED]",
    );
  }
  return text;
}

function timestampPrefix(now = Date.now) {
  const date = new Date(now());
  return Number.isNaN(date.getTime()) ? new Date().toISOString() : date.toISOString();
}

/// Line-buffered bounded file writer: rotates `file` -> `file.1` once the
/// next write would exceed `maxBytes`, keeping at most two files. Writes are
/// queued (bounded) and flushed asynchronously through fs.promises so a slow
/// disk never blocks the event loop; any error disables the writer silently.
function createBoundedLogWriter({
  file,
  maxBytes,
  maxQueue = MAX_QUEUE_ENTRIES,
  fsImpl = fs,
  now = Date.now,
} = {}) {
  const io = fsImpl.promises ?? fsImpl;
  let queue = [];
  let flushing = null;
  let disabled = false;
  let bytes = 0;
  let initialized = false;

  function reset() {
    disabled = true;
    queue = [];
  }

  async function initSize() {
    if (initialized) return;
    initialized = true;
    try {
      const stat = await io.stat(file);
      bytes = stat.size;
    } catch {
      bytes = 0;
    }
  }

  async function rotate() {
    try {
      await io.rename(file, `${file}.1`);
    } catch {
      // Missing source (first run) or an old file that cannot be replaced:
      // start the fresh file regardless; the old .1 is best-effort.
      try {
        await io.rm(`${file}.1`, { force: true });
      } catch {}
    }
    bytes = 0;
  }

  async function writeOne(entry) {
    await io.mkdir(path.dirname(file), { recursive: true });
    await initSize();
    const size = Buffer.byteLength(entry, "utf8");
    if (bytes > 0 && bytes + size > maxBytes) {
      await rotate();
    }
    await io.appendFile(file, entry, { encoding: "utf8", mode: 0o600 });
    bytes += size;
  }

  async function drain() {
    while (!disabled && queue.length > 0) {
      const entry = queue.shift();
      try {
        await writeOne(entry);
      } catch {
        reset();
        return;
      }
    }
  }

  function kick() {
    if (disabled || flushing) return;
    flushing = drain().finally(() => {
      flushing = null;
      if (!disabled && queue.length > 0) kick();
    });
  }

  function write(entry) {
    if (disabled || typeof entry !== "string" || !entry) return false;
    if (queue.length >= maxQueue) {
      // Queue is full (slow disk): drop the newest entry instead of growing
      // memory or stalling the caller.
      return false;
    }
    queue.push(entry);
    kick();
    return true;
  }

  async function flush() {
    // Test helper: wait until everything queued so far has been written.
    while (flushing) {
      await flushing;
    }
    if (!disabled && queue.length > 0) {
      kick();
      while (flushing) await flushing;
    }
  }

  return {
    write,
    flush,
    file,
    get disabled() {
      return disabled;
    },
    get pending() {
      return queue.length;
    },
    now,
  };
}

/// stderr capture for the app-server child (and other owned children).
function createPayloadStderrCapture({
  morpheusHome,
  fsImpl = fs,
  now = Date.now,
  maxBytes = MAX_LOG_BYTES,
  maxQueue = MAX_QUEUE_ENTRIES,
  secrets = [],
} = {}) {
  const file = path.join(morpheusHome, "logs", "payload-stderr.log");
  const writer = createBoundedLogWriter({
    file,
    maxBytes,
    maxQueue,
    fsImpl,
    now,
  });

  function stderr(chunk, { label = "app-server", pid = null } = {}) {
    let text;
    try {
      text = Buffer.isBuffer(chunk) ? chunk.toString("utf8") : String(chunk ?? "");
    } catch {
      return false;
    }
    if (!text) return false;
    const redacted = redactSecrets(text, secrets).slice(0, MAX_CHUNK_CHARS);
    const prefix = `[${timestampPrefix(now)}] [${label}${pid ? ` pid=${pid}` : ""}] `;
    // Split into lines so each line carries a timestamp; keep trailing newline
    // out (the writer appends one).
    const lines = redacted.replace(/\r\n/g, "\n").split("\n");
    if (lines.length > 0 && lines[lines.length - 1] === "") lines.pop();
    for (const line of lines) {
      writer.write(`${prefix}${line}\n`);
    }
    return true;
  }

  function main(message) {
    const redacted = redactSecrets(String(message ?? ""), secrets).slice(0, MAX_CHUNK_CHARS);
    return writer.write(
      `[${timestampPrefix(now)}] [electron-main pid=${process.pid}] ${redacted}\n`,
    );
  }

  return { stderr, main, flush: writer.flush, file, writer };
}

/// Append-only JSONL lifecycle diagnostics (`diagnostics/payload-lifecycle.jsonl`)
/// with a size cap: once the cap is reached the file is rotated to `.1` and a
/// fresh file starts (2 files max).
function createPayloadLifecycleLog({
  morpheusHome,
  fsImpl = fs,
  now = Date.now,
  maxBytes = MAX_LIFECYCLE_BYTES,
  maxQueue = MAX_QUEUE_ENTRIES,
} = {}) {
  const file = path.join(morpheusHome, "diagnostics", "payload-lifecycle.jsonl");
  const writer = createBoundedLogWriter({
    file,
    maxBytes,
    maxQueue,
    fsImpl,
    now,
  });

  function record(event, fields = {}) {
    const entry = {
      timestamp: new Date(now()).toISOString(),
      event,
      ...fields,
    };
    let line;
    try {
      line = `${JSON.stringify(entry)}\n`;
    } catch {
      return false;
    }
    return writer.write(line);
  }

  return { record, flush: writer.flush, file, writer };
}

/// Process-wide diagnostics instance: configured early by main.cjs (and by
/// mainEntryGuard before main loads) so every key Electron diagnostic lands in
/// the same bounded log.
let currentDiagnostics = null;

function createPayloadDiagnostics({ morpheusHome, ...options } = {}) {
  const stderr = createPayloadStderrCapture({ morpheusHome, ...options });
  const lifecycle = createPayloadLifecycleLog({ morpheusHome, ...options });
  return {
    morpheusHome,
    stderr: stderr.stderr,
    main: stderr.main,
    lifecycle: lifecycle.record,
    flush: async () => {
      await stderr.flush();
      await lifecycle.flush();
    },
    stderrFile: stderr.file,
    lifecycleFile: lifecycle.file,
  };
}

function configurePayloadDiagnostics(morpheusHome, options = {}) {
  currentDiagnostics = createPayloadDiagnostics({ morpheusHome, ...options });
  return currentDiagnostics;
}

function getPayloadDiagnostics(morpheusHome) {
  if (!currentDiagnostics && morpheusHome) {
    currentDiagnostics = createPayloadDiagnostics({ morpheusHome });
  }
  return currentDiagnostics;
}

/// Write one Electron main diagnostic line (redacted, bounded). Safe to call
/// before main configures the diagnostics: it resolves $MORPHEUS_HOME lazily.
function writeMainDiagnostic(...parts) {
  try {
    const diagnostics =
      currentDiagnostics ??
      configurePayloadDiagnostics(
        require("./morpheusHome.cjs").resolveMorpheusHome(process.env),
      );
    const text = parts
      .map((part) => {
        if (typeof part === "string") return part;
        try {
          return JSON.stringify(part);
        } catch {
          return String(part);
        }
      })
      .join(" ");
    diagnostics.main(text);
  } catch {
    // Diagnostics must never break the caller.
  }
}

function writePayloadLifecycle(event, fields = {}) {
  try {
    const diagnostics =
      currentDiagnostics ??
      configurePayloadDiagnostics(
        require("./morpheusHome.cjs").resolveMorpheusHome(process.env),
      );
    diagnostics.lifecycle(event, fields);
  } catch {
    // Diagnostics must never break the caller.
  }
}

module.exports = {
  MAX_LOG_BYTES,
  MAX_LIFECYCLE_BYTES,
  MAX_QUEUE_ENTRIES,
  MAX_CHUNK_CHARS,
  SECRET_PATTERNS,
  redactSecrets,
  createBoundedLogWriter,
  createPayloadStderrCapture,
  createPayloadLifecycleLog,
  createPayloadDiagnostics,
  configurePayloadDiagnostics,
  getPayloadDiagnostics,
  writeMainDiagnostic,
  writePayloadLifecycle,
};
