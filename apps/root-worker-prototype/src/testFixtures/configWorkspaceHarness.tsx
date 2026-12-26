import { useRef, useState } from "react";
import { createRoot } from "react-dom/client";
import "../theme.css";
import "../styles.css";
import "../ui-primitives.css";
import { ConfigWorkspace, type ConfigWorkspaceHandle } from "../components/ConfigWorkspace";
import { RunConfigPicker } from "../components/RunConfigPicker";
import { NewThreadPopover } from "../components/Panels";
import { useRunConfigController } from "../components/useRunConfigController";
import { localeStore } from "../i18n";
import { LocaleProvider } from "../i18n/react";
import type { RunModel, Thread } from "../types";
import type { ConfigWorkspaceProviderPatchField, ConfigWorkspaceReadParams, ConfigWorkspaceReadResponse, ConfigWorkspaceWriteParams } from "../types";

// Exercise pane widths independently of the full app shell's 1400px minimum.
document.body.style.minWidth = "0";

let writes: ConfigWorkspaceWriteParams[] = [];
const catalogRefresh = new URLSearchParams(location.search).has("catalogRefresh");
const directKeyFixture = new URLSearchParams(location.search).has("directKey");
let fixtureKey: string | null = null;
let keySets = 0, keyClears = 0;
let legacyKeySource = true;
let catalogReads = 0;
let holdNextCatalog = false;
let finishCatalogRead: (() => void) | null = null;
const addedModels: Array<{ model: string; provider: string }> = [];
const liveAddedModels: string[] = [];
let failReads = false;
let conflict = false;
let finishWrite: (() => void) | null = null;
let holdWrites = false;
let delayNextRead = false;
let finishRead: (() => void) | null = null;
let delayNextResource = false;
let finishResource: (() => void) | null = null;
let failResource = false;
let emptyResources = false;
let longPaths = false;
const longResources = new URLSearchParams(location.search).has("longResources");
const i18nFixture = new URLSearchParams(location.search).has("i18n");
const unsetDefaults = new URLSearchParams(location.search).has("unsetDefaults");
const noDefaultsFixture = new URLSearchParams(location.search).has("noDefaults");
const imageProviderFixture = new URLSearchParams(location.search).has("imageProvider");
const liveModelsFixture = new URLSearchParams(location.search).has("liveModels");
const manyModelsFixture = new URLSearchParams(location.search).has("manyModels");
const compactSource = new URLSearchParams(location.search).get("compactSource");
const providerVisual = new URLSearchParams(location.search).has("providerVisual");
const visualHeight = Number(new URLSearchParams(location.search).get("visualHeight")) || 957;
let settingsReads = 0;
let runApplies = 0;
let accountConnected = false;
let accountType = "apiKey";
let logoutFails = false;
let loginFails = false;
let forcedLoginMethod: "chatgpt" | "api" | null = null;
let cancelFails = false;
let loginNumber = 0;
let completeDuringStart = false;
let accountReadFails = false;
let deferLogin = false;
let finishLogin: (() => void) | null = null;
let loginStarts = 0;
let logoutStarts = 0;
const notifications = new Set<(payload: unknown) => void>();
const runModel = { id: "raw-model", model: "raw-model", displayName: "Raw Model", modelProvider: "custom",
  description: "raw model description", supportedReasoningEfforts: [{ reasoningEffort: "low", description: "raw effort" }, { reasoningEffort: "high", description: "raw effort high" }],
  defaultReasoningEffort: "low", serviceTiers: [], hidden: false, isDefault: true } as RunModel;
