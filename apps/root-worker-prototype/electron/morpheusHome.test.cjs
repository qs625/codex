const test = require("node:test");
const assert = require("node:assert/strict");
const os = require("node:os");
const path = require("node:path");

const { resolveMorpheusHome } = require("./morpheusHome.cjs");

test("resolveMorpheusHome trims MORPHEUS_HOME and falls back to HOME", () => {
  assert.equal(
    resolveMorpheusHome({ MORPHEUS_HOME: "  /tmp/custom-home  ", HOME: "/Users/alice" }),
    "/tmp/custom-home",
  );
  assert.equal(
    resolveMorpheusHome({ MORPHEUS_HOME: "   ", HOME: "  /Users/alice  " }),
    path.join("/Users/alice", ".morpheus"),
  );
  assert.equal(
    resolveMorpheusHome({ MORPHEUS_HOME: "", HOME: "/Users/alice" }),
    path.join("/Users/alice", ".morpheus"),
  );
  assert.equal(
    resolveMorpheusHome({ HOME: "" }),
    path.join(os.homedir(), ".morpheus"),
  );
});
