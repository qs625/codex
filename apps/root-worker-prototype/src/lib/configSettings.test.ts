import test from "node:test";
import assert from "node:assert/strict";

import type { ModelOptionEntry } from "./configSettings";
import {
  buildConfigInventory,
  buildGlobalSettingsSections,
  buildConfigSaveParams,
  buildResourceOverview,
  buildSettingsConfigState,
  createProviderRegistryEntry,
  getUnsetDraftValue,
  isProviderRegistryDirty,
  isSettingsDirty,
  resetModelOptionDrafts,
  resetFieldDrafts,
  resetProviderRegistryDrafts,
  updateFieldDraft,
  validateSettingsDrafts,
} from "./configSettings";
import type { ConfigReadResponse } from "../types";

function readResponse(
  config: ConfigReadResponse["config"],
  overrides: Partial<ConfigReadResponse> = {},
): ConfigReadResponse {
  return {
    config,
    origins: {
      model: {
        name: {
          type: "user",
          file: "/home/.morpheus/config.toml",
          profile: null,
        },
        version: "v1",
      },
      sandbox_mode: {
        name: { type: "project", dotCodexFolder: "/work/.morpheus" },
        version: "project-v1",
      },
      ...overrides.origins,
    },
    layers: [
      {
        name: {
          type: "user",
          file: "/home/.morpheus/config.toml",
          profile: null,
        },
        version: "v1",
        config: {},
        disabledReason: null,
      },
      ...(overrides.layers ?? []),
    ],
  };
}


// Test-only helper mirroring the azure-chat model-option shape the settings UI
// writes; ModelHub no longer has a dedicated entry factory.
function createAzureModelOptionEntry(
  existing: ModelOptionEntry[],
): ModelOptionEntry {
  const provider = `azure-gpt${existing.length === 0 ? "" : `-${existing.length}`}`;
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
    maxTokens: "",
    isNew: true,
    isDeleted: false,
    raw: {},
  };
}

test("buildSettingsConfigState maps supported global config fields", () => {
  const state = buildSettingsConfigState(
    readResponse({
      model: "gpt-5",
      model_provider: "openai",
      approval_policy: "on-request",
      sandbox_mode: "workspace-write",
      desktop: { appearanceTheme: "dark" },
    }),
  );

  assert.equal(state.userConfigPath, "/home/.morpheus/config.toml");
  assert.equal(state.userVersion, "v1");
  assert.equal(
    state.fields.find((field) => field.keyPath === "model")?.draftValue,
    "gpt-5",
  );
  assert.equal(
    state.fields.find((field) => field.keyPath === "model")?.section,
    "defaults",
  );
  assert.equal(
    state.fields.find((field) => field.keyPath === "desktop.appearanceTheme")
      ?.draftValue,
    "dark",
  );
  assert.equal(
    state.fields.find((field) => field.keyPath === "sandbox_mode")?.originLabel,
    "Project",
  );
  assert.equal(state.forcedLoginMethod, null);
});

test("buildSettingsConfigState reads only supported forced_login_method values", () => {
  assert.equal(
    buildSettingsConfigState(
      readResponse({ forced_login_method: "chatgpt" }),
    ).forcedLoginMethod,
    "chatgpt",
  );
  assert.equal(
    buildSettingsConfigState(readResponse({ forced_login_method: "api" }))
      .forcedLoginMethod,
    "api",
  );
  for (const value of ["", "other", true, 1, null]) {
    assert.equal(
      buildSettingsConfigState(
        readResponse({ forced_login_method: value }),
      ).forcedLoginMethod,
      null,
    );
  }
});

test("buildConfigSaveParams saves multiple dirty fields with reloadUserConfig", () => {
  const state = buildSettingsConfigState(
    readResponse({
      model: "gpt-5",
      approval_policy: "on-request",
    }),
  );
  const fields = updateFieldDraft(
    updateFieldDraft(state.fields, "model", "gpt-5.1"),
    "approval_policy",
    "never",
  );

  const params = buildConfigSaveParams(fields, state.userVersion);

  assert.deepEqual(params, {
    edits: [
      { keyPath: "model", value: "gpt-5.1", mergeStrategy: "replace" },
      { keyPath: "approval_policy", value: "never", mergeStrategy: "replace" },
    ],
    expectedVersion: "v1",
    reloadUserConfig: true,
  });
});

