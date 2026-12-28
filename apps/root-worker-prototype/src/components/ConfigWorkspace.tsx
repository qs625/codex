import { configT } from "../i18n/catalogs/config";
import { useI18n } from "../i18n/react";
import { forwardRef, useEffect, useImperativeHandle, useRef, useState } from "react";
import type {
  ConfigWorkspaceReadParams, ConfigWorkspaceReadResponse, ConfigWorkspaceScope,
  ConfigWorkspaceProvider, ConfigWorkspaceProviderFields, ConfigWorkspaceProviderPatchField, JsonConfigValue,
  RunModel,
} from "../types";
import {
  buildWorkspaceWrite, canRemoveProvider, configWorkspaceLayer, configWorkspaceRequestThreadId, CONFIG_WORKSPACE_SECTIONS, draftProviderChoices, emptyConfigDraft, fieldDraftValue, fieldFallbackValue,
  configNavGroups, configNavItem, defaultConfigSubpage, normalizeConfigSubpage,
  isCatalogRow, isOwnedProvider, isValidProviderBaseUrl, mergeCatalogRefresh, modelCatalogSignature, modelRowDraft, newModelKey, providerFields, snapshotModelKey,
  pruneDraft, sourceFile, sourceLabel, validateWorkspaceDraft,
  workspaceReferenceErrors, type ConfigDraft,
  workspaceModelChoices,
  PROVIDER_RETRY_FIELDS, PROVIDER_RETRY_DEFAULTS, retryFieldErrors, retryInputValue,
  contextLimitError, normalizeProviderFieldValue, parseContextInput,
  type ProviderRetryField, type ConfigWorkspaceSection, type ConfigWorkspaceSubpage,
} from "../lib/configWorkspace";
import { formatTokenCount } from "../lib/shared";
import { createTransientNoticeTimer, type TransientNoticeTimer } from "../lib/transientNotice";
import { ConfigResources } from "./ConfigResources";
import { ConfigAccount } from "./ConfigAccount";
import { AndroidConnectionSection, SettingsPanel, applyAndroidConnectionInfoDraft } from "./SettingsPanel";
import { AppearanceSettings, TerminalDisplaySettings } from "./ApplicationSettings";
import { ConfigWorkspaceSectionTabs } from "./ConfigWorkspaceSectionTabs";
import { OpenIcon, PlusIcon, RefreshIcon, TrashIcon, XIcon } from "./icons";
import { Button, IconButton, Input, Select } from "./ui";
import "./ConfigWorkspace.css";

type Section = ConfigWorkspaceSection;
type Phase = "loading" | "ready" | "readError" | "savedNeedsRead";
type Navigation =
  | { kind: "scope"; threadId: string | null }
  | { kind: "section"; section: Section; subpage?: ConfigWorkspaceSubpage | null }
  | { kind: "provider"; key: string | null }
  | { kind: "addProvider" }
  | { kind: "close" };
