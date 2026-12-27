import assert from "node:assert/strict";
import test from "node:test";
import {
  assertCssDeclarations,
  assertCssSelectorAbsent,
  readCss,
} from "../test/cssSource";

const workspaceCss = readCss(new URL("./ConfigWorkspace.css", import.meta.url));
const primitivesCss = readCss(new URL("../ui-primitives.css", import.meta.url));

test("config list rows override ui-btn centering so labels hug the left edge", () => {
  assertCssDeclarations(primitivesCss, ".ui-btn", { "justify-content": "center" });
  assertCssDeclarations(workspaceCss, "button.config-resource-select", {
    display: "grid",
    "grid-template-columns": "minmax(0, 1fr)",
    "justify-content": "start",
    "justify-items": "stretch",
    "white-space": "normal",
  });
  assertCssDeclarations(workspaceCss, ".config-provider-list button.config-provider-option", {
    display: "grid",
    "grid-template-columns": "minmax(0, 1fr)",
    "justify-content": "start",
    "justify-items": "stretch",
    "white-space": "normal",
  });
});

test("stream idle timeout keeps the same 160px width as the other retry inputs", () => {
  assertCssDeclarations(workspaceCss, ".config-provider-retry-control .ui-input", { "max-width": "160px" });
  assertCssDeclarations(workspaceCss, ".config-provider-retry-field-full", { "grid-column": "1 / -1" });
  assertCssSelectorAbsent(workspaceCss, ".config-provider-retry-field-full .config-provider-retry-control .ui-input");
});