test("model default edits do not request runtime config reload", () => {
  const state = buildSettingsConfigState(
    readResponse({
      model_reasoning_effort: "medium",
      model_verbosity: "medium",
    }),
  );
  const fields = updateFieldDraft(
    updateFieldDraft(state.fields, "model_reasoning_effort", "high"),
    "model_verbosity",
    "low",
  );

  const params = buildConfigSaveParams(fields, state.userVersion);

  assert.deepEqual(params, {
    edits: [
      {
        keyPath: "model_reasoning_effort",
        value: "high",
        mergeStrategy: "replace",
      },
      {
        keyPath: "model_verbosity",
        value: "low",
        mergeStrategy: "replace",
      },
    ],
    expectedVersion: "v1",
    reloadUserConfig: false,
  });
});

test("configured model options are saved as catalog entries without changing global model", () => {
  const state = buildSettingsConfigState(
    readResponse({
      model: "gpt-5",
      model_provider: "openai",
      model_options: [
        {
          model: "gpt-5.5-2026-04-24",
          provider: "azure-gpt",
          base_url: "https://example.invalid/api/azure/chat",
          wire_api: "azure_chat_completions",
          ak: "abc",
          query_params: { region: "cn" },
          context_window: 200000,
        },
      ],
    }),
  );

  const modelOption = state.modelOptions[0];
  assert.equal(modelOption?.provider, "azure-gpt");
  assert.equal(modelOption?.model, "gpt-5.5-2026-04-24");
  assert.equal(modelOption?.contextWindow, "200000");

  const modelOptions = state.modelOptions.map((entry) =>
    entry.id === modelOption?.id
      ? { ...entry, model: "gpt-5.5-2026-05-01", maxTokens: "8192" }
      : entry,
  );
  const params = buildConfigSaveParams(
    state.fields,
    state.userVersion,
    state.providerRegistry,
    modelOptions,
  );

  assert.deepEqual(params?.edits, [
    {
      keyPath: "model_options",
      mergeStrategy: "replace",
      value: [
        {
          model: "gpt-5.5-2026-05-01",
          provider: "azure-gpt",
          base_url: "https://example.invalid/api/azure/chat",
          wire_api: "azure_chat_completions",
          ak: "abc",
          query_params: { region: "cn" },
          context_window: 200000,
          max_tokens: 8192,
        },
      ],
    },
  ]);
  assert.equal(
    params?.edits.some((edit) => edit.keyPath === "model"),
    false,
  );
  assert.equal(
    params?.edits.some((edit) => edit.keyPath === "model_provider"),
    false,
  );
  assert.equal(params?.reloadUserConfig, false);
});

test("custom provider registry writes provider paths and rejects reserved ids", () => {
  const state = buildSettingsConfigState(
    readResponse({
      model_providers: {
        openai: {
          name: "OpenAI",
          wire_api: "responses",
        },
        corp: {
          name: "Corp Gateway",
          base_url: "https://corp.example.invalid/v1",
          wire_api: "responses",
          env_key: "CORP_API_KEY",
        },
      },
    }),
  );

  assert.deepEqual(
    state.providerRegistry.map((entry) => entry.effectiveId),
    ["corp"],
  );

  const providerRegistry = state.providerRegistry.map((entry) => ({
    ...entry,
    draftId: "corp-east",
    baseUrl: "https://east.example.invalid/v1",
  }));
  const params = buildConfigSaveParams(
    state.fields,
    state.userVersion,
    providerRegistry,
    state.modelOptions,
  );

  assert.deepEqual(params?.edits, [
    { keyPath: "model_providers.corp", value: null, mergeStrategy: "replace" },
    {
      keyPath: "model_providers.corp-east",
      mergeStrategy: "replace",
      value: {
        name: "Corp Gateway",
        base_url: "https://east.example.invalid/v1",
        wire_api: "responses",
        env_key: "CORP_API_KEY",
      },
    },
  ]);
  assert.deepEqual(
    validateSettingsDrafts(
      [{ ...providerRegistry[0]!, draftId: "openai" }],
      state.modelOptions,
    ),
    ['Provider id "openai" is reserved.'],
  );
});

