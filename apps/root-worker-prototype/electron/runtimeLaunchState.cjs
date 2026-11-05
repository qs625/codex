const path = require("node:path");
const { randomUUID } = require("node:crypto");

async function writePayloadFailureEvidence({
  evidencePath = process.env.RUNTIME_CAPSULE_FAILURE_EVIDENCE_PATH,
  fs,
  releaseId = process.env.RUNTIME_CAPSULE_RELEASE_ID,
  payloadPid = process.pid,
  reason,
  now = Date.now,
  createId = randomUUID,
}) {
  const resolvedEvidencePath = normalizeString(evidencePath);
  const resolvedReleaseId = normalizeString(releaseId);
  const resolvedReason = normalizeString(reason);
  if (!resolvedEvidencePath || !resolvedReleaseId || !resolvedReason) {
    return null;
  }
  const timestamp = now();
  if (!Number.isFinite(timestamp) || timestamp < 0) {
    throw new Error("Payload failure evidence requires a valid timestamp");
  }
  const evidence = {
    activationId: `payload-${payloadPid}-${Math.trunc(timestamp)}-${createId()}`,
    releaseId: resolvedReleaseId,
    occurredAt: new Date(timestamp).toISOString(),
    code: "payload_reported_error",
    message: resolvedReason,
    details: {
      payloadPid: String(payloadPid),
      source: "payload",
    },
  };
  const parentDirectory = path.dirname(resolvedEvidencePath);
  const temporaryPath = path.join(
    parentDirectory,
    `.${path.basename(resolvedEvidencePath)}.${createId()}.tmp`,
  );
  await fs.mkdir(parentDirectory, { recursive: true });
  try {
    await fs.writeFile(temporaryPath, `${JSON.stringify(evidence)}\n`, {
      encoding: "utf8",
      mode: 0o600,
    });
    await fs.rename(temporaryPath, resolvedEvidencePath);
  } catch (error) {
    await fs.rm(temporaryPath, { force: true }).catch(() => {});
    throw error;
  }
  return evidence;
}

function normalizeString(value) {
  return typeof value === "string" && value.trim() ? value.trim() : null;
}

module.exports = {
  writePayloadFailureEvidence,
};
