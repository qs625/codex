const path = require("node:path");
const { createHash, randomUUID } = require("node:crypto");

const STORE_VERSION = 1;
const MAX_PENDING_DELIVERIES = 20;
const MAX_COMPLETED_SUMMARIES = 20;
const MAX_PAYLOAD_BYTES = 1024 * 1024;
const MAX_SCREENSHOT_BYTES = 25 * 1024 * 1024;
const MAX_REFERENCED_SCREENSHOT_BYTES = 100 * 1024 * 1024;
const DELIVERY_STATES = new Set([
  "prepared",
  "dispatching",
  "delivery_uncertain",
  "confirmed_unsubmitted",
]);

function createAppAnnotationDeliveryStore(
  rootPath,
  {
    fs,
    now = () => new Date(),
    createId = randomUUID,
    maxScreenshotBytes = MAX_SCREENSHOT_BYTES,
    maxReferencedScreenshotBytes = MAX_REFERENCED_SCREENSHOT_BYTES,
  } = {},
) {
  if (!fs) {
    throw new TypeError("App annotation delivery store requires a filesystem");
  }
  const statePath = path.join(rootPath, "deliveries.json");
  const blobPath = path.join(rootPath, "blobs");
  let updateQueue = Promise.resolve();

  const transact = (mutate) => {
    const operation = updateQueue.then(async () => {
      await ensurePrivateDirectory(rootPath, fs);
      await ensurePrivateDirectory(blobPath, fs);
      const state = await readState(statePath, fs);
      const result = await mutate(state);
      await atomicWriteJson(statePath, state, fs, createId);
      const cleanupErrors = await cleanupUnreferencedBlobs(
        blobPath,
        state.deliveries,
        fs,
      );
      return { ...result, cleanupErrors };
    });
    updateQueue = operation.catch(() => {});
    return operation;
  };

  return {
    async prepare(input, screenshotBytes) {
      const normalized = normalizePreparedDelivery(input);
      const bytes = normalizeScreenshotBytes(screenshotBytes);
      if (bytes.length > maxScreenshotBytes) {
        throw storeError(
          "SCREENSHOT_TOO_LARGE",
          `Annotation screenshot exceeds ${maxScreenshotBytes} bytes.`,
        );
      }
      const payloadBytes = Buffer.byteLength(
        JSON.stringify(normalized.payload),
        "utf8",
      );
      if (payloadBytes > MAX_PAYLOAD_BYTES) {
        throw storeError(
          "PAYLOAD_TOO_LARGE",
          `Pending annotation payload exceeds ${MAX_PAYLOAD_BYTES} bytes.`,
        );
      }
      const screenshot = {
        sha256: createHash("sha256").update(bytes).digest("hex"),
        mimeType: "image/png",
        size: bytes.length,
      };
      return transact(async (state) => {
          const existing = state.deliveries.find(
            (record) => record.requestId === normalized.requestId,
          );
          if (existing) {
            if (
              stablePayload(existing.payload) !== stablePayload(normalized.payload) ||
              existing.screenshot.sha256 !== screenshot.sha256
            ) {
              throw storeError(
                "REQUEST_CONFLICT",
                "The annotation request id is already bound to different content.",
              );
            }
            return { record: clone(existing) };
          }
          if (state.deliveries.length >= MAX_PENDING_DELIVERIES) {
            throw storeError(
              "PENDING_CAPACITY_REACHED",
              `At most ${MAX_PENDING_DELIVERIES} unresolved annotation deliveries are retained.`,
            );
          }
          const referencedBytes = referencedScreenshotBytes(
            state.deliveries,
            screenshot,
          );
          if (referencedBytes > maxReferencedScreenshotBytes) {
            throw storeError(
              "SCREENSHOT_CAPACITY_REACHED",
              `Retained annotation screenshots exceed ${maxReferencedScreenshotBytes} bytes.`,
            );
          }
          await writeBlobIfAbsent(
            blobPath,
            screenshot.sha256,
            bytes,
            fs,
            createId,
          );
          const timestamp = now().toISOString();
          const record = {
            version: STORE_VERSION,
            requestId: normalized.requestId,
            destinationPath: "/self",
            selfThreadId: normalized.selfThreadId,
            payload: normalized.payload,
            screenshot,
            state: "prepared",
            createdAt: timestamp,
            updatedAt: timestamp,
            lastError: null,
          };
          state.deliveries.push(record);
          return { record: clone(record) };
      });
    },

    update(requestId, nextState, fields = {}) {
      if (!DELIVERY_STATES.has(nextState)) {
        return Promise.reject(
          storeError("INVALID_DELIVERY_STATE", "Invalid annotation delivery state."),
        );
      }
      return transact((state) => {
        const record = requireDelivery(state, requestId);
        assertTransition(record.state, nextState);
        record.state = nextState;
        record.updatedAt = now().toISOString();
        if (Object.prototype.hasOwnProperty.call(fields, "selfThreadId")) {
          record.selfThreadId = normalizeOptionalString(fields.selfThreadId, 256);
        }
        if (Object.prototype.hasOwnProperty.call(fields, "lastError")) {
          record.lastError = normalizeOptionalString(fields.lastError, 2_000);
        }
        return { record: clone(record) };
      });
    },

    acknowledge(requestId, acknowledgement) {
      const normalizedAck = normalizeAcknowledgement(requestId, acknowledgement);
      return transact((state) => {
        const index = state.deliveries.findIndex(
          (record) => record.requestId === requestId,
        );
        if (index >= 0) {
          state.deliveries.splice(index, 1);
        }
        const existingIndex = state.completed.findIndex(
          (record) => record.requestId === requestId,
        );
        if (existingIndex >= 0) {
          state.completed.splice(existingIndex, 1);
        }
        state.completed.push(normalizedAck);
        while (state.completed.length > MAX_COMPLETED_SUMMARIES) {
          state.completed.shift();
        }
        return { acknowledgement: clone(normalizedAck) };
      });
    },

    destroy(requestId) {
      return transact((state) => {
        const index = state.deliveries.findIndex(
          (record) => record.requestId === requestId,
        );
        if (index < 0) {
          return { destroyed: false };
        }
        state.deliveries.splice(index, 1);
        return { destroyed: true };
      });
    },

    async snapshot() {
      const operation = updateQueue.then(async () => {
        await ensurePrivateDirectory(rootPath, fs);
        await ensurePrivateDirectory(blobPath, fs);
        const state = await readState(statePath, fs);
        const cleanupErrors = await cleanupUnreferencedBlobs(
          blobPath,
          state.deliveries,
          fs,
        );
        return {
          deliveries: clone(state.deliveries),
          completed: clone(state.completed),
          cleanupErrors,
        };
      });
      updateQueue = operation.then(
        () => undefined,
        () => undefined,
      );
      return operation;
    },
  };
}

