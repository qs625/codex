import { configT } from "../i18n/catalogs/config";
import type {
  ConfigLayerMetadata,
  ConfigWorkspaceCatalogModelEdit,
  ConfigWorkspaceModelOption,
  ConfigWorkspaceModelSource,
  ConfigWorkspaceProvider,
  ConfigWorkspaceProviderPatchField,
  ConfigWorkspaceProviderFields,
  ConfigWorkspaceReadResponse,
  ConfigWorkspaceScope,
  ConfigWorkspaceWriteParams,
  JsonConfigValue,
  RunModel,
} from "../types";
import { getRunModelLabel } from "./runConfig";

/// Draft for one `model_options` row (existing or new manual entry).
///
/// `source` distinguishes a built-in catalog row (context edits fall back to the
/// catalog when cleared) from a manual entry, and `contextWindow` holds the raw
/// `Context window (tokens)` input string so an empty field stays distinct from
/// an explicit `0`. Context edits are addressed by `(provider, model)` and
/// written through the backend's `catalogModels` mechanism.
type ModelRowDraft = ConfigWorkspaceWriteParams["models"][number] & {
  source?: ConfigWorkspaceModelSource | null;
  contextWindow?: string;
};

export type ConfigDraft = Pick<ConfigWorkspaceWriteParams, "fields"> & {
  providers: Record<string, ConfigWorkspaceWriteParams["providers"][number]>;
  models: Record<string, ModelRowDraft>;
};

export function emptyConfigDraft(): ConfigDraft {
  return { fields: {}, providers: {}, models: {} };
}

/// Left-hand navigation sections of the configuration workspace.
export type ConfigWorkspaceSection =
  | "account"
  | "config"
  | "providers"
  | "instructions"
  | "compact"
  | "skills"
  | "application";

/// Full User-layer navigation order (the settings entry).
export const CONFIG_WORKSPACE_SECTIONS: readonly ConfigWorkspaceSection[] = [
  "account", "config", "providers", "instructions", "compact", "skills", "application",
];

/// Sub-pages that split a legacy section into its own navigation item.
///
/// `config` keeps its id and splits into the model defaults (default subpage)
/// and execution/safety fields; `application` splits into appearance (default),
/// terminal display and the mobile companion connection.
export type ConfigWorkspaceSubpage =
  | "model"
  | "execution"
  | "appearance"
  | "terminal"
  | "mobile";

export type ConfigNavGroupId = "account" | "model" | "agent" | "application";

/// Catalog keys the grouped navigation can render (all plain labels, so the
/// caller's translator needs no interpolation arguments).
export type ConfigNavLabelKey =
  | "account"
  | "cloudAccountTitle"
  | "navGroupModel"
  | "navModels"
  | "providers"
  | "navGroupAgent"
  | "navExecution"
  | "instructions"
  | "navCompact"
  | "skills"
  | "application"
  | "navAppearance"
  | "navTerminal"
  | "navMobile"
  | "localTag"
  | "localTagLabel";

export type ConfigNavItem = {
  /// Stable element id used for `aria-labelledby` and roving focus.
  id: string;
  section: ConfigWorkspaceSection;
  subpage: ConfigWorkspaceSubpage | null;
  labelKey: ConfigNavLabelKey;
  /// True while a thread is pinned and this item still reads the local layer.
  localOnly: boolean;
};

export type ConfigNavGroup = {
  id: ConfigNavGroupId;
  labelKey: ConfigNavLabelKey;
  items: ConfigNavItem[];
};

export function defaultConfigSubpage(section: ConfigWorkspaceSection): ConfigWorkspaceSubpage | null {
  if (section === "config") return "model";
  if (section === "application") return "appearance";
  return null;
}

/// Keep a requested subpage only when it belongs to `section`; otherwise fall
/// back to that section's default subpage. Sections without sub-pages always
/// normalize to `null`.
export function normalizeConfigSubpage(
  section: ConfigWorkspaceSection,
  subpage: ConfigWorkspaceSubpage | null | undefined,
): ConfigWorkspaceSubpage | null {
  if (section === "config") return subpage === "execution" ? "execution" : "model";
  if (section === "application") return subpage === "terminal" || subpage === "mobile" ? subpage : "appearance";
  return null;
}

