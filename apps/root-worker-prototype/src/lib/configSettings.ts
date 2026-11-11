import { configT } from "../i18n/catalogs/config";
import type {
  ConfigBatchWriteParams,
  ConfigEdit,
  ConfigLayer,
  ConfigLayerMetadata,
  ConfigReadResponse,
  JsonConfigValue,
} from "../types";

type ConfigFieldKind = "text" | "select";

type ConfigFieldDefinition = {
  keyPath: string;
  label: string;
  section: "defaults" | "execution" | "desktop";
  kind: ConfigFieldKind;
  options?: Array<{ value: string; label: string }>;
  placeholder?: string;
  unsetLabel?: string;
};

export type ConfigFieldState = ConfigFieldDefinition & {
  effectiveValue: string;
  draftValue: string;
  originLabel: string;
  isUnsupported: boolean;
  unsupportedValue: string | null;
};

export type SettingsConfigState = {
  fields: ConfigFieldState[];
  providerRegistry: ProviderRegistryEntry[];
  modelOptions: ModelOptionEntry[];
  configInventory: ConfigInventoryRow[];
  resourceOverview: ResourceOverviewSection[];
  userConfigPath: string | null;
  userVersion: string | null;
};

export type SettingsFieldSection = {
  id: "defaults" | "execution" | "desktop";
  title: string;
  fields: ConfigFieldState[];
};

export type ProviderRegistryEntry = {
  id: string;
  effectiveId: string;
  draftId: string;
  name: string;
  baseUrl: string;
  wireApi: string;
  envKey: string;
  isNew: boolean;
  isDeleted: boolean;
  isReadonly: boolean;
  readonlyReason: string | null;
  raw: Record<string, JsonConfigValue | undefined>;
};

export type ModelOptionEntry = {
  id: string;
  index: number | null;
  model: string;
  provider: string;
  baseUrl: string;
  wireApi: string;
  ak: string;
  envKey: string;
  contextWindow: string;
  maxContextWindow: string;
  autoCompactTokenLimit: string;
  maxTokens: string;
  isNew: boolean;
  isDeleted: boolean;
  raw: Record<string, JsonConfigValue | undefined>;
};

export type ConfigInventoryRow = {
  keyPath: string;
  valueType: string;
  summary: string;
  detail: string | null;
  originLabel: string;
  isEditable: boolean;
};

export type ResourceOverviewSection = {
  id: "global" | "project" | "effective";
  title: string;
  rows: ResourceOverviewRow[];
};

export type ResourceOverviewRow = {
  keyPath: string;
  label: string;
  summary: string;
  detail: string | null;
  sourceLabel: string;
  isEmpty: boolean;
};

type EditableConfigCatalog = {
  providerRegistry: ProviderRegistryEntry[];
  modelOptions: ModelOptionEntry[];
};

