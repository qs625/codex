import test from "node:test";
import assert from "node:assert/strict";
import type { ConfigWorkspaceReadResponse, RunModel } from "../types";
import {
  buildWorkspaceWrite, canRemoveProvider, draftProviderChoices, emptyConfigDraft, isValidProviderBaseUrl, modelRowDraft, newModelKey,
  configNavGroups, configNavItem, configWorkspaceLayer, configWorkspaceRequestThreadId,
  defaultConfigSubpage, normalizeConfigSubpage,
  effectiveContextOverride, mergeCatalogRefresh, modelCatalogSignature, normalizeProviderFieldValue, parseNonNegativeIntegerInput, providerFields, retryFieldErrors,
  pruneDraft, snapshotModelKey, validateWorkspaceDraft, workspaceModelChoices, workspaceReferenceErrors,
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
    inheritedValues: { model: "parent" }, defaults: { model_provider: "one", approval_policy: "on-request" }, origins: { model: origin },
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
  removed.models["new-model:1"] = { index: null, model: "", provider: "missing", remove: false };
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
  // `wireApi` is a protocol selector: patchable only when the row exposes it,
  // and only with a protocol the runtime understands.
  draft.providers["provider:one"]!.patch = { wireApi: "responses" };
  assert.ok(validateWorkspaceDraft(original, draft).length > 0);
  original.providers[0]!.editableFields = ["name", "baseUrl", "wireApi"];
  assert.deepEqual(validateWorkspaceDraft(original, draft), []);
  draft.providers["provider:one"]!.patch = { wireApi: "chat" };
  assert.ok(validateWorkspaceDraft(original, draft).length > 0);
  draft.providers["provider:one"]!.patch = {};
  assert.equal(buildWorkspaceWrite("user", original, draft), null);
});

