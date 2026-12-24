import { configT } from "../i18n/catalogs/config";
import { useI18n } from "../i18n/react";
import { forwardRef, useEffect, useImperativeHandle, useRef, useState } from "react";
import type {
  ConfigWorkspaceReadParams, ConfigWorkspaceReadResponse, ConfigWorkspaceScope,
  ConfigWorkspaceProvider, ConfigWorkspaceProviderFields, ConfigWorkspaceProviderPatchField, JsonConfigValue,
  RunModel,
} from "../types";
import {
  buildWorkspaceWrite, canRemoveProvider, draftProviderChoices, emptyConfigDraft, fieldDraftValue, fieldFallbackValue,
  isCatalogRow, isOwnedProvider, isValidProviderBaseUrl, mergeCatalogRefresh, modelCatalogSignature, modelRowDraft, newModelKey, providerFields, snapshotModelKey,
  sourceFile, sourceLabel, validateWorkspaceDraft,
  workspaceReferenceErrors, type ConfigDraft,
  workspaceModelChoices,
  PROVIDER_RETRY_FIELDS, PROVIDER_RETRY_DEFAULTS, retryFieldErrors, retryInputValue,
  contextLimitError, modelContextHint, normalizeProviderFieldValue, parseContextInput,
  type ProviderRetryField,
} from "../lib/configWorkspace";
import { ConfigResources } from "./ConfigResources";
import { ConfigAccount } from "./ConfigAccount";
import { SettingsPanel } from "./SettingsPanel";
import { CopyIcon, OpenIcon, PlusIcon, RefreshIcon, TrashIcon, XIcon } from "./icons";
import "./ConfigWorkspace.css";

type Section = "account" | "config" | "providers" | "instructions" | "compact" | "skills" | "application";
type Phase = "loading" | "ready" | "saving" | "readError" | "savedNeedsRead";
type Navigation =
  | { kind: "context"; scope: ConfigWorkspaceScope }
  | { kind: "section"; section: Section }
  | { kind: "provider"; key: string | null }
  | { kind: "addProvider" }
  | { kind: "close" };
export type ConfigWorkspaceHandle = { requestClose: () => void; requestSection: (section: Section) => void };
type Props = {
  models?: readonly RunModel[];
  modelsLoading?: boolean;
  modelsError?: string | null;
  selectedThreadId: string | null;
  isActive: boolean;
  onCloseApproved: () => void;
  onOpenFile: (path: string) => void;
  onShowThread: (threadId: string) => void;
  onSaved?: () => void;
};