function normalizePreparedDelivery(input) {
  const requestId = normalizeRequiredString(input?.requestId, 128, "request id");
  if (input?.destinationPath !== "/self") {
    throw storeError(
      "INVALID_DESTINATION",
      "Pending annotation delivery must target exact /self.",
    );
  }
  if (!input?.payload || typeof input.payload !== "object") {
    throw storeError("INVALID_PAYLOAD", "Pending annotation payload is required.");
  }
  if (!isStoredPayload(input.payload)) {
    throw storeError(
      "INVALID_PAYLOAD",
      "Pending annotation payload does not match the durable v1 schema.",
    );
  }
  return {
    requestId,
    selfThreadId: normalizeOptionalString(input.selfThreadId, 256),
    payload: clone(input.payload),
  };
}

function normalizeScreenshotBytes(value) {
  const bytes = Buffer.isBuffer(value) ? value : Buffer.from(value ?? []);
  if (bytes.length === 0) {
    throw storeError(
      "SCREENSHOT_UNAVAILABLE",
      "Window screenshot evidence is required before dispatch.",
    );
  }
  return bytes;
}

function normalizeAcknowledgement(requestId, value) {
  const normalizedRequestId = normalizeRequiredString(
    requestId,
    128,
    "request id",
  );
  if (
    value?.type !== "SEND_ACKNOWLEDGED" ||
    value?.requestId !== normalizedRequestId ||
    value?.destinationPath !== "/self" ||
    !Number.isSafeInteger(value.selectionCount) ||
    value.selectionCount < 1 ||
    value.selectionCount > 20
  ) {
    throw storeError(
      "INVALID_ACKNOWLEDGEMENT",
      "A typed /self acknowledgement is required.",
    );
  }
  return {
    type: "SEND_ACKNOWLEDGED",
    requestId: normalizedRequestId,
    destinationPath: "/self",
    threadId: normalizeRequiredString(value.threadId, 256, "thread id"),
    ackId: normalizeRequiredString(value.ackId, 256, "ack id"),
    selectionCount: value.selectionCount,
    acknowledgedAt: normalizeRequiredString(
      value.acknowledgedAt,
      128,
      "acknowledged time",
    ),
  };
}

