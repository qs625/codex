import assert from "node:assert/strict";
import test from "node:test";

import {
  isEligibleInternalUserLink,
  isLocalMarkdownLinkTarget,
  userLinkDispositionForActivation,
  userLinkDispositionForTarget,
} from "./markdown";

test("plain primary user-link activation requests internal navigation", () => {
  assert.equal(
    userLinkDispositionForActivation({
      altKey: false,
      button: 0,
      ctrlKey: false,
      metaKey: false,
      shiftKey: false,
    }),
    "internal",
  );
});

test("modifiers and middle click request external navigation", () => {
  for (const activation of [
    { altKey: true, button: 0, ctrlKey: false, metaKey: false, shiftKey: false },
    { altKey: false, button: 0, ctrlKey: true, metaKey: false, shiftKey: false },
    { altKey: false, button: 0, ctrlKey: false, metaKey: true, shiftKey: false },
    { altKey: false, button: 0, ctrlKey: false, metaKey: false, shiftKey: true },
    { altKey: false, button: 1, ctrlKey: false, metaKey: false, shiftKey: false },
  ]) {
    assert.equal(userLinkDispositionForActivation(activation), "external");
  }
});

test("only absolute http and https URLs are eligible for internal navigation", () => {
  assert.equal(isEligibleInternalUserLink("https://example.com/path"), true);
  assert.equal(isEligibleInternalUserLink("HTTP://example.com"), true);
  assert.equal(isEligibleInternalUserLink("mailto:user@example.com"), false);
  assert.equal(isEligibleInternalUserLink("javascript:alert(1)"), false);
  assert.equal(isEligibleInternalUserLink("./relative"), false);
});

test("ineligible targets cannot request internal navigation", () => {
  assert.equal(
    userLinkDispositionForTarget("https://example.com", "internal"),
    "internal",
  );
  assert.equal(
    userLinkDispositionForTarget("mailto:user@example.com", "internal"),
    "external",
  );
  assert.equal(
    userLinkDispositionForTarget("https://example.com", "external"),
    "external",
  );
});

test("local markdown targets remain local", () => {
  assert.equal(isLocalMarkdownLinkTarget("../README.md"), true);
  assert.equal(isLocalMarkdownLinkTarget("/tmp/report.md"), true);
  assert.equal(isLocalMarkdownLinkTarget("C:\\report.md"), true);
  assert.equal(isLocalMarkdownLinkTarget("https://example.com"), false);
});