function preference(key: string, fallback: string) {
  try { return localStorage.getItem(`config-workspace:${key}`) ?? fallback; }
  catch { return fallback; }
}
function persist(key: string, value: string) {
  try { localStorage.setItem(`config-workspace:${key}`, value); } catch { /* preferences are optional */ }
}
function providerSelectionKey(snapshot: ConfigWorkspaceReadResponse, row: ConfigWorkspaceProvider) {
  return isOwnedProvider(snapshot, row) ? `provider:${row.id}` : `readonly:${JSON.stringify([row.origin?.name ?? null, row.id])}`;
}
function message(error: unknown) {
  return error instanceof Error ? error.message : () => configT("configurationCouldNotBeReadRetryTheRead");
}
const sections: Section[] = ["account", "config", "providers", "instructions", "compact", "skills", "application"];
const PROVIDER_MODEL_VISIBLE_ROWS = 20;
const sectionLabels = () => ({ account: configT("account"), config: "Config", providers: configT("providers"), instructions: configT("instructions"), compact: "Compact", skills: configT("skills"), application: configT("application") });
const initialSection = () => {
  const value = preference("section", "config");
  return sections.includes(value as Section) ? value as Section : "config";
};
const getFieldDefinitions = (): Array<{ key: string; label: string; options?: string[] }> => [
  { key: "model_provider", label: configT("defaultProvider") },
  { key: "image_provider", label: configT("imageProvider") },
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
    initialSection() !== "providers" && props.selectedThreadId && preference("scope", "user") === "thread" ? "thread" : "user");
  const [section, setSection] = useState<Section>(initialSection);
  const sectionRef = useRef(section);
  sectionRef.current = section;
  const [pending, setPendingState] = useState<Navigation | null>(null);
  const [editor, setEditor] = useState<string | null>(null);
  const [providerTarget, setProviderTarget] = useState<HTMLDivElement | null>(null);
  const [applicationTarget, setApplicationTarget] = useState<HTMLDivElement | null>(null);
  const focusNewProvider = useRef(false);
  const referenceFocus = useRef<string | null>(null);
  const modelFocus = useRef<string | null>(null);
  useEffect(() => {
    if (modelFocus.current) {
      const input = document.getElementById(modelFocus.current);
      if (input) {
        input.focus({ preventScroll: true });
        const detail = input.closest<HTMLElement>(".config-provider-detail");
        if (detail) {
          const bounds = detail.getBoundingClientRect();
          const field = input.getBoundingClientRect();
          if (field.bottom > bounds.bottom) detail.scrollTop += field.bottom - bounds.bottom;
        }
        modelFocus.current = null;
      }
    }
    if (!referenceFocus.current) return;
    const target = document.getElementById(referenceFocus.current);
    if (target) { target.focus(); referenceFocus.current = null; }
  }, [section, editor, draft]);
  useEffect(() => {
    if (focusNewProvider.current && editor?.startsWith("new:")) {
      focusNewProvider.current = false;
      document.getElementById("provider-id")?.focus({ preventScroll: true });
      const detail = document.querySelector<HTMLElement>(".config-provider-detail");
      if (detail) detail.scrollTop = 0;
      const list = document.querySelector<HTMLElement>(".config-provider-list");
      const selected = list?.querySelector<HTMLElement>(`[data-provider-key="${CSS.escape(editor)}"]`);
      if (list && selected) {
        const bounds = list.getBoundingClientRect();
        const row = selected.getBoundingClientRect();
        if (row.bottom > bounds.bottom) list.scrollTop += row.bottom - bounds.bottom;
        else if (row.top < bounds.top) list.scrollTop += row.top - bounds.top;
      }
    }
  }, [editor]);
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
  const catalogRefreshSequence = useRef(0);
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
    // Any full snapshot read supersedes a silent catalog re-read in flight.
    catalogRefreshSequence.current += 1;
    setEditor((selected) => {
      const change = selected ? draftRef.current.providers[selected] : null;
      const id = change?.value?.id;
      if (id && value.providers.some((row) => row.id === id && isOwnedProvider(value, row))) return `provider:${id}`;
      if (selected && value.providers.some((row) => providerSelectionKey(value, row) === selected)) return selected;
      const first = value.providers[0];
      return first ? providerSelectionKey(value, first) : null;
    });
    snapshotRef.current = value; setSnapshot(value);
    requestRef.current = request;
    scopeRef.current = request.scope; setScope(request.scope); persist("scope", request.scope);
    setDraft(emptyConfigDraft());
    setConflict(false); conflictRef.current = false;
    setShowValidation(false);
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
    focusNewProvider.current = true;
    setEditor(key);
  }
  function finishNavigation(nav: Navigation | null) {
    if (!nav) return;
    if (nav.kind === "section") { setSection(nav.section); persist("section", nav.section); }
    if (nav.kind === "context" && nav.scope === "thread" && section === "providers") {
      setSection("config"); persist("section", "config");
    }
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
    const desiredScope = nav?.kind === "context" ? nav.scope
      : nav?.kind === "section" && nav.section === "providers" ? "user" : scopeRef.current;
    const latest = { threadId: selectedRef.current, scope: desiredScope };
    if (phaseRef.current === "loading" || !snapshotRef.current
      || latest.threadId !== lastReadRef.current.threadId || latest.scope !== lastReadRef.current.scope
      || latest.threadId !== requestRef.current.threadId || latest.scope !== requestRef.current.scope) {
      void load(latest, nav ?? undefined);
    } else finishNavigation(nav);
  }
  function navigate(nav: Navigation) {
    if (nav.kind === "section" && nav.section === "account") {
      finishNavigation(nav);
      return;
    }
    if (operation.current || phaseRef.current === "savedNeedsRead" || pendingRef.current) return;
    if (sectionRef.current === "account" && !snapshotRef.current && nav.kind === "section") {
      finishNavigation(nav);
      const desiredScope = nav.section === "providers" ? "user" : scopeRef.current;
      void load(
        { threadId: selectedRef.current, scope: desiredScope },
        nav,
      );
      return;
    }
    if (nav.kind === "provider" || nav.kind === "addProvider") {
      if (!conflictRef.current) finishNavigation(nav);
      return;
    }
    if (nav.kind === "section" && nav.section === section) {
      if (section === "application") document.getElementById("config-application-heading")?.focus();
      return;
    }
    if (nav.kind === "section" && scopeRef.current === "user"
      && ["config", "providers"].includes(section) && ["config", "providers"].includes(nav.section)) {
      if (!conflictRef.current) finishNavigation(nav);
      return;
    }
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
      props.onSaved?.();
      const selectedId = editor ? draftRef.current.providers[editor]?.value?.id : null;
      if (selectedId) setEditor(`provider:${selectedId}`);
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

  useImperativeHandle(ref, () => ({
    requestClose: () => actions.current.navigate({ kind: "close" }),
    requestSection: (section) => actions.current.navigate({ kind: "section", section }),
  }));
  useEffect(() => {
    if (initialSection() === "account") {
      setPhase("ready");
      return () => { ++sequence.current; };
    }
    const request = { threadId: selectedRef.current, scope: scopeRef.current };
    void load(request);
    return () => { ++sequence.current; };
  }, []);
  const previousSelected = useRef(props.selectedThreadId);
  useEffect(() => {
    if (previousSelected.current === props.selectedThreadId) return;
    previousSelected.current = props.selectedThreadId;
    if (sectionRef.current === "account") return;
    actions.current.navigate({ kind: "context", scope: scopeRef.current });
  }, [props.selectedThreadId]);
  const previousModels = useRef(modelCatalogSignature(props.models));
  useEffect(() => {
    const signature = modelCatalogSignature(props.models);
    if (previousModels.current === signature) return;
    // A failed or empty `model/list` is not a catalog change: keep the rows we
    // already show and do not churn workspace reads; the next non-empty list
    // is compared against the last good catalog.
    if (signature === "[]") return;
    // `model/list` refreshed (cache watcher or save). Re-read the workspace
    // snapshot quietly and fold the fresh provider catalogs into place: never
    // touch the draft, never show loading, and keep the old rows on failure.
    if (phase !== "ready" || operation.current || pendingRef.current) return;
    previousModels.current = signature;
    const request = requestRef.current;
    const token = ++catalogRefreshSequence.current;
    const base = snapshotRef.current;
    void window.codexDesktop.readWorkspaceConfig(request).then((response) => {
      if (token !== catalogRefreshSequence.current || snapshotRef.current !== base) return;
      const current = snapshotRef.current;
      if (!current) return;
      const merged = mergeCatalogRefresh(current, response.modelOptions);
      if (merged === current) return;
      snapshotRef.current = merged;
      setSnapshot(merged);
    }).catch(() => {});
  }, [props.models, phase, pending]);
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
  const choices = snapshot ? draftProviderChoices(snapshot, draft) : new Map<string, string>();
  const errors = snapshot ? validateWorkspaceDraft(snapshot, draft, choices) : [];
  const busy = phase === "saving" || phase === "loading" || phase === "savedNeedsRead";
  const editable = phase === "ready" && !pending && !conflict && Boolean(snapshot?.target) && !snapshot?.target?.readonlyReason;
  const canSubmit = phase === "ready" && Boolean(snapshot?.target) && !snapshot?.target?.readonlyReason
    && Boolean(write) && !conflict && errors.length === 0;
  const canSave = editable && canSubmit;
  const references = snapshot ? workspaceReferenceErrors(snapshot, draft, choices) : [];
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
    if (props.isActive && showValidation) errorSummary.current?.focus();
  }, [showValidation, props.isActive]);
  useEffect(() => {
    if (section === "account") setPending(null);
  }, [section]);
  const editorChange = editor ? draft.providers[editor] : null;
  const editorOriginal = snapshot?.providers.find((row) => providerSelectionKey(snapshot, row) === editor) ?? null;
  const isRetryField = (key: string): key is ProviderRetryField =>
    (PROVIDER_RETRY_FIELDS as readonly string[]).includes(key);
  const editorValue = editorChange?.value ?? (editorOriginal ? {
    ...providerFields(editorOriginal),
    ...Object.fromEntries(Object.entries(editorChange?.patch ?? {}).filter(([key]) => key !== "apiKey").map(([key, value]) =>
      [key, isRetryField(key) ? (typeof value === "number" ? value : null) : (value ?? "")])),
  } : null);
  function updateProvider(patch: Partial<ConfigWorkspaceProviderFields>) {
    if (!editor || !editorValue || !editable) return;
    if (editorOriginal && !editorOriginal.editableFields?.includes("id")) {
      const changes = { ...editorChange?.patch };
      for (const [key, value] of Object.entries(patch)) {
        const field = key as ConfigWorkspaceProviderPatchField;
        if (!editorOriginal.editableFields?.includes(field)) continue;
        const original = field === "apiKey" ? null : editorOriginal[field];
        // Integer retry fields keep an explicit `0` and compare numerically;
        // text fields treat null/undefined/"" as the same empty state.
        const unchanged = isRetryField(field)
          ? (typeof value === "number" ? value : null) === (typeof original === "number" ? original : null)
          : (value ?? "") === (original ?? "");
        if (unchanged) delete changes[field];
        else changes[field] = normalizeProviderFieldValue(field, value);
      }
      setDraft({ ...draft, providers: { ...draft.providers, [editor]: {
        originalId: editorOriginal.id, value: null, patch: changes,
      } } });
      return;
    }
    const models = !editorOriginal && patch.id ? Object.fromEntries(Object.entries(draft.models).map(([key, row]) =>
      [key, row.index === null && row.provider === editorValue.id ? { ...row, provider: patch.id! } : row])) : draft.models;
    setDraft({ ...draft, models, providers: { ...draft.providers, [editor]: {
      originalId: editorChange?.originalId ?? editorOriginal?.id ?? null,
      value: { ...editorValue, ...patch },
      patch: editorChange?.patch,
    } } });
    setNotice(null);
  }
  function updateRetry(field: ProviderRetryField, raw: string) {
    const trimmed = raw.trim();
    // `Number("") === 0`, so test the raw string for empty before converting:
    // clearing the field must delete the key, not write `0` (= unlimited).
    const value = trimmed === "" ? null : Number(trimmed);
    updateProvider({ [field]: Number.isNaN(value) ? null : value } as Partial<ConfigWorkspaceProviderFields>);
  }
  function updateProviderKey(value: string | null) {
    if (!editor || !editorValue || !editable ||
        (editorOriginal && !editorOriginal.editableFields?.includes("apiKey"))) return;
    const patch = { ...editorChange?.patch };
    if (value !== null && !value.trim()) delete patch.apiKey;
    else patch.apiKey = value;
    if (!Object.keys(patch).length && editorOriginal && !editorOriginal.editableFields?.includes("id")) {
      const providers = { ...draft.providers };
      delete providers[editor];
      setDraft({ ...draft, providers });
      return;
    }
    setDraft({ ...draft, providers: { ...draft.providers, [editor]: {
      originalId: editorChange?.originalId ?? editorOriginal?.id ?? null,
      value: editorChange?.value ?? (!editorOriginal || editorOriginal.editableFields?.includes("id") ? editorValue : null),
      ...(Object.keys(patch).length ? { patch } : {}),
    } } });
  }
  function changeField(key: string, value: JsonConfigValue) {
    setDraft({ ...draftRef.current, fields: { ...draftRef.current.fields, [key]: value } });
    setNotice(null);
  }
  function cancelNavigation() {
    setPending(null);
    if (props.isActive && previousFocus.current?.isConnected) previousFocus.current.focus();
  }
  function discardDraft() {
    setDraft(emptyConfigDraft());
    if (editor?.startsWith("new:")) {
      const first = snapshotRef.current?.providers[0];
      setEditor(first && snapshotRef.current ? providerSelectionKey(snapshotRef.current, first) : null);
    }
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
  function discardNewProvider(key: string) {
    const id = draft.providers[key]?.value?.id;
    if (!id || !snapshot) return;
    if (fieldDraftValue(snapshot, draft, "model_provider") === id) {
      setError(() => () => configT("providerStillReferenced"));
      focusReference("config-field-model_provider");
      return;
    }
    if (fieldDraftValue(snapshot, draft, "image_provider") === id) {
      setError(() => () => configT("providerStillReferenced"));
      focusReference("config-field-image_provider");
      return;
    }
    const existingPosition = snapshot.modelOptions.findIndex((row, position) => {
      const value = draft.models[snapshotModelKey(position)] ?? { ...row, remove: false };
      return !value.remove && value.provider === id;
    });
    if (existingPosition >= 0) {
      setError(() => () => configT("providerStillReferenced"));
      focusReference(`config-model-provider-${snapshotModelKey(existingPosition)}`);
      return;
    }
    const providers = { ...draft.providers }; delete providers[key];
    const models = Object.fromEntries(Object.entries(draft.models).filter(([, row]) => row.index !== null || row.provider !== id));
    setDraft({ ...draft, providers, models });
    if (editor === key) {
      const first = snapshot.providers[0];
      setEditor(first ? providerSelectionKey(snapshot, first) : null);
    }
  }
  function focusReference(target: string) {
    if (!snapshot) return;
    referenceFocus.current = target;
    if (target.startsWith("config-field-")) {
      setSection("config"); persist("section", "config");
    } else {
      const key = target.slice("config-model-provider-".length);
      const original = key.startsWith("model:")
        ? snapshot.modelOptions[Number(key.slice("model:".length))] ?? null : null;
      const value = draft.models[key] ?? original;
      const currentIndex = snapshot.providers.findIndex((row) => row.id === value?.provider);
      const index = currentIndex >= 0 ? currentIndex : snapshot.providers.findIndex((row) => row.id === original?.provider);
      const fresh = Object.entries(draft.providers).find(([, row]) => !row.originalId && row.value?.id === value?.provider);
      if (fresh) setEditor(fresh[0]);
      else if (index >= 0) {
        const row = snapshot.providers[index]!;
        setEditor(providerSelectionKey(snapshot, row));
      }
      setSection("providers"); persist("section", "providers");
    }
    const mounted = document.getElementById(target);
    if (mounted) { mounted.focus(); referenceFocus.current = null; }
  }
  function renderProviderEditor() {
    if (!editor || !editorValue) return null;
    const capability = (key: ConfigWorkspaceProviderPatchField) =>
      !editorOriginal || Boolean(editorOriginal.editableFields?.includes(key));
    const builtinOpenAi = editorOriginal?.id === "openai" && !editorOriginal.origin;
    const invalidUrl = Boolean(editorValue.baseUrl) && !isValidProviderBaseUrl(editorValue.baseUrl);
    return <div className="config-workspace-provider-editor">
      <h3 className="config-provider-title">{editorValue.name || editorValue.id}</h3>
      <div className="config-provider-source"><span>{editorOriginal ? sourceLabel(editorOriginal.origin) : configT("newProvider")}
        {sourceFile(editorOriginal?.origin) && <> · {sourceFile(editorOriginal?.origin)!.split("/").at(-1)}</>}</span>
        {sourceFile(editorOriginal?.origin) && <button type="button" className="config-open-file" title={configT("openSourceFile")} aria-label={configT("openSourceFile")}
          disabled={conflict || Boolean(pending)} onClick={() => props.onOpenFile(sourceFile(editorOriginal?.origin)!)}><OpenIcon /></button>}
      </div>
      <div className="config-provider-detail-actions">
        {editor.startsWith("new:") ? <button type="button" className="config-open-file" title={configT("discardNewProvider")} aria-label={configT("discardNewProvider")}
          disabled={!editable}
          onClick={() => discardNewProvider(editor)}><XIcon /></button>
          : snapshot && editorOriginal && canRemoveProvider(snapshot, editorOriginal) && <button type="button" className="config-open-file"
            disabled={!editable}
            title={configT(editorChange && !editorChange.value && !editorChange.patch ? "undoRemoval" : "remove")}
            aria-label={configT(editorChange && !editorChange.value && !editorChange.patch ? "undoRemoval" : "remove")}
            onClick={() => {
              const providers = { ...draft.providers };
              if (editorChange && !editorChange.value && !editorChange.patch) delete providers[editor];
              else providers[editor] = { originalId: editorOriginal.id, value: null };
              setDraft({ ...draft, providers });
            }}>{editorChange && !editorChange.value && !editorChange.patch ? <RefreshIcon /> : <TrashIcon />}</button>}
        {editorChange?.value && editorChange.originalId && editorChange.value.id !== editorChange.originalId &&
          <button type="button" className="config-link" disabled={!editable} onClick={() => undoRename(editor)}>{configT("undoRename")}</button>}
      </div>
      <fieldset className="config-provider-fields" disabled={!editable || scope !== "user"}>
      {builtinOpenAi ? <dl className="config-provider-facts">
        <dt>{configT("providerFieldId")}</dt><dd>{editorOriginal.id}</dd>
        <dt>{configT("wireApi")}</dt><dd>{editorOriginal.wireApi ?? configT("unavailable")}</dd>
      </dl> : (["id", "name", "baseUrl", "wireApi"] as const).map((key) =>
        <div className="config-workspace-field" key={key}>
          <label htmlFor={`provider-${key}`}>{({
            id: configT("providerFieldId"), name: configT("name"), baseUrl: configT("baseUrl"),
            wireApi: configT("wireApi"),
          })[key]}</label>
          {key === "wireApi" ? <select id={`provider-${key}`} disabled={!capability(key)} value={editorOriginal && !capability(key) ? "" : editorValue[key]}
            onChange={(event) => updateProvider({ wireApi: event.target.value })}>
            {!capability(key) && <option value="">{configT("secretsHidden")}</option>}
            {["responses", "chat_completions", "azure_chat_completions"].map((wire) => <option key={wire}>{wire}</option>)}
          </select> : <input id={`provider-${key}`} disabled={!capability(key)} value={editorValue[key] ?? ""}
            required={key === "id" || key === "name" || key === "baseUrl"}
            aria-label={key === "id" ? configT("providerIdReferenceKey") : key === "name" ? configT("displayName") : undefined}
            aria-invalid={key === "baseUrl" && invalidUrl}
            aria-describedby={key === "baseUrl" && invalidUrl ? "provider-baseUrl-error" : showValidation && errors.length ? "config-draft-validation" : undefined}
            onChange={(event) => updateProvider({ [key]: event.target.value })} />}
          {key === "baseUrl" && invalidUrl && <small className="config-field-error" id="provider-baseUrl-error">{configT("providerBaseUrlMustBeHttpsWithoutCredentialsOrQueryParameters")}</small>}
        </div>)}
      {!builtinOpenAi && <div className="config-workspace-field">
        <label htmlFor="provider-apiKey">{configT("providerFieldApiKey")}</label>
        <div className="config-field-control config-provider-key-control">
          <input id="provider-apiKey" type="password" autoComplete="new-password"
            disabled={!capability("apiKey")} value={typeof editorChange?.patch?.apiKey === "string" ? editorChange.patch.apiKey : ""}
            onChange={event => updateProviderKey(event.target.value)} />
          <button type="button" className="config-link config-provider-key-clear"
            disabled={!capability("apiKey")} onClick={() => updateProviderKey(null)}>{configT("clearProviderKey")}</button>
        </div>
      </div>}
      {!builtinOpenAi && (() => {
        const retryValues: Partial<Record<ProviderRetryField, number | null>> = {};
        for (const field of PROVIDER_RETRY_FIELDS) {
          const value = editorValue[field];
          retryValues[field] = typeof value === "number" ? value : null;
        }
        const fieldErrors = retryFieldErrors(retryValues);
        const fields: Array<{ field: ProviderRetryField; label: string; full?: boolean }> = [
          { field: "requestRetryBaseDelayMs", label: configT("retryBackoffStart") },
          { field: "requestRetryMaxDelayMs", label: configT("retryBackoffMax") },
          { field: "requestMaxRetries", label: configT("retryRequestRetries") },
          { field: "streamMaxRetries", label: configT("retryStreamRetries") },
          { field: "streamIdleTimeoutMs", label: configT("retryStreamIdleTimeout"), full: true },
        ];
        return <div className="config-provider-retries">
          <div className="config-workspace-heading">
            <h3>{configT("retryHeading")}</h3>
            <span className="config-provider-pill">config.toml</span>
          </div>
          <div className="config-provider-retry-grid">
            {fields.map(({ field, label, full }) => {
              const error = fieldErrors[field];
              const value = editorValue[field];
              const inputId = `provider-retry-${field}`;
              const errorId = `${inputId}-error`;
              const input = <input id={inputId} type="number" inputMode="numeric" min={0}
                disabled={!capability(field)}
                value={typeof value === "number" ? retryInputValue(value) : ""}
                placeholder={`${PROVIDER_RETRY_DEFAULTS[field]} (default)`}
                aria-invalid={Boolean(error)}
                aria-describedby={error ? errorId : undefined}
                onChange={(event) => updateRetry(field, event.target.value)} />;
              const feedback = <>
                {error && <small className="config-field-error" id={errorId} role="alert">{error}</small>}
              </>;
              return <div className={`config-provider-retry-field${full ? " config-provider-retry-field-full" : ""}`} key={field}>
                <label htmlFor={inputId}>{label}</label>
                <div className="config-provider-retry-control">{input}{feedback}</div>
              </div>;
            })}
          </div>
        </div>;
      })()}
      {!builtinOpenAi && editorOriginal?.readonlyReason && <small>{editorOriginal.readonlyReason}</small>}
      </fieldset>
    </div>;
  }
  function renderProviderModels() {
    if (!snapshot || !editorValue) return null;
    const rows = [
      ...snapshot.modelOptions.map((row, position) => ({ key: snapshotModelKey(position), original: row,
        value: draft.models[snapshotModelKey(position)] ?? modelRowDraft(row) })),
      ...Object.entries(draft.models).filter(([key]) => key.startsWith("new-model:")).map(([key, value]) => ({ key, original: null, value })),
    ].filter(({ value }) => value.provider === editorValue.id || value.provider === editorOriginal?.id);
    const visibleRows = rows.slice(0, PROVIDER_MODEL_VISIBLE_ROWS);
    const hiddenRows = rows.slice(PROVIDER_MODEL_VISIBLE_ROWS);
    // A row the user just added must stay visible (and focusable) even when the
    // provider already has more than `PROVIDER_MODEL_VISIBLE_ROWS` catalog rows;
    // only the existing snapshot rows fold behind the details summary.
    const foldedRows = hiddenRows.filter(({ key }) => !key.startsWith("new-model:"));
    const extraDraftRows = hiddenRows.filter(({ key }) => key.startsWith("new-model:"));
    const renderRow = ({ key, original, value }: (typeof rows)[number]) => {
      const catalogAware = Boolean(original && isCatalogRow(original));
      const hasOverride = catalogAware && (value.contextWindow ?? "").trim() !== "";
      const parsed = parseContextInput(value.contextWindow ?? "");
      const contextError = parsed === "invalid" ? configT("contextWindowMustBeAPositiveWholeNumber")
        : catalogAware && typeof parsed === "number" ? contextLimitError(original?.catalogMaxContextWindow, parsed) : null;
      const contextErrorId = `config-model-context-${key}-error`;
      const contextHintId = `config-model-context-${key}-hint`;
      const contextHint = catalogAware ? modelContextHint(original, value.contextWindow) : null;
      const removable = original ? original.index !== null : true;
      const badge = catalogAware ? (hasOverride ? configT("modelBadgeOverride") : configT("modelBadgeCatalog")) : null;
      const modelNameId = `config-model-name-${key}`;
      const contextId = `config-model-context-${key}`;
      return <fieldset className={`config-provider-model-row${value.remove ? " config-provider-model-row-removed" : ""}`} key={key} data-provider={value.provider}
        disabled={!editable || scope !== "user" || Boolean(original?.readonlyReason)}>
        <div className="config-provider-model-cell">
          {catalogAware
            ? <span className="config-provider-model-label">{configT("modelColumnModel")}</span>
            : <label className="config-provider-model-label" htmlFor={modelNameId}>{configT("modelColumnModel")}</label>}
          {catalogAware
            ? <div className="config-provider-model-readonly">
              <span className="config-provider-model-name">{value.model}</span>
              {badge && <span className={`config-provider-badge ${hasOverride ? "config-provider-badge-override" : "config-provider-badge-catalog"}`}>{badge}</span>}
            </div>
            : <input id={modelNameId} aria-label={configT("modelEntryName")} value={value.model}
              onChange={(event) => setDraft({ ...draft, models: { ...draft.models, [key]: { ...value, model: event.target.value } } })} />}
        </div>
        <div className="config-provider-model-cell">
          <label className="config-provider-model-label" htmlFor={contextId}>{configT("modelColumnContext")}</label>
          <input id={contextId} type="number" inputMode="numeric" min={1} aria-label={configT("modelColumnContext")}
            aria-invalid={Boolean(contextError)}
            aria-describedby={[contextError && contextErrorId, contextHint && contextHintId].filter(Boolean).join(" ") || undefined}
            placeholder={configT(catalogAware ? "modelContextPlaceholderCatalog" : "modelContextPlaceholderManual")}
            value={value.contextWindow ?? ""}
            onChange={(event) => setDraft({ ...draft, models: { ...draft.models, [key]: { ...value, contextWindow: event.target.value } } })} />
          {contextHint && <small className="config-provider-model-hint" id={contextHintId}>{contextHint}</small>}
          {contextError && <small className="config-field-error" id={contextErrorId} role="alert">{contextError}</small>}
        </div>
        <div className="config-provider-model-actions">
          {removable && <button type="button" className="config-open-file" title={configT(value.remove ? "undoRemoval" : "remove")} aria-label={configT(value.remove ? "undoRemoval" : "remove")}
            onClick={() => { const models = { ...draft.models }; if (!original) delete models[key]; else models[key] = { ...value, remove: !value.remove }; setDraft({ ...draft, models }); }}>
            {value.remove ? <RefreshIcon /> : <TrashIcon />}</button>}
        </div>
        {!catalogAware && !choices.has(value.provider) && <select id={`config-model-provider-${key}`} aria-label={configT("providerForModel", { model: value.model || configT("newModel") })}
          value={value.provider} aria-invalid={!choices.has(value.provider)} aria-describedby={references.find((item) => item.target === `config-model-provider-${key}`)?.id} onChange={(event) =>
            setDraft({ ...draft, models: { ...draft.models, [key]: { ...value, provider: event.target.value } } })}>
          {!choices.has(value.provider) && <option value={value.provider}>{value.provider || configT("chooseProvider")} {configT("missing")}</option>}
          {[...choices].map(([id, name]) => <option key={id} value={id}>{name} · {id}</option>)}
        </select>}
        {original?.readonlyReason && <small>{original.readonlyReason}</small>}
        {references.filter((item) => item.target === `config-model-provider-${key}`).map((item) =>
          <small className="config-field-error" id={item.id} key={item.id}>{item.message}</small>)}
      </fieldset>;
    };
    return <div className="config-provider-models">
      <div className="config-workspace-heading"><h3>{configT("modelsHeading")}</h3>
        <button type="button" className="config-open-file" title={configT("addModelEntry")} aria-label={configT("addModelEntry")}
          disabled={!editable || scope !== "user"} onClick={() => {
            const key = newModelKey(++nextRow.current);
            modelFocus.current = `config-model-name-${key}`;
            setDraft({ ...draft, models: { ...draft.models, [key]: { index: null, model: "", provider: editorValue.id, remove: false, contextWindow: "" } } });
          }}><PlusIcon /></button>
      </div>
      {visibleRows.map(renderRow)}
      {foldedRows.length > 0 && <details className="config-provider-models-more">
        <summary>{configT("showAllProviderModels", { count: rows.length })}</summary>
        {foldedRows.map(renderRow)}
      </details>}
      {extraDraftRows.map(renderRow)}
    </div>;
  }
  function renderField(field: ReturnType<typeof getFieldDefinitions>[number]) {
    if (!snapshot) return null;
    const value = fieldDraftValue(snapshot, draft, field.key);
    const modelCatalog = scope === "user" && field.key === "model"
      ? workspaceModelChoices(snapshot, draft, props.models ?? []) : null;
    const providerField = field.key === "model_provider" || field.key === "image_provider";
    const options = providerField ? [...choices.keys()]
      : modelCatalog ? [...modelCatalog.choices.keys()] : field.options;
    const fieldDefault = snapshot.defaults?.[field.key];
    const defaultValue = typeof fieldDefault === "string" ? fieldDefault : undefined;
    const fallback = fieldFallbackValue(snapshot, field.key);
    const string = typeof value === "string" ? value
      : value === undefined && typeof fallback === "string" && options?.includes(fallback) ? fallback : "__inherit__";
    const unsupported = string !== "__inherit__" && options && !options.includes(string);
    const reference = references.find((item) => item.target === `config-field-${field.key}`);
    return <div className="config-workspace-field" key={field.key}>
      <label htmlFor={`config-field-${field.key}`}>{field.label}</label>
      <div className="config-field-control">
        {options ? <select id={`config-field-${field.key}`} value={string}
          disabled={scope === "thread" && providerField} aria-invalid={Boolean(unsupported || reference)}
          aria-describedby={reference?.id}
          onChange={(event) => changeField(field.key, event.target.value === "__inherit__" ? null : event.target.value)}>
          <option value="__inherit__">{configT(scope === "user" ? "notSetInUser" : "useInheritedValue")}</option>
          {unsupported && <option value={string}>{string} {configT("missingUnsupported")}</option>}
          {options.map((option) => {
            const label = providerField ? `${choices.get(option)} · ${option}` : modelCatalog?.choices.get(option) ?? option;
            return <option key={option} value={option}>{option === defaultValue ? `${label}${configT("defaultOptionSuffix")}` : label}</option>;
          })}
        </select> : <input id={`config-field-${field.key}`} value={typeof value === "string" ? value : ""}
          aria-describedby={reference?.id} placeholder={configT("inheritedValue", { value: String(snapshot.inheritedValues[field.key] ?? snapshot.defaults?.[field.key] ?? configT("default2")) })}
          onChange={(event) => changeField(field.key, event.target.value)} />}
        {reference && <small id={reference.id} className="config-field-error">{reference.message}</small>}
      </div>
      <div className="config-field-source">
        {modelCatalog && <small role="status">{props.modelsLoading ? configT("configModelsLoading")
          : props.modelsError ? configT("configModelsError", { error: props.modelsError })
          : modelCatalog.catalogCount === 0 ? configT("configModelsEmpty") : modelCatalog.provider === null ? configT("configModelsAllProviders") : null}</small>}
      </div>
    </div>;
  }

  return <section ref={root} className="config-workspace-shell" aria-label={configT("configurationWorkspace")}><div className={`config-workspace${section === "account" ? " config-workspace-account" : ""}`}>
    {section === "account" ? null : section === "application" ? <div className="config-workspace-scopes">{configT("application")}</div> : <div className="config-workspace-scopes" role="tablist" aria-label={configT("writeLayer")} aria-orientation="horizontal" onKeyDown={(event) => {
      if (!["ArrowLeft", "ArrowRight"].includes(event.key)) return;
      event.preventDefault();
      const next = scope === "user" && props.selectedThreadId ? "thread" : "user";
      (event.currentTarget.querySelector(`[data-scope="${next}"]`) as HTMLButtonElement)?.focus();
      navigate({ kind: "context", scope: next });
    }}>
      <button type="button" role="tab" data-scope="user" aria-controls="config-section-panel" aria-selected={scope === "user"} disabled={busy || Boolean(pending) || conflict} onClick={() => navigate({ kind: "context", scope: "user" })}>{configT("userDefaults")}</button>
      <button type="button" role="tab" data-scope="thread" aria-controls="config-section-panel" aria-selected={scope === "thread"} disabled={busy || Boolean(pending) || conflict || !props.selectedThreadId} onClick={() => navigate({ kind: "context", scope: "thread" })}>{configT("currentThreadContext")}</button>
    </div>}
    <aside className="config-workspace-nav">
      <div role="tablist" aria-label={configT("configurationSections")} aria-orientation={narrow ? "horizontal" : "vertical"} onKeyDown={(event) => {
        if (!(narrow ? ["ArrowLeft", "ArrowRight"] : ["ArrowDown", "ArrowUp"]).includes(event.key)) return;
        event.preventDefault();
        const direction = ["ArrowDown", "ArrowRight"].includes(event.key) ? 1 : -1;
        const next = sections[(sections.indexOf(section) + direction + sections.length) % sections.length]!;
        (event.currentTarget.querySelector(`[data-section="${next}"]`) as HTMLButtonElement | null)?.focus();
        navigate({ kind: "section", section: next });
      }}>
        {sections.map((item) => <button key={item} id={`config-section-${item}`} aria-controls="config-section-panel" data-section={item} type="button" role="tab" aria-selected={section === item} tabIndex={section === item ? 0 : -1} disabled={item !== "account" && (busy || Boolean(pending) || conflict)} onClick={() => navigate({ kind: "section", section: item })}>{sectionLabel[item]}</button>)}
      </div>
    </aside>
    <div className="config-workspace-body">
      {scope === "thread" && section !== "application" && section !== "account" && <header className="config-workspace-header">
        <div className="config-context-thread"><span>{configT("thread")} {boundThread ?? configT("noneSelected")}</span> {boundThread && <button type="button" className="config-link" onClick={() => props.onShowThread(boundThread)}>{configT("showThread")}</button>}</div>
        <div className="config-workspace-path">{configT("configCwd")} {snapshot?.context.cwd ?? configT("unavailable")}</div>
        <small>{configT("filesystem")} {snapshot?.context.filesystem ?? configT("unavailable")}</small>
      </header>}
      {detached && section !== "account" && <div className="config-workspace-detached">{configT("draftFor")} {boundThread ?? configT("noThread")} {configT("currentSelection")} {props.selectedThreadId ?? configT("none")} <button type="button" disabled={busy} onClick={() => navigate({ kind: "context", scope })}>{configT("useCurrentThread")}</button></div>}
      <div id="config-section-panel" className={`config-workspace-scroll${section === "providers" ? " config-workspace-provider-scroll" : section === "instructions" || section === "skills" ? " config-workspace-resource-scroll" : ""}`} role="tabpanel" aria-labelledby={`config-section-${section}`}>
        {section === "account" && <ConfigAccount />}
        {section === "config" && <>
          <h2>{scope === "user" ? configT("userConfig") : configT("currentThreadConfigurationContext")}</h2>
          {snapshot?.target && <div className="config-workspace-target"><span>{configT("target")} {snapshot.target.path} {configT("sharedFile")}</span>{snapshot.target.exists && <button type="button" className="config-link" disabled={conflict || Boolean(pending)} onClick={() => props.onOpenFile(snapshot.target!.path)}>{configT("openSourceFile")}</button>}</div>}
        </>}
        {section !== "account" && busy && <p role="status">{phase === "saving" ? configT("savingReadingBackTheOriginalTarget") : phase === "savedNeedsRead" ? configT("savedPreviewUnavailable") : configT("loadingConfiguration", { target: lastReadRef.current.threadId ?? configT("userDefaults") })}</p>}
        {section !== "account" && notice && <p className="config-workspace-notice" role="status">{notice()}</p>}
        {section !== "account" && error && <div className="config-workspace-error" role="alert" ref={errorSummary} tabIndex={-1}>{typeof error === "function" ? error() : error}</div>}
        {section !== "account" && phase === "readError" && <button type="button" className="config-open-file" title={configT("retryRead")} aria-label={configT("retryRead")} onClick={() => void load(lastReadRef.current)}><RefreshIcon /></button>}
        {section !== "account" && phase === "savedNeedsRead" && <button type="button" className="config-open-file" title={configT("retryReadOnly")} aria-label={configT("retryReadOnly")} onClick={() => void retrySavedRead()}><RefreshIcon /></button>}
        {section !== "account" && conflict && <div className="config-workspace-conflict" role="alert">
          <strong>{configT("theConfigurationChangedYourDraftAndOriginalVersionAreKept")}</strong>
          <p>{configT("saveIsBlockedReloadAndDiscardTheDraftToUseTheNewBaseline")}</p>
          <button type="button" onClick={() => setError(null)}>{configT("keepDraft")}</button>
          <button type="button" disabled={busy} onClick={() => void reloadDiscard()}>{configT("reloadAndDiscardDraft")}</button>
          <button type="button" className="config-open-file" title={configT("copyDraft")} aria-label={configT("copyDraft")} onClick={() => void copy(JSON.stringify({ fields: write?.fields ?? {}, providers: write?.providers ?? [], models: write?.models ?? [] }, null, 2))}><CopyIcon /></button>
        </div>}
        {pending && <div className="config-workspace-decision" role="alertdialog" aria-label={configT("unsavedConfigurationChanges")} onKeyDown={(event) => {
          if (event.key === "Escape") { event.preventDefault(); cancelNavigation(); }
        }}>
          <strong>{configT("unsavedChangesFor")} {boundThread ?? configT("userDefaults")}</strong>
          <p>{configT("saveTheOriginalTargetOrDiscardTheseChangesBeforeContinuing")}</p>
          <button type="button" ref={cancelButton} disabled={busy} onClick={cancelNavigation}>{configT("cancel")}</button>
          <button type="button" disabled={busy} onClick={() => { const nav = pendingRef.current; discardDraft(); setConflict(false); conflictRef.current = false; continueNavigation(nav); }}>{configT("discardAndContinue")}</button>
          <button type="button" disabled={!canSubmit} onClick={() => void save(pendingRef.current)}>{configT("saveAndContinue")}</button>
        </div>}
        {section !== "account" && showValidation && errors.length > 0 && <div id="config-validation-errors" ref={errorSummary} tabIndex={-1} className="config-workspace-error" role="alert"><strong>{configT("fixTheseValuesBeforeSaving")}</strong><ul>{errors.map((item) => <li key={item}>{item}</li>)}</ul></div>}
        {(section === "config" || section === "providers") && snapshot && <>
          {!snapshot.target && <p role="status">{snapshot.context.unavailableReason ?? configT("noEligibleWritableLayerWasResolved")}</p>}
          {snapshot.target?.readonlyReason && <p role="status">{snapshot.target.readonlyReason}</p>}
          {references.length > 0 && <div className="config-workspace-error" role="alert">
            <strong>{configT("providerReferencesMustBeUpdatedBeforeSaving")}</strong>
            <ul>{references.map((item) => <li key={item.id}><button type="button" className="config-link" onClick={() => focusReference(item.target)}>{item.message}</button></li>)}</ul>
          </div>}
          {section === "config" && <fieldset disabled={!editable} className="config-workspace-fields"><legend>{configT("defaults")}</legend>
            {fieldDefinitions.slice(0, 4).map(renderField)}
          </fieldset>}
          {section === "providers" && <>
          <h2>{configT("providers")}</h2>
          <div className="config-provider-layout">
          <aside className="config-provider-selector">
          <div className="config-provider-narrow-heading"><label htmlFor="config-provider-select">{configT("provider")}</label></div>
          <select id="config-provider-select" className="config-provider-select" aria-label={configT("provider")} value={editor ?? ""} disabled={busy || Boolean(pending) || conflict}
            onChange={(event) => navigate({ kind: "provider", key: event.target.value })}>
            <option value="" disabled>{configT("chooseProvider")}</option>
            {snapshot.providers.map((row) => {
              const key = providerSelectionKey(snapshot, row);
              return <option key={key} value={key}>{draft.providers[key]?.value?.name || row.name || row.id}</option>;
            })}
            {Object.entries(draft.providers).filter(([, row]) => !row.originalId && row.value).map(([key, row]) =>
              <option key={key} value={key}>{row.value!.name || row.value!.id} · {configT("unsavedChanges")}</option>)}
          </select>
          <div className="config-provider-list">
          {snapshot.providers.map((row, index) => {
            const owned = isOwnedProvider(snapshot, row);
            const key = providerSelectionKey(snapshot, row);
            const staged = owned ? draft.providers[key] : undefined;
            const deleted = Boolean(staged && !staged.value && !staged.patch);
            return <div className="config-workspace-provider" data-provider-key={key} data-provider-id={row.id} key={`${sourceFile(row.origin)}:${row.id}:${index}`}>
              <button type="button" className="config-provider-option" aria-pressed={editor === key} disabled={busy || Boolean(pending) || conflict} onClick={() => navigate({ kind: "provider", key })}>
                <strong>{staged?.value?.name || row.name || row.id}</strong>
                <small>{sourceLabel(row.origin)}{deleted && configT("removalPending")}{staged?.value && staged.value.id !== row.id && configT("unsavedRename")}</small>
              </button>
            </div>;
          })}
          {Object.entries(draft.providers).filter(([, change]) => !change.originalId && change.value).map(([key, change]) =>
            <div className="config-workspace-provider" data-provider-key={key} data-provider-id={change.value!.id} key={key}>
              <button type="button" className="config-provider-option" aria-pressed={editor === key} disabled={!editable}
                onClick={() => navigate({ kind: "provider", key })}><strong>{change.value!.name || change.value!.id}</strong><small>{configT("unsavedChanges")}</small></button>
            </div>)}
          </div>
          <div className="config-provider-add"><button type="button" className="config-open-file" title={configT("addProvider")} aria-label={configT("addProvider")} disabled={!editable || scope !== "user"} onClick={() => navigate({ kind: "addProvider" })}><PlusIcon /></button></div>
          </aside>
          <div className="config-provider-detail">
            {renderProviderEditor()}
            <div className="config-provider-auth" ref={setProviderTarget} />
            {renderProviderModels()}
          </div>
          </div>
          </>}
          {showValidation && errors.length > 0 && write && <p id="config-draft-validation" className="config-workspace-error">{errors.join(" ")}</p>}
          {section === "config" && <details className="config-execution"><summary>{configT("executionOtherDefaults")}</summary>
            <fieldset disabled={!editable} className="config-workspace-fields">{fieldDefinitions.slice(4).map(renderField)}</fieldset>
          </details>}
        </>}
        <div ref={setApplicationTarget} hidden={section !== "application"} />
        <SettingsPanel embeddedSection={!props.isActive ? null : section === "providers" && editorOriginal?.id === "openai" && !editorOriginal.origin ? "provider" : section === "application" ? "application" : null}
          embeddedTarget={section === "providers" ? providerTarget : section === "application" ? applicationTarget : null}
          workspacePath={snapshot?.context.cwd ?? ""} />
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
          section={section} scope={scope} snapshot={snapshot} onReload={() => void load(requestRef.current)} />}
      </div>
      {(section === "config" || section === "providers") && <footer className="config-workspace-footer">
        <span role="status" className="config-workspace-footer-status">
          {phase === "saving" ? configT("saving") : phase === "savedNeedsRead" ? configT("savedPreviewNotUpdated")
            : write ? <>{configT("unsavedChanges")}{errors.length > 0 && <><br /><span className="config-workspace-footer-error">{configT("fixHighlightedFieldToSave")}</span></>}</>
            : configT("noUnsavedChanges")}
        </span>
        <div><button type="button" disabled={!write || busy || conflict || Boolean(pending)} onClick={() => { discardDraft(); setNotice(null); }}>{configT("discardChanges")}</button>
          <button type="button" className="primary" disabled={!canSave} onClick={() => void save()}>{configT("save")}</button></div>
      </footer>}
    </div></div>
  </section>;
});
