const test = require("node:test");
const assert = require("node:assert/strict");
const fs = require("node:fs/promises");
const os = require("node:os");
const path = require("node:path");

const {
  writePayloadFailureEvidence,
} = require("./runtimeLaunchState.cjs");

test("main-entry failure evidence is written atomically for Launcher", async () => {
  const directory = await fs.mkdtemp(
    path.join(os.tmpdir(), "runtime-failure-evidence-"),
  );
  const evidencePath = path.join(directory, "failure.json");
  try {
    const evidence = await writePayloadFailureEvidence({
      evidencePath,
      fs,
      releaseId: "sha256:release",
      payloadPid: 42,
      reason: "main entry failed",
      now: () => Date.parse("2026-11-06T00:00:00Z"),
      createId: () => "evidence-id",
    });

    assert.deepEqual(evidence, {
      activationId: "payload-42-1793923200000-evidence-id",
      releaseId: "sha256:release",
      occurredAt: "2026-11-06T00:00:00.000Z",
      code: "payload_reported_error",
      message: "main entry failed",
      details: {
        payloadPid: "42",
        source: "payload",
      },
    });
    assert.deepEqual(
      JSON.parse(await fs.readFile(evidencePath, "utf8")),
      evidence,
    );
    assert.equal((await fs.stat(evidencePath)).mode & 0o777, 0o600);
  } finally {
    await fs.rm(directory, { recursive: true, force: true });
  }
});

test("main-entry evidence is skipped without Launcher identity", async () => {
  assert.equal(
    await writePayloadFailureEvidence({
      evidencePath: null,
      fs,
      releaseId: "sha256:release",
      reason: "failed",
    }),
    null,
  );
});