const UNSET_VALUE = "__codex_unset__";
const BUILT_IN_PROVIDER_IDS = new Set([
  "openai",
  "amazon-bedrock",
  "ollama",
  "ollama-chat",
  "lmstudio",
]);
const PROVIDER_ID_PATTERN = /^[a-z0-9][a-z0-9._-]*$/;
const WIRE_API_OPTIONS = new Set([
  "responses",
  "chat_completions",
  "azure_chat_completions",
]);
const CONFIG_INVENTORY_LIMIT = 180;
const RESOURCE_KEY_PATHS = [
  "agents",
  "agent_types",
  "skills",
  "plugins",
  "mcp_servers",
  "memory",
  "memory_consolidation",
  "memory_consolidation_thread",
  "tools.skills",
  "tools.plugins",
];
const RUNTIME_REFRESHABLE_CONFIG_KEY_PREFIXES = [
  "approval_policy",
  "sandbox_mode",
  "sandbox_workspace_write",
  "default_permissions",
  "permissions",
  "apps",
  "tool_suggest",
  "tools",
  "hooks",
];
const supportedConfigFields = (): ConfigFieldDefinition[] => [
  {
    keyPath: "model",
    label: configT("defaultModel"),
    section: "defaults",
    kind: "text",
    placeholder: configT("noGlobalDefault"),
    unsetLabel: configT("configDefault"),
  },
  {
    keyPath: "model_provider",
    label: configT("defaultProvider"),
    section: "defaults",
    kind: "text",
    placeholder: configT("noGlobalDefault"),
    unsetLabel: configT("configDefault"),
  },
  {
    keyPath: "model_reasoning_effort",
    label: configT("defaultReasoningEffort"),
    section: "defaults",
    kind: "select",
    unsetLabel: configT("configDefault"),
    options: [
      { value: "none", label: configT("none") },
      { value: "minimal", label: configT("minimal") },
      { value: "low", label: configT("low") },
      { value: "medium", label: configT("medium") },
      { value: "high", label: configT("high") },
      { value: "xhigh", label: configT("xhigh") },
      { value: "max", label: configT("max") },
      { value: "ultra", label: configT("ultra") },
    ],
  },
  {
    keyPath: "model_verbosity",
    label: configT("defaultVerbosity"),
    section: "defaults",
    kind: "select",
    unsetLabel: configT("configDefault"),
    options: [
      { value: "low", label: configT("low") },
      { value: "medium", label: configT("medium") },
      { value: "high", label: configT("high") },
    ],
  },
  {
    keyPath: "approval_policy",
    label: configT("approvalPolicy"),
    section: "execution",
    kind: "select",
    unsetLabel: configT("configDefault"),
    options: [
      { value: "untrusted", label: configT("untrusted") },
      { value: "on-failure", label: configT("onFailure") },
      { value: "on-request", label: configT("onRequest") },
      { value: "never", label: configT("never") },
    ],
  },
  {
    keyPath: "sandbox_mode",
    label: configT("sandboxMode"),
    section: "execution",
    kind: "select",
    unsetLabel: configT("configDefault"),
    options: [
      { value: "read-only", label: configT("readOnly") },
      { value: "workspace-write", label: configT("workspaceWrite") },
      { value: "danger-full-access", label: configT("dangerFullAccess") },
    ],
  },
  {
    keyPath: "web_search",
    label: configT("webSearch"),
    section: "execution",
    kind: "select",
    unsetLabel: configT("configDefault"),
    options: [
      { value: "disabled", label: configT("disabled") },
      { value: "cached", label: configT("cached") },
      { value: "live", label: configT("live") },
    ],
  },
  {
    keyPath: "desktop.appearanceTheme",
    label: configT("appearanceTheme"),
    section: "desktop",
    kind: "select",
    unsetLabel: configT("unset"),
    options: [
      { value: "system", label: configT("system") },
      { value: "light", label: configT("light") },
      { value: "dark", label: configT("dark") },
    ],
  },
];

const configSectionLabels = (): Record<SettingsFieldSection["id"], string> => ({
  defaults: configT("threadDefaults"),
  execution: configT("execution"),
  desktop: configT("desktop"),
});

export function buildSettingsConfigState(
  response: ConfigReadResponse,
): SettingsConfigState {
  const fields = supportedConfigFields().map((definition) =>
    buildFieldState(definition, response),
  );
  const catalog = buildEditableConfigCatalog(response);
  return {
    fields,
    providerRegistry: catalog.providerRegistry,
    modelOptions: catalog.modelOptions,
    configInventory: buildConfigInventory(response, fields),
    resourceOverview: buildResourceOverview(response),
    userConfigPath: findUserConfigPath(response.layers, response.origins),
    userVersion: findUserConfigVersion(response.layers, response.origins),
  };
}

export function buildConfigInventory(
  response: ConfigReadResponse,
  fields: ConfigFieldState[] = [],
): ConfigInventoryRow[] {
  const editablePaths = new Set(fields.map((field) => field.keyPath));
  const rows: ConfigInventoryRow[] = [];
  for (const key of Object.keys(response.config).sort((left, right) =>
    left.localeCompare(right),
  )) {
    flattenConfigValue(
      key,
      response.config[key],
      response,
      editablePaths,
      rows,
    );
    if (rows.length >= CONFIG_INVENTORY_LIMIT) {
      rows.push({
        keyPath: "...",
        valueType: "truncated",
        summary: configT("inventoryLimit", { count: CONFIG_INVENTORY_LIMIT }),
        detail: null,
        originLabel: configT("effectiveConfig"),
        isEditable: false,
      });
      break;
    }
  }
  return rows;
}

export function buildResourceOverview(
  response: ConfigReadResponse,
): ResourceOverviewSection[] {
  const globalRows = resourceRowsFromLayers(response.layers, "global");
  const projectRows = resourceRowsFromLayers(response.layers, "project");
  const effectiveRows = resourceRowsFromConfig(
    response.config,
    configT("effectiveConfig"),
  );

  return [
    {
      id: "global",
      title: configT("globalResources"),
      rows: globalRows.length > 0 ? globalRows : [emptyResourceRow(configT("global"))],
    },
    {
      id: "project",
      title: configT("projectResources"),
      rows:
        projectRows.length > 0 ? projectRows : [emptyResourceRow(configT("project"))],
    },
    {
      id: "effective",
      title: configT("effectiveResourceConfig"),
      rows:
        effectiveRows.length > 0
          ? effectiveRows
          : [emptyResourceRow(configT("effectiveConfig"))],
    },
  ];
}

