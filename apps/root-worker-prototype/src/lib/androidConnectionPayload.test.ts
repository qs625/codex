import test from "node:test";
import assert from "node:assert/strict";

import {
  ANDROID_CONNECTION_PAYLOAD_TYPE,
  buildAndroidConnectionPayload,
  validateAndroidConnectionEndpoint,
} from "./androidConnectionPayload";

test("builds typed Android connection payloads without empty tokens", () => {
  const payload = buildAndroidConnectionPayload({
    endpoint: " wss://example.com/root-worker ",
    token: " ",
  });

  assert.deepEqual(JSON.parse(payload), {
    type: ANDROID_CONNECTION_PAYLOAD_TYPE,
    version: 1,
    endpoint: "wss://example.com/root-worker",
  });
});

test("validates WebSocket endpoint drafts", () => {
  assert.equal(validateAndroidConnectionEndpoint("wss://example.com/ws"), null);
  assert.match(
    validateAndroidConnectionEndpoint("https://example.com") ?? "",
    /ws:\/\//,
  );
  assert.match(
    validateAndroidConnectionEndpoint("ws://example .com") ?? "",
    /whitespace/,
  );
});
