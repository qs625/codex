import test from "node:test";
import assert from "node:assert/strict";
import type { ConfigWorkspaceReadResponse, RunModel } from "../types";
import {
  buildWorkspaceWrite, draftProviderChoices, emptyConfigDraft, providerFields, validateWorkspaceDraft, workspaceModelChoices, workspaceReferenceErrors,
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

test("shared provider choices preserve validation and reference projections without mutating inputs", () => {
  const original = snapshot();
  original.providers[0]!.editableFields = ["name", "baseUrl", "apiKey"];
  const drafts = [emptyConfigDraft()];
  const renamed = emptyConfigDraft();
  renamed.providers.one = { originalId: "one", value: { ...providerFields(original.providers[0]!), id: "renamed" } };
  drafts.push(renamed);
  const repaired = structuredClone(renamed);
  repaired.fields.model_provider = "renamed";
  repaired.models["model:0"] = { index: 0, model: "catalog", provider: "renamed", remove: false };
  drafts.push(repaired);
  const removed = emptyConfigDraft();
  removed.providers.one = { originalId: "one", value: null };
  removed.fields.model = "";
  removed.models.new = { index: null, model: "", provider: "missing", remove: false };
  drafts.push(removed);
  const added = emptyConfigDraft();
  added.providers.new = { originalId: null, value: { ...providerFields(original.providers[1]!), id: "new" } };
  added.fields.model_provider = "new";
  drafts.push(added);
  const patched = emptyConfigDraft();
  patched.providers.one = { originalId: "one", value: null, patch: { name: "New name", apiKey: "fixture\ninvalid" } };
  drafts.push(patched);
  for (const draft of drafts) {
    const before = structuredClone({ original, draft });
    const choices: ReadonlyMap<string, string> = draftProviderChoices(original, draft);
    const entries = [...choices];
    assert.deepEqual(validateWorkspaceDraft(original, draft, choices), validateWorkspaceDraft(original, draft));
    assert.deepEqual(workspaceReferenceErrors(original, draft, choices), workspaceReferenceErrors(original, draft));
    assert.deepEqual([...choices], entries);
    assert.deepEqual({ original, draft }, before);
  }
  assert.deepEqual(validateWorkspaceDraft(original, repaired), []);
  assert.deepEqual(workspaceReferenceErrors(original, repaired), []);
  assert.equal(workspaceReferenceErrors(original, renamed).length, 2);
});

test("advanced provider patches preserve references, distinguish clear from untouched and enforce capabilities", () => {
  const original = snapshot();
  original.providers[0] = { ...original.providers[0]!, readonlyReason: "Advanced",
    editableFields: ["name", "baseUrl"] };
  const draft = emptyConfigDraft();
  draft.providers["provider:one"] = { originalId: "one", value: null, patch: { name: "Renamed" } };
  assert.deepEqual(validateWorkspaceDraft(original, draft), []);
  assert.deepEqual(buildWorkspaceWrite("user", original, draft)?.providers, [
    { originalId: "one", value: null, patch: { name: "Renamed" } },
  ]);
  draft.providers["provider:one"]!.patch = { baseUrl: null };
  assert.deepEqual(validateWorkspaceDraft(original, draft), []);
  draft.providers["provider:one"]!.patch = { baseUrl: "https://user:secret@example.test/?key=secret" };
  assert.ok(validateWorkspaceDraft(original, draft).length > 0);
  draft.providers["provider:one"]!.patch = { envKey: "SECRET_KEY" };
  assert.ok(validateWorkspaceDraft(original, draft).length > 0);
  draft.providers["provider:one"]!.patch = {};
  assert.equal(buildWorkspaceWrite("user", original, draft), null);
});

test("direct API key patches distinguish untouched, set and clear without exposing a saved value", () => {
  const original = snapshot();
  original.providers[0]!.editableFields = ["id", "name", "baseUrl", "wireApi", "apiKey"];
  const draft = emptyConfigDraft();
  assert.equal(buildWorkspaceWrite("user", original, draft), null);
  const fake = "fixture-token-any-provider-prefix";
  draft.providers.one = { originalId: "one", value: null, patch: { apiKey: fake } };
  assert.deepEqual(validateWorkspaceDraft(original, draft), []);
  assert.ok(buildWorkspaceWrite("user", original, draft)!.providers[0]!.patch!.apiKey === fake);
  assert.equal(original.providers[0]!.envKey, "API_KEY");
  draft.providers.one.patch = { apiKey: null };
  assert.deepEqual(validateWorkspaceDraft(original, draft), []);
  assert.equal(buildWorkspaceWrite("user", original, draft)!.providers[0]!.patch!.apiKey, null);
  draft.providers.one.patch = {};
  assert.equal(buildWorkspaceWrite("user", original, draft), null);
  for (const value of [" ", "fixture\ninvalid", "fixture\rinvalid"]) {
    draft.providers.one.patch = { apiKey: value };
    const errors = validateWorkspaceDraft(original, draft);
    assert.ok(errors.length > 0);
    if (value.trim()) assert.ok(errors.every(error => !error.includes(value)));
  }
  draft.providers.new = {
    originalId: null,
    value: { id: "new", name: "New", baseUrl: "https://example.test/v1", wireApi: "responses", envKey: null },
    patch: { apiKey: fake },
  };
  delete draft.providers.one;
  assert.deepEqual(validateWorkspaceDraft(original, draft), []);
  assert.ok(buildWorkspaceWrite("user", original, draft)!.providers[0]!.patch!.apiKey === fake);
});

test("model choices project the existing catalog by provider without changing drafts or custom values", () => {
  const original = snapshot();
  const draft = emptyConfigDraft();
  const model = (provider: string, hidden = false): RunModel => ({
    id: `${provider}:same`, model: "same", modelProvider: provider, displayName: provider,
    description: "", hidden, isDefault: false, supportedReasoningEfforts: [], defaultReasoningEffort: "low",
  });
  const catalog = [model("one"), model("two"), model("one"), model("hidden", true)];
  const before = structuredClone({ original, draft, catalog });
  assert.deepEqual([...workspaceModelChoices(original, draft, catalog).choices.keys()], ["same", "old"]);
  assert.equal(workspaceModelChoices(original, draft, catalog).choices.get("same"), "one · one");
  draft.fields.model_provider = "two";
  assert.equal(workspaceModelChoices(original, draft, catalog).choices.get("same"), "two · two");
  assert.equal(workspaceModelChoices(original, draft, catalog).choices.has("old"), true);
  assert.deepEqual(buildWorkspaceWrite("user", original, draft)?.fields, { model_provider: "two" });
  draft.fields.model_provider = null;
  const unscoped = workspaceModelChoices(original, draft, catalog);
  assert.equal(unscoped.provider, null);
  assert.equal(unscoped.catalogCount, 1);
  assert.equal(unscoped.choices.get("same"), "one · one / two · two");
  const inherited = { ...original, values: { model: "old" }, inheritedValues: { model_provider: "two" } };
  assert.equal(workspaceModelChoices(inherited, emptyConfigDraft(), catalog).choices.get("same"), "two · two");
  assert.deepEqual(original, before.original);
  assert.deepEqual(catalog, before.catalog);
});

test("unset User defaults remove existing keys and are a no-op for already absent keys", () => {
  const original = snapshot();
  const draft = emptyConfigDraft();
  draft.fields.model_provider = null;
  draft.fields.model = null;
  assert.deepEqual(buildWorkspaceWrite("user", original, draft)?.fields, { model_provider: null, model: null });
  original.values = {};
  assert.equal(buildWorkspaceWrite("user", original, draft), null);
});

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