function buildEditableConfigCatalog(
  response: ConfigReadResponse,
): EditableConfigCatalog {
  return {
    providerRegistry: projectProviderRegistry(response),
    modelOptions: projectModelOptions(response),
  };
}

function projectProviderRegistry(
  response: ConfigReadResponse,
): ProviderRegistryEntry[] {
  const value = response.config.model_providers;
  if (!isJsonObject(value)) {
    return [];
  }
  const inlineModelProviders = inlineModelOptionProviderIds(response);
  return Object.entries(value).flatMap(([id, provider]) => {
    if (
      BUILT_IN_PROVIDER_IDS.has(id) ||
      !isJsonObject(provider) ||
      isInlineModelOptionProvider(id, provider, inlineModelProviders)
    ) {
      return [];
    }
    return [providerEntryFromRaw(id, provider, false)];
  });
}

function projectModelOptions(response: ConfigReadResponse): ModelOptionEntry[] {
  const value = response.config.model_options;
  if (!Array.isArray(value)) {
    return [];
  }
  return value
    .map((option, index) =>
      isJsonObject(option)
        ? modelOptionEntryFromRaw(index, option, false)
        : null,
    )
    .filter((option): option is ModelOptionEntry => option != null);
}

export function buildGlobalSettingsSections(
  fields: ConfigFieldState[],
): SettingsFieldSection[] {
  return (["defaults", "execution", "desktop"] as const)
    .map((section) => ({
      id: section,
      title: configSectionLabels()[section],
      fields: fields.filter((field) => field.section === section),
    }))
    .filter((section) => section.fields.length > 0);
}

export function buildConfigSaveParams(
  fields: ConfigFieldState[],
  expectedVersion: string | null,
  providerRegistry: ProviderRegistryEntry[] = [],
  modelOptions: ModelOptionEntry[] = [],
): ConfigBatchWriteParams | null {
  const fieldEdits = fields
    .filter(
      (field) =>
        !field.isUnsupported && field.draftValue !== field.effectiveValue,
    )
    .map((field) => ({
      keyPath: field.keyPath,
      value: valueFromDraft(field.draftValue),
      mergeStrategy: "replace" as const,
    }));
  const edits = [
    ...fieldEdits,
    ...buildEditableConfigCatalogEdits({
      providerRegistry,
      modelOptions,
    }),
  ];

  if (edits.length === 0) {
    return null;
  }

  return {
    edits,
    expectedVersion,
    reloadUserConfig: edits.some((edit) =>
      isRuntimeRefreshableConfigKey(edit.keyPath),
    ),
  };
}

export function updateFieldDraft(
  fields: ConfigFieldState[],
  keyPath: string,
  draftValue: string,
): ConfigFieldState[] {
  return fields.map((field) =>
    field.keyPath === keyPath ? { ...field, draftValue } : field,
  );
}

export function resetFieldDrafts(
  fields: ConfigFieldState[],
): ConfigFieldState[] {
  return fields.map((field) => ({
    ...field,
    draftValue: field.effectiveValue,
  }));
}

export function isSettingsDirty(fields: ConfigFieldState[]) {
  return fields.some(
    (field) =>
      !field.isUnsupported && field.draftValue !== field.effectiveValue,
  );
}

export function isProviderRegistryDirty(
  providerRegistry: ProviderRegistryEntry[],
) {
  return editableConfigCatalogIsDirty({
    providerRegistry,
    modelOptions: [],
  });
}

export function isModelOptionsDirty(modelOptions: ModelOptionEntry[]) {
  return editableConfigCatalogIsDirty({
    providerRegistry: [],
    modelOptions,
  });
}

function isRuntimeRefreshableConfigKey(keyPath: string) {
  return RUNTIME_REFRESHABLE_CONFIG_KEY_PREFIXES.some(
    (prefix) => keyPath === prefix || keyPath.startsWith(`${prefix}.`),
  );
}

export function validateSettingsDrafts(
  providerRegistry: ProviderRegistryEntry[],
  modelOptions: ModelOptionEntry[],
): string[] {
  return validateEditableConfigCatalog({
    providerRegistry,
    modelOptions,
  });
}

