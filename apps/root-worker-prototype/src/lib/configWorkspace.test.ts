import test from "node:test";
import assert from "node:assert/strict";
import type { ConfigWorkspaceReadResponse } from "../types";
import {
  buildWorkspaceWrite, emptyConfigDraft, providerFields, validateWorkspaceDraft,
} from "./configWorkspace";

function snapshot(): ConfigWorkspaceReadResponse {
  const origin = {
    name: { type: "user" as const, file: "/home/config.toml", profile: null },
    version: "original",
  };
  const resources = { sources: [], roots: [], unavailableReason: null, omissions: [] };
  return {
    context: { threadId: "A", cwd: "/work/A", cwdIdentity: "1:2", filesystem: "local", unavailableReason: null },
    target: { path: "/home/config.toml", version: "original", exists: true, identity: null, readonlyReason: null },
    values: { model: "old", model_provider: "one" },
    effectiveValues: { model: "old", model_provider: "one" },
    inheritedValues: { model: "parent" }, origins: { model: origin },
    providers: ["one", "two"].map((id) => ({
      id, name: id, baseUrl: "https://example.test/v1", wireApi: "responses",
      envKey: "API_KEY", origin, readonlyReason: null,
    })),
    modelOptions: [{ index: 0, model: "catalog", provider: "one", readonlyReason: null }],
    compactPreview: null, compactError: null, instructions: resources, skills: resources,
  };
}

test("remove override submits null and retains the original target/version", () => {
  const original = snapshot();
  const draft = emptyConfigDraft();
  draft.fields.model = null;
  const write = buildWorkspaceWrite("user", original, draft)!;
  assert.deepEqual(write.fields, { model: null });
  assert.equal(write.target.version, "original");
  assert.equal(write.context.threadId, "A");
  assert.equal(original.values.model, "old");
  delete draft.fields.model;
  assert.equal(buildWorkspaceWrite("user", original, draft), null);
});

test("provider rename requires explicit references and rejects collision with an unchanged row", () => {
  const original = snapshot();
  const draft = emptyConfigDraft();
  draft.providers.one = { originalId: "one", value: { ...providerFields(original.providers[0]!), id: "two" } };
  assert.ok(validateWorkspaceDraft(original, draft).includes("Provider ID must be unique."));
  draft.providers.one.value!.id = "renamed";
  assert.ok(validateWorkspaceDraft(original, draft).includes("Choose a remaining default provider before saving."));
  draft.fields.model_provider = "renamed";
  draft.models["model:0"] = { index: 0, model: "catalog", provider: "renamed", remove: false };
  assert.deepEqual(validateWorkspaceDraft(original, draft), []);
  const write = buildWorkspaceWrite("user", original, draft)!;
  assert.equal(write.providers[0]!.originalId, "one");
  assert.equal(write.providers[0]!.value!.id, "renamed");
  assert.equal(original.modelOptions[0]!.provider, "one");
});

test("provider fields reject secret-bearing URLs and accept variable names only", () => {
  const original = snapshot();
  for (const baseUrl of ["https://user:secret@example.test", "https://example.test?key=secret", "file:///tmp/config"]) {
    const draft = emptyConfigDraft();
    draft.providers.one = { originalId: "one", value: { ...providerFields(original.providers[0]!), baseUrl } };
    assert.ok(validateWorkspaceDraft(original, draft).some((error) => error.includes("base URL")));
  }
  const draft = emptyConfigDraft();
  draft.providers.one = { originalId: "one", value: { ...providerFields(original.providers[0]!), envKey: "secret value" } };
  assert.ok(validateWorkspaceDraft(original, draft).includes("Environment key must be a variable name."));
});
