"use strict";

const path = require("node:path");

function nativeActivationModulePath({
  platform = process.platform,
  resourcesPath = process.resourcesPath,
  dirname = __dirname,
} = {}) {
  if (platform !== "darwin") {
    return null;
  }
  if (process.env.MORPHEUS_COMPUTER_USE_ACTIVATION_NATIVE_PATH) {
    return process.env.MORPHEUS_COMPUTER_USE_ACTIVATION_NATIVE_PATH;
  }
  if (resourcesPath) {
    return path.join(
      resourcesPath,
      "native",
      "computerUseActivationNative.node",
    );
  }
  return path.join(dirname, "computerUseActivationNative.node");
}

function loadComputerUseActivationNative(options = {}) {
  const modulePath = nativeActivationModulePath(options);
  if (!modulePath) {
    return {
      currentApplicationBundleIdentifier() {
        return "";
      },
      cooperativeActivateExistingTarget() {
        return { ok: false, code: "activation-platform-unsupported" };
      },
      restoreSourceApplication() {
        return { ok: false, code: "activation-platform-unsupported" };
      },
    };
  }
  try {
    return require(modulePath);
  } catch (error) {
    const code =
      error && typeof error === "object" && "code" in error
        ? String(error.code)
        : "activation-native-load-failed";
    return {
      currentApplicationBundleIdentifier() {
        return "";
      },
      cooperativeActivateExistingTarget() {
        return { ok: false, code };
      },
      restoreSourceApplication() {
        return { ok: false, code };
      },
    };
  }
}

module.exports = {
  loadComputerUseActivationNative,
  nativeActivationModulePath,
};