function validateEditableConfigCatalog(
  catalog: EditableConfigCatalog,
): string[] {
  const errors: string[] = [];
  const providerIds = new Set<string>();
  for (const entry of catalog.providerRegistry) {
    if (entry.isDeleted) {
      continue;
    }
    const id = entry.draftId.trim();
    if (!id) {
      errors.push(configT("providerIdIsRequired"));
    } else if (!PROVIDER_ID_PATTERN.test(id)) {
      errors.push(
        configT("providerKeyInvalid", { id }),
      );
    } else if (BUILT_IN_PROVIDER_IDS.has(id)) {
      errors.push(configT("providerKeyReserved", { id }));
    } else if (providerIds.has(id)) {
      errors.push(configT("providerKeyDuplicate", { id }));
    }
    providerIds.add(id);
    if (!entry.name.trim()) {
      errors.push(
        configT("providerNeedsName", { id: id || entry.effectiveId }),
      );
    }
    if (!entry.baseUrl.trim()) {
      errors.push(configT("providerNeedsUrl", { id: id || entry.effectiveId }));
    }
    if (!WIRE_API_OPTIONS.has(entry.wireApi)) {
      errors.push(
        configT("providerWireUnsupported", { id: id || entry.effectiveId }),
      );
    }
  }

  const modelPairs = new Set<string>();
  for (const entry of catalog.modelOptions) {
    if (entry.isDeleted) {
      continue;
    }
    const provider = entry.provider.trim();
    const model = entry.model.trim();
    if (!provider) {
      errors.push(configT("configuredModelProviderIsRequired"));
    } else if (BUILT_IN_PROVIDER_IDS.has(provider) && provider !== "openai") {
      errors.push(configT("modelProviderReserved", { provider }));
    }
    if (!model) {
      errors.push(configT("configuredModelIdIsRequired"));
    }
    const pair = `${provider}/${model}`;
    if (provider && model && modelPairs.has(pair)) {
      errors.push(configT("modelDuplicate", { model: pair }));
    }
    modelPairs.add(pair);
    for (const [label, value] of [
      [configT("contextWindowLimit"), entry.contextWindow],
      [configT("maxContextWindowLimit"), entry.maxContextWindow],
      [configT("autoCompactTokenLimit"), entry.autoCompactTokenLimit],
      [configT("maxTokensLimit"), entry.maxTokens],
    ] as const) {
      if (
        value.trim() &&
        (!/^\d+$/.test(value.trim()) || Number(value.trim()) <= 0)
      ) {
        errors.push(
          configT("modelPositive", { model: model || configT("configuredModel"), label }),
        );
      }
    }
    if (entry.wireApi.trim() && !WIRE_API_OPTIONS.has(entry.wireApi)) {
      errors.push(
        configT("modelWireUnsupported", { model: model || configT("configuredModel") }),
      );
    }
  }

  return errors;
}

export function createProviderRegistryEntry(
  existing: ProviderRegistryEntry[],
): ProviderRegistryEntry {
  const draftId = nextUniqueId(
    "custom-provider",
    new Set(existing.map((entry) => entry.draftId)),
  );
  return {
    id: `new-provider:${draftId}`,
    effectiveId: draftId,
    draftId,
    name: configT("customProvider2"),
    baseUrl: "",
    wireApi: "responses",
    envKey: "",
    isNew: true,
    isDeleted: false,
    isReadonly: false,
    readonlyReason: null,
    raw: {},
  };
}

export function createModelHubOptionEntry(
  existing: ModelOptionEntry[],
): ModelOptionEntry {
  const provider = nextUniqueId(
    "modelhub-gpt",
    new Set(existing.map((entry) => entry.provider)),
  );
  return {
    id: `new-model:${provider}`,
    index: null,
    model: "",
    provider,
    baseUrl: "",
    wireApi: "azure_chat_completions",
    ak: "",
    envKey: "",
    contextWindow: "",
    maxContextWindow: "",
    autoCompactTokenLimit: "",
    maxTokens: "",
    isNew: true,
    isDeleted: false,
    raw: {},
  };
}

export function resetProviderRegistryDrafts(
  entries: ProviderRegistryEntry[],
): ProviderRegistryEntry[] {
  return resetEditableConfigCatalog({
    providerRegistry: entries,
    modelOptions: [],
  }).providerRegistry;
}

export function resetModelOptionDrafts(
  entries: ModelOptionEntry[],
): ModelOptionEntry[] {
  return resetEditableConfigCatalog({
    providerRegistry: [],
    modelOptions: entries,
  }).modelOptions;
}

export function getUnsetDraftValue() {
  return UNSET_VALUE;
}

