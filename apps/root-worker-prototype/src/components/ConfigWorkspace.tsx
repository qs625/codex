import { forwardRef, useEffect, useImperativeHandle, useRef, useState } from "react";
import type {
  ConfigWorkspaceReadParams, ConfigWorkspaceReadResponse, ConfigWorkspaceScope,
  ConfigWorkspaceProviderFields, JsonConfigValue,
} from "../types";
import {
  buildWorkspaceWrite, draftProviderChoices, emptyConfigDraft, fieldDraftValue,
  isOwnedProvider, providerFields, sourceFile, sourceLabel, validateWorkspaceDraft,
  type ConfigDraft,
} from "../lib/configWorkspace";
import "./ConfigWorkspace.css";

type Section = "config" | "instructions" | "compact" | "skills";
type Phase = "loading" | "ready" | "saving" | "readError" | "savedNeedsRead";
type Navigation =
  | { kind: "context"; scope: ConfigWorkspaceScope }
  | { kind: "section"; section: Section }
  | { kind: "provider"; key: string | null }
  | { kind: "addProvider" }
  | { kind: "close" };
export type ConfigWorkspaceHandle = { requestClose: () => void };
type Props = {
  selectedThreadId: string | null;
  isActive: boolean;
  onCloseApproved: () => void;
  onOpenFile: (path: string) => void;
  onShowThread: (threadId: string) => void;
  onOpenAccount: () => void;
  onBusyChange: (busy: boolean) => void;
};

function preference(key: string, fallback: string) {
  try { return localStorage.getItem(`config-workspace:${key}`) ?? fallback; }
  catch { return fallback; }
}
function persist(key: string, value: string) {
  try { localStorage.setItem(`config-workspace:${key}`, value); } catch { /* preferences are optional */ }
}
function message(error: unknown) {
  return error instanceof Error ? error.message : "Configuration could not be read. Retry the read.";
}
const sections: Section[] = ["config", "instructions", "compact", "skills"];
const sectionLabel = { config: "Config", instructions: "Instructions", compact: "Compact", skills: "Skills" };
const initialSection = () => {
  const value = preference("section", "config");
  return sections.includes(value as Section) ? value as Section : "config";
};
const fieldDefinitions: Array<{ key: string; label: string; options?: string[] }> = [
  { key: "model_provider", label: "Default provider" },
  { key: "model", label: "Default model" },
  { key: "model_reasoning_effort", label: "Reasoning effort", options: ["none", "minimal", "low", "medium", "high", "xhigh", "max", "ultra"] },
  { key: "model_verbosity", label: "Verbosity", options: ["low", "medium", "high"] },
  { key: "approval_policy", label: "Approval policy", options: ["untrusted", "on-failure", "on-request", "never"] },
  { key: "sandbox_mode", label: "Sandbox mode", options: ["read-only", "workspace-write", "danger-full-access"] },
  { key: "web_search", label: "Web search", options: ["disabled", "cached", "live"] },
  { key: "personality", label: "Personality", options: ["none", "friendly", "pragmatic"] },
];

