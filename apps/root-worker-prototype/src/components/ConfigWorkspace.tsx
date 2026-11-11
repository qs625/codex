import { configT } from "../i18n/catalogs/config";
import { useI18n } from "../i18n/react";
import { forwardRef, useEffect, useImperativeHandle, useRef, useState } from "react";
import type {
  ConfigWorkspaceReadParams, ConfigWorkspaceReadResponse, ConfigWorkspaceScope,
  ConfigWorkspaceProviderFields, JsonConfigValue,
  RunModel,
} from "../types";
import {
  buildWorkspaceWrite, draftProviderChoices, emptyConfigDraft, fieldDraftValue,
  isOwnedProvider, providerFields, sourceFile, sourceLabel, validateWorkspaceDraft,
  workspaceReferenceErrors, type ConfigDraft,
  workspaceModelChoices,
} from "../lib/configWorkspace";
import { ConfigResources } from "./ConfigResources";
import { OpenIcon } from "./icons";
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
  models?: readonly RunModel[];
  modelsLoading?: boolean;
  modelsError?: string | null;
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
  return error instanceof Error ? error.message : () => configT("configurationCouldNotBeReadRetryTheRead");
}
const sections: Section[] = ["config", "instructions", "compact", "skills"];
const sectionLabels = () => ({ config: "Config", instructions: configT("instructions"), compact: "Compact", skills: configT("skills") });
const initialSection = () => {
  const value = preference("section", "config");
  return sections.includes(value as Section) ? value as Section : "config";
};
const getFieldDefinitions = (): Array<{ key: string; label: string; options?: string[] }> => [
  { key: "model_provider", label: configT("defaultProvider") },
  { key: "model", label: configT("defaultModel") },
  { key: "model_reasoning_effort", label: configT("reasoningEffort"), options: ["none", "minimal", "low", "medium", "high", "xhigh", "max", "ultra"] },
  { key: "model_verbosity", label: configT("verbosity"), options: ["low", "medium", "high"] },
  { key: "approval_policy", label: configT("approvalPolicy"), options: ["untrusted", "on-failure", "on-request", "never"] },
  { key: "sandbox_mode", label: configT("sandboxMode"), options: ["read-only", "workspace-write", "danger-full-access"] },
  { key: "web_search", label: configT("webSearch"), options: ["disabled", "cached", "live"] },
  { key: "personality", label: configT("personality"), options: ["none", "friendly", "pragmatic"] },
];