function buildFieldState(
  definition: ConfigFieldDefinition,
  response: ConfigReadResponse,
): ConfigFieldState {
  const value = valueAtPath(response.config, definition.keyPath);
  const scalar = scalarConfigValue(value);
  const isUnset = value === undefined || value === null;
  const supportsValue =
    isUnset ||
    (definition.kind === "text" && scalar !== null) ||
    (definition.kind === "select" &&
      definition.options?.some((option) => option.value === scalar) === true);
  const effectiveValue = isUnset || scalar === null ? UNSET_VALUE : scalar;

  return {
    ...definition,
    effectiveValue,
    draftValue: effectiveValue,
    originLabel: originLabel(response.origins[definition.keyPath]),
    isUnsupported: !supportsValue,
    unsupportedValue: supportsValue ? null : formatConfigValue(value),
  };
}

function valueAtPath(
  root: Record<string, JsonConfigValue | undefined>,
  keyPath: string,
): JsonConfigValue | undefined {
  let current: JsonConfigValue | undefined = root;
  for (const segment of keyPath.split(".")) {
    if (!current || typeof current !== "object" || Array.isArray(current)) {
      return undefined;
    }
    current = current[segment];
  }
  return current;
}

function flattenConfigValue(
  keyPath: string,
  value: JsonConfigValue | undefined,
  response: ConfigReadResponse,
  editablePaths: Set<string>,
  rows: ConfigInventoryRow[],
) {
  if (rows.length >= CONFIG_INVENTORY_LIMIT) {
    return;
  }
  if (isJsonObject(value)) {
    const entries = Object.entries(value).filter(
      ([, entryValue]) => entryValue !== undefined,
    );
    if (entries.length === 0) {
      rows.push(configInventoryRow(keyPath, value, response, editablePaths));
      return;
    }
    for (const [key, entryValue] of entries.sort(([left], [right]) =>
      left.localeCompare(right),
    )) {
      flattenConfigValue(
        `${keyPath}.${key}`,
        entryValue,
        response,
        editablePaths,
        rows,
      );
      if (rows.length >= CONFIG_INVENTORY_LIMIT) {
        return;
      }
    }
    return;
  }
  rows.push(configInventoryRow(keyPath, value, response, editablePaths));
}

function configInventoryRow(
  keyPath: string,
  value: JsonConfigValue | undefined,
  response: ConfigReadResponse,
  editablePaths: Set<string>,
): ConfigInventoryRow {
  const summary = summarizeConfigValue(value);
  return {
    keyPath,
    valueType: configValueType(value),
    summary,
    detail: detailConfigValue(value, summary),
    originLabel: originLabel(originForPath(response.origins, keyPath)),
    isEditable: editablePaths.has(keyPath),
  };
}

function originForPath(
  origins: ConfigReadResponse["origins"],
  keyPath: string,
): ConfigLayerMetadata | undefined {
  let current = keyPath;
  while (current) {
    const origin = origins[current];
    if (origin) {
      return origin;
    }
    const dot = current.lastIndexOf(".");
    current = dot === -1 ? "" : current.slice(0, dot);
  }
  return undefined;
}

function resourceRowsFromLayers(
  layers: ConfigLayer[] | null,
  scope: "global" | "project",
): ResourceOverviewRow[] {
  if (!layers) {
    return [];
  }
  return layers.flatMap((layer) => {
    if (scope === "global" && !isGlobalLayer(layer)) {
      return [];
    }
    if (scope === "project" && layer.name.type !== "project") {
      return [];
    }
    if (!isJsonObject(layer.config)) {
      return [];
    }
    return resourceRowsFromConfig(layer.config, layerLabel(layer));
  });
}

function resourceRowsFromConfig(
  config: Record<string, JsonConfigValue | undefined>,
  sourceLabel: string,
): ResourceOverviewRow[] {
  return RESOURCE_KEY_PATHS.flatMap((keyPath) => {
    const value = valueAtPath(config, keyPath);
    if (value === undefined) {
      return [];
    }
    return [resourceOverviewRow(keyPath, value, sourceLabel)];
  });
}

function resourceOverviewRow(
  keyPath: string,
  value: JsonConfigValue | undefined,
  sourceLabel: string,
): ResourceOverviewRow {
  const summary = summarizeConfigValue(value);
  return {
    keyPath,
    label: resourceLabel(keyPath),
    summary,
    detail: detailConfigValue(value, summary),
    sourceLabel,
    isEmpty: false,
  };
}

function emptyResourceRow(sourceLabel: string): ResourceOverviewRow {
  return {
    keyPath: "",
    label: configT("noResourceConfig"),
    summary:
      configT("noAgentsSkillsPluginsOrMemoryConfigFoundInThisLayer"),
    detail: null,
    sourceLabel,
    isEmpty: true,
  };
}

function isGlobalLayer(layer: ConfigLayer) {
  return layer.name.type === "user" || layer.name.type === "system";
}