function normalizeRequiredString(value, maxLength, label) {
  const normalized = typeof value === "string" ? value.trim() : "";
  if (!normalized || Buffer.byteLength(normalized, "utf8") > maxLength) {
    throw storeError("INVALID_RECORD", `Invalid ${label}.`);
  }
  return normalized;
}

function normalizeOptionalString(value, maxLength) {
  if (value == null) {
    return null;
  }
  return normalizeRequiredString(value, maxLength, "record field");
}

function assertTransition(current, next) {
  const allowed = {
    prepared: new Set(["prepared", "dispatching", "confirmed_unsubmitted"]),
    dispatching: new Set(["dispatching", "delivery_uncertain"]),
    delivery_uncertain: new Set(["delivery_uncertain"]),
    confirmed_unsubmitted: new Set([
      "confirmed_unsubmitted",
      "prepared",
      "dispatching",
    ]),
  };
  if (!allowed[current]?.has(next)) {
    throw storeError(
      "INVALID_DELIVERY_TRANSITION",
      `Cannot move annotation delivery from ${current} to ${next}.`,
    );
  }
}

function requireDelivery(state, requestId) {
  const record = state.deliveries.find(
    (candidate) => candidate.requestId === requestId,
  );
  if (!record) {
    throw storeError(
      "DELIVERY_NOT_FOUND",
      "Pending annotation delivery was not found.",
    );
  }
  return record;
}

async function readState(statePath, fs) {
  try {
    const parsed = JSON.parse(await fs.readFile(statePath, "utf8"));
    return normalizeState(parsed);
  } catch (error) {
    if (error?.code === "ENOENT") {
      return emptyState();
    }
    throw error;
  }
}

function normalizeState(value) {
  if (
    value?.version !== STORE_VERSION ||
    !Array.isArray(value.deliveries) ||
    !Array.isArray(value.completed) ||
    value.deliveries.length > MAX_PENDING_DELIVERIES ||
    value.completed.length > MAX_COMPLETED_SUMMARIES ||
    value.deliveries.some((record) => !isStoredDelivery(record)) ||
    value.completed.some((record) => !isStoredAcknowledgement(record)) ||
    hasDuplicateRequestIds(value.deliveries) ||
    hasDuplicateRequestIds(value.completed) ||
    hasDuplicateRequestIds([...value.deliveries, ...value.completed]) ||
    hasInconsistentScreenshotSizes(value.deliveries) ||
    referencedScreenshotBytes(value.deliveries) >
      MAX_REFERENCED_SCREENSHOT_BYTES
  ) {
    throw storeError(
      "DELIVERY_STORE_CORRUPT",
      "The annotation delivery store contains an unknown or invalid record.",
    );
  }
  const deliveries = value.deliveries.map(clone);
  const completed = value.completed.slice(-MAX_COMPLETED_SUMMARIES).map(clone);
  return { version: STORE_VERSION, deliveries, completed };
}

