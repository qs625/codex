const test = require("node:test");
const assert = require("node:assert/strict");

const {
  RESTART_RECOVERY_PROMPTS,
} = require("./restartRecoveryPrompts.cjs");

test("startup fanout uses one ordinary recovery input", () => {
  assert.match(
    RESTART_RECOVERY_PROMPTS.projectRootFanout,
    /Morpheus 客户端已完成重启/,
  );
});
