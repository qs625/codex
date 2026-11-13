import React, { useRef, useState } from "react";
import { createRoot } from "react-dom/client";
import { ToolInspectorPanel } from "../components/ToolInspector";
import type { InspectableToolItem } from "../lib/toolInspector";
import { localeStore } from "../i18n";
import { SelfCommandDialog } from "../components/SelfCommandDialog";
import { useSelfCommandController } from "../components/useSelfCommandController";
import "../styles.css";
import "@xterm/xterm/css/xterm.css";
const exampleImage = new URL("../../../../.morpheus/design/tool-inspect/assets/reference-public-example.jpg", import.meta.url).href;
Object.assign(window, { codexDesktop: {
  getSelfProject: async () => { throw new Error("RAW_SELF_FIXTURE"); },
  startSelfCommand: async () => ({ thread: {} }),
} });

type Scenario = "js" | "image" | "exec-image" | "broken" | "partial" | "error" | "unknown" | "bounded" | "long" | "command" | "empty";
declare global {
  interface Window {
    inspectHarness: { setScenario: (value: Scenario) => void; setWidth: (value: number) => void; setPartial: (text: string) => void; setLocale: (locale: "en" | "zh-CN") => void };
  }
}

function Harness() {
  const self = useSelfCommandController({ formatError: String, onThreadStarted: () => {} });
  const [scenario, setScenario] = useState<Scenario>(
    new URLSearchParams(location.search).get("scenario") === "command" ? "command" : "js",
  );
  const [width, setWidth] = useState(420);
  const [partial, setPartial] = useState("first partial output");
  const [visible, setVisible] = useState(true);
  const triggerRef = useRef<HTMLButtonElement | null>(null);
  window.inspectHarness = { setScenario: value => { setScenario(value); setVisible(true); }, setWidth, setPartial, setLocale: (locale) => { localeStore.setPreference(locale); } };
  let item: InspectableToolItem = {
    type: "builtinToolCall", id: scenario, tool: "exec", status: "completed",
    arguments: { code: "  const label = '<script>text only</script>';\r\nawait tools.poll_event({});", api_key: "fixture-secret" },
    output: { content: "Recorded result" },
  };
  if (scenario === "partial") item = { ...item, status: "running", output: { content: partial } };
  if (scenario === "error") item = { ...item, status: "failed", output: { error: "Recorded fixture failure", code: "E_FIXTURE", password: "fixture-secret" } };
  if (scenario === "empty") item = { ...item, output: "" };
  if (scenario === "bounded") item = { ...item, tool: "functions.apply_patch", arguments: { input: "*** Begin Patch\ncaptured prefix" }, output: { summary: "captured" } };
  if (scenario === "unknown") item = { ...item, tool: "unknown", status: "new_status", arguments: { code: "this is a JSON field, not JS" }, output: { image_url: exampleImage, path: "/fixture/no-read" } };
  if (scenario === "long") item = { ...item, tool: "long_captured_tool_name_".repeat(15), arguments: { note: "  original\n".repeat(5000) }, output: "long\n".repeat(5000) };
  if (scenario === "image" || scenario === "exec-image" || scenario === "broken") {
    const parts = [
      { type: "input_text", text: "Synthetic recorded image attachment; not a live tool result." },
      { type: "input_image", image_url: scenario === "broken" ? `${location.origin}/missing-fixture-image.png` : new URL(exampleImage, location.href).href, detail: "original" },
    ];
    item = { ...item, id: "attempt-scoped-display", tool: scenario === "exec-image" ? "exec" : "functions.view_image",
      arguments: { path: "/fixture/audit-only.png" },
      output: scenario === "exec-image" ? { content: parts } : { type: "function_call_output", call_id: "provider-original-call", output: parts },
    };
  }
  if (scenario === "command") item = {
    type: "commandExecution", id: scenario, command: "node --version", cwd: "/fixture",
    status: "completed", aggregatedOutput: partial, exitCode: 0, durationMs: 0,
  };
  return <>
    <style>{`body{margin:0;min-width:0}.fixture-inspector{position:relative;height:660px;max-width:calc(100vw - 16px);margin:8px auto}.fixture-inspector>.tool-inspector-view{height:100%;width:100%}`}</style>
    <button ref={triggerRef} type="button" onClick={() => setVisible(true)}>Inspect fixture</button>
    {scenario === "command" ? <textarea aria-label="Recorded command output" value={partial} onChange={event => setPartial(event.target.value)} /> : null}
    <button type="button" onClick={() => { void self.open(); }}>Self fixture</button>
    <SelfCommandDialog {...self} onClose={self.close} onSubmit={() => { void self.submit(); }} onTextChange={self.setText} />
    <div className="fixture-inspector" style={{ width }}>
      {visible ? <ToolInspectorPanel item={item} onClose={() => {
        setVisible(false); requestAnimationFrame(() => triggerRef.current?.focus());
      }} /> : null}
    </div>
  </>;
}
createRoot(document.getElementById("root")!).render(<Harness />);
