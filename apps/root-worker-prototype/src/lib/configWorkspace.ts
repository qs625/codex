import { configT } from "../i18n/catalogs/config";
import type {
  ConfigLayerMetadata,
  ConfigWorkspaceProvider,
  ConfigWorkspaceProviderFields,
  ConfigWorkspaceReadResponse,
  ConfigWorkspaceScope,
  ConfigWorkspaceWriteParams,
  JsonConfigValue,
  RunModel,
} from "../types";
import { getRunModelLabel } from "./runConfig";

export type ConfigDraft = Pick<ConfigWorkspaceWriteParams, "fields"> & {
  providers: Record<string, ConfigWorkspaceWriteParams["providers"][number]>;
  models: Record<string, ConfigWorkspaceWriteParams["models"][number]>;
};

export function emptyConfigDraft(): ConfigDraft {
  return { fields: {}, providers: {}, models: {} };
}

export function providerFields(row: ConfigWorkspaceProvider): ConfigWorkspaceProviderFields {
  return {
    id: row.id, name: row.name ?? "", baseUrl: row.baseUrl ?? "",
    wireApi: row.wireApi ?? "responses", envKey: row.envKey,
  };
}

export function sourceFile(origin: ConfigLayerMetadata | null | undefined): string | null {
  const source = origin?.name;
  if (!source) return null;
  if ("file" in source) return source.file;
  if (source.type === "project") return `${source.dotCodexFolder}/config.toml`;
  return null;
}

export function sourceLabel(origin: ConfigLayerMetadata | null | undefined): string {
  if (!origin) return configT("builtin");
  const source = origin.name;
  if (source.type === "user") return source.profile ? configT("userProfile", { profile: source.profile }) : configT("user");
  if (source.type === "project") return configT("threadConfigurationSource");
  if (source.type === "sessionFlags") return configT("sessionOverride");
  return configT("managedConfiguration");
}

export function isOwnedProvider(snapshot: ConfigWorkspaceReadResponse, row: ConfigWorkspaceProvider): boolean {
  return row.origin?.name.type === "user"
    && row.origin.name.profile === null
    && row.origin.name.file === snapshot.target?.path;
}

function same(left: unknown, right: unknown) {
  return JSON.stringify(left) === JSON.stringify(right);
}

export function buildWorkspaceWrite(
  scope: ConfigWorkspaceScope,
  snapshot: ConfigWorkspaceReadResponse,
  draft: ConfigDraft,
): ConfigWorkspaceWriteParams | null {
  if (!snapshot.target) return null;
  const fields = Object.fromEntries(Object.entries(draft.fields).filter(([key, value]) =>
    value === null ? snapshot.values[key] !== undefined : !same(value, snapshot.values[key]),
  ));
  const providers = Object.values(draft.providers).filter((change) => {
    if (change.patch) return Object.keys(change.patch).length > 0;
    if (!change.originalId) return change.value !== null;
    if (!change.value) return true;
    const original = snapshot.providers.find((row) =>
      row.id === change.originalId && isOwnedProvider(snapshot, row));
    return !original || !same(providerFields(original), change.value);
  });
  const models = Object.values(draft.models).filter((change) => {
    if (change.index === null) return !change.remove;
    const original = snapshot.modelOptions.find((row) => row.index === change.index);
    return change.remove || original?.model !== change.model || original?.provider !== change.provider;
  });
  if (!Object.keys(fields).length && !providers.length && !models.length) return null;
  return { scope, context: snapshot.context, target: snapshot.target, fields, providers, models };
}

export function draftProviderChoices(snapshot: ConfigWorkspaceReadResponse, draft: ConfigDraft) {
  const choices = new Map<string, string>();
  for (const row of snapshot.providers) {
    const change = isOwnedProvider(snapshot, row)
      ? Object.values(draft.providers).find((edit) => edit.originalId === row.id)
      : undefined;
    if (change && (change.value || !change.patch)) {
      if (change.value) choices.set(change.value.id, change.value.name || change.value.id);
    } else choices.set(row.id, row.name ?? row.id);
  }
  for (const change of Object.values(draft.providers)) {
    if (!change.originalId && change.value) choices.set(change.value.id, change.value.name || change.value.id);
  }
  return choices;
}

