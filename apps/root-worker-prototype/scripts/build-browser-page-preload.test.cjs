"use strict";

const assert = require("node:assert/strict");
const { readFileSync } = require("node:fs");
const path = require("node:path");
const test = require("node:test");
const vm = require("node:vm");

const {
  buildBrowserPagePreloadSource,
  entryPath,
  locatorPath,
  nativeCatalogPath,
  outputPath,
} = require("./build-browser-page-preload.cjs");

test("browser guest preload bundle is self-contained for Electron sandbox", () => {
  const source = buildBrowserPagePreloadSource({
    entrySource: readFileSync(entryPath, "utf8"),
    locatorSource: readFileSync(locatorPath, "utf8"),
    nativeCatalogSource: readFileSync(nativeCatalogPath, "utf8"),
  });
  const required = [];
  const ipcRenderer = {
    on() {},
    send() {},
  };
  const window = {
    addEventListener() {},
  };
  window.top = {};

  vm.runInNewContext(source, {
    document: {},
    require(specifier) {
      required.push(specifier);
      if (specifier === "electron") {
        return { ipcRenderer };
      }
      throw new Error(`sandbox preload cannot require ${specifier}`);
    },
    window,
  });

  assert.deepEqual(required, ["electron"]);
  assert.doesNotMatch(source, /require\(["']\.\//);
  assert.match(source, /function browserAnnotationSelectorHint\(/);
});

test("generated preload artifact matches the source authorities and main path", () => {
  const generated = buildBrowserPagePreloadSource({
    entrySource: readFileSync(entryPath, "utf8"),
    locatorSource: readFileSync(locatorPath, "utf8"),
    nativeCatalogSource: readFileSync(nativeCatalogPath, "utf8"),
  });
  assert.equal(readFileSync(outputPath, "utf8"), generated);

  const mainSource = readFileSync(
    path.join(__dirname, "..", "electron", "main.cjs"),
    "utf8",
  );
  assert.match(
    mainSource,
    /preloadPath: path\.join\(__dirname, "browserPagePreload\.bundle\.cjs"\)/,
  );

  const packageSource = readFileSync(
    path.join(__dirname, "..", "package.json"),
    "utf8",
  );
  assert.match(packageSource, /"prebuild": "[^"]*build:browser-page-preload"/);
});
