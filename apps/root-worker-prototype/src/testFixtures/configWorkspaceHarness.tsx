import { useRef, useState } from "react";
import { createRoot } from "react-dom/client";
import "../styles.css";
import { ConfigWorkspace, type ConfigWorkspaceHandle } from "../components/ConfigWorkspace";
import type { ConfigWorkspaceReadParams, ConfigWorkspaceReadResponse, ConfigWorkspaceWriteParams } from "../types";

let writes: ConfigWorkspaceWriteParams[] = [];
let failReads = false;
let conflict = false;
let finishWrite: (() => void) | null = null;
let delayNextRead = false;
let finishRead: (() => void) | null = null;
const reads: ConfigWorkspaceReadParams[] = [];
const saved = new Map<string, string>();
function response(request: ConfigWorkspaceReadParams): ConfigWorkspaceReadResponse {
  const id = request.threadId ?? "none";
  const resources = { sources: [], roots: [], unavailableReason: null, omissions: [] };
  return {
    context: { threadId: request.threadId, cwd: request.threadId ? `/work/${id}` : null,
      cwdIdentity: request.threadId ? `inode-${id}` : null, filesystem: request.threadId ? "local" : null,
      unavailableReason: request.threadId ? null : "No thread selected." },
    target: { path: request.scope === "user" ? "/home/config.toml" : `/work/${id}/.morpheus/config.toml`,
      version: `version-${id}`, exists: true, identity: `target-${id}`, readonlyReason: null },
    values: { model: saved.get(id) ?? `model-${id}` }, effectiveValues: { model: saved.get(id) ?? `model-${id}` },
    inheritedValues: { model: "inherited-model" }, origins: {}, modelOptions: [],
    providers: [{ id: "openai", name: "OpenAI", baseUrl: null, wireApi: null, envKey: null, origin: null, readonlyReason: "Built-in" }],
    compactPreview: { source: "builtIn", path: null, text: "Fixture compact preview" }, compactError: null,
    instructions: resources, skills: resources,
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
      <button onClick={() => setOpened(JSON.stringify({ writes, reads }))}>Inspect calls</button>
    </div>
    <output style={{ display: "block", height: 30, overflow: "auto", overflowWrap: "anywhere" }}>{opened}</output>
    <div className="workspace-tab-panel" style={{ height: "calc(100vh - 120px)" }}>{closed ? <p>Config closed</p> : <ConfigWorkspace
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
