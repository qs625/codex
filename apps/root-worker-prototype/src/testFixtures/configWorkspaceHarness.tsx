import { useRef, useState } from "react";
import { createRoot } from "react-dom/client";
import "../styles.css";
import { ConfigWorkspace, type ConfigWorkspaceHandle } from "../components/ConfigWorkspace";
import { SettingsPanel } from "../components/SettingsPanel";
import { RunConfigPicker } from "../components/RunConfigPicker";
import { localeStore } from "../i18n";
import { LocaleProvider } from "../i18n/react";
import type { RunModel, Thread } from "../types";
import type { ConfigWorkspaceReadParams, ConfigWorkspaceReadResponse, ConfigWorkspaceWriteParams } from "../types";

// Exercise pane widths independently of the full app shell's 1400px minimum.
document.body.style.minWidth = "0";

let writes: ConfigWorkspaceWriteParams[] = [];
let failReads = false;
let conflict = false;
let finishWrite: (() => void) | null = null;
let delayNextRead = false;
let finishRead: (() => void) | null = null;
let delayNextResource = false;
let finishResource: (() => void) | null = null;
let failResource = false;
let emptyResources = false;
let longPaths = false;
const longResources = new URLSearchParams(location.search).has("longResources");
const i18nFixture = new URLSearchParams(location.search).has("i18n");
const fullSettings = new URLSearchParams(location.search).has("fullSettings");
const unsetDefaults = new URLSearchParams(location.search).has("unsetDefaults");
const compactSource = new URLSearchParams(location.search).get("compactSource");
let settingsReads = 0;
let runApplies = 0;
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
    values: unsetDefaults ? {} : { model: saved.get(id) ?? `model-${id}`, model_provider: "custom", model_reasoning_effort: "low" }, effectiveValues: unsetDefaults ? {} : { model: saved.get(id) ?? `model-${id}`, model_provider: "custom" },
    inheritedValues: unsetDefaults ? {} : { model: "inherited-model" }, origins: {
      model: origin, model_provider: origin, model_reasoning_effort: origin,
    }, modelOptions: [{ index: 0, model: "custom-model", provider: "custom", readonlyReason: null }],
    providers: [
      { id: "openai", name: "OpenAI", baseUrl: null, wireApi: null, envKey: null, origin: null, readonlyReason: "Built-in" },
      { id: "custom", name: "Custom Provider", baseUrl: "https://example.test/v1", wireApi: "responses", envKey: "API_KEY", origin, readonlyReason: null },
      { id: "second", name: "Second Provider", baseUrl: "https://other.test/v1", wireApi: "responses", envKey: null, origin, readonlyReason: null },
      { id: "advanced", name: null, baseUrl: null, wireApi: null, envKey: null, origin, readonlyReason: "Advanced or sensitive fields; edit the source file." },
    ],
    compactPreview: compactSource === "error" ? null : {
      source: compactSource === "file" ? "userFile" : "builtIn",
      path: compactSource === "file" ? `/compact/${request.scope}/COMPACT.md` : null,
      text: "Fixture compact preview",
    }, compactError: compactSource === "error" ? "RAW_COMPACT_READ_ERROR" : null,
    instructions: resources("instructions"), skills: resources("skills"),
  };
}
window.codexDesktop = {
  readConfig: async () => {
    settingsReads++;
    const origin = { name: { type: "user", file: "/home/config.toml", profile: null }, version: "raw-version" };
    return {
      config: { model: "raw-model", model_provider: "custom", approval_policy: "on-request",
        model_providers: { custom: { name: "Raw Provider", base_url: "https://raw.test/v1", wire_api: "responses", env_key: "RAW_API_KEY" } },
        model_options: [{ model: "raw-model", provider: "custom" }] },
      origins: { model: origin, model_provider: origin },
      layers: [{ ...origin, config: {}, disabledReason: null }],
    };
  },
  subscribe: () => () => {},
  readAccount: async () => ({ account: null, requiresOpenaiAuth: true }),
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
    await new Promise<void>((resolve) => { finishWrite = resolve; });
    if (conflict) return { ok: false, error: { code: "configVersionConflict", message: "Fixture conflict" } };
    saved.set(params.context.threadId ?? "none", String(params.fields.model ?? "inherited-model"));
    return { ok: true, response: { status: "ok", version: "saved", filePath: params.target.path, overriddenMetadata: null } };
  },
} as unknown as Window["codexDesktop"];