function isStoredDelivery(value) {
  return (
    value?.version === STORE_VERSION &&
    isBoundedNonEmptyString(value.requestId, 128) &&
    value.destinationPath === "/self" &&
    DELIVERY_STATES.has(value.state) &&
    (value.selfThreadId === null ||
      isBoundedNonEmptyString(value.selfThreadId, 256)) &&
    isStoredPayload(value.payload) &&
    /^[a-f0-9]{64}$/.test(value.screenshot?.sha256 ?? "") &&
    value.screenshot?.mimeType === "image/png" &&
    Number.isSafeInteger(value.screenshot?.size) &&
    value.screenshot.size > 0 &&
    value.screenshot.size <= MAX_SCREENSHOT_BYTES &&
    isIsoTimestamp(value.createdAt) &&
    isIsoTimestamp(value.updatedAt) &&
    (value.lastError === null ||
      isBoundedNonEmptyString(value.lastError, 2_000))
  );
}

function emptyState() {
  return { version: STORE_VERSION, deliveries: [], completed: [] };
}

function isStoredAcknowledgement(value) {
  return (
    value?.type === "SEND_ACKNOWLEDGED" &&
    isBoundedNonEmptyString(value.requestId, 128) &&
    value.destinationPath === "/self" &&
    isBoundedNonEmptyString(value.threadId, 256) &&
    isBoundedNonEmptyString(value.ackId, 256) &&
    Number.isSafeInteger(value.selectionCount) &&
    value.selectionCount >= 1 &&
    value.selectionCount <= 20 &&
    isIsoTimestamp(value.acknowledgedAt)
  );
}

function isStoredPayload(value) {
  return (
    value &&
    typeof value === "object" &&
    isBoundedNonEmptyString(value.prompt, MAX_PAYLOAD_BYTES) &&
    Array.isArray(value.selections) &&
    value.selections.length >= 1 &&
    value.selections.length <= 20 &&
    value.selections.every(isStoredSelection)
  );
}

function isStoredSelection(value) {
  return (
    value &&
    typeof value === "object" &&
    isBoundedNonEmptyString(value.id, 256) &&
    isBoundedNonEmptyString(value.comment, 1_200) &&
    isNormalizedRect(value.rect)
  );
}

function isNormalizedRect(value) {
  return (
    value &&
    ["x", "y", "width", "height"].every(
      (key) => Number.isFinite(value[key]) && value[key] >= 0 && value[key] <= 1,
    ) &&
    value.width > 0 &&
    value.height > 0 &&
    value.x + value.width <= 1.000001 &&
    value.y + value.height <= 1.000001
  );
}

function isBoundedNonEmptyString(value, maxBytes) {
  return (
    typeof value === "string" &&
    Boolean(value.trim()) &&
    Buffer.byteLength(value, "utf8") <= maxBytes
  );
}

function isIsoTimestamp(value) {
  return (
    typeof value === "string" &&
    Number.isFinite(Date.parse(value)) &&
    new Date(value).toISOString() === value
  );
}

function referencedScreenshotBytes(deliveries, candidate) {
  const screenshots = new Map(
    deliveries.map((record) => [
      record.screenshot.sha256,
      record.screenshot.size,
    ]),
  );
  if (candidate) {
    screenshots.set(candidate.sha256, candidate.size);
  }
  return [...screenshots.values()].reduce((total, size) => total + size, 0);
}

function hasDuplicateRequestIds(records) {
  return new Set(records.map((record) => record.requestId)).size !== records.length;
}

