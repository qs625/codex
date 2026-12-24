import test from "node:test";
import assert from "node:assert/strict";

import {
  controlApiUrl,
  controlBaseFromLocation,
  controlBaseFromPathname,
  isWebRuntime,
} from "./runtimeMode";

test("controlBaseFromPathname strips the /app suffix and keeps the mount prefix", () => {
  assert.equal(controlBaseFromPathname("/app/"), "/");
  assert.equal(controlBaseFromPathname("/morpheus/app/"), "/morpheus/");
  assert.equal(controlBaseFromPathname("/morpheus/"), "/morpheus/");
  assert.equal(controlBaseFromPathname("/morpheus"), "/morpheus/");
  assert.equal(controlBaseFromPathname("/"), "/");
  assert.equal(controlBaseFromPathname("/morpheus/app/threads/1?x=1"), "/morpheus/");
});

test("controlApiUrl joins the base and a relative path without double slashes", () => {
  assert.equal(controlApiUrl("/morpheus/", "api/instances"), "/morpheus/api/instances");
  assert.equal(controlApiUrl("/morpheus", "/api/me"), "/morpheus/api/me");
  assert.equal(controlApiUrl("/", "login"), "/login");
});

test("controlBaseFromLocation tolerates a missing location", () => {
  assert.equal(controlBaseFromLocation(undefined), "/");
  assert.equal(controlBaseFromLocation({ pathname: "/morpheus/app/" }), "/morpheus/");
});

test("isWebRuntime is false outside the web build", () => {
  assert.equal(isWebRuntime(), false);
});