const runThread = { id: "A", model: "raw-model", modelProvider: "custom", reasoningEffort: "low" } as Thread;
const fixtureModels: RunModel[] = [
  ...["discard-A", "draft-A", "draft-C", "saved-C", "section-save", "close-draft", "raw-dirty-model", "discovered-model", "shared-model"]
    .map((model) => ({ ...runModel, id: model, model, displayName: model })),
  { ...runModel, id: "second-model", model: "second-model", displayName: "Second model", modelProvider: "second" },
  { ...runModel, id: "second-shared", model: "shared-model", displayName: "Shared second", modelProvider: "second" },
];
const reads: ConfigWorkspaceReadParams[] = [];
const saved = new Map<string, string>();
const savedImageProviders = new Map<string, string | null>();
const removedProviders = new Set<string>();
const unsetModel = new Set<string>();
const unsetModelProvider = new Set<string>();
const providerRenames = new Map<string, { id?: string; name?: string }>();
function response(request: ConfigWorkspaceReadParams): ConfigWorkspaceReadResponse {
  const id = request.threadId ?? "none";
  const origin = { name: { type: "user" as const, file: "/home/config.toml", profile: null }, version: `version-${id}` };
  const resources = (kind: string) => ({ sources: emptyResources ? [] : [
    { path: `/home/${kind}/first.md`, name: `${kind} first`, enabled: true },
    { path: `/home/${kind}/second.md`, name: `${kind} second`, enabled: true },
    ...(longResources ? Array.from({ length: 60 }, (_, index) => ({
      path: `/home/${kind}/${"long-directory/".repeat(5)}source-${index}.md`, name: `${kind} source ${index}`, enabled: true,
    })) : []),
  ], roots: [`/home/${kind}`, ...(longResources ? Array.from({ length: 20 }, (_, index) => `/home/${kind}/root-${index}`) : [])], unavailableReason: null, omissions: ["Disk discovery, not historical loaded facts."] });
  return {
    context: { threadId: request.threadId, cwd: request.threadId ? (longPaths ? `/work/${"long-context-directory/".repeat(8)}${id}` : `/work/${id}`) : null,
      cwdIdentity: request.threadId ? `inode-${id}` : null, filesystem: request.threadId ? "local" : null,
      unavailableReason: request.threadId ? null : "No thread selected." },
    target: { path: request.scope === "user" ? "/home/config.toml" : `/work/${id}/.morpheus/config.toml`,
      version: `version-${id}`, exists: true, identity: `target-${id}`, readonlyReason: null },
    values: unsetDefaults ? {} : { ...(unsetModel.has(id) ? {} : { model: saved.get(id) ?? `model-${id}` }),
      ...(unsetModelProvider.has(id) ? {} : { model_provider: "custom" }), model_reasoning_effort: "low",
      ...(savedImageProviders.has(id) ? savedImageProviders.get(id) === null ? {} : { image_provider: savedImageProviders.get(id) } : imageProviderFixture ? { image_provider: "second" } : {}) },
    effectiveValues: unsetDefaults ? {} : { model: saved.get(id) ?? `model-${id}`, model_provider: "custom",
      ...(imageProviderFixture ? { image_provider: "second" } : {}) },
    inheritedValues: unsetDefaults ? {} : { model: "inherited-model" },
    defaults: unsetDefaults ? {} : noDefaultsFixture ? undefined : {
      model_provider: "openai", model_verbosity: "medium", approval_policy: "on-request",
      sandbox_mode: "read-only", web_search: "cached", personality: "none",
    }, origins: {
      model: origin, model_provider: origin, model_reasoning_effort: origin,
      ...(imageProviderFixture ? { image_provider: origin } : {}),
    }, modelOptions: [{ index: 0, model: "custom-model", provider: "custom", readonlyReason: null },
      ...(liveModelsFixture ? [
        { index: null, model: "DeepSeek-V4.1-Flash-1214", provider: "traex", source: "catalog" as const,
          catalogContextWindow: 500_000, catalogMaxContextWindow: 500_000, contextWindow: null, readonlyReason: null },
        { index: null, model: "ep-live-model", provider: "second", source: "catalog" as const,
          catalogContextWindow: 128_000, catalogMaxContextWindow: 1_000_000, contextWindow: null, readonlyReason: null },
        { index: 1, model: "configured-override", provider: "second", source: "override" as const,
          catalogContextWindow: 128_000, catalogMaxContextWindow: 128_000, contextWindow: 64_000, readonlyReason: null },
      ] : []),
      ...(manyModelsFixture ? Array.from({ length: 25 }, (_, index) => ({
        index: null, model: `ark-live-model-${String(index + 1).padStart(2, "0")}`, provider: "second", source: "catalog" as const,
        catalogContextWindow: 128_000, catalogMaxContextWindow: 128_000, contextWindow: null, readonlyReason: null,
      })) : []),
      ...liveAddedModels.map((model) => ({ index: null, model, provider: "second", source: "catalog" as const,
        catalogContextWindow: 128_000, catalogMaxContextWindow: 128_000, contextWindow: null, readonlyReason: null })),
      ...addedModels.map((entry, index) => ({ ...entry, index: index + 1, readonlyReason: null }))],
    providers: ([
      { id: "openai", name: "OpenAI", baseUrl: null, wireApi: null, envKey: null, origin: null, readonlyReason: "Built-in" },
      { id: "custom", name: "Custom Provider", baseUrl: "https://example.test/v1", wireApi: "responses",
        envKey: directKeyFixture ? legacyKeySource ? "FIXTURE_LEGACY_KEY_SOURCE" : null : "API_KEY", origin,
        requestMaxRetries: 5, requestRetryBaseDelayMs: 200, requestRetryMaxDelayMs: 60000, streamMaxRetries: 5, streamIdleTimeoutMs: 300000,
        readonlyReason: directKeyFixture && fixtureKey ? "Advanced or sensitive fields; edit the source file." : null,
        editableFields: directKeyFixture && fixtureKey ? ["name", "baseUrl", "apiKey"] : ["id", "name", "baseUrl", "wireApi", "envKey", "apiKey",
          "requestMaxRetries", "requestRetryBaseDelayMs", "requestRetryMaxDelayMs", "streamMaxRetries", "streamIdleTimeoutMs"] },
      { id: "second", name: "Second Provider", baseUrl: "https://other.test/v1", wireApi: "responses", envKey: null, origin, readonlyReason: null, editableFields: ["id", "name", "baseUrl", "wireApi", "envKey"] },
      ...(liveModelsFixture ? [
        { id: "traex", name: "Traex", baseUrl: "https://traex.test/v1", wireApi: "responses", envKey: null, origin, readonlyReason: null,
          editableFields: ["id", "name", "baseUrl", "wireApi", "envKey"] as ConfigWorkspaceProviderPatchField[] },
      ] : []),
      { id: "advanced", name: "Advanced", baseUrl: "https://advanced.test/v1", wireApi: "chat_completions", envKey: null, origin, readonlyReason: "Advanced or sensitive fields; edit the source file.", editableFields: ["name", "baseUrl", "wireApi"] },
      { id: "locked", name: "Locked", baseUrl: "https://locked.test/v1", wireApi: "azure_chat_completions", envKey: null, origin, readonlyReason: "Advanced or sensitive fields; edit the source file.", editableFields: ["name", "baseUrl"] },
    ] as ConfigWorkspaceReadResponse["providers"]).filter((row) => !removedProviders.has(row.id)).map((row) => {
      const rename = providerRenames.get(row.id);
      return rename ? { ...row, id: rename.id ?? row.id, name: rename.name ?? row.name } : row;
    }),
    compactPreview: compactSource === "error" ? null : {
      source: compactSource === "file" ? "userFile" : "builtIn",
      path: compactSource === "file" ? `/compact/${request.scope}/COMPACT.md` : null,
      text: "Fixture compact preview",
    }, compactError: compactSource === "error" ? "RAW_COMPACT_READ_ERROR" : null,
    instructions: resources("instructions"), skills: resources("skills"),
  };
}
window.codexDesktop = {
  listModels: async () => {
    catalogReads++;
    if (holdNextCatalog) {
      holdNextCatalog = false;
      await new Promise<void>(resolve => { finishCatalogRead = resolve; });
    }
    return { data: [...(catalogRefresh ? [runModel] : []), ...fixtureModels,
      ...(liveModelsFixture ? [
        { ...runModel, id: "traex:DeepSeek-V4.1-Flash-1214", model: "DeepSeek-V4.1-Flash-1214", modelProvider: "traex", displayName: "DeepSeek-V4.1-Flash-1214" },
        { ...runModel, id: "second:ep-live-model", model: "ep-live-model", modelProvider: "second", displayName: "ep-live-model" },
      ] : []),
      ...liveAddedModels.map(model => ({ ...runModel, id: `second:${model}`, model, modelProvider: "second", displayName: model })),
      ...addedModels.map(entry => ({
      ...runModel, id: entry.model, model: entry.model, modelProvider: entry.provider, displayName: entry.model,
    }))] };
  },
  listThreadProviders: async () => ({ data: [] }),
  readConfig: async () => {
    settingsReads++;
    const origin = { name: { type: "user", file: "/home/config.toml", profile: null }, version: "raw-version" };
    return {
      config: { model: "raw-model", model_provider: "custom", approval_policy: "on-request",
        model_providers: { custom: { name: "Raw Provider", base_url: "https://raw.test/v1", wire_api: "responses", env_key: "RAW_API_KEY" } },
        model_options: [{ model: "raw-model", provider: "custom" }],
        ...(forcedLoginMethod ? { forced_login_method: forcedLoginMethod } : {}) },
      origins: { model: origin, model_provider: origin },
      layers: [{ ...origin, config: {}, disabledReason: null }],
    };
  },
  subscribe: (callback: (payload: unknown) => void) => {
    notifications.add(callback);
    return () => { notifications.delete(callback); };
  },
  readAccount: async () => {
    if (accountReadFails) throw Error("RAW_ACCOUNT_SECRET");
    return { account: accountConnected ? accountType === "chatgpt"
      ? { type: "chatgpt", email: "fixture@example.invalid", planType: "pro" }
      : { type: "apiKey" } : null, requiresOpenaiAuth: true };
  },
  startAccountLogin: async (params: { type: string }) => {
    loginStarts++;
    if (deferLogin) await new Promise<void>((resolve) => { finishLogin = resolve; });
    if (loginFails) {
      throw Error(
        params.type === "apiKey"
          ? "API key login is disabled. Use ChatGPT login instead."
          : "ChatGPT login is disabled. Use API key login instead.",
      );
    }
    if (params.type === "apiKey") { accountType = "apiKey"; accountConnected = true; return { type: "apiKey" }; }
    accountType = "chatgpt";
    const loginId = `login-${++loginNumber}`;
    if (completeDuringStart) {
      accountConnected = true;
      for (const callback of notifications) callback({ type: "notification", notification: {
        method: "account/login/completed", params: { loginId, success: true },
      } });
    }
    return params.type === "chatgptDeviceCode"
      ? { type: "chatgptDeviceCode", loginId, verificationUrl: "https://example.test/device", userCode: "FIXTURE-CODE" }
      : { type: "chatgpt", loginId, authUrl: "https://example.test/login" };
  },
  cancelAccountLogin: async () => { if (cancelFails) throw Error("RAW_SECRET_URL"); return { status: "canceled" }; },
  logoutAccount: async () => {
    logoutStarts++;
    if (logoutFails) throw Error("RAW_LOGOUT_SECRET");
    accountConnected = false;
    accountType = "apiKey";
    for (const callback of notifications) callback({ type: "notification", notification: { method: "account/updated" } });
    return {};
  },
  openLink: async () => {},
  getAndroidConnectionInfo: async () => ({ enabled: false, reason: "raw listener unavailable" }),
  readWorkspaceConfig: async (request: ConfigWorkspaceReadParams) => {
    reads.push(request);
    if (delayNextRead) {
      delayNextRead = false;
      await new Promise<void>((resolve) => { finishRead = resolve; });
    }
    if (failReads) throw new Error("Fixture read failed");
    return response(request);
  },
  readWorkspaceResource: async (request: { path: string; context: { threadId: string | null } }) => {
    if (delayNextResource) {
      delayNextResource = false;
      await new Promise<void>((resolve) => { finishResource = resolve; });
    }
    if (failResource) throw Error("Fixture source read failed");
    return { path: request.path, content: `# ${request.path.includes("first") ? "First source" : "Second source"}\n\nPreview for ${request.context.threadId ?? "User"}.\n\n- Read-only content.${longResources ? "\n\nLong source paragraph.".repeat(160) : ""}` };
  },
  writeWorkspaceConfig: async (params: ConfigWorkspaceWriteParams) => {
    writes.push(params);
    await new Promise<void>((resolve) => { finishWrite = resolve; if (!holdWrites) resolve(); });
    if (conflict) return { ok: false, error: { code: catalogRefresh ? "configValidationError" : "configVersionConflict", message: "Fixture conflict" } };
    if (directKeyFixture) for (const provider of params.providers) {
      if (provider.patch && Object.hasOwn(provider.patch, "apiKey")) {
        const key = provider.patch.apiKey;
        if (key === null) { fixtureKey = null; keyClears++; }
        else if (typeof key === "string" && key) { fixtureKey = key; legacyKeySource = false; keySets++; }
      }
    }
    if (catalogRefresh) for (const entry of params.models) {
      if (entry.index === null && !entry.remove) addedModels.push({ model: entry.model, provider: entry.provider });
    }
    for (const change of params.providers) {
      if (!change.originalId) continue;
      if (!change.patch && change.value === null) removedProviders.add(change.originalId);
      if (typeof change.patch?.name === "string") providerRenames.set(change.originalId, { ...providerRenames.get(change.originalId), name: change.patch.name });
      if (change.value && change.value.id !== change.originalId) providerRenames.set(change.originalId, { ...providerRenames.get(change.originalId), id: change.value.id });
    }
    const id = params.context.threadId ?? "none";
    if (Object.hasOwn(params.fields, "model")) {
      if (typeof params.fields.model === "string") { saved.set(id, params.fields.model); unsetModel.delete(id); }
      else { saved.delete(id); unsetModel.add(id); }
    } else if (!saved.has(id)) saved.set(id, `model-${id}`);
    if (Object.hasOwn(params.fields, "model_provider")) {
      if (typeof params.fields.model_provider === "string") unsetModelProvider.delete(id);
      else unsetModelProvider.add(id);
    }
    if (Object.hasOwn(params.fields, "image_provider")) {
      savedImageProviders.set(id, typeof params.fields.image_provider === "string" ? params.fields.image_provider : null);
    }
    return { ok: true, response: { status: "ok", version: "saved", filePath: params.target.path, overriddenMetadata: null } };
  },
} as unknown as Window["codexDesktop"];