/// Grouped navigation of the configuration workspace (4 groups, 10 items).
///
/// The legacy section ids still decide which config layer owns the content
/// (see `configWorkspaceLayer`); a pinned thread additionally keeps the local
/// items visible with `localOnly` so the caller can tag them and read the local
/// file when they are selected. A cloud thread's Providers item edits its
/// sandbox User layer, so it is not local-only there.
export function configNavGroups(isThread: boolean, cloudThread = false): ConfigNavGroup[] {
  const providersLocal = isThread && !cloudThread;
  return [
    {
      id: "account",
      labelKey: "account",
      items: [
        { id: "config-section-account", section: "account", subpage: null, labelKey: "cloudAccountTitle", localOnly: isThread },
      ],
    },
    {
      id: "model",
      labelKey: "navGroupModel",
      items: [
        { id: "config-section-config", section: "config", subpage: "model", labelKey: "navModels", localOnly: false },
        { id: "config-section-providers", section: "providers", subpage: null, labelKey: "providers", localOnly: providersLocal },
      ],
    },
    {
      id: "agent",
      labelKey: "navGroupAgent",
      items: [
        { id: "config-sub-execution", section: "config", subpage: "execution", labelKey: "navExecution", localOnly: false },
        { id: "config-section-instructions", section: "instructions", subpage: null, labelKey: "instructions", localOnly: false },
        { id: "config-section-compact", section: "compact", subpage: null, labelKey: "navCompact", localOnly: false },
        { id: "config-section-skills", section: "skills", subpage: null, labelKey: "skills", localOnly: false },
      ],
    },
    {
      id: "application",
      labelKey: "application",
      items: [
        { id: "config-section-application", section: "application", subpage: "appearance", labelKey: "navAppearance", localOnly: isThread },
        { id: "config-sub-terminal", section: "application", subpage: "terminal", labelKey: "navTerminal", localOnly: isThread },
        { id: "config-sub-mobile", section: "application", subpage: "mobile", labelKey: "navMobile", localOnly: isThread },
      ],
    },
  ];
}

export function configNavItem(
  section: ConfigWorkspaceSection,
  subpage: ConfigWorkspaceSubpage | null,
  isThread: boolean,
  cloudThread = false,
): ConfigNavItem {
  const items = configNavGroups(isThread, cloudThread).flatMap((group) => group.items);
  const wanted = subpage ?? defaultConfigSubpage(section);
  return items.find((item) => item.section === section && item.subpage === wanted)
    ?? items.find((item) => item.section === section)
    ?? items[0]!;
}

/// A thread's own config only owns the project layer: model/default fields,
/// instructions, compact and skills. Account, Application and the provider
/// registry are User-layer concepts and are not shown while a thread is pinned.
/// A cloud thread is the exception: its User layer (the sandbox's
/// `$MORPHEUS_HOME/config.toml`) is reachable through the thread's app-server,
/// so its provider registry is shown next to the project-layer sections.
const THREAD_CONFIG_WORKSPACE_SECTIONS: readonly ConfigWorkspaceSection[] = [
  "config", "instructions", "compact", "skills",
];

const CLOUD_THREAD_CONFIG_WORKSPACE_SECTIONS: readonly ConfigWorkspaceSection[] = [
  "config", "providers", "instructions", "compact", "skills",
];

export function configWorkspaceSections(
  scope: ConfigWorkspaceScope,
  cloudThread = false,
): ConfigWorkspaceSection[] {
  if (scope !== "thread") return [...CONFIG_WORKSPACE_SECTIONS];
  const allowed = cloudThread ? CLOUD_THREAD_CONFIG_WORKSPACE_SECTIONS : THREAD_CONFIG_WORKSPACE_SECTIONS;
  return CONFIG_WORKSPACE_SECTIONS.filter((section) => allowed.includes(section));
}

/// Which configuration layer a section edits while a thread is pinned.
///
/// A local thread's sections all edit its project layer. A cloud thread's
/// model/provider settings (Config defaults and the Providers registry) live in
/// the sandbox's User file (`$MORPHEUS_HOME/config.toml`), so those two sections
/// read and write the User layer through that thread; instructions, compact and
/// skills keep reading the thread's project layer.
export function configWorkspaceLayer(
  threadId: string | null,
  section: ConfigWorkspaceSection,
  cloudThread = false,
): ConfigWorkspaceScope {
  if (!threadId) return "user";
  return cloudThread && (section === "config" || section === "providers") ? "user" : "thread";
}