export type ConfigWorkspaceHandle = {
  requestClose: () => void;
  requestSection: (section: Section) => void;
  requestThreadConfig: (threadId: string) => void;
  requestUserConfig: () => void;
};
type Props = {
  models?: readonly RunModel[];
  modelsLoading?: boolean;
  modelsError?: string | null;
  selectedThreadId: string | null;
  isActive: boolean;
  onCloseApproved: () => void;
  onOpenFile: (path: string) => void;
  threadTitles?: ReadonlyMap<string, string>;
  onSaved?: () => void;
  /// A thread whose config should be shown as soon as the panel mounts. The
  /// settings entry always opens the User (local) config; thread config is
  /// reached explicitly from a thread row's config button.
  pendingThreadConfig?: { threadId: string } | null;
  /// The browser client has no local filesystem or local OpenAI account: hide
  /// the "open source file" affordances and the local provider/application
  /// settings that need the Electron bridge.
  webRuntime?: boolean;
  /// Client version from the desktop bootstrap, shown on the Application page
  /// update entry.
  clientVersion?: string;
  /// Ids of the cloud threads whose config lives on their sandbox app-server.
  /// Their model/provider settings are the sandbox's User layer
  /// (`$MORPHEUS_HOME/config.toml`), so those sections are shown and edited
  /// through that thread instead of the local machine.
  cloudThreadIds?: ReadonlySet<string>;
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
type ConfigProviderRowProps = {
  providerKey: string;
  providerId: string;
  selected: boolean;
  name: string;
  source: string;
  disabled: boolean;
  onSelect: () => void;
  onRemove?: () => void;
  removeDisabled?: boolean;
};
function ConfigProviderRow({
  providerKey, providerId, selected, name, source, disabled, onSelect, onRemove, removeDisabled = false,
}: ConfigProviderRowProps) {
  return <div className={`config-workspace-provider${selected ? " config-provider-selected" : ""}`}
    data-provider-key={providerKey} data-provider-id={providerId}>
    <Button variant="ghost" className="ui-row config-provider-option" aria-pressed={selected}
      aria-current={selected ? "true" : undefined} disabled={disabled} onClick={onSelect}>
      <strong>{name}</strong>
      <small>{source}</small>
    </Button>
    {onRemove
      ? <IconButton className="ui-row__act ui-row__act--danger config-provider-delete-button"
          label={configT("remove")} danger disabled={removeDisabled} title={configT("remove")}
          onClick={onRemove}><TrashIcon /></IconButton>
      : <span className="config-provider-row-slot" aria-hidden="true" />}
  </div>;
}
function message(error: unknown) {
  return error instanceof Error ? error.message : () => configT("configurationCouldNotBeReadRetryTheRead");
}
const PROVIDER_MODEL_VISIBLE_ROWS = 20;
const initialSection = () => {
  const value = preference("section", "config");
  return CONFIG_WORKSPACE_SECTIONS.includes(value as Section) ? value as Section : "config";
};
type ConfigFieldGroup = "model" | "execution";
/// Plain field labels with no interpolation parameters, so `configT(labelKey)`
/// can be called with a single argument.
type ConfigFieldLabelKey =
  | "defaultProvider"
  | "imageProvider"
  | "defaultModel"
  | "reasoningEffort"
  | "verbosity"
  | "approvalPolicy"
  | "sandboxMode"
  | "webSearch"
  | "personality";
type ConfigFieldDefinition = { key: string; labelKey: ConfigFieldLabelKey; group: ConfigFieldGroup; options?: string[] };

/// Static field table: labels resolve at render time through `configT`, so the
/// table is built once and the two sub-pages filter it by `group`.
const FIELD_DEFINITIONS: readonly ConfigFieldDefinition[] = [
  { key: "model_provider", labelKey: "defaultProvider", group: "model" },
  { key: "image_provider", labelKey: "imageProvider", group: "model" },
  { key: "model", labelKey: "defaultModel", group: "model" },
  { key: "model_reasoning_effort", labelKey: "reasoningEffort", group: "model", options: ["none", "minimal", "low", "medium", "high", "xhigh", "max", "ultra"] },
  { key: "model_verbosity", labelKey: "verbosity", group: "model", options: ["low", "medium", "high"] },
  { key: "approval_policy", labelKey: "approvalPolicy", group: "execution", options: ["untrusted", "on-failure", "on-request", "never"] },
  { key: "sandbox_mode", labelKey: "sandboxMode", group: "execution", options: ["read-only", "workspace-write", "danger-full-access"] },
  { key: "web_search", labelKey: "webSearch", group: "execution", options: ["disabled", "cached", "live"] },
  { key: "personality", labelKey: "personality", group: "model", options: ["none", "friendly", "pragmatic"] },
];
const MODEL_FIELD_DEFINITIONS = FIELD_DEFINITIONS.filter((field) => field.group === "model");
const EXECUTION_FIELD_DEFINITIONS = FIELD_DEFINITIONS.filter((field) => field.group === "execution");

/// Heading element id of the current page (also used as the re-select focus
/// target and the `aria-labelledby` anchor for the panel).
function pageHeadingIdFor(section: Section, subpage: ConfigWorkspaceSubpage | null): string | null {
  if (section === "config") return subpage === "execution" ? "config-execution-heading" : "config-models-heading";
  if (section === "application") {
    return subpage === "terminal" ? "config-terminal-heading"
      : subpage === "mobile" ? "config-mobile-heading" : "config-application-heading";
  }
  return null;
}

/// Mobile connection card for the web runtime, which has no local listener:
/// the web bridge reports `{ enabled: false, reason: "web" }`.
function WebAndroidConnection() {
  const [info, setInfo] = useState<Awaited<ReturnType<Window["codexDesktop"]["getAndroidConnectionInfo"]>> | null>(null);
  const [draft, setDraft] = useState({ endpoint: "", token: "", autoEndpoint: null as string | null, autoToken: null as string | null });
  useEffect(() => {
    let cancelled = false;
    void window.codexDesktop.getAndroidConnectionInfo().then((response) => {
      if (cancelled) return;
      setInfo(response);
      setDraft((current) => applyAndroidConnectionInfoDraft(current, response));
    }).catch((failure: unknown) => {
      if (!cancelled) setInfo({ enabled: false, reason: failure instanceof Error ? failure.message : "unavailable" });
    });
    return () => { cancelled = true; };
  }, []);
  return <AndroidConnectionSection connectionInfo={info} endpoint={draft.endpoint} token={draft.token}
    onEndpointChange={(endpoint) => setDraft((current) => ({ ...current, endpoint }))}
    onTokenChange={(token) => setDraft((current) => ({ ...current, token }))} />;
}

export const ConfigWorkspace = forwardRef<ConfigWorkspaceHandle, Props>(function ConfigWorkspace(props, ref) {
  useI18n("config");
  const [snapshot, setSnapshot] = useState<ConfigWorkspaceReadResponse | null>(null);
  const [draft, setDraftState] = useState<ConfigDraft>(emptyConfigDraft);
  const [phase, setPhaseState] = useState<Phase>("loading");
  // The settings entry always shows the local (User) config. A thread's own
  // config is only shown after `requestThreadConfig(threadId)` pins it here.
  const [threadTarget, setThreadTarget] = useState<string | null>(() => props.pendingThreadConfig?.threadId ?? null);
  const cloudThreadIdsRef = useRef(props.cloudThreadIds);
  cloudThreadIdsRef.current = props.cloudThreadIds;
  const isCloudThread = (threadId: string | null) =>
    Boolean(threadId && cloudThreadIdsRef.current?.has(threadId));
  const cloudThread = isCloudThread(threadTarget);
  // The navigation always lists all ten items. While a thread is pinned, the
  // User-layer items stay visible and are tagged "Local": selecting one reads
  // the local file instead of the thread's project layer.
  const groups = configNavGroups(Boolean(threadTarget), cloudThread);
  // A thread's own config opens on its model defaults even when the stored
  // preference points at a local-only item (for example Account or the
  // appearance/terminal sub-pages); the legacy `config`/`application` values
  // map to their default sub-pages.
  const [section, setSection] = useState<Section>(() => {
    const initial = initialSection();
    const pending = props.pendingThreadConfig?.threadId ?? null;
    if (!pending) return initial;
    const item = configNavItem(initial, defaultConfigSubpage(initial), true, isCloudThread(pending));
    return item.localOnly ? "config" : initial;
  });
  const [subpage, setSubpage] = useState<ConfigWorkspaceSubpage | null>(() => defaultConfigSubpage(section));
  const subpageRef = useRef(subpage);
  subpageRef.current = subpage;
  const activeItem = configNavItem(section, subpage, Boolean(threadTarget), cloudThread);
  const localOnly = activeItem.localOnly;
  const effectiveThread = localOnly ? null : threadTarget;
  // A cloud thread's Config/Providers sections edit the sandbox User layer;
  // its other sections (instructions, compact, skills) keep the project layer.
  const scope: ConfigWorkspaceScope = configWorkspaceLayer(effectiveThread, section, isCloudThread(effectiveThread));
  const effectiveThreadFor = (threadId: string | null, targetSection: Section, targetSubpage: ConfigWorkspaceSubpage | null): string | null =>
    threadId && !configNavItem(targetSection, targetSubpage, true, isCloudThread(threadId)).localOnly ? threadId : null;
  const selectedRef = useRef(props.selectedThreadId);
  selectedRef.current = props.selectedThreadId;
  const requestFor = (threadId: string | null, targetSection: Section, targetSubpage: ConfigWorkspaceSubpage | null = null): ConfigWorkspaceReadParams => {
    const selected = selectedRef.current;
    const thread = effectiveThreadFor(threadId, targetSection, targetSubpage);
    return {
      threadId: thread ?? configWorkspaceRequestThreadId(selected, isCloudThread(selected), props.webRuntime),
      scope: configWorkspaceLayer(thread, targetSection, isCloudThread(thread)),
    };
  };
  const sectionRef = useRef(section);
  sectionRef.current = section;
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
  }, [section, subpage, editor, draft]);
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
  scopeRef.current = scope;
  const threadTargetRef = useRef(threadTarget);
  threadTargetRef.current = threadTarget;
  const conflictRef = useRef(conflict);
  conflictRef.current = conflict;
  const requestRef = useRef<ConfigWorkspaceReadParams>(requestFor(threadTarget, section, subpage));
  const lastReadRef = useRef(requestRef.current);
  const sequence = useRef(0);
  const catalogRefreshSequence = useRef(0);
  const nextRow = useRef(0);
  const afterLoad = useRef<Navigation | null>(null);
  const root = useRef<HTMLElement>(null);
  const autosaveTimer = useRef<number | null>(null);
  const noticeTimer = useRef<TransientNoticeTimer | null>(null);
  const writeChain = useRef<Promise<void>>(Promise.resolve());
  const savingRef = useRef(false);
  const immediateAutosave = useRef(false);
  const syncedDraft = useRef<ConfigDraft | null>(null);
  const lastWrittenDraft = useRef<ConfigDraft | null>(null);
  const lastWrittenParams = useRef<string | null>(null);
  useEffect(() => {
    const observer = new ResizeObserver(([entry]) => setNarrow((entry?.contentRect.width ?? 0) <= 640));
    if (root.current) observer.observe(root.current);
    return () => observer.disconnect();
  }, []);
  useEffect(() => () => {
    noticeTimer.current?.dispose();
    noticeTimer.current = null;
  }, []);
  // Application pages own their heading: landing on one (from the settings
  // entry or a tab switch) focuses it, as the old Application page did.
  useEffect(() => {
    if (section !== "application") return;
    const id = pageHeadingIdFor(section, subpage);
    if (id) document.getElementById(id)?.focus();
  }, [section, subpage]);

  /// The "saved" confirmation is transient: it clears itself after a short
  /// delay, and any edit, new save or unmount cancels the pending countdown.
  function clearNotice() {
    noticeTimer.current?.clear();
    setNotice(null);
  }
  function showNotice(message: () => string) {
    setNotice(() => message);
    const timer = (noticeTimer.current ??= createTransientNoticeTimer({
      onExpire: () => {
        noticeTimer.current = null;
        setNotice(null);
      },
    }));
    timer.show();
  }

  function setPhase(value: Phase) { phaseRef.current = value; setPhaseState(value); }
  function setDraft(value: ConfigDraft) { draftRef.current = value; setDraftState(value); }
  /// Record an edit and let the debounced autosave pick it up (the effect on
  /// `draft` schedules it; discrete actions pass `immediate`).
  function editDraft(value: ConfigDraft, immediate = false) {
    setDraft(value);
    immediateAutosave.current = immediate;
    clearNotice();
  }
  function applySnapshot(value: ConfigWorkspaceReadResponse, request: ConfigWorkspaceReadParams, nextDraft?: ConfigDraft) {
    // Any full snapshot read supersedes a silent catalog re-read in flight.
    catalogRefreshSequence.current += 1;
    const before = draftRef.current;
    setEditor((selected) => {
      const change = selected ? before.providers[selected] : null;
      const id = change?.value?.id ?? change?.originalId;
      if (id && value.providers.some((row) => row.id === id && isOwnedProvider(value, row))) return `provider:${id}`;
      // A still-unsaved new provider keeps its draft selection across a readback.
      if (selected && change?.value) return selected;
      if (selected && value.providers.some((row) => providerSelectionKey(value, row) === selected)) return selected;
      const first = value.providers[0];
      return first ? providerSelectionKey(value, first) : null;
    });
    snapshotRef.current = value; setSnapshot(value);
    requestRef.current = request;
    // The draft just came from a snapshot readback, not from a user edit: do
    // not treat it as a new change to write back.
    const synced = nextDraft ?? emptyConfigDraft();
    syncedDraft.current = synced;
    setDraft(synced);
    setConflict(false); conflictRef.current = false;
    setShowValidation(false);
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
    clearNotice();
  }
  function finishNavigation(nav: Navigation | null) {
    if (!nav) return;
    if (nav.kind === "section") {
      const nextSubpage = normalizeConfigSubpage(nav.section, nav.subpage ?? defaultConfigSubpage(nav.section));
      sectionRef.current = nav.section;
      setSection(nav.section); persist("section", nav.section);
      subpageRef.current = nextSubpage;
      setSubpage(nextSubpage);
    }
    if (nav.kind === "scope") {
      threadTargetRef.current = nav.threadId; setThreadTarget(nav.threadId);
    }
    if (nav.kind === "provider") setEditor(nav.key);
    if (nav.kind === "addProvider") addProvider();
    if (nav.kind === "close") props.onCloseApproved();
  }
  async function load(request: ConfigWorkspaceReadParams, continuation?: Navigation, target?: string | null) {
    const token = ++sequence.current;
    lastReadRef.current = request;
    if (target !== undefined) {
      threadTargetRef.current = target;
      setThreadTarget(target);
    }
    if (continuation) afterLoad.current = continuation;
    setPhase("loading"); setError(null); clearNotice();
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
    const desiredThread = nav?.kind === "scope" ? nav.threadId : threadTargetRef.current;
    const desiredSection = nav?.kind === "section" ? nav.section : sectionRef.current;
    const desiredSubpage = nav?.kind === "section"
      ? normalizeConfigSubpage(nav.section, nav.subpage ?? defaultConfigSubpage(nav.section))
      : subpageRef.current;
    const latest = requestFor(desiredThread, desiredSection, desiredSubpage);
    const needsLoad = phaseRef.current === "loading" || !snapshotRef.current
      || latest.threadId !== lastReadRef.current.threadId || latest.scope !== lastReadRef.current.scope
      || latest.threadId !== requestRef.current.threadId || latest.scope !== requestRef.current.scope;
    // Any pending or in-flight automatic write settles before navigating, so
    // leaving a section, scope or the panel never drops the last edit.
    void flushPending().then(() => {
      if (nav?.kind === "close") { finishNavigation(nav); return; }
      if (conflictRef.current) return;
      if (needsLoad) void load(latest, nav ?? undefined, desiredThread);
      else finishNavigation(nav);
    });
  }
  function navigate(nav: Navigation) {
    // The navigation always renders all ten items: while a thread is pinned,
    // the User-layer items stay visible and read the local file (they are
    // tagged "Local" and the content title gets the same suffix).
    // Account reads no config file and stays clickable while loading or
    // conflicted: it switches immediately. Coming from a thread view it also
    // loads the local file so the scope line's target names the local config.
    if (nav.kind === "section" && nav.section === "account") {
      finishNavigation(nav);
      if (conflictRef.current || phaseRef.current === "savedNeedsRead") return;
      const target = threadTargetRef.current;
      const next = requestFor(target, "account", null);
      const sameFile = next.threadId === requestRef.current.threadId && next.scope === requestRef.current.scope;
      if (!sameFile) {
        void flushPending().then(() => {
          if (!conflictRef.current) void load(next, nav, target);
        });
      }
      return;
    }
    if (phaseRef.current === "savedNeedsRead") return;
    if (nav.kind === "scope" && sectionRef.current === "account") {
      // Account never reads the config file: pinning a thread while it is open
      // lands on that thread's model defaults; unpinning just updates the scope.
      if (!nav.threadId) { finishNavigation(nav); return; }
      threadTargetRef.current = nav.threadId; setThreadTarget(nav.threadId);
      sectionRef.current = "config";
      subpageRef.current = "model";
      setSection("config"); setSubpage("model"); persist("section", "config");
      void load(requestFor(nav.threadId, "config", "model"), { kind: "section", section: "config", subpage: "model" }, nav.threadId);
      return;
    }
    if (sectionRef.current === "account" && !snapshotRef.current && nav.kind === "section") {
      finishNavigation(nav);
      const target = threadTargetRef.current;
      const nextSubpage = normalizeConfigSubpage(nav.section, nav.subpage ?? defaultConfigSubpage(nav.section));
      void load(requestFor(target, nav.section, nextSubpage), nav, target);
      return;
    }
    if (nav.kind === "provider" || nav.kind === "addProvider") {
      if (!conflictRef.current) finishNavigation(nav);
      return;
    }
    if (nav.kind === "section" && nav.section === section) {
      const nextSubpage = normalizeConfigSubpage(nav.section, nav.subpage ?? defaultConfigSubpage(nav.section));
      if (nextSubpage === subpage) {
        // Re-selecting the current page focuses its heading (the settings
        // entry lands on the Appearance & language heading focused).
        const headingId = pageHeadingIdFor(section, subpage);
        if (headingId) document.getElementById(headingId)?.focus();
        return;
      }
      // Switching between sub-pages of the same section keeps the loaded
      // snapshot: model/execution and appearance/terminal/mobile share a file.
      if (!conflictRef.current) finishNavigation(nav);
      return;
    }
    // Switching between two items that read the same config file does not need
    // a reload: the model/execution sub-pages, the Providers registry and (on
    // a cloud thread) the sandbox User layer all share one file, and a local
    // item opened from a thread view reads the local file without a new read.
    if (nav.kind === "section" && ["config", "providers"].includes(section) && ["config", "providers"].includes(nav.section)) {
      const nextSubpage = nav.subpage ?? defaultConfigSubpage(nav.section);
      const currentThread = effectiveThreadFor(threadTargetRef.current, section, subpage);
      const nextThread = effectiveThreadFor(threadTargetRef.current, nav.section, nextSubpage);
      const sameFile = currentThread === nextThread
        && configWorkspaceLayer(currentThread, section, isCloudThread(currentThread)) === configWorkspaceLayer(nextThread, nav.section, isCloudThread(nextThread));
      if (sameFile) {
        if (!conflictRef.current) finishNavigation(nav);
        return;
      }
    }
    if (nav.kind === "scope") {
      if (conflictRef.current) return;
      if (nav.threadId === threadTargetRef.current) {
        // Re-requesting the pinned scope re-reads when the last attempt is still
        // in flight or failed: a cloud thread's connection may have opened (or
        // been reconnected) since that read, and a retry must not be a no-op.
        if (phaseRef.current === "loading" || phaseRef.current === "readError") {
          void load(requestFor(nav.threadId, sectionRef.current, subpageRef.current), undefined, nav.threadId);
        }
        return;
      }
      // Pin the requested scope immediately: a section click while the read is
      // still in flight must not fall back to the local config.
      threadTargetRef.current = nav.threadId;
      setThreadTarget(nav.threadId);
      // Pinning a thread while a local-only item is open lands on its model
      // defaults, matching the thread-config entry point.
      if (nav.threadId && configNavItem(sectionRef.current, subpageRef.current, true, isCloudThread(nav.threadId)).localOnly) {
        sectionRef.current = "config";
        subpageRef.current = "model";
        setSection("config"); setSubpage("model"); persist("section", "config");
      }
    }
    continueNavigation(nav);
  }
  const actions = useRef({ navigate });
  actions.current.navigate = navigate;

  /// Re-read the baseline after an automatic write and keep whatever the user
  /// edited while the write was in flight (never drop a keystroke).
  async function finishSavedRead() {
    const bound = requestRef.current;
    const previous = snapshotRef.current;
    const response = await window.codexDesktop.readWorkspaceConfig(bound);
    const currentDraft = draftRef.current;
    const pruned = previous ? pruneDraft(previous, response, currentDraft, lastWrittenDraft.current) : emptyConfigDraft();
    const writtenDraft = lastWrittenDraft.current;
    lastWrittenDraft.current = null;
    applySnapshot(response, bound, pruned);
    setPhase("ready");
    if (currentDraft !== writtenDraft && buildWorkspaceWrite(scopeRef.current, response, pruned)) scheduleAutosave();
  }

  /// One automatic write + readback. Runs inside `writeChain` so writes are
  /// serialized and always see the latest draft at execution time.
  async function autosaveOnce() {
    const current = snapshotRef.current;
    if (!current || !current.target || current.target.readonlyReason) return;
    if (phaseRef.current !== "ready" || conflictRef.current) return;
    const draft = draftRef.current;
    const errors = validateWorkspaceDraft(current, draft);
    if (errors.length) { setShowValidation(true); return; }
    const params = buildWorkspaceWrite(scopeRef.current, current, draft);
    if (!params) return;
    // A readback that has not caught up with the write we just made must not
    // trigger an identical write again.
    if (JSON.stringify(params) === lastWrittenParams.current) return;
    const previous = current;
    const draftAtWrite = draft;
    const bound = requestRef.current;
    savingRef.current = true;
    setError(null); clearNotice();
    let written = false;
    try {
      const result = await window.codexDesktop.writeWorkspaceConfig(params);
      if (!result.ok) {
        if (result.error.code === "configVersionConflict") {
          setConflict(true); conflictRef.current = true;
        }
        setError(result.error.message);
        return;
      }
      written = true;
      lastWrittenParams.current = JSON.stringify(params);
      props.onSaved?.();
      showNotice(() => configT("savedTarget", { path: result.response.filePath }));
      lastWrittenDraft.current = draftAtWrite;
      const response = await window.codexDesktop.readWorkspaceConfig(bound);
      const latestDraft = draftRef.current;
      const pruned = pruneDraft(previous, response, latestDraft, draftAtWrite);
      lastWrittenDraft.current = null;
      applySnapshot(response, bound, pruned);
      // Only keep saving when the user changed something while the write was
      // in flight; a clean readback must not schedule another write.
      if (latestDraft !== draftAtWrite && buildWorkspaceWrite(scopeRef.current, response, pruned)) scheduleAutosave();
    } catch (failure) {
      if (written) {
        setPhase("savedNeedsRead");
        setError(() => () => configT("savedButThePreviewCouldNotBeUpdatedRetryTheReadTheWriteWillNotBeRepeated"));
      } else setError(() => message(failure));
    } finally { savingRef.current = false; }
  }
  function queueAutosave() {
    writeChain.current = writeChain.current.then(() => autosaveOnce());
    return writeChain.current;
  }
  /// Debounced automatic save: typing waits for a short pause, discrete actions
  /// (delete / clear key) call this with `0` to write immediately.
  function scheduleAutosave(delay = 500) {
    if (autosaveTimer.current != null) window.clearTimeout(autosaveTimer.current);
    autosaveTimer.current = window.setTimeout(() => { autosaveTimer.current = null; void queueAutosave(); }, delay);
  }
  function flushPending() {
    if (autosaveTimer.current != null) {
      window.clearTimeout(autosaveTimer.current);
      autosaveTimer.current = null;
      void queueAutosave();
    }
    return writeChain.current;
  }

  useImperativeHandle(ref, () => ({
    requestClose: () => actions.current.navigate({ kind: "close" }),
    requestSection: (section) => actions.current.navigate({ kind: "section", section }),
    requestThreadConfig: (threadId) => actions.current.navigate({ kind: "scope", threadId }),
    requestUserConfig: () => actions.current.navigate({ kind: "scope", threadId: null }),
  }));
  useEffect(() => {
    if (sectionRef.current === "account") {
      setPhase("ready");
      return () => { ++sequence.current; if (autosaveTimer.current != null) window.clearTimeout(autosaveTimer.current); };
    }
    const target = threadTargetRef.current;
    void load(requestFor(target, sectionRef.current, subpageRef.current), undefined, target);
    return () => { ++sequence.current; if (autosaveTimer.current != null) window.clearTimeout(autosaveTimer.current); };
  }, []);
  const pendingThreadConfig = props.pendingThreadConfig;
  useEffect(() => {
    if (pendingThreadConfig) actions.current.navigate({ kind: "scope", threadId: pendingThreadConfig.threadId });
  }, [pendingThreadConfig]);
  const previousSelected = useRef(props.selectedThreadId);
  useEffect(() => {
    if (previousSelected.current === props.selectedThreadId) return;
    previousSelected.current = props.selectedThreadId;
    if (sectionRef.current === "account") return;
    // A pinned thread config keeps showing that thread; the User config only
    // refreshes its inherited values for the newly selected thread.
    if (threadTargetRef.current) return;
    continueNavigation({ kind: "scope", threadId: null });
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
    if (phase !== "ready" || savingRef.current) return;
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
    }).catch((refreshError) => {
      // Quiet refresh: keep the old rows, but leave a diagnostic trail instead
      // of swallowing the failure completely.
      console.warn("morpheus: config catalog refresh failed", refreshError);
    });
  }, [props.models, phase]);

  const write = snapshot ? buildWorkspaceWrite(scope, snapshot, draft) : null;
  const choices = snapshot ? draftProviderChoices(snapshot, draft) : new Map<string, string>();
  const errors = snapshot ? validateWorkspaceDraft(snapshot, draft, choices) : [];
  const busy = phase === "loading" || phase === "savedNeedsRead";
  const editable = phase === "ready" && !conflict && Boolean(snapshot?.target) && !snapshot?.target?.readonlyReason;
  const references = snapshot ? workspaceReferenceErrors(snapshot, draft, choices) : [];
  // Any draft change (after the initial load) schedules a debounced automatic
  // write. Validation runs inside the write so an invalid draft simply keeps
  // its inline errors and never reaches the config file.
  useEffect(() => {
    if (draft === syncedDraft.current) return;
    const immediate = immediateAutosave.current;
    immediateAutosave.current = false;
    if (phase !== "ready" || conflict || !snapshot?.target || snapshot.target.readonlyReason) return;
    if (!write && !Object.keys(draft.fields).length && !Object.keys(draft.providers).length && !Object.keys(draft.models).length) return;
    scheduleAutosave(immediate ? 0 : 500);
  }, [draft, phase, conflict, snapshot?.target?.path, snapshot?.target?.readonlyReason]);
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
      clearNotice();
      return;
    }
    const models = !editorOriginal && patch.id ? Object.fromEntries(Object.entries(draft.models).map(([key, row]) =>
      [key, row.index === null && row.provider === editorValue.id ? { ...row, provider: patch.id! } : row])) : draft.models;
    setDraft({ ...draft, models, providers: { ...draft.providers, [editor]: {
      originalId: editorChange?.originalId ?? editorOriginal?.id ?? null,
      value: { ...editorValue, ...patch },
      patch: editorChange?.patch,
    } } });
    clearNotice();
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
      editDraft({ ...draft, providers }, value === null);
      return;
    }
    editDraft({ ...draft, providers: { ...draft.providers, [editor]: {
      originalId: editorChange?.originalId ?? editorOriginal?.id ?? null,
      value: editorChange?.value ?? (!editorOriginal || editorOriginal.editableFields?.includes("id") ? editorValue : null),
      ...(Object.keys(patch).length ? { patch } : {}),
    } } }, value === null);
  }
  function changeField(key: string, value: JsonConfigValue) {
    setDraft({ ...draftRef.current, fields: { ...draftRef.current.fields, [key]: value } });
    clearNotice();
  }
  async function reloadDiscard() {
    await flushPending();
    await load(requestRef.current);
  }
  async function retrySavedRead() {
    if (savingRef.current) return;
    savingRef.current = true; setError(null);
    try { await finishSavedRead(); }
    catch { setPhase("savedNeedsRead"); setError(() => () => configT("savedPreviewIsStillUnavailableRetryTheRead")); }
    finally { savingRef.current = false; }
  }

  function undoRename(key: string) {
    const change = draft.providers[key];
    if (change?.originalId && change.value) setDraft({ ...draft, providers: {
      ...draft.providers, [key]: { ...change, value: { ...change.value, id: change.originalId } },
    } });
    clearNotice();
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
    clearNotice();
    if (editor === key) {
      const first = snapshot.providers[0];
      setEditor(first ? providerSelectionKey(snapshot, first) : null);
    }
  }
  function focusReference(target: string) {
    if (!snapshot) return;
    referenceFocus.current = target;
    if (target.startsWith("config-field-")) {
      const nextSubpage = normalizeConfigSubpage("config", target.startsWith("config-field-approval_policy") || target.startsWith("config-field-sandbox_mode") || target.startsWith("config-field-web_search") ? "execution" : "model");
      // Go through the normal navigation so a layer change (for example a
      // local-only Providers page opened from a thread view) re-reads the file
      // that owns the field instead of editing the wrong snapshot.
      navigate({ kind: "section", section: "config", subpage: nextSubpage });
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
      // The provider registry belongs to the layer the current snapshot reads:
      // the local User view and a cloud thread's sandbox User layer switch
      // directly. A local thread's project snapshot has no provider registry,
      // so the reference stays listed on its model page.
      if (scopeRef.current === "user") navigate({ kind: "section", section: "providers", subpage: null });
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
        {!props.webRuntime && sourceFile(editorOriginal?.origin) && <IconButton className="config-open-file" label={configT("openSourceFile")} title={configT("openSourceFile")}
          disabled={conflict} onClick={() => props.onOpenFile(sourceFile(editorOriginal?.origin)!)}><OpenIcon /></IconButton>}
      </div>
      <div className="config-provider-detail-actions">
        {editor.startsWith("new:") && <IconButton className="config-open-file" label={configT("discardNewProvider")} title={configT("discardNewProvider")}
          disabled={!editable}
          onClick={() => discardNewProvider(editor)}><XIcon /></IconButton>}
        {editorChange?.value && editorChange.originalId && editorChange.value.id !== editorChange.originalId &&
          <Button variant="ghost" size="sm" className="config-link" disabled={!editable} onClick={() => undoRename(editor)}>{configT("undoRename")}</Button>}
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
          {key === "wireApi" ? <Select id={`provider-${key}`} disabled={!capability(key)} value={editorValue[key]}
            onChange={(value) => updateProvider({ wireApi: value })} options={["responses", "chat_completions", "azure_chat_completions"].map((wire) => ({ value: wire, label: wire }))} /> : <Input id={`provider-${key}`} disabled={!capability(key)} value={editorValue[key] ?? ""}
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
          <Input id="provider-apiKey" type="password" autoComplete="new-password"
            disabled={!capability("apiKey")} value={typeof editorChange?.patch?.apiKey === "string" ? editorChange.patch.apiKey : ""}
            placeholder={!capability("apiKey") ? configT("secretsHidden") : undefined}
            onChange={event => updateProviderKey(event.target.value)} />
          <Button variant="secondary" size="sm" className="config-provider-key-clear"
            disabled={!capability("apiKey")} onClick={() => updateProviderKey(null)}>{configT("clearProviderKey")}</Button>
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
          </div>
          <div className="config-provider-retry-grid">
            {fields.map(({ field, label, full }) => {
              const error = fieldErrors[field];
              const value = editorValue[field];
              const inputId = `provider-retry-${field}`;
              const errorId = `${inputId}-error`;
              const input = <Input id={inputId} type="number" inputMode="numeric" min={0}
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
      const parsed = parseContextInput(value.contextWindow ?? "");
      const contextError = parsed === "invalid" ? configT("contextWindowMustBeAPositiveWholeNumber")
        : catalogAware && typeof parsed === "number" ? contextLimitError(original?.catalogMaxContextWindow, parsed) : null;
      const contextErrorId = `config-model-context-${key}-error`;
      const removable = original ? original.index !== null : true;
      const catalogDefault = catalogAware ? original?.catalogContextWindow ?? null : null;
      const catalogMax = catalogAware ? original?.catalogMaxContextWindow ?? null : null;
      const contextPlaceholder = catalogDefault != null
        ? formatTokenCount(catalogDefault)
        : configT(catalogAware ? "modelContextPlaceholderCatalog" : "modelContextPlaceholderManual");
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
            </div>
            : <Input id={modelNameId} aria-label={configT("modelEntryName")} value={value.model}
              onChange={(event) => editDraft({ ...draft, models: { ...draft.models, [key]: { ...value, model: event.target.value } } })} />}
        </div>
        <div className="config-provider-model-cell">
          <div className="config-provider-model-label-row">
            <label className="config-provider-model-label" htmlFor={contextId}>{configT("modelColumnContext")}</label>
            {catalogMax != null && <span className="config-provider-model-max">{configT("modelContextLimit", { value: formatTokenCount(catalogMax) })}</span>}
          </div>
          <Input id={contextId} type="number" inputMode="numeric" min={1} aria-label={configT("modelColumnContext")}
            aria-invalid={Boolean(contextError)}
            aria-describedby={contextError ? contextErrorId : undefined}
            placeholder={contextPlaceholder}
            value={value.contextWindow ?? ""}
            onChange={(event) => editDraft({ ...draft, models: { ...draft.models, [key]: { ...value, contextWindow: event.target.value } } })} />
          {contextError && <small className="config-field-error" id={contextErrorId} role="alert">{contextError}</small>}
        </div>
        <div className="config-provider-model-actions">
          {removable && <IconButton className="config-open-file" label={configT("remove")} title={configT("remove")}
            onClick={() => {
              const models = { ...draft.models };
              // Removing a row writes immediately; a draft-only row is dropped locally.
              if (!original) { delete models[key]; editDraft({ ...draft, models }); }
              else editDraft({ ...draft, models: { ...models, [key]: { ...value, remove: true } } }, true);
            }}><TrashIcon /></IconButton>}
        </div>
        {!catalogAware && !choices.has(value.provider) && <Select id={`config-model-provider-${key}`} ariaLabel={configT("providerForModel", { model: value.model || configT("newModel") })}
          value={value.provider} aria-invalid={!choices.has(value.provider)} aria-describedby={references.find((item) => item.target === `config-model-provider-${key}`)?.id} onChange={(next) =>
            editDraft({ ...draft, models: { ...draft.models, [key]: { ...value, provider: next } } })}
          options={[
            ...(!choices.has(value.provider) ? [{ value: value.provider, label: `${value.provider || configT("chooseProvider")} ${configT("missing")}` }] : []),
            ...[...choices].map(([id, name]) => ({ value: id, label: `${name} · ${id}` })),
          ]} />}
        {references.filter((item) => item.target === `config-model-provider-${key}`).map((item) =>
          <small className="config-field-error" id={item.id} key={item.id}>{item.message}</small>)}
      </fieldset>;
    };
    return <div className="config-provider-models">
      <div className="config-workspace-heading"><h3>{configT("modelsHeading")}</h3>
        <IconButton className="config-open-file" label={configT("addModelEntry")} title={configT("addModelEntry")}
          disabled={!editable || scope !== "user"} onClick={() => {
            const key = newModelKey(++nextRow.current);
            modelFocus.current = `config-model-name-${key}`;
            setDraft({ ...draft, models: { ...draft.models, [key]: { index: null, model: "", provider: editorValue.id, remove: false, contextWindow: "" } } });
            clearNotice();
          }}><PlusIcon /></IconButton>
      </div>
      {visibleRows.map(renderRow)}
      {foldedRows.length > 0 && <details className="config-provider-models-more">
        <summary>{configT("showAllProviderModels", { count: rows.length })}</summary>
        {foldedRows.map(renderRow)}
      </details>}
      {extraDraftRows.map(renderRow)}
    </div>;
  }
  function renderField(field: ConfigFieldDefinition) {
    if (!snapshot) return null;
    const value = fieldDraftValue(snapshot, draft, field.key);
    // The live model catalog belongs to the selected thread. Only User-layer
    // Config (the local User config or a cloud thread's sandbox User layer)
    // lists it, and only while that catalog belongs to the thread being shown;
    // a local thread's Config section edits its project layer, so the stored
    // model stays a plain input there.
    const catalogThreadMatches = !threadTarget || threadTarget === props.selectedThreadId;
    const modelCatalog = scope === "user" && catalogThreadMatches && field.key === "model"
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
      <label htmlFor={`config-field-${field.key}`}>{configT(field.labelKey)}</label>
      <div className="config-field-control">
        {options ? <Select id={`config-field-${field.key}`} value={string}
          disabled={scope === "thread" && providerField} aria-invalid={Boolean(unsupported || reference)}
          aria-describedby={reference?.id}
          onChange={(next) => changeField(field.key, next === "__inherit__" ? null : next)}
          options={[
            { value: "__inherit__", label: configT(scope === "user" ? "notSetInUser" : "useInheritedValue") },
            ...(unsupported ? [{ value: string, label: `${string} ${configT("missingUnsupported")}` }] : []),
            ...options.map((option) => {
              const label = providerField ? `${choices.get(option)} · ${option}` : modelCatalog?.choices.get(option) ?? option;
              return { value: option, label: option === defaultValue ? `${label}${configT("defaultOptionSuffix")}` : label };
            }),
          ]} /> : <Input id={`config-field-${field.key}`} value={typeof value === "string" ? value : ""}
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

  // One page heading per sub-page. Local pages show the item name; a thread's
  // project-layer pages show the thread config title, and a local item opened
  // from a thread view gets the " · Local" suffix.
  const pageTitle = section === "config" || section === "application"
    ? configT(activeItem.labelKey)
    : null;
  const pageHeadingId = pageHeadingIdFor(section, subpage);
  const threadTitle = threadTarget
    ? (props.threadTitles?.get(threadTarget)?.trim() || threadTarget)
    : "";
  // The scope line describes what the content area is reading: a pinned
  // thread's project layer, or the local defaults (also when a local-only item
  // is selected while a thread is pinned).
  const scopeLine = threadTarget && !localOnly
    ? `${configT(scope === "user" ? "threadScopeUserLayer" : "threadScope", { thread: threadTitle })} · ${configT("threadScopeMeta", {
        cwd: snapshot?.context.cwd ?? configT("unavailable"),
        filesystem: snapshot?.context.filesystem ?? configT("unavailable"),
      })}`
    : configT("localScope");
  return <section ref={root} className="config-workspace-shell" aria-label={configT("configurationWorkspace")}><div className="config-workspace">
    <aside className="config-workspace-nav">
      <ConfigWorkspaceSectionTabs groups={groups} active={activeItem} labels={(key) => configT(key)}
        ariaLabel={configT("configurationSections")} narrow={narrow} busy={busy} conflict={conflict}
        onNavigate={(next) => navigate({ kind: "section", section: next.section, subpage: next.subpage })} />
    </aside>
    <div className="config-workspace-body">
      <header className={`config-workspace-header config-scope-line${localOnly && threadTarget ? " config-scope-line--local" : ""}`} aria-label={configT("threadScopeLabel")}>
        <span className="config-scope-pill">{scopeLine}</span>
        {snapshot?.target && !(phase === "loading" && threadTarget && localOnly) && <span className="config-workspace-target"><span>{configT("target")} {snapshot.target.exists && !props.webRuntime
          ? <Button variant="ghost" size="sm" className="config-link config-workspace-target-path" title={configT("openSourceFile")} disabled={conflict} onClick={() => props.onOpenFile(snapshot.target!.path)}>{snapshot.target.path}</Button>
          : snapshot.target.path}</span></span>}
      </header>
      <div id="config-section-panel" className={`config-workspace-scroll${section === "providers" ? " config-workspace-provider-scroll" : section === "instructions" || section === "skills" ? " config-workspace-resource-scroll" : ""}`} role="tabpanel" aria-labelledby={activeItem.id}>
        {section === "account" && <ConfigAccount titleSuffix={threadTarget ? configT("localTitleSuffix") : ""} />}
        {pageTitle && <h2 tabIndex={-1} id={pageHeadingId!}>{threadTarget && !localOnly
          ? configT("currentThreadConfigurationContext")
          : `${pageTitle}${threadTarget && localOnly ? configT("localTitleSuffix") : ""}`}</h2>}
        {section !== "account" && busy && <p role="status">{phase === "savedNeedsRead" ? configT("savedPreviewUnavailable") : configT("loadingConfiguration", { target: threadTarget && !localOnly ? lastReadRef.current.threadId ?? configT("currentThreadConfigurationContext") : configT("userDefaults") })}</p>}
        {section !== "account" && notice && <p className="config-workspace-notice" role="status">{notice()}</p>}
        {section !== "account" && error && <div className="config-workspace-error" role="alert" tabIndex={-1}>{typeof error === "function" ? error() : error}</div>}
        {section !== "account" && phase === "readError" && <IconButton className="config-open-file" label={configT("retryRead")} title={configT("retryRead")} onClick={() => void load(lastReadRef.current)}><RefreshIcon /></IconButton>}
        {section !== "account" && phase === "savedNeedsRead" && <IconButton className="config-open-file" label={configT("retryReadOnly")} title={configT("retryReadOnly")} onClick={() => void retrySavedRead()}><RefreshIcon /></IconButton>}
        {section !== "account" && conflict && <div className="config-workspace-conflict" role="alert">
          <strong>{configT("theConfigurationChangedYourDraftAndOriginalVersionAreKept")}</strong>
          <p>{configT("saveIsBlockedReloadAndDiscardTheDraftToUseTheNewBaseline")}</p>
          <Button variant="secondary" size="sm" disabled={busy} onClick={() => void reloadDiscard()}>{configT("reloadAndDiscardDraft")}</Button>
        </div>}
        {section !== "account" && showValidation && errors.length > 0 && <div id="config-validation-errors" tabIndex={-1} className="config-workspace-error" role="alert"><strong>{configT("fixTheseValuesBeforeSaving")}</strong><ul>{errors.map((item) => <li key={item}>{item}</li>)}</ul></div>}
        {(section === "config" || section === "providers") && snapshot && <>
          {!snapshot.target && <p role="status">{snapshot.context.unavailableReason ?? configT("noEligibleWritableLayerWasResolved")}</p>}
          {snapshot.target?.readonlyReason && <p role="status">{snapshot.target.readonlyReason}</p>}
          {references.length > 0 && <div className="config-workspace-error" role="alert">
            <strong>{configT("providerReferencesMustBeUpdatedBeforeSaving")}</strong>
            <ul>{references.map((item) => <li key={item.id}><Button variant="ghost" size="sm" className="config-link" onClick={() => focusReference(item.target)}>{item.message}</Button></li>)}</ul>
          </div>}
          {section === "config" && subpage === "execution"
            ? <fieldset disabled={!editable} className="config-workspace-fields"><legend>{configT("executionHeading")}</legend>
                {EXECUTION_FIELD_DEFINITIONS.map(renderField)}
              </fieldset>
            : section === "config" && <fieldset disabled={!editable} className="config-workspace-fields"><legend>{configT("defaults")}</legend>
                {MODEL_FIELD_DEFINITIONS.map(renderField)}
              </fieldset>}
          {section === "providers" && <>
          <h2>{configT("providers")}{threadTarget && localOnly ? configT("localTitleSuffix") : ""}</h2>
          <div className="config-provider-layout">
          <aside className="config-provider-selector">
          <div className="config-provider-narrow-heading"><label htmlFor="config-provider-select">{configT("provider")}</label></div>
          <Select id="config-provider-select" className="config-provider-select" ariaLabel={configT("provider")} value={editor ?? ""} disabled={busy || conflict}
            onChange={(next) => navigate({ kind: "provider", key: next })} placeholder={configT("chooseProvider")}
            options={[
              { value: "", label: configT("chooseProvider"), disabled: true },
              ...snapshot.providers.map((row) => {
                const key = providerSelectionKey(snapshot, row);
                return { value: key, label: draft.providers[key]?.value?.name || row.name || row.id };
              }),
              ...Object.entries(draft.providers).filter(([, row]) => !row.originalId && row.value).map(([key, row]) => ({ value: key, label: row.value!.name || row.value!.id })),
            ]} />
          <div className="config-provider-list">
          {snapshot.providers.map((row, index) => {
            const owned = isOwnedProvider(snapshot, row);
            const key = providerSelectionKey(snapshot, row);
            const staged = owned ? draft.providers[key] : undefined;
            return <ConfigProviderRow
              key={`${sourceFile(row.origin)}:${row.id}:${index}`}
              providerKey={key}
              providerId={row.id}
              selected={editor === key}
              name={staged?.value?.name || row.name || row.id}
              source={sourceLabel(row.origin)}
              disabled={busy || conflict}
              onSelect={() => navigate({ kind: "provider", key })}
              onRemove={canRemoveProvider(snapshot, row) ? () => {
                  const providers = { ...draft.providers };
                  providers[key] = { originalId: row.id, value: null };
                  editDraft({ ...draft, providers }, true);
                } : undefined}
              removeDisabled={!editable}
            />;
          })}
          {Object.entries(draft.providers).filter(([, change]) => !change.originalId && change.value).map(([key, change]) =>
            <ConfigProviderRow
              key={key}
              providerKey={key}
              providerId={change.value!.id}
              selected={editor === key}
              name={change.value!.name || change.value!.id}
              source={configT("newProvider")}
              disabled={!editable}
              onSelect={() => navigate({ kind: "provider", key })}
            />)}
          </div>
          <div className="config-provider-add"><IconButton className="config-open-file" label={configT("addProvider")} title={configT("addProvider")} disabled={!editable || scope !== "user"} onClick={() => navigate({ kind: "addProvider" })}><PlusIcon /></IconButton></div>
          </aside>
          <div className="config-provider-detail">
            {renderProviderEditor()}
            <div className="config-provider-auth" ref={setProviderTarget} />
            {renderProviderModels()}
          </div>
          </div>
          </>}
          {showValidation && errors.length > 0 && write && <p id="config-draft-validation" className="config-workspace-error">{errors.join(" ")}</p>}
        </>}
        {section === "application" && subpage === "appearance" && <AppearanceSettings clientVersion={props.clientVersion} showUpdate={!props.webRuntime} />}
        {section === "application" && subpage === "terminal" && <TerminalDisplaySettings />}
        {section === "application" && subpage === "mobile" && props.webRuntime && <WebAndroidConnection />}
        <div ref={setApplicationTarget} hidden={section !== "application" || subpage !== "mobile"} />
        <SettingsPanel embeddedSection={props.webRuntime || !props.isActive ? null : section === "providers" && !effectiveThread && editorOriginal?.id === "openai" && !editorOriginal.origin ? "provider" : section === "application" && subpage === "mobile" ? "application" : null}
          embeddedTarget={section === "providers" ? providerTarget : section === "application" && subpage === "mobile" ? applicationTarget : null}
          workspacePath={snapshot?.context.cwd ?? ""} />
        {section === "compact" && <div className="config-workspace-resource">
          <div className="config-compact-heading">
            <h3>{configT("navCompact")}</h3>
            {!props.webRuntime && snapshot?.compactPreview?.path && <IconButton className="config-open-file" label={configT("openFile")} title={configT("openFile")} onClick={() => props.onOpenFile(snapshot.compactPreview!.path!)}><OpenIcon /></IconButton>}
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
    </div></div>
  </section>;
});