function Harness() {
  const [thread, setThread] = useState<string | null>("A");
  const [closed, setClosed] = useState(false);
  const [opened, setOpened] = useState("");
  const [catalogState, setCatalogState] = useState("ready");
  const [catalogGeneration, setCatalogGeneration] = useState(0);
  const [paneWidth, setPaneWidth] = useState<number | undefined>(() => Number(new URLSearchParams(location.search).get("pane")) || undefined);
  const ref = useRef<ConfigWorkspaceHandle>(null);
  const models = catalogState === "empty" || catalogState === "error" ? [] : [
    ...fixtureModels,
    ...(liveModelsFixture ? [
      { ...runModel, id: "traex:DeepSeek-V4.1-Flash-1214", model: "DeepSeek-V4.1-Flash-1214", modelProvider: "traex", displayName: "DeepSeek-V4.1-Flash-1214" },
      { ...runModel, id: "second:ep-live-model", model: "ep-live-model", modelProvider: "second", displayName: "ep-live-model" },
    ] : []),
    ...liveAddedModels.map((model) => ({ ...runModel, id: `second:${model}`, model, modelProvider: "second", displayName: model })),
  ];
  return <>
    {providerVisual && <aside style={{ position: "absolute", left: 12, top: 12, width: 210, fontSize: 12 }}>Synthetic component fixture · not installed<br />850 × 957 Config pane in 1584 × 993 canvas</aside>}
    <div hidden={providerVisual} style={{ display: providerVisual ? "none" : "flex", flexWrap: "wrap", height: 90, paddingLeft: i18nFixture ? 160 : 0, overflow: "auto" }}>
      {["A", "B", "C"].map((id) => <button key={id} onClick={() => setThread(id)}>Select {id}</button>)}
      <button onClick={() => setThread(null)}>Select none</button>
      <button onClick={() => ref.current?.requestClose()}>Close Config</button>
      <button onClick={() => ref.current?.requestSection("application")}>Open Application settings</button>
      <button onClick={() => ref.current?.requestThreadConfig(thread ?? "A")}>Open thread config</button>
      <button onClick={() => ref.current?.requestThreadConfig("A")}>Open thread A config</button>
      <button onClick={() => ref.current?.requestUserConfig()}>Open local config</button>
      <button onClick={() => { completeDuringStart = !completeDuringStart; }}>Toggle early completion</button>
      <button onClick={() => { accountReadFails = !accountReadFails; }}>Toggle account read failure</button>
      <button onClick={() => { deferLogin = !deferLogin; }}>Toggle login delay</button>
      <button onClick={() => { finishLogin?.(); finishLogin = null; }}>Complete login start</button>
      <button onClick={() => { for (const callback of notifications) callback({
        type: "notification", notification: { method: "account/updated" },
      }); }}>Account updated</button>
      <button onClick={() => { failReads = !failReads; }}>Toggle read failure</button>
      <button onClick={() => { conflict = !conflict; }}>Toggle conflict</button>
      <button onClick={() => { holdWrites = !holdWrites; }}>Hold writes</button>
      <button onClick={() => { finishWrite?.(); finishWrite = null; }}>Complete write</button>
      <button onClick={() => { delayNextRead = true; }}>Delay next read</button>
      <button onClick={() => { finishRead?.(); finishRead = null; }}>Complete read</button>
      <button onClick={() => { delayNextResource = true; }}>Delay next resource</button>
      <button onClick={() => { finishResource?.(); finishResource = null; }}>Complete resource</button>
      <button onClick={() => { failResource = !failResource; }}>Toggle resource failure</button>
      <button onClick={() => { emptyResources = !emptyResources; setThread((value) => value === "A" ? "B" : "A"); }}>Toggle empty resources</button>
      <button onClick={() => { longPaths = true; setThread((value) => value === "A" ? "B" : "A"); }}>Long paths</button>
      <button onClick={() => setPaneWidth(410)}>Pane 410</button>
      <button onClick={() => setPaneWidth(undefined)}>Pane full</button>
      <button onClick={() => { cancelFails = !cancelFails; }}>Toggle cancel failure</button>
      <button onClick={() => { logoutFails = !logoutFails; }}>Toggle logout failure</button>
      <button onClick={() => { loginFails = !loginFails; }}>Toggle login failure</button>
      <button onClick={() => { forcedLoginMethod = "api"; }}>Force API login</button>
      <button onClick={() => { forcedLoginMethod = "chatgpt"; }}>Force ChatGPT login</button>
      <button onClick={() => { forcedLoginMethod = null; }}>Clear forced login</button>
      <button onClick={() => {
        for (const callback of notifications) callback({ type: "notification", notification: {
          method: "account/login/completed", params: { loginId: "old-login", success: true },
        } });
      }}>Complete old login</button>
      <button onClick={() => {
        accountConnected = true;
        for (const callback of notifications) callback({ type: "notification", notification: {
          method: "account/login/completed", params: { loginId: `login-${loginNumber}`, success: true },
        } });
      }}>Complete current login</button>
      <button onClick={() => {
        for (const callback of notifications) callback({ type: "notification", notification: {
          method: "account/login/completed",
          params: { loginId: `login-${loginNumber}`, success: false, error: "ChatGPT login is disabled. Use API key login instead." },
        } });
      }}>Complete current login with error</button>
      {["ready", "loading", "error", "empty"].map((state) => <button key={state} onClick={() => setCatalogState(state)}>Model catalog {state}</button>)}
      <button onClick={() => { const model = `live-added-model-${catalogGeneration + 1}`; liveAddedModels.push(model); setCatalogGeneration((value) => value + 1); }}>Refresh model catalog</button>
      <button onClick={() => setOpened(JSON.stringify({ writes: directKeyFixture ? writes.map(write => ({
        ...write, providers: write.providers.map(provider => ({ ...provider, patch: provider.patch
          ? Object.fromEntries(Object.entries(provider.patch).map(([key, value]) => [key, key === "apiKey" && value !== null ? "[redacted]" : value])) : undefined })),
      })) : writes, reads, settingsReads, runApplies, loginStarts, logoutStarts }))}>Inspect calls</button>
      {directKeyFixture && <button onClick={() => setOpened(JSON.stringify({
        configured: Boolean(fixtureKey), keySets, keyClears, legacyKeySource,
      }))}>Inspect key facts</button>}
      <button onMouseDown={(event) => event.stopPropagation()} style={i18nFixture ? { position: "fixed", left: 0, top: 0, zIndex: 100000 } : undefined} onClick={() => localeStore.setPreference("en")}>Language English</button>
      <button onMouseDown={(event) => event.stopPropagation()} style={i18nFixture ? { position: "fixed", left: 0, top: 36, zIndex: 100000 } : undefined} onClick={() => localeStore.setPreference("zh-CN")}>Language Chinese</button>
      {i18nFixture && <RunConfigPicker disabled={false} models={[runModel]} modelsError={null} modelsLoading={false}
        onApply={(value) => { runApplies++; setOpened(JSON.stringify(value)); }} selectedThread={runThread} />}
    </div>
    <output style={{ display: providerVisual ? "none" : "block", height: 30, overflow: "auto", overflowWrap: "anywhere" }}>{opened}</output>
    <div className="workspace-tab-panel" style={providerVisual
      ? { position: "absolute", left: paneWidth ? 0 : 238, top: 36, width: paneWidth ?? 850, height: visualHeight }
      : { height: "calc(100vh - 120px)", maxWidth: paneWidth }}>{closed ? <p>Config closed</p> : <ConfigWorkspace
      models={models}
      modelsLoading={catalogState === "loading"}
      modelsError={catalogState === "error" ? "RAW_MODEL_DIRECTORY_ERROR" : null}
      ref={ref} selectedThreadId={thread} isActive onCloseApproved={() => setClosed(true)}
      onOpenFile={setOpened} threadTitles={new Map([["A", "Alpha thread"], ["B", "Beta thread"], ["C", "Gamma thread"]])}
    />}</div>
  </>;
}