function layerLabel(layer: ConfigLayer) {
  const label = originLabel({ name: layer.name, version: layer.version });
  return layer.disabledReason ? configT("resourceDisabled", { label }) : label;
}

function resourceLabel(keyPath: string) {
  switch (keyPath) {
    case "agents":
    case "agent_types":
      return configT("agents");
    case "skills":
    case "tools.skills":
      return configT("skills");
    case "plugins":
    case "tools.plugins":
      return configT("plugins");
    case "memory":
    case "memory_consolidation":
    case "memory_consolidation_thread":
      return configT("memory");
    case "mcp_servers":
      return configT("mcpServers");
    default:
      return keyPath;
  }
}

function summarizeConfigValue(value: JsonConfigValue | undefined): string {
  if (value === undefined) {
    return configT("unset");
  }
  if (value === null) {
    return "null";
  }
  if (typeof value === "string") {
    return truncate(value || '""', 160);
  }
  if (typeof value === "number" || typeof value === "boolean") {
    return String(value);
  }
  if (Array.isArray(value)) {
    return configT("items", { count: value.length });
  }
  const keys = Object.keys(value).filter((key) => value[key] !== undefined);
  if (keys.length === 0) {
    return configT("emptyObject");
  }
  return configT("keys", { count: keys.length, keys: truncate(keys.slice(0, 8).join(", "), 120) });
}

function detailConfigValue(
  value: JsonConfigValue | undefined,
  summary: string,
): string | null {
  if (value === undefined) {
    return null;
  }
  if (typeof value !== "object" || value === null) {
    return summary.length > 90 ? summary : null;
  }
  return JSON.stringify(sortJson(value), null, 2);
}

function configValueType(value: JsonConfigValue | undefined) {
  if (value === undefined) {
    return "unset";
  }
  if (value === null) {
    return "null";
  }
  if (Array.isArray(value)) {
    return "array";
  }
  return typeof value;
}

function truncate(value: string, maxLength: number) {
  return value.length > maxLength
    ? `${value.slice(0, maxLength - 3)}...`
    : value;
}

function scalarConfigValue(value: JsonConfigValue | undefined): string | null {
  if (value === undefined || value === null) {
    return null;
  }
  if (typeof value === "string") {
    return value;
  }
  if (typeof value === "number" || typeof value === "boolean") {
    return String(value);
  }
  return null;
}

function valueFromDraft(value: string): JsonConfigValue {
  return value === UNSET_VALUE ? null : value;
}

function originLabel(metadata: ConfigLayerMetadata | undefined) {
  const source = metadata?.name;
  if (!source) {
    return configT("default2");
  }
  switch (source.type) {
    case "user":
      return source.profile ? configT("userProfile", { profile: source.profile }) : configT("user");
    case "project":
      return configT("project");
    case "system":
      return configT("system");
    case "mdm":
    case "legacyManagedConfigTomlFromFile":
    case "legacyManagedConfigTomlFromMdm":
      return configT("managed");
    case "sessionFlags":
      return configT("session");
    default:
      return "Config";
  }
}

function findUserConfigPath(
  layers: ConfigLayer[] | null,
  origins: Record<string, ConfigLayerMetadata | undefined>,
) {
  const userLayer = layers?.find((layer) => layer.name.type === "user");
  if (userLayer?.name.type === "user") {
    return userLayer.name.file;
  }
  for (const metadata of Object.values(origins)) {
    if (metadata?.name.type === "user") {
      return metadata.name.file;
    }
  }
  return null;
}

function findUserConfigVersion(
  layers: ConfigLayer[] | null,
  origins: Record<string, ConfigLayerMetadata | undefined>,
) {
  const userLayer = layers?.find((layer) => layer.name.type === "user");
  if (userLayer?.name.type === "user") {
    return userLayer.version;
  }
  for (const metadata of Object.values(origins)) {
    if (metadata?.name.type === "user") {
      return metadata.version;
    }
  }
  return null;
}

function formatConfigValue(value: JsonConfigValue | undefined) {
  if (value === undefined) {
    return configT("unset");
  }
  try {
    return JSON.stringify(value);
  } catch {
    return String(value);
  }
}

function providerEntryFromRaw(
  id: string,
  raw: Record<string, JsonConfigValue | undefined>,
  isNew: boolean,
): ProviderRegistryEntry {
  const hasAdvancedFields = Object.keys(raw).some(
    (key) => !["name", "base_url", "wire_api", "env_key"].includes(key),
  );
  return {
    id,
    effectiveId: id,
    draftId: id,
    name: stringValue(raw.name),
    baseUrl: stringValue(raw.base_url),
    wireApi: stringValue(raw.wire_api) || "responses",
    envKey: stringValue(raw.env_key),
    isNew,
    isDeleted: false,
    isReadonly: hasAdvancedFields,
    readonlyReason: hasAdvancedFields
      ? configT("containsAdvancedProviderFields")
      : null,
    raw: { ...raw },
  };
}