export function validateWorkspaceDraft(
  snapshot: ConfigWorkspaceReadResponse,
  draft: ConfigDraft,
  choices: ReadonlyMap<string, string> = draftProviderChoices(snapshot, draft),
): string[] {
  const errors: string[] = [];
  const ownIds = new Map<string, number>();
  for (const row of snapshot.providers.filter((row) => isOwnedProvider(snapshot, row))) {
    const edit = Object.values(draft.providers).find((change) => change.originalId === row.id);
    const id = edit && (edit.value || !edit.patch) ? edit.value?.id : row.id;
    if (id) ownIds.set(id, (ownIds.get(id) ?? 0) + 1);
  }
  const editedIds = new Set<string>();
  for (const change of Object.values(draft.providers)) {
    if (change.patch) {
      const original = snapshot.providers.find((row) => row.id === change.originalId && isOwnedProvider(snapshot, row));
      for (const [key, value] of Object.entries(change.patch)) {
        if (key === "apiKey") {
          if (change.originalId && !original?.editableFields?.includes("apiKey")) errors.push(configT("readonly"));
          if (value !== null && (!value.trim() || value.length > 16_384 || /[\u0000-\u001f\u007f]/.test(value))) errors.push(configT("providerApiKeyInvalid"));
          continue;
        }
        if (change.value || !["name", "baseUrl"].includes(key) || !original?.editableFields?.includes(key as "name" | "baseUrl")) errors.push(configT("readonly"));
        if (value === null) continue;
        if (key === "name" && !value.trim()) errors.push(configT("providerDisplayNameIsRequired"));
        if (key === "baseUrl") {
          try {
            const url = new URL(value);
            if (!["http:", "https:"].includes(url.protocol) || url.username || url.password || url.search || url.hash) throw new Error();
          } catch { errors.push(configT("providerBaseUrlMustBeHttpsWithoutCredentialsOrQueryParameters")); }
        }
      }
      if (!change.value) continue;
    }
    const value = change.value;
    if (!value) continue;
    if (!/^[a-z0-9][a-z0-9._-]*$/.test(value.id)) errors.push(configT("providerIdMustBeALowercaseRegistryKey"));
    if (editedIds.has(value.id) || (ownIds.get(value.id) ?? 0) > (change.originalId ? 1 : 0)) errors.push(configT("providerIdMustBeUnique"));
    editedIds.add(value.id);
    if (!value.name.trim()) errors.push(configT("providerDisplayNameIsRequired"));
    try {
      const url = new URL(value.baseUrl);
      if (!["http:", "https:"].includes(url.protocol) || url.username || url.password || url.search || url.hash) throw new Error();
    } catch { errors.push(configT("providerBaseUrlMustBeHttpsWithoutCredentialsOrQueryParameters")); }
    if (value.envKey && !/^[A-Za-z_][A-Za-z0-9_]*$/.test(value.envKey)) errors.push(configT("environmentKeyMustBeAVariableName"));
  }
  const selectedProvider = Object.hasOwn(draft.fields, "model_provider")
    ? draft.fields.model_provider : snapshot.values.model_provider;
  if (typeof selectedProvider === "string" && !choices.has(selectedProvider)) errors.push(configT("chooseARemainingDefaultProviderBeforeSaving"));
  const rows = snapshot.modelOptions.map((row) => draft.models[`model:${row.index}`] ?? { ...row, remove: false });
  rows.push(...Object.values(draft.models).filter((row) => row.index === null).map((row) => ({ ...row, readonlyReason: null })));
  const pairs = new Set<string>();
  for (const row of rows) {
    if (row.remove) continue;
    if (!row.model.trim() || !choices.has(row.provider)) errors.push(configT("eachModelEntryNeedsAModelAndARemainingProvider"));
    const pair = JSON.stringify([row.model, row.provider]);
    if (pairs.has(pair)) errors.push(configT("modelEntriesMustHaveUniqueProvidermodelPairs"));
    pairs.add(pair);
  }
  for (const key of ["model", "model_provider"]) {
    if (typeof draft.fields[key] === "string" && !(draft.fields[key] as string).trim()) errors.push(configT("fieldCannotBeEmpty", { field: key === "model" ? configT("model") : configT("provider") }));
  }
  return [...new Set(errors)];
}

export function fieldDraftValue(snapshot: ConfigWorkspaceReadResponse, draft: ConfigDraft, key: string): JsonConfigValue | undefined {
  return Object.hasOwn(draft.fields, key) ? draft.fields[key] : snapshot.values[key];
}

export function workspaceModelChoices(snapshot: ConfigWorkspaceReadResponse, draft: ConfigDraft, models: readonly RunModel[]) {
  const providerValue = fieldDraftValue(snapshot, draft, "model_provider");
  const provider = typeof providerValue === "string" ? providerValue
    : typeof snapshot.inheritedValues.model_provider === "string" ? snapshot.inheritedValues.model_provider : null;
  const grouped = new Map<string, Map<string | null, string>>();
  for (const model of models) {
    if (model.hidden || (provider !== null && model.modelProvider !== provider)) continue;
    const providers = grouped.get(model.model) ?? new Map<string | null, string>();
    providers.set(model.modelProvider ?? null, getRunModelLabel(model));
    grouped.set(model.model, providers);
  }
  const choices = new Map([...grouped].map(([model, providers]) => [model, [...providers.values()].join(" / ")]));
  const catalogCount = choices.size;
  const current = fieldDraftValue(snapshot, draft, "model");
  if (typeof current === "string" && !choices.has(current)) {
    choices.set(current, configT("currentCustomModel", { model: current }));
  }
  return { choices, catalogCount, provider };
}

export function workspaceReferenceErrors(
  snapshot: ConfigWorkspaceReadResponse,
  draft: ConfigDraft,
  choices: ReadonlyMap<string, string> = draftProviderChoices(snapshot, draft),
) {
  const result: Array<{ id: string; target: string; message: string }> = [];
  const selected = fieldDraftValue(snapshot, draft, "model_provider");
  if (typeof selected === "string" && !choices.has(selected)) result.push({
    id: "config-provider-reference-error", target: "config-field-model_provider",
    message: configT("missingDefaultProvider", { provider: selected }),
  });
  const rows = [
    ...snapshot.modelOptions.map((row) => ({ key: `model:${row.index}`, value: draft.models[`model:${row.index}`] ?? { ...row, remove: false } })),
    ...Object.entries(draft.models).filter(([, row]) => row.index === null).map(([key, value]) => ({ key, value })),
  ];
  for (const { key, value } of rows) {
    if (!value.remove && !choices.has(value.provider)) result.push({
      id: `config-model-reference-error-${key}`, target: `config-model-provider-${key}`,
      message: configT("missingModelProvider", { model: value.model || configT("empty"), provider: value.provider || configT("empty") }),
    });
  }
  return result;
}