test("custom provider registry rename is dirty even when value is unchanged", () => {
  const state = buildSettingsConfigState(
    readResponse({
      model_providers: {
        corp: {
          name: "Corp Gateway",
          base_url: "https://corp.example.invalid/v1",
          wire_api: "responses",
          env_key: "CORP_API_KEY",
        },
      },
    }),
  );
  const providerRegistry = state.providerRegistry.map((entry) => ({
    ...entry,
    draftId: "corp2",
  }));

  assert.equal(isProviderRegistryDirty(providerRegistry), true);
  assert.deepEqual(
    buildConfigSaveParams(
      state.fields,
      state.userVersion,
      providerRegistry,
      state.modelOptions,
    )?.edits,
    [
      {
        keyPath: "model_providers.corp",
        value: null,
        mergeStrategy: "replace",
      },
      {
        keyPath: "model_providers.corp2",
        mergeStrategy: "replace",
        value: {
          name: "Corp Gateway",
          base_url: "https://corp.example.invalid/v1",
          wire_api: "responses",
          env_key: "CORP_API_KEY",
        },
      },
    ],
  );
});

test("config save params combine field and editable catalog edits in stable order", () => {
  const state = buildSettingsConfigState(
    readResponse({
      approval_policy: "on-request",
      model_options: [{ model: "gpt-5.5", provider: "azure-gpt" }],
      model_providers: {
        corp: {
          name: "Corp Gateway",
          base_url: "https://corp.example.invalid/v1",
          wire_api: "responses",
        },
      },
    }),
  );
  const fields = updateFieldDraft(state.fields, "approval_policy", "never");
  const providerRegistry = state.providerRegistry.map((entry) => ({
    ...entry,
    draftId: "corp-east",
  }));
  const modelOptions = state.modelOptions.map((entry) => ({
    ...entry,
    model: "gpt-5.5-latest",
  }));

  const params = buildConfigSaveParams(
    fields,
    state.userVersion,
    providerRegistry,
    modelOptions,
  );

  assert.deepEqual(params?.edits, [
    { keyPath: "approval_policy", value: "never", mergeStrategy: "replace" },
    { keyPath: "model_providers.corp", value: null, mergeStrategy: "replace" },
    {
      keyPath: "model_providers.corp-east",
      mergeStrategy: "replace",
      value: {
        name: "Corp Gateway",
        base_url: "https://corp.example.invalid/v1",
        wire_api: "responses",
      },
    },
    {
      keyPath: "model_options",
      mergeStrategy: "replace",
      value: [{ model: "gpt-5.5-latest", provider: "azure-gpt" }],
    },
  ]);
  assert.equal(params?.reloadUserConfig, true);
});

test("inline model option providers are not duplicated as custom registry entries", () => {
  const state = buildSettingsConfigState(
    readResponse({
      model_options: [
        {
          model: "gpt-5.5-2026-04-24",
          provider: "azure-gpt",
          base_url: "https://example.invalid/azure",
        },
      ],
      model_providers: {
        "azure-gpt": {
          name: "azure-gpt",
          base_url: "https://example.invalid/azure",
          wire_api: "azure_chat_completions",
        },
        "corp": {
          name: "Corp Gateway",
          base_url: "https://corp.example.invalid/v1",
          wire_api: "responses",
        },
      },
    }),
  );

  assert.deepEqual(
    state.providerRegistry.map((entry) => entry.effectiveId),
    ["corp"],
  );
});

test("real custom provider with same id as inline model option remains visible", () => {
  const state = buildSettingsConfigState(
    readResponse({
      model_options: [
        {
          model: "gpt-5.5-2026-04-24",
          provider: "azure-gpt",
          base_url: "https://example.invalid/azure",
          ak: "inline-ak",
        },
      ],
      model_providers: {
        "azure-gpt": {
          name: "azure-gpt",
          base_url: "https://gateway.example.invalid/v1",
          wire_api: "azure_chat_completions",
          env_key: "AZURE_API_KEY",
        },
      },
    }),
  );

  assert.deepEqual(
    state.providerRegistry.map((entry) => entry.effectiveId),
    ["azure-gpt"],
  );
});

test("provider registry preserves advanced fields as readonly", () => {
  const state = buildSettingsConfigState(
    readResponse({
      model_providers: {
        corp: {
          name: "Corp Gateway",
          base_url: "https://corp.example.invalid/v1",
          wire_api: "responses",
          query_params: { tenant: "codex" },
        },
      },
    }),
  );
  const entry = state.providerRegistry[0];

  assert.equal(entry?.isReadonly, true);
  assert.equal(isProviderRegistryDirty(state.providerRegistry), false);
  assert.equal(
    buildConfigSaveParams(
      state.fields,
      state.userVersion,
      state.providerRegistry,
      state.modelOptions,
    ),
    null,
  );
});