function modelOptionEntryFromRaw(
  index: number,
  raw: Record<string, JsonConfigValue | undefined>,
  isNew: boolean,
): ModelOptionEntry {
  return {
    id: `${index}:${stringValue(raw.provider)}:${stringValue(raw.model)}`,
    index,
    model: stringValue(raw.model),
    provider: stringValue(raw.provider),
    baseUrl: stringValue(raw.base_url),
    wireApi: stringValue(raw.wire_api),
    ak: stringValue(raw.ak),
    envKey: stringValue(raw.env_key),
    contextWindow: stringValue(raw.context_window),
    maxContextWindow: stringValue(raw.max_context_window),
    autoCompactTokenLimit: stringValue(raw.auto_compact_token_limit),
    maxTokens: stringValue(raw.max_tokens),
    isNew,
    isDeleted: false,
    raw: { ...raw },
  };
}

function buildProviderRegistryEdits(providerRegistry: ProviderRegistryEntry[]) {
  return providerRegistry
    .filter((entry) => providerEntryDirty(entry))
    .flatMap((entry) => {
      const oldPath = `model_providers.${entry.effectiveId}`;
      if (entry.isDeleted) {
        return entry.isNew
          ? []
          : [
              {
                keyPath: oldPath,
                value: null,
                mergeStrategy: "replace" as const,
              },
            ];
      }
      const nextId = entry.draftId.trim();
      const nextValue = providerValueFromEntry(entry);
      if (!entry.isNew && nextId !== entry.effectiveId) {
        return [
          { keyPath: oldPath, value: null, mergeStrategy: "replace" as const },
          {
            keyPath: `model_providers.${nextId}`,
            value: nextValue,
            mergeStrategy: "replace" as const,
          },
        ];
      }
      return [
        {
          keyPath: `model_providers.${nextId}`,
          value: nextValue,
          mergeStrategy: "replace" as const,
        },
      ];
    });
}

function buildEditableConfigCatalogEdits(
  catalog: EditableConfigCatalog,
): ConfigEdit[] {
  return [
    ...buildProviderRegistryEdits(catalog.providerRegistry),
    ...buildModelOptionsEdits(catalog.modelOptions),
  ];
}

function resetEditableConfigCatalog(
  catalog: EditableConfigCatalog,
): EditableConfigCatalog {
  return {
    providerRegistry: catalog.providerRegistry
      .filter((entry) => !entry.isNew)
      .map((entry) =>
        providerEntryFromRaw(entry.effectiveId, entry.raw, false),
      ),
    modelOptions: catalog.modelOptions
      .filter((entry) => !entry.isNew)
      .map((entry, fallbackIndex) =>
        modelOptionEntryFromRaw(entry.index ?? fallbackIndex, entry.raw, false),
      ),
  };
}

function editableConfigCatalogIsDirty(catalog: EditableConfigCatalog) {
  return (
    catalog.providerRegistry.some((entry) => providerEntryDirty(entry)) ||
    catalog.modelOptions.some((entry) => modelOptionDirty(entry))
  );
}

function buildModelOptionsEdits(modelOptions: ModelOptionEntry[]) {
  if (!isModelOptionsDirty(modelOptions)) {
    return [];
  }
  return [
    {
      keyPath: "model_options",
      value: modelOptions
        .filter((entry) => !entry.isDeleted)
        .map((entry) => modelOptionValueFromEntry(entry)),
      mergeStrategy: "replace" as const,
    },
  ];
}

function providerValueFromEntry(entry: ProviderRegistryEntry): JsonConfigValue {
  return cleanObject({
    ...entry.raw,
    name: entry.name.trim(),
    base_url: entry.baseUrl.trim(),
    wire_api: entry.wireApi,
    env_key: entry.envKey.trim() || undefined,
  });
}

function modelOptionValueFromEntry(entry: ModelOptionEntry): JsonConfigValue {
  return cleanObject({
    ...entry.raw,
    model: entry.model.trim(),
    provider: entry.provider.trim(),
    base_url: entry.baseUrl.trim() || undefined,
    wire_api: entry.wireApi.trim() || undefined,
    ak: entry.ak.trim() || undefined,
    env_key: entry.envKey.trim() || undefined,
    context_window: numberOrUndefined(entry.contextWindow),
    max_context_window: numberOrUndefined(entry.maxContextWindow),
    auto_compact_token_limit: numberOrUndefined(entry.autoCompactTokenLimit),
    max_tokens: numberOrUndefined(entry.maxTokens),
  });
}