function hasInconsistentScreenshotSizes(records) {
  const sizes = new Map();
  for (const record of records) {
    const previous = sizes.get(record.screenshot.sha256);
    if (previous !== undefined && previous !== record.screenshot.size) {
      return true;
    }
    sizes.set(record.screenshot.sha256, record.screenshot.size);
  }
  return false;
}

async function writeBlobIfAbsent(blobPath, hash, bytes, fs, createId) {
  await ensurePrivateDirectory(blobPath, fs);
  const targetPath = path.join(blobPath, `${hash}.png`);
  try {
    await fs.access(targetPath);
    return;
  } catch (error) {
    if (error?.code !== "ENOENT") {
      throw error;
    }
  }
  const temporaryPath = path.join(blobPath, `.${hash}.${createId()}.tmp`);
  let handle;
  try {
    handle = await fs.open(temporaryPath, "wx", 0o600);
    await handle.writeFile(bytes);
    await handle.sync();
    await handle.close();
    handle = null;
    await fs.rename(temporaryPath, targetPath);
    await fs.chmod(targetPath, 0o600);
    await syncDirectoryBestEffort(blobPath, fs);
  } catch (error) {
    await handle?.close().catch(() => {});
    await fs.unlink(temporaryPath).catch(() => {});
    throw error;
  }
}

async function atomicWriteJson(filePath, state, fs, createId) {
  const directory = path.dirname(filePath);
  const temporaryPath = path.join(
    directory,
    `.${path.basename(filePath)}.${createId()}.tmp`,
  );
  let handle;
  try {
    handle = await fs.open(temporaryPath, "wx", 0o600);
    await handle.writeFile(`${JSON.stringify(state, null, 2)}\n`, "utf8");
    await handle.sync();
    await handle.close();
    handle = null;
    await fs.rename(temporaryPath, filePath);
    await fs.chmod(filePath, 0o600);
    await syncDirectoryBestEffort(directory, fs);
  } catch (error) {
    await handle?.close().catch(() => {});
    await fs.unlink(temporaryPath).catch(() => {});
    throw error;
  }
}

async function ensurePrivateDirectory(directory, fs) {
  await fs.mkdir(directory, { recursive: true, mode: 0o700 });
  await fs.chmod(directory, 0o700);
}

async function cleanupUnreferencedBlobs(blobPath, deliveries, fs) {
  const referenced = new Set(
    deliveries.map((record) => `${record.screenshot.sha256}.png`),
  );
  const cleanupErrors = [];
  let entries;
  try {
    entries = await fs.readdir(blobPath, { withFileTypes: true });
  } catch (error) {
    if (error?.code === "ENOENT") {
      return cleanupErrors;
    }
    throw error;
  }
  for (const entry of entries) {
    if (
      !entry.isFile() ||
      (referenced.has(entry.name) && !entry.name.startsWith("."))
    ) {
      continue;
    }
    try {
      await fs.unlink(path.join(blobPath, entry.name));
    } catch (error) {
      cleanupErrors.push({
        path: entry.name,
        message: error instanceof Error ? error.message : String(error),
      });
    }
  }
  if (cleanupErrors.length === 0) {
    await syncDirectoryBestEffort(blobPath, fs);
  }
  return cleanupErrors;
}

async function syncDirectoryBestEffort(directory, fs) {
  let handle;
  try {
    handle = await fs.open(directory, "r");
    await handle.sync();
  } catch {
    // Directory fsync is not supported on every platform.
  } finally {
    await handle?.close().catch(() => {});
  }
}

function stablePayload(value) {
  return JSON.stringify(value);
}

function clone(value) {
  return structuredClone(value);
}

function storeError(code, message) {
  const error = new Error(message);
  error.code = code;
  return error;
}

module.exports = {
  MAX_COMPLETED_SUMMARIES,
  MAX_PAYLOAD_BYTES,
  MAX_PENDING_DELIVERIES,
  MAX_REFERENCED_SCREENSHOT_BYTES,
  MAX_SCREENSHOT_BYTES,
  createAppAnnotationDeliveryStore,
};