/// The thread id a workspace request names when no thread is pinned.
///
/// The local User config inherits from the selected local thread, so a local
/// selection is passed through. A cloud thread id only names a sandbox
/// app-server: the desktop client must not send it to the local one, while the
/// web client has no local app-server and always addresses the selected cloud
/// thread's sandbox.
export function configWorkspaceRequestThreadId(
  selectedThreadId: string | null,
  selectedIsCloudThread: boolean,
  webRuntime = false,
): string | null {
  if (!selectedThreadId) return null;
  if (webRuntime) return selectedThreadId;
  return selectedIsCloudThread ? null : selectedThreadId;
}

/// Provider retry/timeout fields that are stored as integers. `0` is a real
/// value for the retry counts ("unlimited"), so it must survive round-trips.
export const PROVIDER_RETRY_FIELDS = [
  "requestRetryBaseDelayMs",
  "requestRetryMaxDelayMs",
  "requestMaxRetries",
  "streamMaxRetries",
  "streamIdleTimeoutMs",
] as const;
export type ProviderRetryField = (typeof PROVIDER_RETRY_FIELDS)[number];

export function providerFields(row: ConfigWorkspaceProvider): ConfigWorkspaceProviderFields {
  return {
    id: row.id, name: row.name ?? "", baseUrl: row.baseUrl ?? "",
    wireApi: row.wireApi ?? "responses", envKey: row.envKey,
    requestMaxRetries: row.requestMaxRetries ?? null,
    requestRetryBaseDelayMs: row.requestRetryBaseDelayMs ?? null,
    requestRetryMaxDelayMs: row.requestRetryMaxDelayMs ?? null,
    streamMaxRetries: row.streamMaxRetries ?? null,
    streamIdleTimeoutMs: row.streamIdleTimeoutMs ?? null,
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

/// Whether the user can delete this provider from the workspace.
///
/// Removal deletes the whole `[model_providers.<id>]` entry, so it does not
/// require every field to be editable in place: advanced providers keep their
/// non-safe fields read-only (only safe fields appear in `editableFields`),
/// but they can still be removed from the user layer. Built-in and non-owned
/// providers cannot be removed here.
export function canRemoveProvider(snapshot: ConfigWorkspaceReadResponse, row: ConfigWorkspaceProvider): boolean {
  return isOwnedProvider(snapshot, row);
}

/// Draft key for a snapshot model row, addressed by its position in
/// `snapshot.modelOptions`. Catalog rows carry a `null` index, so position is
/// the only stable identity across the catalog/override/configured mix.
export function snapshotModelKey(position: number): string {
  return `model:${position}`;
}

function modelRowIdentity(row: { provider: string; model: string }): string {
  return JSON.stringify([row.provider, row.model]);
}

/// Content signature of the live model catalog the composer last listed.
///
/// `ConfigWorkspace` uses it to ignore re-renders that hand back an equal list
/// (or an empty list after a failed `model/list`): only a real content change
/// is worth a silent workspace snapshot re-read. Order is not significant —
/// provider rows are projected in their own order by the backend.
export function modelCatalogSignature(models: readonly RunModel[] | undefined): string {
  return JSON.stringify((models ?? [])
    .filter((model) => !model.hidden)
    .map((model) => [model.modelProvider ?? null, model.model, model.contextWindow ?? null])
    .sort((left, right) => JSON.stringify(left).localeCompare(JSON.stringify(right))));
}

/// Fold a silently re-read `model_options` projection into the current
/// snapshot without moving any existing row.
///
/// Draft rows are addressed by position (`model:<position>`), so a catalog
/// refresh must update catalog metadata in place and append newly discovered
/// models at the end; it must never reorder or drop rows (a failed or empty
/// directory keeps the previous list intact). Returns the same snapshot object
/// when nothing changed so callers can skip a re-render.
export function mergeCatalogRefresh(
  snapshot: ConfigWorkspaceReadResponse,
  fresh: readonly ConfigWorkspaceModelOption[],
): ConfigWorkspaceReadResponse {
  const freshByIdentity = new Map(fresh.map((row) => [modelRowIdentity(row), row]));
  let changed = false;
  const seen = new Set<string>();
  const rows = snapshot.modelOptions.map((row) => {
    const identity = modelRowIdentity(row);
    seen.add(identity);
    const next = freshByIdentity.get(identity);
    if (!next || same(next, row)) return row;
    changed = true;
    return next;
  });
  for (const row of fresh) {
    const identity = modelRowIdentity(row);
    if (seen.has(identity)) continue;
    seen.add(identity);
    changed = true;
    rows.push(row);
  }
  return changed ? { ...snapshot, modelOptions: rows } : snapshot;
}

/// Draft key for a newly added manual model row.
export function newModelKey(sequence: number): string {
  return `new-model:${sequence}`;
}

/// A row is catalog-aware (shows the Catalog badge + context placeholder + limit
/// validation) only when the backend marks its source as catalog or override.
/// Rows without an explicit source (legacy / manually configured) are treated
/// as manual rows: editable Model ID, no catalog numbers, no limit check.
export function isCatalogRow(row: { source?: ConfigWorkspaceModelSource | null }): boolean {
  return row.source === "catalog" || row.source === "override";
}

/// Default placeholder values the design shows for the retry/timeout fields.
/// These are display-only; an empty field never writes them back.
export const PROVIDER_RETRY_DEFAULTS: Record<ProviderRetryField, number> = {
  requestRetryBaseDelayMs: 200,
  requestRetryMaxDelayMs: 60_000,
  requestMaxRetries: 5,
  streamMaxRetries: 5,
  streamIdleTimeoutMs: 300_000,
};

/// Parse a retry input string into `null` (clear the key) or a non-negative
/// integer. Returns `"invalid"` when the string is not a non-negative integer so
/// the caller can surface a local error instead of silently coercing.
export function parseNonNegativeIntegerInput(raw: string): number | null | "invalid" {
  const trimmed = raw.trim();
  if (trimmed === "") return null;
  if (!/^\d+$/.test(trimmed)) return "invalid";
  const value = Number(trimmed);
  return Number.isSafeInteger(value) ? value : "invalid";
}

/// Render a stored retry value as the input's display string. `null` (absent)
/// renders empty so the placeholder shows; `0` renders "0" verbatim.
export function retryInputValue(value: number | null | undefined): string {
  return value === null || value === undefined ? "" : String(value);
}

/// Inline per-field errors for the Retries section. Kept separate from the
/// summary list so the component can mark the offending input. `0` is valid for
/// both retry counts ("unlimited"); the two backoff fields and the idle timeout
/// must be strictly positive, and backoff max may not fall below backoff start.
export function retryFieldErrors(
  values: Partial<Record<ProviderRetryField, number | null>>,
): Partial<Record<ProviderRetryField, string>> {
  const errors: Partial<Record<ProviderRetryField, string>> = {};
  for (const field of PROVIDER_RETRY_FIELDS) {
    const value = values[field];
    if (value === null || value === undefined) continue;
    if (!Number.isInteger(value)) { errors[field] = configT("retryMustBeAWholeNumber"); continue; }
    if (field === "requestMaxRetries" || field === "streamMaxRetries") {
      if (value < 0 || value > 100) errors[field] = configT("retryCountMustBeBetween0And100");
    } else if (value <= 0) {
      errors[field] = configT("retryValueMustBePositive");
    }
  }
  const start = values.requestRetryBaseDelayMs;
  const max = values.requestRetryMaxDelayMs;
  if (start != null && max != null && Number.isInteger(start) && Number.isInteger(max) && max < start) {
    errors.requestRetryMaxDelayMs = configT("retryBackoffMaxMustBeAtLeast", { value: start });
  }
  return errors;
}

function same(left: unknown, right: unknown) {
  return JSON.stringify(left) === JSON.stringify(right);
}

/// Default draft for one snapshot model row. Catalog rows carry their catalog
/// numbers + source so the component can render the badge, placeholder and
/// limit check; configured/manual rows leave `contextWindow` empty and stay
/// read-only. A stored `context_window` equal to the catalog default is not an
/// override: it is shown as the empty default so saving clears it.
export function modelRowDraft(row: ConfigWorkspaceModelOption): ModelRowDraft {
  return {
    index: row.index, model: row.model, provider: row.provider, remove: false,
    source: row.source ?? null,
    contextWindow: retryInputValue(isCatalogRow(row) && row.contextWindow === row.catalogContextWindow ? null : row.contextWindow),
  };
}

/// Parse a `Context window (tokens)` input. Empty clears the override (`null`),
/// a positive integer sets it, anything else (non-integer, zero, negative) is
/// `"invalid"` so the caller can surface a local error instead of writing it.
export function parseContextInput(raw: string): number | null | "invalid" {
  const value = parseNonNegativeIntegerInput(raw);
  return value === null || value === "invalid"
    ? value
    : value > 0
      ? value
      : "invalid";
}

/// Per-row upper-limit check for a catalog override. `null` effective max means
/// the catalog exposes no bound (manual/non-active rows), so nothing is flagged.
export function contextLimitError(effectiveMax: number | null | undefined, value: number): string | null {
  if (effectiveMax != null && value > effectiveMax) return configT("contextWindowMustBeAtMost", { value: effectiveMax });
  return null;
}

/// Resolve the context-window override a catalog row actually needs. A value
/// equal to the catalog default is not an override (the catalog already
/// supplies it), so it resolves to `null` and is never written to
/// `model_options`. Manual rows have no catalog default and keep their value.
export function effectiveContextOverride(
  row: Pick<ConfigWorkspaceModelOption, "source" | "catalogContextWindow"> | null | undefined,
  value: number | null,
): number | null {
  if (value === null) return null;
  if (row && isCatalogRow(row) && row.catalogContextWindow === value) return null;
  return value;
}

/// Normalize a provider field value to its wire form. Integer retry fields keep
/// an explicit `0` ("unlimited") and clear only on `null`; text fields clear on
/// an empty string. The patch path uses this so `0` is never coerced into a key
/// removal and text fields never write an empty string.
export function normalizeProviderFieldValue(
  field: ConfigWorkspaceProviderPatchField,
  value: unknown,
): JsonConfigValue {
  if ((PROVIDER_RETRY_FIELDS as readonly string[]).includes(field)) {
    return typeof value === "number" && Number.isFinite(value) ? value : null;
  }
  return typeof value === "string" && value.trim() !== "" ? value : null;
}

export function buildWorkspaceWrite(
  scope: ConfigWorkspaceScope,
  snapshot: ConfigWorkspaceReadResponse,
  draft: ConfigDraft,
): ConfigWorkspaceWriteParams | null {
  if (!snapshot.target) return null;
  const fields = Object.fromEntries(Object.entries(draft.fields).filter(([key, value]) =>
    value === null ? snapshot.values[key] !== undefined
      : snapshot.values[key] === undefined && same(value, fieldFallbackValue(snapshot, key)) ? false
      : !same(value, snapshot.values[key]),
  ));
  const providers = Object.values(draft.providers).filter((change) => {
    if (change.patch) return Object.keys(change.patch).length > 0;
    if (!change.originalId) return change.value !== null;
    if (!change.value) return true;
    const original = snapshot.providers.find((row) =>
      row.id === change.originalId && isOwnedProvider(snapshot, row));
    return !original || !same(providerFields(original), change.value);
  });
  const models: ConfigWorkspaceWriteParams["models"] = [];
  const catalogModels: ConfigWorkspaceCatalogModelEdit[] = [];
  for (const [key, row] of Object.entries(draft.models)) {
    if (key.startsWith("new-model:")) {
      if (row.remove) continue;
      models.push({ index: null, model: row.model, provider: row.provider, remove: false });
      // The `models` add runs first, so a following `catalogModels` edit finds
      // the freshly added entry and only sets its context override.
      const parsed = parseContextInput(row.contextWindow ?? "");
      if (parsed !== "invalid" && parsed !== null) {
        catalogModels.push({ provider: row.provider, model: row.model, contextWindow: parsed });
      }
      continue;
    }
    if (!key.startsWith("model:")) continue;
    const original = snapshot.modelOptions[Number(key.slice("model:".length))];
    if (!original) continue;
    if (row.remove) {
      // Only rows backed by a `model_options` entry (override/manual) can be
      // removed by index; a pure catalog row has nothing to remove.
      if (original.index !== null) models.push({ index: original.index, model: original.model, provider: original.provider, remove: true });
      continue;
    }
    // Catalog/override rows carry a read-only model/provider; only manual rows
    // can be renamed or re-pointed. Either way the model/provider edit is an
    // index-addressed merge that preserves the entry's context override.
    if (!isCatalogRow(original) && original.index !== null
      && (original.model !== row.model || original.provider !== row.provider)) {
      models.push({ index: original.index, model: row.model, provider: row.provider, remove: false });
    }
    // Context edits go through `catalogModels`, addressed by the row's
    // (possibly renamed) `(provider, model)` pair. Empty clears the override,
    // and a value equal to the catalog default is treated as cleared so a
    // redundant override already in config.toml is removed on the next save.
    const parsed = parseContextInput(row.contextWindow ?? retryInputValue(original.contextWindow));
    const nextContext = effectiveContextOverride(original, parsed === "invalid" ? null : parsed);
    if (parsed !== "invalid" && nextContext !== (original.contextWindow ?? null)) {
      catalogModels.push({ provider: row.provider, model: row.model, contextWindow: nextContext });
    }
  }
  // Saving anything also drops stale `context_window` entries that merely
  // repeat the catalog default (they are not overrides). Piggybacked on a real
  // save so an untouched config never shows a spurious unsaved state.
  if (Object.keys(fields).length || providers.length || models.length || catalogModels.length) {
    const edited = new Set(catalogModels.map((edit) => modelRowIdentity(edit)));
    const removed = new Set(models.filter((edit) => edit.remove).map((edit) => modelRowIdentity(edit)));
    for (const row of snapshot.modelOptions) {
      if (row.index === null || !isCatalogRow(row) || row.contextWindow == null
        || row.contextWindow !== row.catalogContextWindow) continue;
      const identity = modelRowIdentity(row);
      if (edited.has(identity) || removed.has(identity)) continue;
      edited.add(identity);
      catalogModels.push({ provider: row.provider, model: row.model, contextWindow: null });
    }
  }
  if (!Object.keys(fields).length && !providers.length && !models.length && !catalogModels.length) return null;
  return { scope, context: snapshot.context, target: snapshot.target, fields, providers, models, catalogModels };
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

/// Rebase a draft onto a freshly read snapshot after an automatic write.
///
/// Autosave writes the draft and re-reads the file; edits the user made while
/// the write was in flight must survive that readback. Anything the new
/// snapshot already reflects is dropped from the draft, provider entries are
/// keyed by the provider's current id (a rename changes its key) and model
/// rows follow their `(provider, model)` identity to the new position.
export function pruneDraft(
  previous: ConfigWorkspaceReadResponse,
  next: ConfigWorkspaceReadResponse,
  draft: ConfigDraft,
  written: ConfigDraft | null = null,
): ConfigDraft {
  const fields = Object.fromEntries(Object.entries(draft.fields).filter(([key, value]) =>
    value === null ? next.values[key] !== undefined : !same(value, next.values[key])));
  const providers: ConfigDraft["providers"] = {};
  for (const [key, change] of Object.entries(draft.providers)) {
    const writtenChange = written
      ? Object.values(written.providers).find((item) => item.originalId === change.originalId && (item.value?.id ?? null) === (change.value?.id ?? null))
        ?? Object.values(written.providers).find((item) => item.originalId === change.originalId && change.originalId !== null)
      : undefined;
    const candidates = new Set([change.originalId, change.value?.id, writtenChange?.value?.id, writtenChange?.originalId]
      .filter((id): id is string => typeof id === "string"));
    const original = next.providers.find((row) => candidates.has(row.id) && isOwnedProvider(next, row));
    if (change.patch) {
      const patch = Object.fromEntries(Object.entries(change.patch).filter(([field, value]) => {
        if (writtenChange?.patch && Object.hasOwn(writtenChange.patch, field) && same(writtenChange.patch[field as ConfigWorkspaceProviderPatchField], value)) return false;
        if (!original || field === "apiKey") return true;
        const current = original[field as keyof ConfigWorkspaceProvider];
        return (PROVIDER_RETRY_FIELDS as readonly string[]).includes(field)
          ? value !== (current ?? null)
          : (value ?? "") !== (current ?? "");
      }));
      if (Object.keys(patch).length) providers[key] = { ...change, patch };
      continue;
    }
    if (!change.value) {
      if (change.originalId && original) providers[key] = change;
      continue;
    }
    if (original && same(providerFields(original), change.value)) continue;
    if (original) { providers[`provider:${original.id}`] = { originalId: original.id, value: change.value }; continue; }
    // The readback may not reflect a rename yet: keep the edit addressed to the
    // original provider so the next write still renames it.
    if (change.originalId) {
      providers[key] = { originalId: change.originalId, value: change.value };
      continue;
    }
    providers[key] = { originalId: null, value: change.value };
  }
  const models: ConfigDraft["models"] = {};
  for (const [key, row] of Object.entries(draft.models)) {
    if (key.startsWith("new-model:")) {
      if (row.remove) continue;
      const position = next.modelOptions.findIndex((item) => !isCatalogRow(item) && item.index !== null
        && item.model === row.model && item.provider === row.provider);
      if (position < 0) { models[key] = row; continue; }
      const original = next.modelOptions[position]!;
      const base = modelRowDraft(original);
      if (row.model === base.model && row.provider === base.provider && (row.contextWindow ?? "") === (base.contextWindow ?? "")) continue;
      models[snapshotModelKey(position)] = { ...base, ...row, index: original.index, source: original.source ?? null };
      continue;
    }
    if (!key.startsWith("model:")) continue;
    const previousRow = previous.modelOptions[Number(key.slice("model:".length))];
    if (!previousRow) continue;
    let position = next.modelOptions.findIndex((item) => !isCatalogRow(item) && item.provider === row.provider && item.model === row.model);
    if (position < 0) position = next.modelOptions.findIndex((item) => item.provider === previousRow.provider && item.model === previousRow.model);
    if (position < 0) continue;
    const original = next.modelOptions[position]!;
    const base = modelRowDraft(original);
    if (row.remove) {
      if (original.index !== null) models[snapshotModelKey(position)] = { ...base, ...row, remove: true, index: original.index, source: original.source ?? null };
      continue;
    }
    if (row.model === base.model && row.provider === base.provider && (row.contextWindow ?? "") === (base.contextWindow ?? "")) continue;
    models[snapshotModelKey(position)] = { ...base, ...row, index: original.index, source: original.source ?? null };
  }
  return { fields, providers, models };
}

export function isValidProviderBaseUrl(value: string): boolean {
  try {
    const url = new URL(value);
    return (
      ["http:", "https:"].includes(url.protocol) &&
      !url.username &&
      !url.password &&
      !url.search &&
      !url.hash
    );
  } catch {
    return false;
  }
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
    const original = snapshot.providers.find((row) => row.id === change.originalId && isOwnedProvider(snapshot, row));
    // A pure removal (no replacement value, no patch) discards the provider, so
    // any historical retry values it carries must not block the removal.
    const removing = change.value === null && !change.patch;
    if (!removing) {
      const retryValues: Partial<Record<ProviderRetryField, number | null>> = {};
      if (original) for (const field of PROVIDER_RETRY_FIELDS) retryValues[field] = original[field] ?? null;
      if (change.value) for (const field of PROVIDER_RETRY_FIELDS) retryValues[field] = change.value[field] ?? null;
      if (change.patch) for (const field of PROVIDER_RETRY_FIELDS) {
        if (Object.hasOwn(change.patch, field)) retryValues[field] = (change.patch[field] as number | null | undefined) ?? null;
      }
      for (const message of Object.values(retryFieldErrors(retryValues))) if (message) errors.push(message);
    }
    if (change.patch) {
      for (const [key, value] of Object.entries(change.patch)) {
        if (key === "apiKey") {
          if (change.originalId && !original?.editableFields?.includes("apiKey")) errors.push(configT("readonly"));
          if (value !== null && (typeof value !== "string" || !value.trim() || value.length > 16_384 || /[\u0000-\u001f\u007f]/.test(value))) errors.push(configT("providerApiKeyInvalid"));
          continue;
        }
        if ((PROVIDER_RETRY_FIELDS as readonly string[]).includes(key)) {
          // Integer retry/timeout patches are validated above via retryFieldErrors;
          // they only need the capability check here.
          if (!original?.editableFields?.includes(key as ConfigWorkspaceProviderPatchField)) errors.push(configT("readonly"));
          continue;
        }
        if (change.value || !["name", "baseUrl", "wireApi"].includes(key) || !original?.editableFields?.includes(key as "name" | "baseUrl" | "wireApi")) errors.push(configT("readonly"));
        if (value === null) continue;
        if (typeof value !== "string") { errors.push(configT("readonly")); continue; }
        if (key === "name" && !value.trim()) errors.push(configT("providerDisplayNameIsRequired"));
        if (key === "baseUrl" && !isValidProviderBaseUrl(value)) {
          errors.push(configT("providerBaseUrlMustBeHttpsWithoutCredentialsOrQueryParameters"));
        }
        if (key === "wireApi" && !["responses", "chat_completions", "azure_chat_completions"].includes(value)) {
          errors.push(configT("providerWireApiInvalid"));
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
    if (!isValidProviderBaseUrl(value.baseUrl)) errors.push(configT("providerBaseUrlMustBeHttpsWithoutCredentialsOrQueryParameters"));
    if (value.envKey && !/^[A-Za-z_][A-Za-z0-9_]*$/.test(value.envKey)) errors.push(configT("environmentKeyMustBeAVariableName"));
  }
  const selectedProvider = Object.hasOwn(draft.fields, "model_provider")
    ? draft.fields.model_provider : snapshot.values.model_provider;
  if (typeof selectedProvider === "string" && !choices.has(selectedProvider)) errors.push(configT("chooseARemainingDefaultProviderBeforeSaving"));
  const selectedImageProvider = Object.hasOwn(draft.fields, "image_provider")
    ? draft.fields.image_provider : snapshot.values.image_provider;
  if (typeof selectedImageProvider === "string" && !choices.has(selectedImageProvider)) errors.push(configT("chooseARemainingImageProviderBeforeSaving"));
  const rows: Array<{ model: string; provider: string; remove: boolean }> = [];
  for (const [key, row] of Object.entries(draft.models)) {
    const isNew = key.startsWith("new-model:");
    const original = isNew ? null
      : key.startsWith("model:") ? snapshot.modelOptions[Number(key.slice("model:".length))] ?? null : null;
    if (!isNew && !original) continue;
    // Context window is validated for every row that carries one: an invalid
    // (non-integer / non-positive) value blocks save, and a catalog row is also
    // checked against its effective upper bound. Manual rows have no limit.
    const parsed = parseContextInput(row.contextWindow ?? (original ? retryInputValue(original.contextWindow) : ""));
    if (parsed === "invalid") errors.push(configT("contextWindowMustBeAPositiveWholeNumber"));
    else if (parsed !== null && original && isCatalogRow(original)) {
      const limit = contextLimitError(original.catalogMaxContextWindow, parsed);
      if (limit) errors.push(limit);
    }
    // Catalog rows are derived, not user entries, so they don't participate in
    // the manual-entry reference/uniqueness checks below.
    if (original && isCatalogRow(original)) continue;
    rows.push({ model: row.model, provider: row.provider, remove: row.remove });
  }
  for (const row of snapshot.modelOptions) {
    if (isCatalogRow(row)) continue;
    const key = snapshotModelKey(snapshot.modelOptions.indexOf(row));
    if (draft.models[key]) continue;
    rows.push({ model: row.model, provider: row.provider, remove: false });
  }
  const pairs = new Set<string>();
  for (const row of rows) {
    if (row.remove) continue;
    if (!row.model.trim() || !choices.has(row.provider)) errors.push(configT("eachModelEntryNeedsAModelAndARemainingProvider"));
    const pair = JSON.stringify([row.model, row.provider]);
    if (pairs.has(pair)) errors.push(configT("modelEntriesMustHaveUniqueProvidermodelPairs"));
    pairs.add(pair);
  }
  for (const key of ["model", "model_provider", "image_provider"]) {
    if (typeof draft.fields[key] === "string" && !(draft.fields[key] as string).trim()) errors.push(configT("fieldCannotBeEmpty", {
      field: key === "model" ? configT("model") : key === "image_provider" ? configT("imageProvider") : configT("provider"),
    }));
  }
  return [...new Set(errors)];
}

export function fieldDraftValue(snapshot: ConfigWorkspaceReadResponse, draft: ConfigDraft, key: string): JsonConfigValue | undefined {
  return Object.hasOwn(draft.fields, key) ? draft.fields[key] : snapshot.values[key];
}

/// Value the form shows when the selected layer does not set `key`: the
/// inherited value when one exists, otherwise the built-in default.
export function fieldFallbackValue(snapshot: ConfigWorkspaceReadResponse, key: string): JsonConfigValue | undefined {
  return snapshot.inheritedValues[key] !== undefined ? snapshot.inheritedValues[key] : snapshot.defaults?.[key];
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
  const selectedImage = fieldDraftValue(snapshot, draft, "image_provider");
  if (typeof selectedImage === "string" && !choices.has(selectedImage)) result.push({
    id: "config-image-provider-reference-error", target: "config-field-image_provider",
    message: configT("missingImageProvider", { provider: selectedImage }),
  });
  const rows = [
    ...snapshot.modelOptions.map((row, position) => ({ key: snapshotModelKey(position), value: draft.models[snapshotModelKey(position)] ?? { ...row, remove: false } })),
    ...Object.entries(draft.models).filter(([key]) => key.startsWith("new-model:")).map(([key, value]) => ({ key, value })),
  ];
  for (const { key, value } of rows) {
    if (isCatalogRow(value) || value.remove || choices.has(value.provider)) continue;
    result.push({
      id: `config-model-reference-error-${key}`, target: `config-model-provider-${key}`,
      message: configT("missingModelProvider", { model: value.model || configT("empty"), provider: value.provider || configT("empty") }),
    });
  }
  return result;
}
