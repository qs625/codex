import test from "node:test";
import assert from "node:assert/strict";

import { resolveForcedLoginMethod } from "./configSettings";
import type { ConfigReadResponse } from "../types";

function readResponse(
  config: ConfigReadResponse["config"],
): ConfigReadResponse {
  return { config, origins: {}, layers: [] };
}

test("resolveForcedLoginMethod reads only supported values", () => {
  assert.equal(
    resolveForcedLoginMethod(readResponse({ forced_login_method: "chatgpt" })),
    "chatgpt",
  );
  assert.equal(
    resolveForcedLoginMethod(readResponse({ forced_login_method: "api" })),
    "api",
  );
  for (const value of [undefined, "", "other", true, 1, null]) {
    assert.equal(
      resolveForcedLoginMethod(readResponse({ forced_login_method: value })),
      null,
    );
  }
});
