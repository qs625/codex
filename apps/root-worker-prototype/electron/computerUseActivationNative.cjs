"use strict";

const fs = require("node:fs");
const path = require("node:path");

function nativeActivationModulePath({
  allowDevelopmentOverride = false,
  env = process.env,
  fsOps = fs,
  isPackaged = false,
  platform = process.platform,
  resourcesPath = process.resourcesPath,
  dirname = __dirname,
} = {}) {
  if (platform !== "darwin") {
    return null;
  }
  const override = env.MORPHEUS_COMPUTER_USE_ACTIVATION_NATIVE_PATH;
  if (override && allowDevelopmentOverride && !isPackaged) {
    return path.resolve(override);
  }
  if (isPackaged) {
    if (!resourcesPath) {
      throw nativeLoadError("activation-native-resources-unavailable");
    }
    const resourcesDirectory = fsOps.realpathSync(resourcesPath);
    const nativeDirectory = fsOps.realpathSync(
      path.join(resourcesPath, "native"),
    );
    const modulePath = fsOps.realpathSync(
      path.join(
        resourcesPath,
        "native",
        "computerUseActivationNative.node",
      ),
    );
    if (
      !isStrictDescendant(resourcesDirectory, nativeDirectory) ||
      !isStrictDescendant(nativeDirectory, modulePath)
    ) {
      throw nativeLoadError("activation-native-path-escaped-resources");
    }
    return modulePath;
  }
  return path.join(dirname, "computerUseActivationNative.node");
}

function isStrictDescendant(directory, candidate) {
  const relative = path.relative(directory, candidate);
  return (
    relative !== "" &&
    relative !== ".." &&
    !relative.startsWith(`..${path.sep}`) &&
    !path.isAbsolute(relative)
  );
}

function loadComputerUseActivationNative(options = {}) {
  let modulePath;
  try {
    modulePath = nativeActivationModulePath(options);
  } catch (error) {
    return unavailableNativeAuthority(error);
  }
  if (!modulePath) {
    return unavailableNativeAuthority(
      nativeLoadError("activation-platform-unsupported"),
    );
  }
  try {
    return require(modulePath);
  } catch (error) {
    return unavailableNativeAuthority(error);
  }
}

function nativeLoadError(code) {
  const error = new Error(code);
  error.code = code;
  return error;
}

function unavailableNativeAuthority(error) {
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

module.exports = {
  loadComputerUseActivationNative,
  nativeActivationModulePath,
};