test("unset draft values clear config paths", () => {
  const state = buildSettingsConfigState(readResponse({ model: "gpt-5" }));
  const fields = updateFieldDraft(state.fields, "model", getUnsetDraftValue());

  const params = buildConfigSaveParams(fields, state.userVersion);

  assert.equal(params?.edits[0]?.value, null);
});

test("write failure can keep dirty drafts by leaving helper state untouched", () => {
  const state = buildSettingsConfigState(readResponse({ model: "gpt-5" }));
  const fields = updateFieldDraft(state.fields, "model", "gpt-5.1");

  assert.equal(isSettingsDirty(fields), true);
  assert.equal(
    fields.find((field) => field.keyPath === "model")?.draftValue,
    "gpt-5.1",
  );
});

test("resetFieldDrafts reverts dirty fields to effective values", () => {
  const state = buildSettingsConfigState(readResponse({ model: "gpt-5" }));
  const fields = updateFieldDraft(state.fields, "model", "gpt-5.1");

  assert.equal(isSettingsDirty(fields), true);
  assert.equal(isSettingsDirty(resetFieldDrafts(fields)), false);
});

test("reset helpers restore provider and model catalog drafts", () => {
  const state = buildSettingsConfigState(
    readResponse({
      model_options: [{ model: "a", provider: "azure-gpt" }],
      model_providers: {
        corp: {
          name: "Corp",
          base_url: "https://corp.example.invalid/v1",
          wire_api: "responses",
        },
      },
    }),
  );
  const providerDrafts = [
    { ...state.providerRegistry[0]!, name: "Changed" },
    createProviderRegistryEntry(state.providerRegistry),
  ];
  const modelDrafts = [
    { ...state.modelOptions[0]!, model: "changed" },
    createAzureModelOptionEntry(state.modelOptions),
  ];

  assert.equal(resetProviderRegistryDrafts(providerDrafts).length, 1);
  assert.equal(resetProviderRegistryDrafts(providerDrafts)[0]?.name, "Corp");
  assert.equal(resetModelOptionDrafts(modelDrafts).length, 1);
  assert.equal(resetModelOptionDrafts(modelDrafts)[0]?.model, "a");
});

test("missing optional fields and unsupported nested values do not crash", () => {
  const state = buildSettingsConfigState(
    readResponse({
      approval_policy: {
        granular: {
          sandbox_approval: true,
          rules: true,
          skill_approval: true,
          request_permissions: false,
          mcp_elicitations: true,
        },
      },
    }),
  );

  const model = state.fields.find((field) => field.keyPath === "model");
  const approval = state.fields.find(
    (field) => field.keyPath === "approval_policy",
  );

  assert.equal(model?.draftValue, getUnsetDraftValue());
  assert.equal(approval?.isUnsupported, true);
  assert.match(approval?.unsupportedValue ?? "", /granular/);
});

test("unsupported text field objects and arrays stay readonly and unsaved", () => {
  const objectState = buildSettingsConfigState(
    readResponse({
      model: { unexpected: "nested" },
    }),
  );
  const objectModel = objectState.fields.find(
    (field) => field.keyPath === "model",
  );

  assert.equal(objectModel?.isUnsupported, true);
  assert.match(objectModel?.unsupportedValue ?? "", /nested/);
  assert.equal(
    buildConfigSaveParams(objectState.fields, objectState.userVersion),
    null,
  );

  const arrayState = buildSettingsConfigState(
    readResponse({
      model_provider: ["openai"],
    }),
  );
  const arrayProvider = arrayState.fields.find(
    (field) => field.keyPath === "model_provider",
  );

  assert.equal(arrayProvider?.isUnsupported, true);
  assert.match(arrayProvider?.unsupportedValue ?? "", /openai/);
  assert.equal(
    buildConfigSaveParams(arrayState.fields, arrayState.userVersion),
    null,
  );
});

