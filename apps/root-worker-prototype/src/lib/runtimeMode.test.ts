import test from "node:test";
import assert from "node:assert/strict";

import {
  controlApiUrl,
  controlBaseFromLocation,
  controlBaseFromPathname,
  isWebRuntime,
  loginNextFromLocation,
  loginUrlFromLocation,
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

test("loginNextFromLocation returns the web-client path and search, never an unsafe value", () => {
  assert.equal(
    loginNextFromLocation({ pathname: "/morpheus/app/", search: "" }),
    "/morpheus/app/",
  );
  assert.equal(
    loginNextFromLocation({ pathname: "/morpheus/app/threads/1", search: "?x=1" }),
    "/morpheus/app/threads/1?x=1",
  );
  // Not the web client (console home, API routes) → no return target.
  assert.equal(loginNextFromLocation({ pathname: "/morpheus/", search: "" }), null);
  assert.equal(loginNextFromLocation({ pathname: "/morpheus/api/me", search: "" }), null);
  // Values the control plane's safe_return_path would reject are omitted.
  assert.equal(loginNextFromLocation(undefined), null);
  assert.equal(loginNextFromLocation({ pathname: "//evil/app/" }), null);
  assert.equal(loginNextFromLocation({ pathname: "/morpheus/app/../login" }), null);
  assert.equal(loginNextFromLocation({ pathname: "/morpheus/app/", search: "?q=a b" }), null);
  assert.equal(loginNextFromLocation({ pathname: "/morpheus/app/%2e%2e/x" }), null);
  assert.equal(loginNextFromLocation({ pathname: "/morpheus/app/", search: "?q=中文" }), null);
  assert.equal(loginNextFromLocation({ pathname: "/morpheus/app/", search: "?u=https://x" }), null);
});

test("loginUrlFromLocation appends an encoded next only when there is a safe one", () => {
  assert.equal(
    loginUrlFromLocation("/morpheus/", { pathname: "/morpheus/app/", search: "" }),
    "/morpheus/login?next=%2Fmorpheus%2Fapp%2F",
  );
  assert.equal(
    loginUrlFromLocation("/", { pathname: "/app/", search: "?thread=1" }),
    "/login?next=%2Fapp%2F%3Fthread%3D1",
  );
  assert.equal(
    loginUrlFromLocation("/morpheus/", { pathname: "/morpheus/", search: "" }),
    "/morpheus/login",
  );
  assert.equal(loginUrlFromLocation("/morpheus/", undefined), "/morpheus/login");
});
