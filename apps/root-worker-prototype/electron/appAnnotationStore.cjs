const fs = require("node:fs/promises");
const path = require("node:path");
const { randomUUID } = require("node:crypto");

function createAppAnnotationStore(
  directory,
  {
    now = () => new Date(),
    fileSystem = fs,
    platform = process.platform,
  } = {},
) {
  const storePath = path.join(directory, "deliveries.json");
  let operation = Promise.resolve();

  function serialized(task) {
    const result = operation.then(task, task);
    operation = result.catch(() => {});
    return result;
  }

  async function read() {
    try {
      const value = JSON.parse(await fileSystem.readFile(storePath, "utf8"));
      assertSnapshot(value, "DELIVERY_STORE_INCOMPATIBLE");
      return value;
    } catch (error) {
      if (error?.code !== "ENOENT") {
        throw error;
      }
      return { version: 1, deliveries: [], completed: [] };
    }
  }

  async function write(value) {
    assertSnapshot(value, "INVALID_DELIVERY_SNAPSHOT");
    await fileSystem.mkdir(directory, { recursive: true });
    const temporaryPath = `${storePath}.${process.pid}.${randomUUID()}.tmp`;
    let file;
    try {
      file = await fileSystem.open(temporaryPath, "wx", 0o600);
      await file.writeFile(JSON.stringify(value, null, 2), "utf8");
      await file.sync();
      await file.close();
      file = null;
      await fileSystem.rename(temporaryPath, storePath);
      await syncDirectory(fileSystem, directory, platform);
    } catch (error) {
      await file?.close().catch(() => {});
      await fileSystem.rm(temporaryPath, { force: true }).catch(() => {});
      throw error;
    }
  }

  return {
    snapshot: () => serialized(read),
    prepare(record) {
      return serialized(async () => {
        const value = await read();
        if (
          value.completed.some(
            (candidate) => candidate.requestId === record.requestId,
          )
        ) {
          const error = new Error("Request id already completed");
          error.code = "REQUEST_ALREADY_COMPLETED";
          throw error;
        }
        const existing = value.deliveries.find(
          (candidate) => candidate.requestId === record.requestId,
        );
        if (existing) {
          if (!samePreparedRequest(existing, record)) {
            const error = new Error(
              "Request id is already bound to a different annotation payload",
            );
            error.code = "REQUEST_CONFLICT";
            throw error;
          }
          return { existing: true, record: existing };
        }
        if (value.deliveries.length >= 64) {
          const error = new Error("Pending annotation delivery capacity reached");
          error.code = "DELIVERY_CAPACITY_REACHED";
          throw error;
        }
        const timestamp = now().toISOString();
        const next = {
          version: 1,
          ...record,
          state: "prepared",
          createdAt: timestamp,
          updatedAt: timestamp,
          lastError: null,
        };
        assertDeliveryRecord(next);
        value.deliveries.push(next);
        await write(value);
        return { existing: false, record: next };
      });
    },
    update(requestId, state, patch = {}) {
      return serialized(async () => {
        const value = await read();
        const index = value.deliveries.findIndex(
          (candidate) => candidate.requestId === requestId,
        );
        if (index < 0) {
          const error = new Error("Delivery not found");
          error.code = "DELIVERY_NOT_FOUND";
          throw error;
        }
        const next = {
          ...value.deliveries[index],
          ...patch,
          state,
          updatedAt: now().toISOString(),
        };
        assertDeliveryRecord(next);
        value.deliveries[index] = next;
        await write(value);
        return value.deliveries[index];
      });
    },
    acknowledge(requestId, acknowledgement) {
      return serialized(async () => {
        if (
          !isAcknowledgement(acknowledgement) ||
          acknowledgement.requestId !== requestId
        ) {
          const error = new Error("Acknowledgement schema is invalid");
          error.code = "INVALID_ACKNOWLEDGEMENT";
          throw error;
        }
        const value = await read();
        const completed = value.completed.find(
          (candidate) => candidate.requestId === requestId,
        );
        if (completed) {
          if (JSON.stringify(completed) !== JSON.stringify(acknowledgement)) {
            const error = new Error(
              "Request id is already bound to another acknowledgement",
            );
            error.code = "REQUEST_CONFLICT";
            throw error;
          }
          return;
        }
        if (
          !value.deliveries.some(
            (candidate) => candidate.requestId === requestId,
          )
        ) {
          const error = new Error("Delivery not found");
          error.code = "DELIVERY_NOT_FOUND";
          throw error;
        }
        value.deliveries = value.deliveries.filter(
          (candidate) => candidate.requestId !== requestId,
        );
        value.completed = [
          ...value.completed.filter(
            (candidate) => candidate.requestId !== requestId,
          ),
          acknowledgement,
        ].slice(-32);
        await write(value);
      });
    },
    destroy(requestId) {
      return serialized(async () => {
        const value = await read();
        const previousLength = value.deliveries.length;
        value.deliveries = value.deliveries.filter(
          (candidate) => candidate.requestId !== requestId,
        );
        if (value.deliveries.length !== previousLength) {
          await write(value);
        }
        return { destroyed: value.deliveries.length !== previousLength };
      });
    },
  };
}