function Harness() {
  const [thread, setThread] = useState<string | null>("A");
  const [closed, setClosed] = useState(false);
  const [opened, setOpened] = useState("");
  const [account, setAccount] = useState(false);
  const [catalogState, setCatalogState] = useState("ready");
  const [paneWidth, setPaneWidth] = useState<number | undefined>(() => Number(new URLSearchParams(location.search).get("pane")) || undefined);
  const ref = useRef<ConfigWorkspaceHandle>(null);
  return <>
    <div style={{ display: "flex", flexWrap: "wrap", height: 90, overflow: "auto" }}>
      {["A", "B", "C"].map((id) => <button key={id} onClick={() => setThread(id)}>Select {id}</button>)}
      <button onClick={() => setThread(null)}>Select none</button>
      <button onClick={() => ref.current?.requestClose()}>Close Config</button>
      <button onClick={() => { failReads = !failReads; }}>Toggle read failure</button>
      <button onClick={() => { conflict = !conflict; }}>Toggle conflict</button>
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
      {["ready", "loading", "error", "empty"].map((state) => <button key={state} onClick={() => setCatalogState(state)}>Model catalog {state}</button>)}
      <button onClick={() => setOpened(JSON.stringify({ writes, reads, settingsReads, runApplies }))}>Inspect calls</button>
      <button onMouseDown={(event) => event.stopPropagation()} style={i18nFixture ? { position: "fixed", left: 0, top: 0, zIndex: 100000 } : undefined} onClick={() => localeStore.setPreference("en")}>Language English</button>
      <button onMouseDown={(event) => event.stopPropagation()} style={i18nFixture ? { position: "fixed", left: 0, top: 36, zIndex: 100000 } : undefined} onClick={() => localeStore.setPreference("zh-CN")}>Language Chinese</button>
      {i18nFixture && <RunConfigPicker disabled={false} models={[runModel]} modelsError={null} modelsLoading={false}
        onApply={(value) => { runApplies++; setOpened(JSON.stringify(value)); }} selectedThread={runThread} />}
    </div>
    <output style={{ display: "block", height: 30, overflow: "auto", overflowWrap: "anywhere" }}>{opened}</output>
    <div className="workspace-tab-panel" style={{ height: "calc(100vh - 120px)", maxWidth: paneWidth }}>{closed ? <p>Config closed</p> : <ConfigWorkspace
      models={catalogState === "empty" || catalogState === "error" ? [] : fixtureModels}
      modelsLoading={catalogState === "loading"}
      modelsError={catalogState === "error" ? "RAW_MODEL_DIRECTORY_ERROR" : null}
      ref={ref} selectedThreadId={thread} isActive={!account} onCloseApproved={() => setClosed(true)}
      onOpenFile={setOpened} onShowThread={setThread} onOpenAccount={() => setAccount(true)} onBusyChange={() => {}}
    />}</div>
    {account && i18nFixture ? <SettingsPanel accountOnly={!fullSettings} workspacePath="/work/A" onClose={() => setAccount(false)} /> : account && <div role="dialog" aria-label="Account" style={{ position: "fixed", inset: 20, background: "#ddd", padding: 20 }}>
      <label>Account API key<input type="password" /></label>
      <button onClick={() => setAccount(false)}>Close account</button>
    </div>}
  </>;
}
createRoot(document.getElementById("root")!).render(<LocaleProvider><Harness /></LocaleProvider>);