export const ConfigWorkspace = forwardRef<ConfigWorkspaceHandle, Props>(function ConfigWorkspace(props, ref) {
  const [snapshot, setSnapshot] = useState<ConfigWorkspaceReadResponse | null>(null);
  const [draft, setDraftState] = useState<ConfigDraft>(emptyConfigDraft);
  const [phase, setPhaseState] = useState<Phase>("loading");
  const [scope, setScope] = useState<ConfigWorkspaceScope>(() =>
    props.selectedThreadId && preference("scope", "user") === "thread" ? "thread" : "user");
  const [section, setSection] = useState<Section>(initialSection);
  const [pending, setPendingState] = useState<Navigation | null>(null);
  const [editor, setEditor] = useState<string | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [notice, setNotice] = useState<string | null>(null);
  const [conflict, setConflict] = useState(false);
  const [showValidation, setShowValidation] = useState(false);
  const snapshotRef = useRef(snapshot);
  const draftRef = useRef(draft);
  const phaseRef = useRef(phase);
  const scopeRef = useRef(scope);
  const selectedRef = useRef(props.selectedThreadId);
  selectedRef.current = props.selectedThreadId;
  const pendingRef = useRef(pending);
  const conflictRef = useRef(conflict);
  conflictRef.current = conflict;
  const requestRef = useRef<ConfigWorkspaceReadParams>({ threadId: props.selectedThreadId, scope });
  const lastReadRef = useRef(requestRef.current);
  const sequence = useRef(0);
  const operation = useRef(false);
  const nextRow = useRef(0);
  const afterLoad = useRef<Navigation | null>(null);
  const afterSavedRead = useRef<Navigation | null>(null);
  const cancelButton = useRef<HTMLButtonElement>(null);
  const previousFocus = useRef<HTMLElement | null>(null);
  const errorSummary = useRef<HTMLDivElement>(null);
  const root = useRef<HTMLElement>(null);

  function setPhase(value: Phase) { phaseRef.current = value; setPhaseState(value); }
  function setDraft(value: ConfigDraft) { draftRef.current = value; setDraftState(value); }
  function setPending(value: Navigation | null) { pendingRef.current = value; setPendingState(value); }
  function applySnapshot(value: ConfigWorkspaceReadResponse, request: ConfigWorkspaceReadParams) {
    snapshotRef.current = value; setSnapshot(value);
    requestRef.current = request;
    scopeRef.current = request.scope; setScope(request.scope); persist("scope", request.scope);
    setDraft(emptyConfigDraft());
    setConflict(false); conflictRef.current = false;
    setEditor(null); setShowValidation(false);
  }
  function dirtyNow() {
    return snapshotRef.current
      ? Boolean(buildWorkspaceWrite(scopeRef.current, snapshotRef.current, draftRef.current))
      : false;
  }

  function addProvider() {
    const current = snapshotRef.current;
    if (!current || scopeRef.current !== "user" || current.target?.readonlyReason) return;
    const choices = draftProviderChoices(current, draftRef.current);
    let id = "custom-provider";
    for (let suffix = 2; choices.has(id); suffix++) id = `custom-provider-${suffix}`;
    const key = `new:${++nextRow.current}`;
    setDraft({ ...draftRef.current, providers: {
      ...draftRef.current.providers,
      [key]: { originalId: null, value: { id, name: "Custom provider", baseUrl: "", wireApi: "responses", envKey: null } },
    } });
    setEditor(key);
  }
  function finishNavigation(nav: Navigation | null) {
    if (!nav) return;
    if (nav.kind === "section") { setSection(nav.section); persist("section", nav.section); }
    if (nav.kind === "provider") setEditor(nav.key);
    if (nav.kind === "addProvider") addProvider();
    if (nav.kind === "close") props.onCloseApproved();
  }
  async function load(request: ConfigWorkspaceReadParams, continuation?: Navigation) {
    const token = ++sequence.current;
    lastReadRef.current = request;
    if (continuation) afterLoad.current = continuation;
    setPhase("loading"); setError(null);
    try {
      const response = await window.codexDesktop.readWorkspaceConfig(request);
      if (token !== sequence.current) return;
      applySnapshot(response, request);
      setPhase("ready");
      const continuation = afterLoad.current;
      afterLoad.current = null;
      finishNavigation(continuation);
    } catch (failure) {
      if (token !== sequence.current) return;
      setPhase("readError"); setError(message(failure));
    }
  }
  function continueNavigation(nav: Navigation | null) {
    setPending(null);
    if (nav?.kind === "close") { finishNavigation(nav); return; }
    const desiredScope = nav?.kind === "context" ? nav.scope : scopeRef.current;
    const latest = { threadId: selectedRef.current, scope: desiredScope };
    if (phaseRef.current === "loading"
      || latest.threadId !== lastReadRef.current.threadId || latest.scope !== lastReadRef.current.scope
      || latest.threadId !== requestRef.current.threadId || latest.scope !== requestRef.current.scope) {
      void load(latest, nav ?? undefined);
    } else finishNavigation(nav);
  }
  function navigate(nav: Navigation) {
    if (operation.current || phaseRef.current === "savedNeedsRead") return;
    if (dirtyNow()) {
      previousFocus.current = document.activeElement instanceof HTMLElement
        && root.current?.contains(document.activeElement) ? document.activeElement : null;
      setPending(nav);
      return;
    }
    continueNavigation(nav);
  }
  const actions = useRef({ navigate, save: () => {} });
  actions.current.navigate = navigate;

  async function finishSavedRead(nav: Navigation | null) {
    const bound = requestRef.current;
    const response = await window.codexDesktop.readWorkspaceConfig(bound);
    applySnapshot(response, bound);
    setPhase("ready");
    continueNavigation(nav ?? { kind: "context", scope: bound.scope });
  }
  async function save(nav: Navigation | null = null) {
    const current = snapshotRef.current;
    if (operation.current || phaseRef.current !== "ready" || conflictRef.current || !current?.target || current.target.readonlyReason) return;
    const errors = validateWorkspaceDraft(current, draftRef.current);
    if (errors.length) { setShowValidation(true); errorSummary.current?.focus(); return; }
    const params = buildWorkspaceWrite(scopeRef.current, current, draftRef.current);
    if (!params) return;
    operation.current = true;
    ++sequence.current;
    setPhase("saving"); setError(null); setNotice(null);
    let written = false;
    try {
      const result = await window.codexDesktop.writeWorkspaceConfig(params);
      if (!result.ok) {
        setPending(null);
        if (result.error.code === "configVersionConflict") {
          setConflict(true); conflictRef.current = true;
        }
        setError(result.error.message); setPhase("ready");
        return;
      }
      written = true;
      setDraft(emptyConfigDraft()); setPending(null);
      setNotice(`Saved to ${result.response.filePath}. Existing threads keep their current configuration.`);
      afterSavedRead.current = nav;
      await finishSavedRead(nav);
      afterSavedRead.current = null;
    } catch (failure) {
      setPending(null);
      if (written) {
        setPhase("savedNeedsRead");
        setError("Saved, but the preview could not be updated. Retry the read; the write will not be repeated.");
      } else { setPhase("ready"); setError(message(failure)); }
    } finally { operation.current = false; }
  }
  actions.current.save = () => { void save(pendingRef.current); };

  useImperativeHandle(ref, () => ({ requestClose: () => actions.current.navigate({ kind: "close" }) }));
  useEffect(() => {
    const request = { threadId: selectedRef.current, scope: scopeRef.current };
    void load(request);
    return () => { ++sequence.current; };
  }, []);
  const previousSelected = useRef(props.selectedThreadId);
  useEffect(() => {
    if (previousSelected.current === props.selectedThreadId) return;
    previousSelected.current = props.selectedThreadId;
    actions.current.navigate({ kind: "context", scope: scopeRef.current });
  }, [props.selectedThreadId]);
  useEffect(() => {
    props.onBusyChange(phase === "saving" || phase === "loading" || phase === "savedNeedsRead");
  }, [phase, props.onBusyChange]);
  useEffect(() => { if (pending) cancelButton.current?.focus(); }, [pending]);
  useEffect(() => {
    if (!props.isActive) return;
    function key(event: KeyboardEvent) {
      if ((event.metaKey || event.ctrlKey) && event.key.toLowerCase() === "s") {
        event.preventDefault(); actions.current.save();
      }
    }
    window.addEventListener("keydown", key);
    return () => window.removeEventListener("keydown", key);
  }, [props.isActive]);

  const write = snapshot ? buildWorkspaceWrite(scope, snapshot, draft) : null;
  const errors = snapshot ? validateWorkspaceDraft(snapshot, draft) : [];
  const busy = phase === "saving" || phase === "loading" || phase === "savedNeedsRead";
  const editable = phase === "ready" && !pending && Boolean(snapshot?.target) && !snapshot?.target?.readonlyReason;
  const canSubmit = phase === "ready" && Boolean(snapshot?.target) && !snapshot?.target?.readonlyReason
    && Boolean(write) && !conflict && errors.length === 0;
  const canSave = editable && canSubmit;
  const choices = snapshot ? draftProviderChoices(snapshot, draft) : new Map<string, string>();
  const boundThread = snapshot?.context.threadId ?? null;
  const detached = Boolean(snapshot) && boundThread !== props.selectedThreadId;
  const wasDirty = useRef(false);
  useEffect(() => {
    const cleared = wasDirty.current && !write;
    wasDirty.current = Boolean(write);
    if (cleared && detached && phaseRef.current === "ready" && !operation.current && !pendingRef.current) {
      continueNavigation({ kind: "context", scope: scopeRef.current });
    }
  }, [Boolean(write), detached, phase, pending]);
  useEffect(() => {
    if (props.isActive && (error || showValidation)) errorSummary.current?.focus();
  }, [error, showValidation, props.isActive]);
  const editorChange = editor ? draft.providers[editor] : null;
  const editorOriginal = editor?.startsWith("provider:")
    ? snapshot?.providers.find((row) => row.id === editor.slice("provider:".length) && isOwnedProvider(snapshot, row))
    : null;
  const editorValue = editorChange?.value ?? (editorOriginal ? providerFields(editorOriginal) : null);
  function updateProvider(patch: Partial<ConfigWorkspaceProviderFields>) {
    if (!editor || !editorValue || !editable) return;
    setDraft({ ...draft, providers: { ...draft.providers, [editor]: {
      originalId: editorChange?.originalId ?? editorOriginal?.id ?? null,
      value: { ...editorValue, ...patch },
    } } });
    setNotice(null);
  }
  function changeField(key: string, value: JsonConfigValue) {
    setDraft({ ...draftRef.current, fields: { ...draftRef.current.fields, [key]: value } });
    setNotice(null);
  }
  function cancelNavigation() {
    setPending(null);
    if (props.isActive && previousFocus.current?.isConnected) previousFocus.current.focus();
  }
  async function reloadDiscard() {
    if (operation.current) return;
    await load(requestRef.current);
  }
  async function retrySavedRead() {
    if (operation.current) return;
    operation.current = true; setPhase("saving"); setError(null);
    try { await finishSavedRead(afterSavedRead.current); afterSavedRead.current = null; }
    catch { setPhase("savedNeedsRead"); setError("Saved; preview is still unavailable. Retry the read."); }
    finally { operation.current = false; }
  }
  async function copy(text: string) {
    try { await navigator.clipboard.writeText(text); setNotice("Copied."); }
    catch { setError("Could not copy. Select the text and copy it manually."); }
  }

  return <section ref={root} className="config-workspace" aria-label="Configuration workspace">
    <aside className="config-workspace-nav">
      <div className="config-workspace-scopes" aria-label="Write layer">
        <button type="button" aria-pressed={scope === "user"} disabled={busy} onClick={() => navigate({ kind: "context", scope: "user" })}>User defaults</button>
        <button type="button" aria-pressed={scope === "thread"} disabled={busy || !props.selectedThreadId} onClick={() => navigate({ kind: "context", scope: "thread" })}>Current thread</button>
      </div>
      <div role="tablist" aria-label="Configuration sections" aria-orientation="vertical" onKeyDown={(event) => {
        if (event.key !== "ArrowDown" && event.key !== "ArrowUp") return;
        event.preventDefault();
        const direction = event.key === "ArrowDown" ? 1 : -1;
        const next = sections[(sections.indexOf(section) + direction + sections.length) % sections.length]!;
        (event.currentTarget.querySelector(`[data-section="${next}"]`) as HTMLButtonElement | null)?.focus();
        navigate({ kind: "section", section: next });
      }}>
        {sections.map((item) => <button key={item} data-section={item} type="button" role="tab" aria-selected={section === item} tabIndex={section === item ? 0 : -1} disabled={busy} onClick={() => navigate({ kind: "section", section: item })}>{sectionLabel[item]}</button>)}
      </div>
      <button type="button" className="config-workspace-account" onClick={props.onOpenAccount}>Account & connections</button>
    </aside>
    <div className="config-workspace-body">
      <header className="config-workspace-header">
        <div>Thread: {boundThread ?? "None selected"} {boundThread && <button type="button" onClick={() => props.onShowThread(boundThread)}>Show thread</button>}</div>
        <div className="config-workspace-path">Cwd: {snapshot?.context.cwd ?? "Unavailable"}</div>
        <div>Basis: {snapshot?.context.unavailableReason ? "User disk preview / thread context unavailable" : "Live thread cwd · disk preview"} · Filesystem: {snapshot?.context.filesystem ?? "Unavailable"}</div>
        {detached && <div className="config-workspace-detached">Draft / preview for {boundThread ?? "no thread"} · Current selection: {props.selectedThreadId ?? "none"} <button type="button" disabled={busy} onClick={() => navigate({ kind: "context", scope })}>Use current thread</button></div>}
      </header>
      <div className="config-workspace-scroll">
        <h2>{scope === "user" ? "User defaults" : "Current thread configuration context"}</h2>
        <p className="config-workspace-muted">Saved defaults apply to future configuration loads. Existing threads are not changed.</p>
        {snapshot?.target && <div className="config-workspace-target"><span>Target: {snapshot.target.path}</span><span>{scope === "thread" ? "Shared file: other threads resolving this source will see future changes." : "Shared User defaults."}</span>{snapshot.target.exists && <button type="button" onClick={() => props.onOpenFile(snapshot.target!.path)}>Open source file</button>}</div>}
        {busy && <p role="status">{phase === "saving" ? "Saving / reading back the original target…" : phase === "savedNeedsRead" ? "Saved; preview unavailable." : `Loading configuration for ${lastReadRef.current.threadId ?? "User defaults"}…`}</p>}
        {notice && <p className="config-workspace-notice" role="status">{notice}</p>}
        {error && <div className="config-workspace-error" role="alert" ref={errorSummary} tabIndex={-1}>{error}</div>}
        {phase === "readError" && <button type="button" onClick={() => void load(lastReadRef.current)}>Retry read</button>}
        {phase === "savedNeedsRead" && <button type="button" onClick={() => void retrySavedRead()}>Retry read only</button>}
        {conflict && <div className="config-workspace-conflict" role="alert">
          <strong>The configuration changed. Your draft and original version are kept.</strong>
          <p>Save is blocked. Reload and discard the draft to use the new baseline.</p>
          <button type="button" onClick={() => setError(null)}>Keep draft</button>
          <button type="button" disabled={busy} onClick={() => void reloadDiscard()}>Reload and discard draft</button>
          <button type="button" onClick={() => void copy(JSON.stringify({ fields: write?.fields ?? {}, providers: write?.providers ?? [], models: write?.models ?? [] }, null, 2))}>Copy draft</button>
        </div>}
        {pending && <div className="config-workspace-decision" role="alertdialog" aria-label="Unsaved configuration changes" onKeyDown={(event) => {
          if (event.key === "Escape") { event.preventDefault(); cancelNavigation(); }
        }}>
          <strong>Unsaved changes for {boundThread ?? "User defaults"}</strong>
          <p>Save the original target or discard these changes before continuing.</p>
          <button type="button" ref={cancelButton} disabled={busy} onClick={cancelNavigation}>Cancel</button>
          <button type="button" disabled={busy} onClick={() => { const nav = pendingRef.current; setDraft(emptyConfigDraft()); setConflict(false); conflictRef.current = false; continueNavigation(nav); }}>Discard and continue</button>
          <button type="button" disabled={!canSubmit} onClick={() => void save(pendingRef.current)}>Save and continue</button>
        </div>}
        {showValidation && errors.length > 0 && <div id="config-validation-errors" ref={errorSummary} tabIndex={-1} className="config-workspace-error" role="alert"><strong>Fix these values before saving:</strong><ul>{errors.map((item) => <li key={item}>{item}</li>)}</ul></div>}
        {section === "config" && snapshot && <>
          {!snapshot.target && <p role="status">{snapshot.context.unavailableReason ?? "No eligible writable layer was resolved."}</p>}
          {snapshot.target?.readonlyReason && <p role="status">{snapshot.target.readonlyReason}</p>}
          <fieldset disabled={!editable} className="config-workspace-fields"><legend>Defaults & execution</legend>
            {fieldDefinitions.map((field) => {
              const value = fieldDraftValue(snapshot, draft, field.key);
              const removing = Object.hasOwn(draft.fields, field.key) && value === null;
              const options = field.key === "model_provider" ? [...choices.keys()] : field.options;
              const string = typeof value === "string" ? value : "__inherit__";
              const unsupported = string !== "__inherit__" && options && !options.includes(string);
              return <div className="config-workspace-field" key={field.key}>
                <label htmlFor={`config-field-${field.key}`}>{field.label}</label>
                {options ? <select id={`config-field-${field.key}`} value={string} disabled={scope === "thread" && field.key === "model_provider"} aria-invalid={Boolean(unsupported)} onChange={(event) => changeField(field.key, event.target.value === "__inherit__" ? null : event.target.value)}>
                  <option value="__inherit__">Use inherited value</option>
                  {unsupported && <option value={string}>{string} (missing / unsupported)</option>}
                  {options.map((option) => <option key={option} value={option}>{field.key === "model_provider" ? `${choices.get(option)} · ${option}` : option}</option>)}
                </select> : <input id={`config-field-${field.key}`} value={typeof value === "string" ? value : ""} placeholder={`Inherited: ${String(snapshot.effectiveValues[field.key] ?? "default")}`} onChange={(event) => changeField(field.key, event.target.value)} />}
                <small>{removing ? `Override removal pending · Inherited disk preview: ${String(snapshot.inheritedValues[field.key] ?? "default")}` : `${snapshot.values[field.key] !== undefined ? "Saved override" : "No override"} · Disk preview: ${String(snapshot.effectiveValues[field.key] ?? "default")} · ${sourceLabel(snapshot.origins[field.key])}`}</small>
                {removing ? <button type="button" onClick={() => { const fields = { ...draft.fields }; delete fields[field.key]; setDraft({ ...draft, fields }); }}>Undo removal</button>
                  : snapshot.values[field.key] !== undefined && <button type="button" disabled={scope === "thread" && field.key === "model_provider"} onClick={() => changeField(field.key, null)}>Remove override</button>}
              </div>;
            })}
          </fieldset>
          <div className="config-workspace-heading"><h3>Providers</h3><button type="button" disabled={!editable || scope !== "user"} onClick={() => navigate({ kind: "addProvider" })}>Add provider</button></div>
          {snapshot.providers.map((row, index) => {
            const owned = isOwnedProvider(snapshot, row);
            const key = `provider:${row.id}`;
            const staged = owned ? draft.providers[key] : undefined;
            const deleted = Boolean(staged && !staged.value);
            return <div className="config-workspace-provider" key={`${sourceFile(row.origin)}:${row.id}:${index}`}>
              <div><strong>{staged?.value?.id ?? row.id}</strong> · {sourceLabel(row.origin)}{row.readonlyReason && <span> · Read-only</span>}{deleted && <span> · Removal pending</span>}</div>
              <small className="config-workspace-path">{sourceFile(row.origin) ?? row.readonlyReason}</small>
              {owned && !row.readonlyReason && scope === "user" ? <div>
                <button type="button" disabled={!editable || deleted} onClick={() => navigate({ kind: "provider", key })}>Edit</button>
                <button type="button" disabled={!editable} onClick={() => {
                  const providers = { ...draft.providers };
                  if (deleted) delete providers[key]; else providers[key] = { originalId: row.id, value: null };
                  setDraft({ ...draft, providers });
                }}>{deleted ? "Undo removal" : "Remove"}</button>
              </div> : <div><span>{row.readonlyReason}</span>{sourceFile(row.origin) && <button type="button" onClick={() => props.onOpenFile(sourceFile(row.origin)!)}>Open source file</button>}</div>}
            </div>;
          })}
          {Object.entries(draft.providers).filter(([, change]) => !change.originalId && change.value).map(([key, change]) => <div className="config-workspace-provider" key={key}><strong>{change.value!.id}</strong> · New provider <button type="button" disabled={!editable} onClick={() => navigate({ kind: "provider", key })}>Edit</button><button type="button" disabled={!editable} onClick={() => { const providers = { ...draft.providers }; delete providers[key]; setDraft({ ...draft, providers }); if (editor === key) setEditor(null); }}>Discard new provider</button></div>)}
          {editor && editorValue && <fieldset disabled={!editable} className="config-workspace-provider-editor"><legend>Edit provider</legend>
            {(["id", "name", "baseUrl", "envKey"] as const).map((key) => <label key={key}>{({ id: "Provider ID / reference key", name: "Display name", baseUrl: "Base URL", envKey: "Environment variable name" })[key]}<input value={editorValue[key] ?? ""} onChange={(event) => updateProvider({ [key]: key === "envKey" ? event.target.value || null : event.target.value })} /></label>)}
            <label>Wire API<select value={editorValue.wireApi} onChange={(event) => updateProvider({ wireApi: event.target.value })}>{["responses", "chat_completions", "azure_chat_completions"].map((value) => <option key={value} value={value}>{value}</option>)}</select></label>
            <small>Variable name only. Secret values are never read or shown. Renaming does not repair references automatically.</small>
            <button type="button" onClick={() => navigate({ kind: "provider", key: null })}>Back to provider list</button>
          </fieldset>}
          <div className="config-workspace-heading"><h3>Configured model entries</h3><button type="button" disabled={!editable || scope !== "user"} onClick={() => { const key = `new-model:${++nextRow.current}`; setDraft({ ...draft, models: { ...draft.models, [key]: { index: null, model: "", provider: "", remove: false } } }); }}>Add model entry</button></div>
          {[...snapshot.modelOptions.map((row) => ({ key: `model:${row.index}`, original: row, value: draft.models[`model:${row.index}`] ?? { index: row.index, model: row.model, provider: row.provider, remove: false } })),
            ...Object.entries(draft.models).filter(([, row]) => row.index === null).map(([key, value]) => ({ key, original: null, value })),
          ].map(({ key, original, value }) => <fieldset className="config-workspace-model" key={key} disabled={!editable || scope !== "user" || Boolean(original?.readonlyReason)}>
            <input aria-label="Model entry name" value={value.model} onChange={(event) => setDraft({ ...draft, models: { ...draft.models, [key]: { ...value, model: event.target.value } } })} />
            <select aria-label={`Provider for ${value.model || "new model"}`} value={value.provider} aria-invalid={!choices.has(value.provider)} onChange={(event) => setDraft({ ...draft, models: { ...draft.models, [key]: { ...value, provider: event.target.value } } })}>
              {!choices.has(value.provider) && <option value={value.provider}>{value.provider || "Choose provider"} (missing)</option>}
              {[...choices].map(([id, name]) => <option key={id} value={id}>{name} · {id}</option>)}
            </select>
            <button type="button" onClick={() => { const models = { ...draft.models }; if (value.index === null) delete models[key]; else models[key] = { ...value, remove: !value.remove }; setDraft({ ...draft, models }); }}>{value.remove ? "Undo removal" : "Remove"}</button>
            {original?.readonlyReason && <small>{original.readonlyReason}</small>}
          </fieldset>)}
          {errors.length > 0 && write && <p className="config-workspace-error">{errors.join(" ")}</p>}
        </>}
        {section === "compact" && <div className="config-workspace-resource">
          <h3>Compact · disk preview</h3><p>Running thread Compact source: Unavailable. This preview does not prove what was loaded.</p>
          {snapshot?.compactPreview ? <>
            <div className="config-workspace-path">{snapshot.compactPreview.source} · {snapshot.compactPreview.path ?? "No source file"}</div>
            {snapshot.compactPreview.path && <><button type="button" onClick={() => props.onOpenFile(snapshot.compactPreview!.path!)}>Open source in editor</button><button type="button" onClick={() => void copy(snapshot.compactPreview!.path!)}>Copy source path</button></>}
            <pre>{snapshot.compactPreview.text ?? ""}</pre>
          </> : <p>{snapshot?.compactError ?? snapshot?.context.unavailableReason ?? "Preview unavailable."}</p>}
        </div>}
        {(section === "instructions" || section === "skills") && snapshot && <div className="config-workspace-resource">
          <h3>{sectionLabel[section]} · disk preview</h3>
          <p>Discoverable sources do not prove historical thread injection or loaded skills. Running thread loaded sources: Unavailable.</p>
          {snapshot[section].unavailableReason && <p role="status">{snapshot[section].unavailableReason}</p>}
          {snapshot[section].omissions.map((item) => <p className="config-workspace-muted" key={item}>{item}</p>)}
          {snapshot[section].roots.length > 0 && <details><summary>Discovery roots</summary>{snapshot[section].roots.map((path) => <div className="config-workspace-path" key={path}>{path}</div>)}</details>}
          {snapshot[section].sources.map((source) => <div className="config-workspace-provider" key={source.path}>
            <strong>{source.name}</strong> · {source.enabled ? "Discoverable" : "Disabled"}
            <div className="config-workspace-path">{source.path}</div>
            <button type="button" onClick={() => props.onOpenFile(source.path)}>Open source in editor</button>
            <button type="button" onClick={() => void copy(source.path)}>Copy source path</button>
          </div>)}
          {!snapshot[section].unavailableReason && snapshot[section].sources.length === 0 && <p>No sources returned by disk discovery. Review omissions above.</p>}
        </div>}
      </div>
      <footer className="config-workspace-footer">
        <span role="status">{phase === "saving" ? "Saving…" : phase === "savedNeedsRead" ? "Saved; preview not updated" : write ? "Unsaved changes" : "No unsaved changes"}</span>
        <div><button type="button" disabled={!write || busy || conflict} onClick={() => { setDraft(emptyConfigDraft()); setNotice(null); }}>Discard changes</button>
          <button type="button" className="primary" disabled={!canSave} onClick={() => void save()}>Save</button></div>
      </footer>
    </div>
  </section>;
});