function providerEntryDirty(entry: ProviderRegistryEntry) {
  if (entry.isDeleted) {
    return true;
  }
  if (entry.isReadonly) {
    return false;
  }
  if (!entry.isNew && entry.draftId.trim() !== entry.effectiveId) {
    return true;
  }
  return stableJson(providerValueFromEntry(entry)) !== stableJson(entry.raw);
}

function modelOptionDirty(entry: ModelOptionEntry) {
  if (entry.isDeleted) {
    return true;
  }
  return stableJson(modelOptionValueFromEntry(entry)) !== stableJson(entry.raw);
}

function stringValue(value: JsonConfigValue | undefined): string {
  if (typeof value === "string") {
    return value;
  }
  if (typeof value === "number" || typeof value === "boolean") {
    return String(value);
  }
  return "";
}

function numberOrUndefined(value: string) {
  const trimmed = value.trim();
  return trimmed ? Number(trimmed) : undefined;
}

function cleanObject(
  value: Record<string, JsonConfigValue | undefined>,
): Record<string, JsonConfigValue | undefined> {
  return Object.fromEntries(
    Object.entries(value).filter(
      ([, entryValue]) => entryValue !== undefined && entryValue !== "",
    ),
  );
}

function isJsonObject(
  value: JsonConfigValue | undefined,
): value is Record<string, JsonConfigValue | undefined> {
  return value != null && typeof value === "object" && !Array.isArray(value);
}

function inlineModelOptionProviderIds(response: ConfigReadResponse) {
  const ids = new Map<string, Set<string>>();
  const modelOptions = response.config.model_options;
  if (!Array.isArray(modelOptions)) {
    return ids;
  }
  for (const option of modelOptions) {
    if (!isJsonObject(option) || !option.base_url) {
      continue;
    }
    const provider = stringValue(option.provider);
    if (provider) {
      const synthesizedProvider = synthesizedProviderFromModelOption(
        provider,
        option,
      );
      const existing = ids.get(provider) ?? new Set<string>();
      existing.add(stableJson(synthesizedProvider));
      ids.set(provider, existing);
    }
  }
  return ids;
}

function isInlineModelOptionProvider(
  id: string,
  provider: Record<string, JsonConfigValue | undefined>,
  inlineModelProviders: Map<string, Set<string>>,
) {
  return (
    inlineModelProviders
      .get(id)
      ?.has(stableJson(cleanObject({ ...provider }))) === true
  );
}

function synthesizedProviderFromModelOption(
  provider: string,
  option: Record<string, JsonConfigValue | undefined>,
) {
  const queryParams = queryParamsFromModelOption(option);
  return cleanObject({
    name: provider,
    base_url: option.base_url,
    env_key: option.env_key,
    env_key_instructions: option.env_key_instructions,
    experimental_bearer_token: option.experimental_bearer_token,
    wire_api: option.wire_api ?? "azure_chat_completions",
    query_params: queryParams,
    http_headers: option.http_headers,
    env_http_headers: option.env_http_headers,
    request_max_retries: option.request_max_retries,
    stream_max_retries: option.stream_max_retries,
    stream_idle_timeout_ms: option.stream_idle_timeout_ms,
    websocket_connect_timeout_ms: option.websocket_connect_timeout_ms,
  });
}

function queryParamsFromModelOption(
  option: Record<string, JsonConfigValue | undefined>,
) {
  const queryParams = isJsonObject(option.query_params)
    ? { ...option.query_params }
    : {};
  const ak = stringValue(option.ak);
  if (ak) {
    queryParams.ak = ak;
  }
  return Object.keys(queryParams).length > 0 ? queryParams : undefined;
}

function stableJson(value: unknown) {
  return JSON.stringify(sortJson(value));
}

function sortJson(value: unknown): unknown {
  if (Array.isArray(value)) {
    return value.map((entry) => sortJson(entry));
  }
  if (!value || typeof value !== "object") {
    return value;
  }
  return Object.fromEntries(
    Object.entries(value)
      .sort(([left], [right]) => left.localeCompare(right))
      .map(([key, entryValue]) => [key, sortJson(entryValue)]),
  );
}

function nextUniqueId(base: string, existing: Set<string>) {
  if (!existing.has(base)) {
    return base;
  }
  let suffix = 2;
  while (existing.has(`${base}-${suffix}`)) {
    suffix += 1;
  }
  return `${base}-${suffix}`;
}
