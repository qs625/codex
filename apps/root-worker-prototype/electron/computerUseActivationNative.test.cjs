"use strict";

const assert = require("node:assert/strict");
const path = require("node:path");
const test = require("node:test");

const {
  loadComputerUseActivationNative,
  nativeActivationModulePath,
} = require("./computerUseActivationNative.cjs");

test("packaged activation native path ignores inherited overrides", () => {
  const resourcesPath = path.join(path.sep, "verified", "Resources");
  const nativeDirectory = path.join(resourcesPath, "native");
  const modulePath = path.join(
    nativeDirectory,
    "computerUseActivationNative.node",
  );
  const resolved = nativeActivationModulePath({
    allowDevelopmentOverride: true,
    env: {
      MORPHEUS_COMPUTER_USE_ACTIVATION_NATIVE_PATH:
        "/tmp/attacker.node",
    },
    fsOps: {
      realpathSync(candidate) {
        if (candidate === resourcesPath) return resourcesPath;
        if (candidate === nativeDirectory) return nativeDirectory;
        if (candidate === modulePath) return modulePath;
        throw new Error(`unexpected path: ${candidate}`);
      },
    },
    isPackaged: true,
    platform: "darwin",
    resourcesPath,
  });

  assert.equal(resolved, modulePath);
});

test("packaged activation native path rejects symlink escape", () => {
  const resourcesPath = path.join(path.sep, "verified", "Resources");
  const nativeDirectory = path.join(resourcesPath, "native");
  const modulePath = path.join(
    nativeDirectory,
    "computerUseActivationNative.node",
  );
  assert.throws(
    () =>
      nativeActivationModulePath({
        fsOps: {
          realpathSync(candidate) {
            if (candidate === resourcesPath) return resourcesPath;
            return candidate === nativeDirectory
              ? nativeDirectory
              : path.join(path.sep, "tmp", "attacker.node");
          },
        },
        isPackaged: true,
        platform: "darwin",
        resourcesPath,
      }),
    (error) =>
      error?.code === "activation-native-path-escaped-resources" &&
      modulePath.endsWith("computerUseActivationNative.node"),
  );
});

test("packaged activation native path rejects native directory escape", () => {
  const resourcesPath = path.join(path.sep, "verified", "Resources");
  const nativeDirectory = path.join(resourcesPath, "native");
  assert.throws(
    () =>
      nativeActivationModulePath({
        fsOps: {
          realpathSync(candidate) {
            if (candidate === resourcesPath) return resourcesPath;
            if (candidate === nativeDirectory) {
              return path.join(path.sep, "tmp", "native");
            }
            return path.join(path.sep, "tmp", "native", path.basename(candidate));
          },
        },
        isPackaged: true,
        platform: "darwin",
        resourcesPath,
      }),
    (error) => error?.code === "activation-native-path-escaped-resources",
  );
});

test("development activation override requires explicit opt-in", () => {
  const override = path.join("tmp", "development.node");
  const common = {
    dirname: "/checkout/electron",
    env: { MORPHEUS_COMPUTER_USE_ACTIVATION_NATIVE_PATH: override },
    isPackaged: false,
    platform: "darwin",
    resourcesPath: "/ignored",
  };

  assert.equal(
    nativeActivationModulePath(common),
    "/checkout/electron/computerUseActivationNative.node",
  );
  assert.equal(
    nativeActivationModulePath({
      ...common,
      allowDevelopmentOverride: true,
    }),
    path.resolve(override),
  );
});

test("packaged native path failures become typed unavailable authority", () => {
  const authority = loadComputerUseActivationNative({
    fsOps: {
      realpathSync() {
        const error = new Error("missing");
        error.code = "ENOENT";
        throw error;
      },
    },
    isPackaged: true,
    platform: "darwin",
    resourcesPath: "/verified/Resources",
  });

  assert.deepEqual(authority.cooperativeActivateExistingTarget(), {
    ok: false,
    code: "ENOENT",
  });
});
