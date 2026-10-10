"use strict";

const path = require("node:path");

const COMPUTER_USE_HELPER_APP_NAME = "Root Worker Computer Use";
const COMPUTER_USE_HELPER_BUNDLE_IDENTIFIER =
  "com.openai.root-worker-prototype.computer-use.dev";
const COMPUTER_USE_HELPER_IDENTIFIER_REQUIREMENT = `=identifier "${COMPUTER_USE_HELPER_BUNDLE_IDENTIFIER}"`;
const COMPUTER_USE_HELPER_RESOURCE_DIR_NAME = "computer-use-helper";
const COMPUTER_USE_HELPER_APP_RELATIVE_PATH = path.join(
  COMPUTER_USE_HELPER_RESOURCE_DIR_NAME,
  `${COMPUTER_USE_HELPER_APP_NAME}.app`,
);

function verifyComputerUseHelperBundle({
  appPath,
  cwd = path.dirname(appPath),
  runCommand,
}) {
  runCommand(
    "codesign",
    [
      "--verify",
      "--deep",
      "--strict",
      "--test-requirement",
      COMPUTER_USE_HELPER_IDENTIFIER_REQUIREMENT,
      appPath,
    ],
    { cwd },
  );
}

function signComputerUseHelperBundle({
  appPath,
  cwd = path.dirname(appPath),
  runCommand,
}) {
  runCommand(
    "codesign",
    [
      "--force",
      "--sign",
      "-",
      "--identifier",
      COMPUTER_USE_HELPER_BUNDLE_IDENTIFIER,
      appPath,
    ],
    { cwd },
  );
  verifyComputerUseHelperBundle({ appPath, cwd, runCommand });
}

function signRuntimeBundleWithComputerUseHelper({
  helperAppPath,
  outerAppPath,
  cwd = path.dirname(outerAppPath),
  runCommand,
}) {
  signComputerUseHelperBundle({
    appPath: helperAppPath,
    cwd,
    runCommand,
  });
  runCommand(
    "codesign",
    ["--force", "--deep", "--sign", "-", outerAppPath],
    { cwd },
  );
  verifyComputerUseHelperBundle({
    appPath: helperAppPath,
    cwd,
    runCommand,
  });
  runCommand(
    "codesign",
    ["--verify", "--deep", "--strict", outerAppPath],
    { cwd },
  );
}

function verifyRuntimeBundleWithComputerUseHelper({
  helperAppPath,
  outerAppPath,
  cwd = path.dirname(outerAppPath),
  runCommand,
}) {
  verifyComputerUseHelperBundle({
    appPath: helperAppPath,
    cwd,
    runCommand,
  });
  runCommand(
    "codesign",
    ["--verify", "--deep", "--strict", outerAppPath],
    { cwd },
  );
}

module.exports = {
  COMPUTER_USE_HELPER_APP_NAME,
  COMPUTER_USE_HELPER_APP_RELATIVE_PATH,
  COMPUTER_USE_HELPER_BUNDLE_IDENTIFIER,
  COMPUTER_USE_HELPER_IDENTIFIER_REQUIREMENT,
  COMPUTER_USE_HELPER_RESOURCE_DIR_NAME,
  signComputerUseHelperBundle,
  signRuntimeBundleWithComputerUseHelper,
  verifyComputerUseHelperBundle,
  verifyRuntimeBundleWithComputerUseHelper,
};