function CatalogRefreshHarness() {
  const [popup, setPopup] = useState(false);
  const [calls, setCalls] = useState("");
  const catalog = useRunConfigController({
    applyThreadSelection: () => {}, clearGlobalError: () => {}, reportGlobalError: () => {},
    selectedThread: null, selectedThreadId: null,
  });
  return <>
    <button onClick={() => localeStore.setPreference("en")}>Language English</button>
    <button onClick={() => setPopup(true)}>Open project creation</button>
    <button onClick={() => { holdWrites = !holdWrites; }}>Hold writes</button>
    <button onClick={() => { finishWrite?.(); finishWrite = null; }}>Complete write</button>
    <button onClick={() => { holdNextCatalog = true; }}>Hold next catalog</button>
    <button onClick={() => { finishCatalogRead?.(); finishCatalogRead = null; }}>Complete catalog read</button>
    <button onClick={() => { conflict = !conflict; }}>Toggle conflict</button>
    <button onClick={() => { failReads = !failReads; }}>Toggle read failure</button>
    <button onClick={() => setCalls(JSON.stringify({ writes, catalogReads }))}>Inspect calls</button>
    <output>{calls}</output>
    <section aria-label="Run picker fixture"><RunConfigPicker disabled={false} selectedThread={runThread}
      models={catalog.models} modelsLoading={catalog.modelsLoading} modelsError={catalog.modelsError}
      onApply={() => { runApplies++; }}
    /></section>
    {popup && <section aria-label="Project creation fixture"><NewThreadPopover
      existingProjectPaths={[]} workspacePath="/fixture/project" onCancel={() => setPopup(false)} onSubmit={() => {}}
      runModels={catalog.models} runModelsLoading={catalog.modelsLoading} runModelsError={catalog.modelsError}
    /></section>}
    <ConfigWorkspace models={catalog.models} modelsLoading={catalog.modelsLoading} modelsError={catalog.modelsError}
      selectedThreadId={null} isActive onSaved={catalog.refreshModels}
      onCloseApproved={() => {}} onOpenFile={() => {}}
    />
  </>;
}
createRoot(document.getElementById("root")!).render(<LocaleProvider>
  {catalogRefresh ? <CatalogRefreshHarness /> : <Harness />}
</LocaleProvider>);
