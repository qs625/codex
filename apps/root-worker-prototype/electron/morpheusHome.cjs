// Shared `$MORPHEUS_HOME` resolution. A non-empty (trimmed) override wins;
// otherwise fall back to `$HOME/.morpheus` (or the OS home directory).

const os = require("node:os");
const path = require("node:path");
const { trimmed } = require("./textNormalize.cjs");

function resolveMorpheusHome(env = process.env) {
  return trimmed(env.MORPHEUS_HOME) || path.join(
    trimmed(env.HOME) || os.homedir(),
    ".morpheus",
  );
}

module.exports = { resolveMorpheusHome };
