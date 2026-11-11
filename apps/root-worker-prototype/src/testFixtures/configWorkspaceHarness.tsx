import { useRef, useState } from "react";
import { createRoot } from "react-dom/client";
import "../styles.css";
import { ConfigWorkspace, type ConfigWorkspaceHandle } from "../components/ConfigWorkspace";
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
  ], roots: [`/home/${kind}`], unavailableReason: null, omissions: ["Disk discovery, not historical loaded facts."] });
  return {
    context: { threadId: request.threadId, cwd: request.threadId ? (longPaths ? `/work/${"long-context-directory/".repeat(8)}${id}` : `/work/${id}`) : null,
      cwdIdentity: request.threadId ? `inode-${id}` : null, filesystem: request.threadId ? "local" : null,
      unavailableReason: request.threadId ? null : "No thread selected." },
    target: { path: request.scope === "user" ? "/home/config.toml" : `/work/${id}/.morpheus/config.toml`,
      version: `version-${id}`, exists: true, identity: `target-${id}`, readonlyReason: null },
    values: { model: saved.get(id) ?? `model-${id}`, model_provider: "custom", model_reasoning_effort: "low" }, effectiveValues: { model: saved.get(id) ?? `model-${id}`, model_provider: "custom" },
    inheritedValues: { model: "inherited-model" }, origins: {
      model: origin, model_provider: origin, model_reasoning_effort: origin,
    }, modelOptions: [{ index: 0, model: "custom-model", provider: "custom", readonlyReason: null }],
    providers: [
      { id: "openai", name: "OpenAI", baseUrl: null, wireApi: null, envKey: null, origin: null, readonlyReason: "Built-in" },
      { id: "custom", name: "Custom Provider", baseUrl: "https://example.test/v1", wireApi: "responses", envKey: "API_KEY", origin, readonlyReason: null },
      { id: "second", name: "Second Provider", baseUrl: "https://other.test/v1", wireApi: "responses", envKey: null, origin, readonlyReason: null },
      { id: "advanced", name: null, baseUrl: null, wireApi: null, envKey: null, origin, readonlyReason: "Advanced or sensitive fields; edit the source file." },
    ],
    compactPreview: { source: "builtIn", path: null, text: "Fixture compact preview" }, compactError: null,
    instructions: resources("instructions"), skills: resources("skills"),
  };
}
window.codexDesktop = {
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
      <button onClick={() => setOpened(JSON.stringify({ writes, reads }))}>Inspect calls</button>
    </div>
    <output style={{ display: "block", height: 30, overflow: "auto", overflowWrap: "anywhere" }}>{opened}</output>
    <div className="workspace-tab-panel" style={{ height: "calc(100vh - 120px)", maxWidth: paneWidth }}>{closed ? <p>Config closed</p> : <ConfigWorkspace
      ref={ref} selectedThreadId={thread} isActive={!account} onCloseApproved={() => setClosed(true)}
      onOpenFile={setOpened} onShowThread={setThread} onOpenAccount={() => setAccount(true)} onBusyChange={() => {}}
    />}</div>
    {account && <div role="dialog" aria-label="Account" style={{ position: "fixed", inset: 20, background: "#ddd", padding: 20 }}>
      <label>Account API key<input type="password" /></label>
      <button onClick={() => setAccount(false)}>Close account</button>
    </div>}
  </>;
}
createRoot(document.getElementById("root")!).render(<Harness />);