export const ConfigWorkspace = forwardRef<ConfigWorkspaceHandle, Props>(function ConfigWorkspace(props, ref) {
  useI18n("config");
  const sectionLabel = sectionLabels();
  const fieldDefinitions = getFieldDefinitions();
  const [snapshot, setSnapshot] = useState<ConfigWorkspaceReadResponse | null>(null);
  const [draft, setDraftState] = useState<ConfigDraft>(emptyConfigDraft);
  const [phase, setPhaseState] = useState<Phase>("loading");
  const [scope, setScope] = useState<ConfigWorkspaceScope>(() =>
    props.selectedThreadId && preference("scope", "user") === "thread" ? "thread" : "user");
  const [section, setSection] = useState<Section>(initialSection);
  const [pending, setPendingState] = useState<Navigation | null>(null);
  const [editor, setEditor] = useState<string | null>(null);
  const [error, setError] = useState<string | (() => string) | null>(null);
  const [notice, setNotice] = useState<(() => string) | null>(null);
  const [conflict, setConflict] = useState(false);
  const [showValidation, setShowValidation] = useState(false);
  const [narrow, setNarrow] = useState(false);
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
  useEffect(() => {
    const observer = new ResizeObserver(([entry]) => setNarrow((entry?.contentRect.width ?? 0) <= 640));
    if (root.current) observer.observe(root.current);
    return () => observer.disconnect();
  }, []);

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
      [key]: { originalId: null, value: { id, name: configT("customProvider"), baseUrl: "", wireApi: "responses", envKey: null } },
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
      setPhase("readError"); setError(() => message(failure));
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
    if (operation.current || phaseRef.current === "savedNeedsRead" || pendingRef.current) return;
    if (nav.kind === "provider" || nav.kind === "addProvider") {
      if (!conflictRef.current) finishNavigation(nav);
      return;
    }
    if (nav.kind === "section" && nav.section === section) return;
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
      const savedPath = result.response.filePath;
      setNotice(() => () => configT("savedTarget", { path: savedPath }));
      afterSavedRead.current = nav;
      await finishSavedRead(nav);
      afterSavedRead.current = null;
    } catch (failure) {
      setPending(null);
      if (written) {
        setPhase("savedNeedsRead");
        setError(() => () => configT("savedButThePreviewCouldNotBeUpdatedRetryTheReadTheWriteWillNotBeRepeated"));
      } else { setPhase("ready"); setError(() => message(failure)); }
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
  const editable = phase === "ready" && !pending && !conflict && Boolean(snapshot?.target) && !snapshot?.target?.readonlyReason;
  const canSubmit = phase === "ready" && Boolean(snapshot?.target) && !snapshot?.target?.readonlyReason
    && Boolean(write) && !conflict && errors.length === 0;
  const canSave = editable && canSubmit;
  const choices = snapshot ? draftProviderChoices(snapshot, draft) : new Map<string, string>();
  const references = snapshot ? workspaceReferenceErrors(snapshot, draft) : [];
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
    catch { setPhase("savedNeedsRead"); setError(() => () => configT("savedPreviewIsStillUnavailableRetryTheRead")); }
    finally { operation.current = false; }
  }
  async function copy(text: string) {
    try { await navigator.clipboard.writeText(text); setNotice(() => () => configT("copied")); }
    catch { setError(() => () => configT("couldNotCopySelectTheTextAndCopyItManually")); }
  }

  function undoRename(key: string) {
    const change = draft.providers[key];
    if (change?.originalId && change.value) setDraft({ ...draft, providers: {
      ...draft.providers, [key]: { ...change, value: { ...change.value, id: change.originalId } },
    } });
  }
  function renderField(field: ReturnType<typeof getFieldDefinitions>[number]) {
    if (!snapshot) return null;
    const value = fieldDraftValue(snapshot, draft, field.key);
    const removing = Object.hasOwn(draft.fields, field.key) && value === null;
    const modelCatalog = scope === "user" && field.key === "model"
      ? workspaceModelChoices(snapshot, draft, props.models ?? []) : null;
    const options = field.key === "model_provider" ? [...choices.keys()]
      : modelCatalog ? [...modelCatalog.choices.keys()] : field.options;
    const string = typeof value === "string" ? value : "__inherit__";
    const unsupported = string !== "__inherit__" && options && !options.includes(string);
    const reference = references.find((item) => item.target === `config-field-${field.key}`);
    const descriptionId = `config-field-description-${field.key}`;
    return <div className="config-workspace-field" key={field.key}>
      <label htmlFor={`config-field-${field.key}`}>{field.label}</label>
      <div className="config-field-control">
        {options ? <select id={`config-field-${field.key}`} value={string}
          disabled={scope === "thread" && field.key === "model_provider"} aria-invalid={Boolean(unsupported || reference)}
          aria-describedby={`${descriptionId}${reference ? ` ${reference.id}` : ""}`}
          onChange={(event) => changeField(field.key, event.target.value === "__inherit__" ? null : event.target.value)}>
          <option value="__inherit__">{configT(scope === "user" ? "notSetInUser" : "useInheritedValue")}</option>
          {unsupported && <option value={string}>{string} {configT("missingUnsupported")}</option>}
          {options.map((option) => <option key={option} value={option}>{field.key === "model_provider" ? `${choices.get(option)} · ${option}` : modelCatalog?.choices.get(option) ?? option}</option>)}
        </select> : <input id={`config-field-${field.key}`} value={typeof value === "string" ? value : ""}
          aria-describedby={descriptionId} placeholder={configT("inheritedValue", { value: String(snapshot.inheritedValues[field.key] ?? configT("default2")) })}
          onChange={(event) => changeField(field.key, event.target.value)} />}
        {reference && <small id={reference.id} className="config-field-error">{reference.message}</small>}
      </div>
      <div id={descriptionId} className="config-field-source">
        <small>{removing ? configT(scope === "user" ? "userRemovalDefault" : "removalInherited", { value: String(snapshot.inheritedValues[field.key] ?? configT("default2")) })
          : configT("savedValueSource", { value: String(snapshot.values[field.key] ?? configT(scope === "user" ? "notSetInUser" : "inherited")), source: sourceLabel(snapshot.origins[field.key]) })}</small>
        {scope === "user" && (field.key === "model_provider" || field.key === "model") && <small>{configT("userUnsetHelp")}</small>}
        {modelCatalog && <small role="status">{props.modelsLoading ? configT("configModelsLoading")
          : props.modelsError ? configT("configModelsError", { error: props.modelsError })
          : modelCatalog.catalogCount === 0 ? configT("configModelsEmpty") : modelCatalog.provider === null ? configT("configModelsAllProviders") : null}</small>}
        {removing ? <button type="button" className="config-link" onClick={() => {
          const fields = { ...draft.fields }; delete fields[field.key]; setDraft({ ...draft, fields });
        }}>{configT("undoRemoval")}</button> : snapshot.values[field.key] !== undefined && <button type="button" className="config-link"
          disabled={scope === "thread" && field.key === "model_provider"} onClick={() => changeField(field.key, null)}>{configT("removeOverride")}</button>}
      </div>
    </div>;
  }

  return <section ref={root} className="config-workspace-shell" aria-label={configT("configurationWorkspace")}><div className="config-workspace">
    <div className="config-workspace-scopes" role="tablist" aria-label={configT("writeLayer")} aria-orientation="horizontal" onKeyDown={(event) => {
      if (!["ArrowLeft", "ArrowRight"].includes(event.key)) return;
      event.preventDefault();
      const next = scope === "user" && props.selectedThreadId ? "thread" : "user";
      (event.currentTarget.querySelector(`[data-scope="${next}"]`) as HTMLButtonElement)?.focus();
      navigate({ kind: "context", scope: next });
    }}>
      <button type="button" role="tab" data-scope="user" aria-controls="config-section-panel" aria-selected={scope === "user"} disabled={busy || Boolean(pending) || conflict} onClick={() => navigate({ kind: "context", scope: "user" })}>{configT("userDefaults")}</button>
      <button type="button" role="tab" data-scope="thread" aria-controls="config-section-panel" aria-selected={scope === "thread"} disabled={busy || Boolean(pending) || conflict || !props.selectedThreadId} onClick={() => navigate({ kind: "context", scope: "thread" })}>{configT("currentThreadContext")}</button>
    </div>
    <aside className="config-workspace-nav">
      <div role="tablist" aria-label={configT("configurationSections")} aria-orientation={narrow ? "horizontal" : "vertical"} onKeyDown={(event) => {
        if (!(narrow ? ["ArrowLeft", "ArrowRight"] : ["ArrowDown", "ArrowUp"]).includes(event.key)) return;
        event.preventDefault();
        const direction = ["ArrowDown", "ArrowRight"].includes(event.key) ? 1 : -1;
        const next = sections[(sections.indexOf(section) + direction + sections.length) % sections.length]!;
        (event.currentTarget.querySelector(`[data-section="${next}"]`) as HTMLButtonElement | null)?.focus();
        navigate({ kind: "section", section: next });
      }}>
        {sections.map((item) => <button key={item} id={`config-section-${item}`} aria-controls="config-section-panel" data-section={item} type="button" role="tab" aria-selected={section === item} tabIndex={section === item ? 0 : -1} disabled={busy || Boolean(pending) || conflict} onClick={() => navigate({ kind: "section", section: item })}>{sectionLabel[item]}</button>)}
      </div>
      <button type="button" className="config-workspace-account" onClick={props.onOpenAccount}>{configT("accountConnections")}</button>
    </aside>
    <div className="config-workspace-body">
      {scope === "thread" && <header className="config-workspace-header">
        <div className="config-context-thread"><span>{configT("thread")} {boundThread ?? configT("noneSelected")}</span> {boundThread && <button type="button" className="config-link" onClick={() => props.onShowThread(boundThread)}>{configT("showThread")}</button>}</div>
        <div className="config-workspace-path">{configT("configCwd")} {snapshot?.context.cwd ?? configT("unavailable")}</div>
        <small>{configT("filesystem")} {snapshot?.context.filesystem ?? configT("unavailable")}</small>
      </header>}
      {detached && <div className="config-workspace-detached">{configT("draftFor")} {boundThread ?? configT("noThread")} {configT("currentSelection")} {props.selectedThreadId ?? configT("none")} <button type="button" disabled={busy} onClick={() => navigate({ kind: "context", scope })}>{configT("useCurrentThread")}</button></div>}
      <div id="config-section-panel" className={`config-workspace-scroll${section === "instructions" || section === "skills" ? " config-workspace-resource-scroll" : ""}`} role="tabpanel" aria-labelledby={`config-section-${section}`}>
        {section === "config" && <>
          <h2>{scope === "user" ? configT("userConfig") : configT("currentThreadConfigurationContext")}</h2>
          {snapshot?.target && <div className="config-workspace-target"><span>{configT("target")} {snapshot.target.path} {configT("sharedFile")}</span>{snapshot.target.exists && <button type="button" className="config-link" disabled={conflict || Boolean(pending)} onClick={() => props.onOpenFile(snapshot.target!.path)}>{configT("openSourceFile")}</button>}</div>}
        </>}
        {busy && <p role="status">{phase === "saving" ? configT("savingReadingBackTheOriginalTarget") : phase === "savedNeedsRead" ? configT("savedPreviewUnavailable") : configT("loadingConfiguration", { target: lastReadRef.current.threadId ?? configT("userDefaults") })}</p>}
        {notice && <p className="config-workspace-notice" role="status">{notice()}</p>}
        {error && <div className="config-workspace-error" role="alert" ref={errorSummary} tabIndex={-1}>{typeof error === "function" ? error() : error}</div>}
        {phase === "readError" && <button type="button" onClick={() => void load(lastReadRef.current)}>{configT("retryRead")}</button>}
        {phase === "savedNeedsRead" && <button type="button" onClick={() => void retrySavedRead()}>{configT("retryReadOnly")}</button>}
        {conflict && <div className="config-workspace-conflict" role="alert">
          <strong>{configT("theConfigurationChangedYourDraftAndOriginalVersionAreKept")}</strong>
          <p>{configT("saveIsBlockedReloadAndDiscardTheDraftToUseTheNewBaseline")}</p>
          <button type="button" onClick={() => setError(null)}>{configT("keepDraft")}</button>
          <button type="button" disabled={busy} onClick={() => void reloadDiscard()}>{configT("reloadAndDiscardDraft")}</button>
          <button type="button" onClick={() => void copy(JSON.stringify({ fields: write?.fields ?? {}, providers: write?.providers ?? [], models: write?.models ?? [] }, null, 2))}>{configT("copyDraft")}</button>
        </div>}
        {pending && <div className="config-workspace-decision" role="alertdialog" aria-label={configT("unsavedConfigurationChanges")} onKeyDown={(event) => {
          if (event.key === "Escape") { event.preventDefault(); cancelNavigation(); }
        }}>
          <strong>{configT("unsavedChangesFor")} {boundThread ?? configT("userDefaults")}</strong>
          <p>{configT("saveTheOriginalTargetOrDiscardTheseChangesBeforeContinuing")}</p>
          <button type="button" ref={cancelButton} disabled={busy} onClick={cancelNavigation}>{configT("cancel")}</button>
          <button type="button" disabled={busy} onClick={() => { const nav = pendingRef.current; setDraft(emptyConfigDraft()); setConflict(false); conflictRef.current = false; continueNavigation(nav); }}>{configT("discardAndContinue")}</button>
          <button type="button" disabled={!canSubmit} onClick={() => void save(pendingRef.current)}>{configT("saveAndContinue")}</button>
        </div>}
        {showValidation && errors.length > 0 && <div id="config-validation-errors" ref={errorSummary} tabIndex={-1} className="config-workspace-error" role="alert"><strong>{configT("fixTheseValuesBeforeSaving")}</strong><ul>{errors.map((item) => <li key={item}>{item}</li>)}</ul></div>}
        {section === "config" && snapshot && <>
          {!snapshot.target && <p role="status">{snapshot.context.unavailableReason ?? configT("noEligibleWritableLayerWasResolved")}</p>}
          {snapshot.target?.readonlyReason && <p role="status">{snapshot.target.readonlyReason}</p>}
          {references.length > 0 && <div className="config-workspace-error" role="alert">
            <strong>{configT("providerReferencesMustBeUpdatedBeforeSaving")}</strong>
            <ul>{references.map((item) => <li key={item.id}><button type="button" className="config-link" onClick={() => document.getElementById(item.target)?.focus()}>{item.message}</button></li>)}</ul>
          </div>}
          {editor && editorValue && <fieldset disabled={!editable} className="config-workspace-provider-editor"><legend>{configT("editUserProvider")}</legend>
            <button type="button" className="config-link" onClick={() => navigate({ kind: "provider", key: null })}>{configT("backToProviderList")}</button>
            {(["id", "name", "baseUrl"] as const).map((key) => <div className="config-workspace-field" key={key}><label htmlFor={`provider-${key}`}>{({ id: configT("providerIdReferenceKey"), name: configT("displayName"), baseUrl: configT("baseUrl") })[key]}</label><input id={`provider-${key}`} aria-describedby={errors.length ? "config-draft-validation" : undefined} value={editorValue[key]} onChange={(event) => updateProvider({ [key]: event.target.value })} /></div>)}
            <div className="config-workspace-field"><label htmlFor="provider-wire">{configT("wireApi")}</label><select id="provider-wire" value={editorValue.wireApi} onChange={(event) => updateProvider({ wireApi: event.target.value })}>{["responses", "chat_completions", "azure_chat_completions"].map((value) => <option key={value} value={value}>{value}</option>)}</select></div>
            <div className="config-workspace-field"><label htmlFor="provider-envKey">{configT("environmentVariableName")}</label><input id="provider-envKey" aria-describedby={errors.length ? "config-draft-validation" : undefined} value={editorValue.envKey ?? ""} onChange={(event) => updateProvider({ envKey: event.target.value || null })} /></div>
            <small>{configT("secretsHidden")}</small>
            {editorChange?.originalId && editorValue.id !== editorChange.originalId && <button type="button" className="config-link" onClick={() => undoRename(editor)}>{configT("undoRename")}</button>}
          </fieldset>}
          <fieldset disabled={!editable} className="config-workspace-fields"><legend>{configT("defaults")}</legend>
            {fieldDefinitions.slice(0, 3).map(renderField)}
          </fieldset>
          {!editor && <>
          <div className="config-workspace-heading"><h3>{configT("providers")}</h3><button type="button" disabled={!editable || scope !== "user"} onClick={() => navigate({ kind: "addProvider" })}>{configT("addProvider")}</button></div>
          {snapshot.providers.map((row, index) => {
            const owned = isOwnedProvider(snapshot, row);
            const key = `provider:${row.id}`;
            const staged = owned ? draft.providers[key] : undefined;
            const deleted = Boolean(staged && !staged.value);
            return <div className="config-workspace-provider" key={`${sourceFile(row.origin)}:${row.id}:${index}`}>
              <div className="config-provider-identity"><strong>{staged?.value?.id ?? row.id}</strong><small>{sourceLabel(row.origin)}{row.readonlyReason && configT("readonly")}{deleted && configT("removalPending")}{staged?.value && staged.value.id !== row.id && configT("unsavedRename")}</small>
                {sourceFile(row.origin) && <small className="config-workspace-path">{sourceFile(row.origin)}</small>}
              </div>
              {owned && !row.readonlyReason && scope === "user" ? <div>
                <button type="button" disabled={!editable || deleted} onClick={() => navigate({ kind: "provider", key })}>{configT("edit")}</button>
                <button type="button" disabled={!editable} onClick={() => {
                  const providers = { ...draft.providers };
                  if (deleted) delete providers[key]; else providers[key] = { originalId: row.id, value: null };
                  setDraft({ ...draft, providers });
                }}>{deleted ? configT("undoRemoval") : configT("remove")}</button>
                {staged?.value && staged.value.id !== row.id && <button type="button" disabled={!editable} onClick={() => undoRename(key)}>{configT("undoRename")}</button>}
              </div> : <div>{row.origin && row.readonlyReason && <small>{configT("advancedSecretsHidden")}</small>}{sourceFile(row.origin) && <button type="button" disabled={conflict || Boolean(pending)} onClick={() => props.onOpenFile(sourceFile(row.origin)!)}>{configT("openSourceFile")}</button>}</div>}
            </div>;
          })}
          {Object.entries(draft.providers).filter(([, change]) => !change.originalId && change.value).map(([key, change]) => <div className="config-workspace-provider" key={key}><strong>{change.value!.id}</strong> {configT("newProvider")}<button type="button" disabled={!editable} onClick={() => navigate({ kind: "provider", key })}>{configT("edit")}</button><button type="button" disabled={!editable} onClick={() => { const providers = { ...draft.providers }; delete providers[key]; setDraft({ ...draft, providers }); if (editor === key) setEditor(null); }}>{configT("discardNewProvider")}</button></div>)}
          </>}
          <div className="config-workspace-heading"><h3>{configT("configuredModelEntries")}</h3><button type="button" disabled={!editable || scope !== "user"} onClick={() => { const key = `new-model:${++nextRow.current}`; setDraft({ ...draft, models: { ...draft.models, [key]: { index: null, model: "", provider: "", remove: false } } }); }}>{configT("addModelEntry")}</button></div>
          {[...snapshot.modelOptions.map((row) => ({ key: `model:${row.index}`, original: row, value: draft.models[`model:${row.index}`] ?? { index: row.index, model: row.model, provider: row.provider, remove: false } })),
            ...Object.entries(draft.models).filter(([, row]) => row.index === null).map(([key, value]) => ({ key, original: null, value })),
          ].map(({ key, original, value }) => <fieldset className="config-workspace-model" key={key} disabled={!editable || scope !== "user" || Boolean(original?.readonlyReason)}>
            <input aria-label={configT("modelEntryName")} value={value.model} onChange={(event) => setDraft({ ...draft, models: { ...draft.models, [key]: { ...value, model: event.target.value } } })} />
            <select id={`config-model-provider-${key}`} aria-label={configT("providerForModel", { model: value.model || configT("newModel") })} value={value.provider} aria-invalid={!choices.has(value.provider)} aria-describedby={references.find((item) => item.target === `config-model-provider-${key}`)?.id} onChange={(event) => setDraft({ ...draft, models: { ...draft.models, [key]: { ...value, provider: event.target.value } } })}>
              {!choices.has(value.provider) && <option value={value.provider}>{value.provider || configT("chooseProvider")} {configT("missing")}</option>}
              {[...choices].map(([id, name]) => <option key={id} value={id}>{name} · {id}</option>)}
            </select>
            <button type="button" onClick={() => { const models = { ...draft.models }; if (value.index === null) delete models[key]; else models[key] = { ...value, remove: !value.remove }; setDraft({ ...draft, models }); }}>{value.remove ? configT("undoRemoval") : configT("remove")}</button>
            {original?.readonlyReason && <small>{original.readonlyReason}</small>}
            {references.filter((item) => item.target === `config-model-provider-${key}`).map((item) => <small className="config-field-error" id={item.id} key={item.id}>{item.message}</small>)}
          </fieldset>)}
          {errors.length > 0 && write && <p id="config-draft-validation" className="config-workspace-error">{errors.join(" ")}</p>}
          <details className="config-execution"><summary>{configT("executionOtherDefaults")}</summary>
            <fieldset disabled={!editable} className="config-workspace-fields">{fieldDefinitions.slice(3).map(renderField)}</fieldset>
          </details>
        </>}
        {section === "compact" && <div className="config-workspace-resource">
          <div className="config-compact-heading">
            <h3>Compact</h3>
            {snapshot?.compactPreview?.path && <button type="button" className="config-open-file" title={configT("openFile")} aria-label={configT("openFile")} onClick={() => props.onOpenFile(snapshot.compactPreview!.path!)}><OpenIcon /></button>}
          </div>
          {snapshot?.compactPreview ? <>
            <div className="config-workspace-path">{snapshot.compactPreview.source} · {snapshot.compactPreview.path ?? configT("noSourceFile")}</div>
            <pre>{snapshot.compactPreview.text ?? ""}</pre>
          </> : <p>{snapshot?.compactError ?? snapshot?.context.unavailableReason ?? configT("previewUnavailable")}</p>}
        </div>}
        {(section === "instructions" || section === "skills") && snapshot && <ConfigResources
          key={`${section}:${scope}:${snapshot.context.threadId}:${snapshot.context.cwdIdentity}`}
          section={section} scope={scope} snapshot={snapshot} onReload={() => void load(requestRef.current)}
          onOpenFile={props.onOpenFile} />}
      </div>
      {section === "config" && <footer className="config-workspace-footer">
        <span role="status">{phase === "saving" ? configT("saving") : phase === "savedNeedsRead" ? configT("savedPreviewNotUpdated") : write ? configT("unsavedChanges") : configT("noUnsavedChanges")}</span>
        <div><button type="button" disabled={!write || busy || conflict || Boolean(pending)} onClick={() => { setDraft(emptyConfigDraft()); setNotice(null); }}>{configT("discardChanges")}</button>
          <button type="button" className="primary" disabled={!canSave} onClick={() => void save()}>{configT("save")}</button></div>
      </footer>}
    </div></div>
  </section>;
});