test("global settings sections keep model defaults outside provider registry", () => {
  const state = buildSettingsConfigState(
    readResponse({
      model_provider: "azure",
      sandbox_mode: "workspace-write",
      desktop: { appearanceTheme: "dark" },
    }),
  );
  const sections = buildGlobalSettingsSections(state.fields);

  assert.deepEqual(
    sections.map((section) => section.id),
    ["defaults", "execution", "desktop"],
  );
  assert.equal(
    sections.some((section) =>
      section.fields.some((field) => field.keyPath === "model_provider"),
    ),
    true,
  );
});

test("model option validation rejects empty models and non-positive windows", () => {
  const entry = {
    ...createAzureModelOptionEntry([]),
    model: "",
    provider: "azure-gpt",
    contextWindow: "0",
  };

  assert.deepEqual(validateSettingsDrafts([], [entry]), [
    "Configured model id is required.",
    "Configured model context window must be positive.",
  ]);
});

test("config inventory includes unknown nested effective config with origins", () => {
  const state = buildSettingsConfigState(
    readResponse(
      {
        model: "gpt-5",
        workflow: {
          approval: {
            enabled: true,
            reviewers: ["alice", "bob"],
          },
        },
        desktop: {
          appearanceTheme: "dark",
          customSidebarWidth: 320,
        },
      },
      {
        origins: {
          "workflow": {
            name: { type: "project", dotCodexFolder: "/work/.morpheus" },
            version: "project-v1",
          },
          "desktop.customSidebarWidth": {
            name: {
              type: "user",
              file: "/home/.morpheus/config.toml",
              profile: null,
            },
            version: "v1",
          },
        },
      },
    ),
  );

  const workflowEnabled = state.configInventory.find(
    (row) => row.keyPath === "workflow.approval.enabled",
  );
  const reviewers = state.configInventory.find(
    (row) => row.keyPath === "workflow.approval.reviewers",
  );
  const customDesktop = state.configInventory.find(
    (row) => row.keyPath === "desktop.customSidebarWidth",
  );

  assert.equal(workflowEnabled?.summary, "true");
  assert.equal(workflowEnabled?.originLabel, "Project");
  assert.equal(reviewers?.valueType, "array");
  assert.match(reviewers?.detail ?? "", /alice/);
  assert.equal(customDesktop?.summary, "320");
  assert.equal(customDesktop?.originLabel, "User");
  assert.equal(
    state.configInventory.find((row) => row.keyPath === "model")?.isEditable,
    true,
  );
});

test("resource overview derives global project and effective resource config", () => {
  const overview = buildResourceOverview(
    readResponse(
      {
        agents: { reviewer: { model: "gpt-5.4" } },
        memory: { enabled: true },
      },
      {
        layers: [
          {
            name: {
              type: "user",
              file: "/home/.morpheus/config.toml",
              profile: null,
            },
            version: "user-v1",
            config: {
              skills: { enabled: ["ui-design"] },
            },
            disabledReason: null,
          },
          {
            name: { type: "project", dotCodexFolder: "/work/.morpheus" },
            version: "project-v1",
            config: {
              agents: { owner: { model: "gpt-5.6" } },
              memory: { project: true },
            },
            disabledReason: null,
          },
        ],
      },
    ),
  );

  assert.deepEqual(
    overview.map((section) => section.id),
    ["global", "project", "effective"],
  );
  assert.equal(
    overview
      .find((section) => section.id === "global")
      ?.rows.some((row) => row.keyPath === "skills"),
    true,
  );
  assert.equal(
    overview
      .find((section) => section.id === "project")
      ?.rows.some((row) => row.keyPath === "agents"),
    true,
  );
  assert.equal(
    overview
      .find((section) => section.id === "effective")
      ?.rows.some((row) => row.keyPath === "memory"),
    true,
  );
});

test("readonly inventory rows never become save edits", () => {
  const state = buildSettingsConfigState(
    readResponse({
      model: "gpt-5",
      unknown_runtime: { enabled: true },
    }),
  );
  const rows = buildConfigInventory(
    readResponse({
      model: "gpt-5",
      unknown_runtime: { enabled: true },
    }),
  );

  assert.equal(
    rows.some((row) => row.keyPath === "unknown_runtime.enabled"),
    true,
  );
  assert.equal(
    buildConfigSaveParams(
      state.fields,
      state.userVersion,
      state.providerRegistry,
      state.modelOptions,
    ),
    null,
  );
});