function isDeliveryRecord(value) {
  return Boolean(
    value &&
      hasExactKeys(value, [
        "version",
        "requestId",
        "destinationPath",
        "selfThreadId",
        "payload",
        "state",
        "createdAt",
        "updatedAt",
        "lastError",
      ]) &&
      value.version === 1 &&
      boundedNonEmpty(value.requestId, 128) &&
      value.destinationPath === "/self" &&
      boundedNonEmpty(value.selfThreadId, 128) &&
      value.payload &&
      hasExactKeys(value.payload, ["prompt", "annotations"]) &&
      boundedNonEmpty(value.payload.prompt, 24_000) &&
      Array.isArray(value.payload.annotations) &&
      value.payload.annotations.length >= 1 &&
      value.payload.annotations.length <= 20 &&
      value.payload.annotations.every(isAnnotation) &&
      new Set(value.payload.annotations.map((annotation) => annotation.id)).size ===
        value.payload.annotations.length &&
      ["prepared", "dispatching", "delivery_uncertain", "confirmed_unsubmitted"].includes(
        value.state,
      ) &&
      isIsoTimestamp(value.createdAt) &&
      isIsoTimestamp(value.updatedAt) &&
      (value.lastError === null || boundedNonEmpty(value.lastError, 2_000)),
  );
}

function isAnnotation(value) {
  return Boolean(
    value &&
      hasExactKeys(value, [
        "id",
        "surface",
        "region",
        "tag",
        "role",
        "label",
        "textExcerpt",
        "ancestryHints",
        "comment",
      ]) &&
      boundedNonEmpty(value.id, 128) &&
      value.surface === "morpheus_app" &&
      boundedNonEmpty(value.region, 100) &&
      boundedNonEmpty(value.tag, 64) &&
      boundedNonEmpty(value.comment, 1_200) &&
      (value.role === null ||
        boundedNonEmpty(value.role, 100)) &&
      (value.label === null ||
        boundedNonEmpty(value.label, 256)) &&
      (value.textExcerpt === null ||
        boundedNonEmpty(value.textExcerpt, 512)) &&
      Array.isArray(value.ancestryHints) &&
      value.ancestryHints.length <= 5 &&
      value.ancestryHints.every(
        (hint) => boundedNonEmpty(hint, 160),
      ),
  );
}

function isAcknowledgement(value) {
  return Boolean(
    value &&
      hasExactKeys(value, [
        "type",
        "requestId",
        "destinationPath",
        "threadId",
        "ackId",
        "annotationCount",
        "acknowledgedAt",
      ]) &&
      value.type === "SEND_ACKNOWLEDGED" &&
      boundedNonEmpty(value.requestId, 128) &&
      value.destinationPath === "/self" &&
      boundedNonEmpty(value.threadId, 128) &&
      boundedNonEmpty(value.ackId, 128) &&
      Number.isSafeInteger(value.annotationCount) &&
      value.annotationCount > 0 &&
      value.annotationCount <= 20 &&
      isIsoTimestamp(value.acknowledgedAt),
  );
}

function assertDeliveryRecord(record) {
  if (!isDeliveryRecord(record)) {
    const error = new Error("Delivery record schema is invalid");
    error.code = "INVALID_DELIVERY_RECORD";
    throw error;
  }
}

function hasUniqueRequestIds(snapshot) {
  const ids = [
    ...snapshot.deliveries.map((record) => record.requestId),
    ...snapshot.completed.map((record) => record.requestId),
  ];
  return new Set(ids).size === ids.length;
}

function assertSnapshot(snapshot, code) {
  if (
    !snapshot ||
    !hasExactKeys(snapshot, ["version", "deliveries", "completed"]) ||
    snapshot.version !== 1 ||
    !Array.isArray(snapshot.deliveries) ||
    !Array.isArray(snapshot.completed) ||
    snapshot.deliveries.length > 64 ||
    snapshot.completed.length > 32 ||
    !snapshot.deliveries.every(isDeliveryRecord) ||
    !snapshot.completed.every(isAcknowledgement) ||
    !hasUniqueRequestIds(snapshot)
  ) {
    const error = new Error("App annotation store schema is invalid");
    error.code = code;
    throw error;
  }
}

function boundedNonEmpty(value, maxBytes) {
  return (
    typeof value === "string" &&
    value.trim().length > 0 &&
    Buffer.byteLength(value, "utf8") <= maxBytes
  );
}

function hasExactKeys(value, expected) {
  if (!value || typeof value !== "object" || Array.isArray(value)) {
    return false;
  }
  const keys = Object.keys(value).sort();
  const sortedExpected = [...expected].sort();
  return (
    keys.length === sortedExpected.length &&
    keys.every((key, index) => key === sortedExpected[index])
  );
}

function isIsoTimestamp(value) {
  if (typeof value !== "string") {
    return false;
  }
  const timestamp = Date.parse(value);
  return Number.isFinite(timestamp) && new Date(timestamp).toISOString() === value;
}

function samePreparedRequest(existing, candidate) {
  return (
    existing.destinationPath === candidate.destinationPath &&
    existing.selfThreadId === candidate.selfThreadId &&
    JSON.stringify(existing.payload) === JSON.stringify(candidate.payload)
  );
}

async function syncDirectory(fileSystem, directory, platform) {
  if (platform === "win32") {
    return;
  }
  let handle;
  try {
    handle = await fileSystem.open(directory, "r");
    await handle.sync();
  } catch (error) {
    if (!["EINVAL", "EISDIR", "ENOTSUP"].includes(error?.code)) {
      throw error;
    }
  } finally {
    await handle?.close().catch(() => {});
  }
}

module.exports = { createAppAnnotationStore };