test("advanced owned providers remain removable even without an editable id field", () => {
  const original = snapshot();
  original.providers[0] = { ...original.providers[0]!, readonlyReason: "Advanced", editableFields: ["name", "baseUrl"] };
  const builtin = { ...original.providers[0]!, id: "openai", origin: null, readonlyReason: "Built-in provider", editableFields: [] };
  const projectOrigin = { name: { type: "project" as const, dotCodexFolder: "/work/.morpheus" }, version: "project" };
  const project = { ...original.providers[0]!, id: "project-provider", origin: projectOrigin, readonlyReason: "Provider belongs to another configuration source." };
  assert.equal(canRemoveProvider(original, original.providers[0]!), true);
  assert.equal(canRemoveProvider(original, builtin), false);
  assert.equal(canRemoveProvider(original, project), false);
  // A pure removal needs no field capability and submits a null whole value.
  const draft = emptyConfigDraft();
  draft.providers["provider:two"] = { originalId: "two", value: null };
  assert.deepEqual(validateWorkspaceDraft(original, draft), []);
  assert.deepEqual(buildWorkspaceWrite("user", original, draft)?.providers, [{ originalId: "two", value: null }]);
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

test("image provider selection writes, clears and validates references independently of the default provider", () => {
  const original = snapshot();
  original.values.image_provider = "one";
  const draft = emptyConfigDraft();
  draft.fields.image_provider = "two";
  assert.deepEqual(validateWorkspaceDraft(original, draft), []);
  assert.deepEqual(buildWorkspaceWrite("user", original, draft)?.fields, { image_provider: "two" });
  assert.deepEqual(workspaceReferenceErrors(original, draft), []);

  draft.fields.image_provider = "missing-image";
  assert.ok(validateWorkspaceDraft(original, draft).includes("Choose a remaining image provider before saving."));
  const references = workspaceReferenceErrors(original, draft);
  assert.deepEqual(references, [{
    id: "config-image-provider-reference-error",
    target: "config-field-image_provider",
    message: references[0]!.message,
  }]);
  assert.match(references[0]!.message, /missing-image/);

  draft.fields.image_provider = "";
  assert.ok(validateWorkspaceDraft(original, draft).some((error) => error.includes("Image provider cannot be empty")));

  draft.fields.image_provider = null;
  assert.deepEqual(validateWorkspaceDraft(original, draft), []);
  assert.deepEqual(buildWorkspaceWrite("user", original, draft)?.fields, { image_provider: null });
  assert.deepEqual(workspaceReferenceErrors(original, draft), []);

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

test("choosing the built-in default value on an unset field is not a write", () => {
  const original = snapshot();
  original.values = {};
  const draft = emptyConfigDraft();
  // Selecting the default option for an unset field records the same value the
  // form already displays; it must not create a write until it differs.
  draft.fields.approval_policy = "on-request";
  assert.equal(buildWorkspaceWrite("user", original, draft), null);
  draft.fields.approval_policy = "never";
  assert.deepEqual(buildWorkspaceWrite("user", original, draft)?.fields, { approval_policy: "never" });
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

test("provider base URL validation accepts HTTP(S) and rejects secret-bearing or malformed URLs", () => {
  for (const baseUrl of ["https://example.test/v1", "http://localhost:8080/v1"]) {
    assert.equal(isValidProviderBaseUrl(baseUrl), true);
  }
  for (const baseUrl of [
    "",
    "not a url",
    "file:///tmp/config",
    "https://user@example.test",
    "https://:secret@example.test",
    "https://example.test?key=secret",
    "https://example.test#fragment",
  ]) {
    assert.equal(isValidProviderBaseUrl(baseUrl), false);
  }
});

test("retry inputs distinguish 0 (unlimited) from empty (clear) and reject non-integers", () => {
  assert.equal(parseNonNegativeIntegerInput("0"), 0);
  assert.equal(parseNonNegativeIntegerInput("5"), 5);
  assert.equal(parseNonNegativeIntegerInput(""), null);
  assert.equal(parseNonNegativeIntegerInput("   "), null);
  assert.equal(parseNonNegativeIntegerInput("1.5"), "invalid");
  assert.equal(parseNonNegativeIntegerInput("-1"), "invalid");
  assert.equal(parseNonNegativeIntegerInput("abc"), "invalid");
  // `Number("") === 0`; the parser must not treat empty as unlimited.
  assert.notEqual(parseNonNegativeIntegerInput(""), 0);
  // `0` stays 0 on the wire, empty clears to null, text fields clear on "".
  assert.equal(normalizeProviderFieldValue("requestMaxRetries", 0), 0);
  assert.equal(normalizeProviderFieldValue("requestMaxRetries", null), null);
  assert.equal(normalizeProviderFieldValue("name", ""), null);
  assert.equal(normalizeProviderFieldValue("name", "  x "), "  x ");
  assert.deepEqual(retryFieldErrors({ requestMaxRetries: 0, streamMaxRetries: 100 }), {});
  assert.ok(retryFieldErrors({ requestMaxRetries: 101 }).requestMaxRetries);
  assert.ok(retryFieldErrors({ requestRetryBaseDelayMs: 0 }).requestRetryBaseDelayMs);
  assert.ok(retryFieldErrors({ requestRetryBaseDelayMs: 2000, requestRetryMaxDelayMs: 500 }).requestRetryMaxDelayMs);
});

test("retry provider patch preserves 0, clears on null and blocks out-of-range counts", () => {
  const original = snapshot();
  original.providers[0]!.editableFields = ["name", "baseUrl", "requestMaxRetries", "streamMaxRetries"];
  const draft = emptyConfigDraft();
  draft.providers.one = { originalId: "one", value: null, patch: { requestMaxRetries: 0 } };
  assert.deepEqual(validateWorkspaceDraft(original, draft), []);
  assert.equal(buildWorkspaceWrite("user", original, draft)!.providers[0]!.patch!.requestMaxRetries, 0);
  draft.providers.one.patch = { requestMaxRetries: 250 };
  assert.ok(validateWorkspaceDraft(original, draft).length > 0);
  draft.providers.one.patch = { requestMaxRetries: null };
  assert.deepEqual(validateWorkspaceDraft(original, draft), []);
  assert.equal(buildWorkspaceWrite("user", original, draft)!.providers[0]!.patch!.requestMaxRetries, null);
});

test("removing a provider is not blocked by a historical invalid retry value", () => {
  const original = snapshot();
  // A file with a legacy invalid value (e.g. a 0 backoff start) must still be
  // removable; only edits/replacements re-validate retry fields. `two` is not the
  // default provider and is not referenced by any model.
  original.providers[1] = { ...original.providers[1]!, requestRetryBaseDelayMs: 0, editableFields: ["id", "name", "baseUrl"] };
  const draft = emptyConfigDraft();
  draft.providers["provider:two"] = { originalId: "two", value: null };
  assert.deepEqual(validateWorkspaceDraft(original, draft), []);
  assert.deepEqual(buildWorkspaceWrite("user", original, draft)!.providers, [
    { originalId: "two", value: null },
  ]);
});

test("catalog rows write overrides via catalogModels while manual rows keep plain model edits", () => {
  const original = snapshot();
  original.values.model_provider = "one";
  original.modelOptions = [
    { index: null, model: "gpt-5.4", provider: "one", source: "catalog",
      catalogContextWindow: 272000, catalogMaxContextWindow: 1000000,
      contextWindow: null, readonlyReason: null },
    { index: 0, model: "manual", provider: "one", source: "configured", readonlyReason: null },
  ];
  // Unedited catalog row writes nothing.
  assert.equal(buildWorkspaceWrite("user", original, emptyConfigDraft()), null);
  // Setting a catalog override writes a catalogModels edit, not a models edit.
  const draft = emptyConfigDraft();
  draft.models[snapshotModelKey(0)] = { ...modelRowDraft(original.modelOptions[0]!), contextWindow: "500000" };
  assert.deepEqual(buildWorkspaceWrite("user", original, draft)!.catalogModels, [
    { provider: "one", model: "gpt-5.4", contextWindow: 500000 },
  ]);
  // A value equal to the catalog default is not an override: it writes
  // nothing (and clears a redundant stored default on save).
  draft.models[snapshotModelKey(0)]!.contextWindow = "272000";
  assert.deepEqual(validateWorkspaceDraft(original, draft), []);
  assert.equal(buildWorkspaceWrite("user", original, draft), null);
  // Over-limit catalog value is rejected; clearing writes a null override.
  draft.models[snapshotModelKey(0)]!.contextWindow = "2000000";
  assert.ok(validateWorkspaceDraft(original, draft).some((error) => error.includes("1000000")));
  draft.models[snapshotModelKey(0)]!.contextWindow = "";
  assert.deepEqual(validateWorkspaceDraft(original, draft), []);
  assert.deepEqual(buildWorkspaceWrite("user", original, draft), null);
  // A manual row's positive context is accepted with no catalog limit.
  const manual = emptyConfigDraft();
  manual.models[snapshotModelKey(1)] = { ...modelRowDraft(original.modelOptions[1]!), contextWindow: "123456" };
  assert.deepEqual(validateWorkspaceDraft(original, manual), []);
  assert.deepEqual(buildWorkspaceWrite("user", original, manual)!.catalogModels, [
    { provider: "one", model: "manual", contextWindow: 123456 },
  ]);
  // New manual model with context adds the entry then sets its override.
  const added = emptyConfigDraft();
  added.models[newModelKey(1)] = { index: null, model: "fresh", provider: "one", remove: false, contextWindow: "9000" };
  const write = buildWorkspaceWrite("user", original, added)!;
  assert.deepEqual(write.models, [{ index: null, model: "fresh", provider: "one", remove: false }]);
  assert.deepEqual(write.catalogModels, [{ provider: "one", model: "fresh", contextWindow: 9000 }]);
});

test("catalog refresh updates rows in place, appends new models and keeps drafts addressable", () => {
  const original = snapshot();
  original.modelOptions = [
    { index: 0, model: "custom-model", provider: "one", source: "configured", readonlyReason: null },
    { index: null, model: "DeepSeek-V4.1-Flash-1214", provider: "one", source: "catalog",
      catalogContextWindow: 500_000, catalogMaxContextWindow: 500_000, contextWindow: null, readonlyReason: null },
  ];
  const draft = emptyConfigDraft();
  draft.models[snapshotModelKey(1)] = { ...modelRowDraft(original.modelOptions[1]!), contextWindow: "400000" };
  draft.fields.model = "draft-model";
  const fresh = [
    { index: 0, model: "custom-model", provider: "one", source: "configured" as const, readonlyReason: null },
    { index: null, model: "DeepSeek-V4.1-Flash-1214", provider: "one", source: "catalog" as const,
      catalogContextWindow: 500_000, catalogMaxContextWindow: 1_000_000, contextWindow: null, readonlyReason: null },
    { index: null, model: "new-live-model", provider: "two", source: "catalog" as const,
      catalogContextWindow: 128_000, catalogMaxContextWindow: 128_000, contextWindow: null, readonlyReason: null },
  ];
  const merged = mergeCatalogRefresh(original, fresh);
  // Existing rows keep their position (draft keys stay valid); new models are appended.
  assert.deepEqual(merged.modelOptions.map((row) => [row.provider, row.model]), [
    ["one", "custom-model"], ["one", "DeepSeek-V4.1-Flash-1214"], ["two", "new-live-model"],
  ]);
  assert.equal(merged.modelOptions[1]!.catalogMaxContextWindow, 1_000_000);
  assert.equal(draft.models[snapshotModelKey(1)]!.contextWindow, "400000");
  assert.equal(draft.fields.model, "draft-model");
  // The original snapshot is not mutated.
  assert.equal(original.modelOptions[1]!.catalogMaxContextWindow, 500_000);
  assert.equal(original.modelOptions.length, 2);
});

test("catalog refresh is a no-op for an unchanged or failed/empty directory", () => {
  const original = snapshot();
  assert.equal(mergeCatalogRefresh(original, original.modelOptions), original);
  assert.equal(mergeCatalogRefresh(original, []), original);
  const partial = mergeCatalogRefresh(original, []);
  assert.equal(partial.modelOptions.length, original.modelOptions.length);
});

test("catalog refresh folds a configured override in place and keeps existing catalog rows when a provider directory is empty", () => {
  const original = snapshot();
  original.modelOptions = [
    { index: 0, model: "gpt-5.4", provider: "one", source: "catalog",
      catalogContextWindow: 272_000, catalogMaxContextWindow: 272_000, contextWindow: null, readonlyReason: null },
    { index: null, model: "DeepSeek-V4.1-Flash-1214", provider: "traex", source: "catalog",
      catalogContextWindow: 500_000, catalogMaxContextWindow: 500_000, contextWindow: null, readonlyReason: null },
  ];
  // A provider-scoped directory now has a configured entry for the same
  // (provider, model): the backend folds it into an Override row.
  const fresh = [
    { index: 0, model: "gpt-5.4", provider: "one", source: "override" as const,
      catalogContextWindow: 272_000, catalogMaxContextWindow: 1_000_000, contextWindow: 900_000, readonlyReason: null },
  ];
  const merged = mergeCatalogRefresh(original, fresh);
  assert.deepEqual(merged.modelOptions.map((row) => [row.provider, row.model, row.source]), [
    ["one", "gpt-5.4", "override"],
    ["traex", "DeepSeek-V4.1-Flash-1214", "catalog"],
  ]);
  // An empty directory for `traex` (offline cache miss) must not drop its row.
  const emptyTraex = mergeCatalogRefresh(merged, [fresh[0]!]);
  assert.equal(emptyTraex, merged);
  assert.equal(original.modelOptions[0]!.source, "catalog");
});

test("model catalog signature ignores hidden models, order and empty failures", () => {
  const model = (provider: string, name: string, hidden = false): RunModel => ({
    id: `${provider}:${name}`, model: name, modelProvider: provider, displayName: name,
    description: "", hidden, isDefault: false, supportedReasoningEfforts: [], defaultReasoningEffort: "low",
  });
  const base = modelCatalogSignature([model("one", "a"), model("two", "b")]);
  assert.equal(base, modelCatalogSignature([model("two", "b"), model("one", "a"), model("one", "hidden", true)]));
  assert.notEqual(base, modelCatalogSignature([model("one", "a"), model("two", "b"), model("ark", "c")]));
  assert.equal(modelCatalogSignature([]), modelCatalogSignature(undefined));
});

test("a catalog default context window is never an override and is cleared on save", () => {
  const catalog = { source: "catalog" as const, catalogContextWindow: 500_000, catalogMaxContextWindow: 500_000 };
  assert.equal(effectiveContextOverride(catalog, 500_000), null);
  assert.equal(effectiveContextOverride(catalog, 400_000), 400_000);
  assert.equal(effectiveContextOverride(catalog, null), null);
  assert.equal(effectiveContextOverride({ source: "override", catalogContextWindow: 128_000 }, 128_000), null);
  assert.equal(effectiveContextOverride({ source: "override", catalogContextWindow: 128_000 }, 64_000), 64_000);
  // Manual rows have no catalog default: every positive value is an override.
  assert.equal(effectiveContextOverride({ source: "configured" }, 64_000), 64_000);
  assert.equal(effectiveContextOverride(null, 64_000), 64_000);
  // A stored 500K override equal to the catalog default shows as the empty
  // default (placeholder) so saving removes the redundant entry.
  const original = snapshot();
  original.modelOptions = [
    { index: 0, model: "DeepSeek-V4.1-Flash-1214", provider: "traex", source: "override",
      catalogContextWindow: 500_000, catalogMaxContextWindow: 500_000,
      contextWindow: 500_000, readonlyReason: null },
  ];
  assert.equal(modelRowDraft(original.modelOptions[0]!).contextWindow, "");
  // A stale default override alone is not an unsaved change; it is cleared on
  // the next real save (piggybacked, no extra dirty state on load).
  assert.equal(buildWorkspaceWrite("user", original, emptyConfigDraft()), null);
  const save = emptyConfigDraft();
  save.fields.model = "another-model";
  assert.deepEqual(buildWorkspaceWrite("user", original, save)!.catalogModels, [
    { provider: "traex", model: "DeepSeek-V4.1-Flash-1214", contextWindow: null },
  ]);
  // An explicit default value typed by the user also clears instead of writing.
  const draft = emptyConfigDraft();
  draft.models[snapshotModelKey(0)] = { ...modelRowDraft(original.modelOptions[0]!), contextWindow: "500000" };
  assert.deepEqual(buildWorkspaceWrite("user", original, draft)!.catalogModels, [
    { provider: "traex", model: "DeepSeek-V4.1-Flash-1214", contextWindow: null },
  ]);
  // Clearing an actual override still sends null.
  original.modelOptions[0] = { ...original.modelOptions[0]!, contextWindow: 64_000 };
  const cleared = emptyConfigDraft();
  cleared.models[snapshotModelKey(0)] = { ...modelRowDraft(original.modelOptions[0]!), contextWindow: "" };
  assert.deepEqual(buildWorkspaceWrite("user", original, cleared)!.catalogModels, [
    { provider: "traex", model: "DeepSeek-V4.1-Flash-1214", contextWindow: null },
  ]);
});

test("pruneDraft drops what a readback already reflects and keeps in-flight edits addressable", () => {
  const before = snapshot();
  const after = structuredClone(before);
  after.values = { model: "new-model", model_provider: "one" };
  after.providers[0] = { ...after.providers[0]!, name: "One renamed" };
  after.modelOptions = [{ index: 0, model: "catalog", provider: "one", readonlyReason: null }];
  const draft = emptyConfigDraft();
  draft.fields.model = "new-model";
  draft.fields.model_provider = "one";
  draft.providers.one = { originalId: "one", value: { ...providerFields(after.providers[0]!), name: "One renamed" } };
  const pruned = pruneDraft(before, after, draft, draft);
  // Everything the readback already contains is pruned: no repeat write.
  assert.deepEqual(pruned, emptyConfigDraft());
  assert.equal(buildWorkspaceWrite("user", after, pruned), null);

  // An in-flight edit made after the write stays in the draft.
  const later = structuredClone(draft);
  later.fields.model = "typed-during-write";
  later.providers.one = { originalId: "one", value: { ...providerFields(after.providers[0]!), name: "Typed during write" } };
  const kept = pruneDraft(before, after, later, draft);
  assert.deepEqual(kept.fields, { model: "typed-during-write" });
  assert.deepEqual(kept.providers["provider:one"], { originalId: "one", value: { ...providerFields(after.providers[0]!), name: "Typed during write" } });

  // A provider removed while the readback has not caught up stays queued.
  const removed = emptyConfigDraft();
  removed.providers.one = { originalId: "one", value: null };
  assert.deepEqual(pruneDraft(before, after, removed, removed).providers, { one: { originalId: "one", value: null } });

  // A patch equal to what was written is dropped; a newer field edit survives.
  const patched = emptyConfigDraft();
  patched.providers.one = { originalId: "one", value: null, patch: { name: "One renamed" } };
  assert.deepEqual(pruneDraft(before, before, patched, patched).providers, {});
  const patchedLater = emptyConfigDraft();
  patchedLater.providers.one = { originalId: "one", value: null, patch: { name: "One renamed", apiKey: "fixture-key" } };
  assert.deepEqual(pruneDraft(before, before, patchedLater, patched).providers.one?.patch, { apiKey: "fixture-key" });

  // A renamed provider keeps its draft keyed to the new readback id and is
  // dropped once the readback already carries the new id.
  const renamed = emptyConfigDraft();
  renamed.providers["provider:one"] = { originalId: "one", value: { ...providerFields(before.providers[0]!), id: "renamed" } };
  const renamedRead = structuredClone(before);
  renamedRead.providers[0] = { ...renamedRead.providers[0]!, id: "renamed" };
  assert.deepEqual(pruneDraft(before, renamedRead, renamed, renamed).providers, {});
  assert.deepEqual(pruneDraft(before, before, renamed, renamed).providers, renamed.providers);

  // A new manual model row moves from `new-model:` to its new `model:` slot and
  // is dropped when the readback matches it exactly.
  const added = emptyConfigDraft();
  added.models[newModelKey(1)] = { index: null, model: "fresh", provider: "one", remove: false, contextWindow: "64000" };
  const addedRead = structuredClone(before);
  addedRead.modelOptions.push({ index: 1, model: "fresh", provider: "one", contextWindow: 64_000, readonlyReason: null });
  const moved = pruneDraft(before, addedRead, added, added);
  assert.deepEqual(moved.models, {});
  const edited = emptyConfigDraft();
  edited.models[newModelKey(1)] = { index: null, model: "fresh", provider: "one", remove: false, contextWindow: "32000" };
  const movedEdit = pruneDraft(before, addedRead, edited, added);
  assert.deepEqual(Object.keys(movedEdit.models), [snapshotModelKey(1)]);
  assert.equal(movedEdit.models[snapshotModelKey(1)]?.contextWindow, "32000");

  // An existing row's context edit survives when the readback has not applied it.
  const context = emptyConfigDraft();
  context.models[snapshotModelKey(0)] = { ...modelRowDraft(before.modelOptions[0]!), contextWindow: "32000" };
  const contextKept = pruneDraft(before, before, context, context);
  assert.equal(contextKept.models[snapshotModelKey(0)]?.contextWindow, "32000");
  const contextRead = structuredClone(before);
  contextRead.modelOptions[0] = { ...contextRead.modelOptions[0]!, contextWindow: 32_000 };
  assert.deepEqual(pruneDraft(before, contextRead, context, context).models, {});
});

test("a cloud thread's Config and Providers sections edit its sandbox User layer, its other sections the project layer", () => {
  const sections = (isThread: boolean, cloudThread = false) =>
    configNavGroups(isThread, cloudThread).flatMap((group) => group.items.map((item) => item.section));
  // Local User config (no thread pinned) is always the local User layer.
  for (const section of sections(false)) {
    assert.equal(configWorkspaceLayer(null, section, false), "user");
    assert.equal(configWorkspaceLayer(null, section, true), "user");
  }
  // A local thread keeps every section on its project layer.
  for (const section of sections(true)) {
    assert.equal(configWorkspaceLayer("local-1", section, false), "thread");
  }
  // A cloud thread's model/provider sections read the sandbox User layer
  // through the thread; its instructions/compact/skills keep the project layer.
  assert.equal(configWorkspaceLayer("cloud-1", "config", true), "user");
  assert.equal(configWorkspaceLayer("cloud-1", "providers", true), "user");
  assert.equal(configWorkspaceLayer("cloud-1", "instructions", true), "thread");
  assert.equal(configWorkspaceLayer("cloud-1", "compact", true), "thread");
  assert.equal(configWorkspaceLayer("cloud-1", "skills", true), "thread");
  // A pinned thread only shows the items that belong to that thread; local-only
  // items (and the groups that would become empty) are not rendered.
  const itemIds = (isThread: boolean, cloudThread = false) =>
    configNavGroups(isThread, cloudThread).flatMap((group) => group.items.map((item) => item.id));
  assert.deepEqual(itemIds(false), [
    "config-section-account", "config-section-config", "config-section-providers",
    "config-sub-execution", "config-section-instructions", "config-section-compact", "config-section-skills",
    "config-section-application", "config-sub-terminal", "config-sub-mobile",
  ]);
  assert.deepEqual(itemIds(true, false), [
    "config-section-config", "config-sub-execution", "config-section-instructions", "config-section-compact", "config-section-skills",
  ]);
  assert.deepEqual(itemIds(true, true), [
    "config-section-config", "config-section-providers", "config-sub-execution", "config-section-instructions", "config-section-compact", "config-section-skills",
  ]);
});

test("an unpinned config request names the selected thread only when the transport can serve it", () => {
  // Desktop: a local selection inherits into the User config; a cloud thread id
  // only names a sandbox app-server and is never sent to the local one.
  assert.equal(configWorkspaceRequestThreadId(null, false, false), null);
  assert.equal(configWorkspaceRequestThreadId("local-1", false, false), "local-1");
  assert.equal(configWorkspaceRequestThreadId("cloud-1", true, false), null);
  // Web: there is no local app-server, so every request must name the selected
  // cloud thread whose sandbox owns the config.
  assert.equal(configWorkspaceRequestThreadId(null, false, true), null);
  assert.equal(configWorkspaceRequestThreadId("cloud-1", true, true), "cloud-1");
  assert.equal(configWorkspaceRequestThreadId("local-1", false, true), "local-1");
});

test("config navigation groups keep the settings entry at four groups and ten items and filter local items from a thread view", () => {
  const user = configNavGroups(false);
  assert.deepEqual(user.map((group) => group.id), ["account", "model", "agent", "application"]);
  assert.deepEqual(user.map((group) => group.items.length), [1, 2, 4, 3]);
  assert.equal(user.flatMap((group) => group.items).some((item) => item.localOnly), false);

  const thread = configNavGroups(true, false);
  assert.deepEqual(thread.map((group) => group.id), ["model", "agent"]);
  assert.deepEqual(thread.map((group) => group.items.length), [1, 4]);
  assert.deepEqual(thread.flatMap((group) => group.items.map((item) => item.id)), [
    "config-section-config", "config-sub-execution", "config-section-instructions", "config-section-compact", "config-section-skills",
  ]);
  // A cloud thread's Providers item edits the sandbox User layer, not the local file.
  const cloud = configNavGroups(true, true);
  assert.deepEqual(cloud.map((group) => group.id), ["model", "agent"]);
  assert.deepEqual(cloud.map((group) => group.items.length), [2, 4]);
  assert.deepEqual(cloud.flatMap((group) => group.items.map((item) => item.id)), [
    "config-section-config", "config-section-providers", "config-sub-execution", "config-section-instructions", "config-section-compact", "config-section-skills",
  ]);
  // Legacy sections map to their default sub-pages; the sub-page is not persisted.
  assert.equal(defaultConfigSubpage("config"), "model");
  assert.equal(defaultConfigSubpage("application"), "appearance");
  assert.equal(defaultConfigSubpage("providers"), null);
  assert.equal(normalizeConfigSubpage("config", "execution"), "execution");
  assert.equal(normalizeConfigSubpage("application", "mobile"), "mobile");
  assert.equal(configNavItem("config", null, false).id, "config-section-config");
  assert.equal(configNavItem("config", "execution", false).id, "config-sub-execution");
  assert.equal(configNavItem("application", "terminal", false).id, "config-sub-terminal");
  // Hidden local-only sections fall back to the first visible thread item.
  assert.equal(configNavItem("application", "terminal", true).id, "config-section-config");
  assert.equal(configNavItem("account", null, true).id, "config-section-config");
  assert.equal(configNavItem("providers", null, true, false).id, "config-section-config");
  assert.equal(configNavItem("providers", null, true, true).id, "config-section-providers");
});
