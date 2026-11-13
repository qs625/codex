import { configT } from "../i18n/catalogs/config";
import { useI18n } from "../i18n/react";
import { useEffect, useLayoutEffect, useMemo, useRef, useState, type RefObject } from "react";

import { ChevronDownIcon } from "./icons";
import {
  ensureCurrentModelVisible,
  getModelServiceTiers,
  getRunModelLabel,
  getRunModelKey,
  groupRunModelsByProvider,
  getSupportedReasoningEfforts,
  isSameRunModel,
  resolveRunConfigDisplaySummary,
  resolveServiceTierForModel,
  resolveSelectionForModel,
} from "../lib/runConfig";
import type { RunConfigSelection } from "../lib/runConfig";
import type { RunModel, Thread } from "../types";

export function RunConfigPicker({
  boundaryRef,
  open: controlledOpen,
  onOpenChange,
  disabled,
  isApplying = false,
  models: sharedModels,
  modelsError,
  modelsLoading,
  onApply,
  selectedThread,
}: {
  boundaryRef?: RefObject<HTMLElement | null>;
  open?: boolean;
  onOpenChange?: (open: boolean) => void;
  disabled: boolean;
  isApplying?: boolean;
  models: RunModel[];
  modelsError: string | null;
  modelsLoading: boolean;
  onApply: (selection: RunConfigSelection) => void;
  selectedThread: Thread | null;
}) {
  const { locale } = useI18n("config");
  const [internalOpen, setInternalOpen] = useState(false);
  const isOpen = controlledOpen ?? internalOpen;
  function setIsOpen(value: boolean | ((current: boolean) => boolean)) {
    const next = typeof value === "function" ? value(isOpen) : value;
    if (controlledOpen === undefined) setInternalOpen(next);
    onOpenChange?.(next);
  }
  const pickerRef = useRef<HTMLDivElement>(null);
  const [layout, setLayout] = useState<{ left: number; top: number; width: number; maxHeight: number } | null>(null);
  const [spaceMessage, setSpaceMessage] = useState(false);
  const models = useMemo(
    () =>
      ensureCurrentModelVisible(
        sharedModels,
        selectedThread?.model ?? null,
        selectedThread?.modelProvider ?? null,
        selectedThread?.reasoningEffort ?? null,
      ),
    [
      selectedThread?.model,
      selectedThread?.modelProvider,
      selectedThread?.reasoningEffort,
      sharedModels,
      locale,
    ],
  );
  const [draftModel, setDraftModel] = useState<string | null>(null);
  const [draftModelProvider, setDraftModelProvider] = useState<string | null>(
    null,
  );
  const [draftReasoningEffort, setDraftReasoningEffort] = useState<
    string | null
  >(null);
  const [draftServiceTier, setDraftServiceTier] = useState<string | null>(null);
  const [fallbackKinds, setFallbackKinds] = useState<Array<"reasoningFallback" | "speedFallback">>([]);
  const fallbackMessage = fallbackKinds.map((key) => configT(key)).join(locale === "zh-CN" ? "；" : "; ") || null;
  const triggerRef = useRef<HTMLButtonElement | null>(null);
  const popoverRef = useRef<HTMLDivElement | null>(null);
  const openThreadIdRef = useRef<string | null>(null);
  const modelsLoadingRef = useRef(modelsLoading);

  useLayoutEffect(() => {
    if (!isOpen) return;
    const shell = boundaryRef?.current ?? document.documentElement;
    const update = () => {
      const bounds = shell.getBoundingClientRect();
      const footerTop = shell.querySelector(".composer-usage-footer")?.getBoundingClientRect().top;
      const bottom = Math.min(bounds.bottom, footerTop ?? bounds.bottom);
      const anchor = triggerRef.current?.getBoundingClientRect();
      const parent = pickerRef.current?.getBoundingClientRect();
      if (!anchor || !parent) return;
      const maxHeight = Math.min(520, bottom - bounds.top - 16);
      if (maxHeight < 100) {
        setSpaceMessage(true);
        setIsOpen(false);
        triggerRef.current?.focus();
        return;
      }
      const width = Math.min(280, bounds.width - 16);
      const popupHeight = Math.min(popoverRef.current?.getBoundingClientRect().height ?? maxHeight, maxHeight);
      const next = {
        width,
        maxHeight,
        left: Math.max(bounds.left + 8, Math.min(anchor.left, bounds.right - width - 8)) - parent.left,
        top: Math.max(bounds.top + 8, Math.min(anchor.bottom + 6, bottom - popupHeight - 8)) - parent.top,
      };
      setLayout((current) => current && current.width === next.width &&
        current.maxHeight === next.maxHeight && current.left === next.left &&
        current.top === next.top ? current : next);
      setSpaceMessage(false);
    };
    update();
    const observer = new ResizeObserver(update);
    observer.observe(shell);
    const composer = pickerRef.current?.closest(".composer-shell");
    if (composer && composer !== shell) observer.observe(composer);
    if (popoverRef.current) observer.observe(popoverRef.current);
    window.addEventListener("resize", update);
    return () => {
      observer.disconnect();
      window.removeEventListener("resize", update);
    };
  }, [isOpen, layout?.maxHeight]);

  const activeSummary = useMemo(
    () => resolveRunConfigDisplaySummary(selectedThread, models),
    [models, selectedThread, locale],
  );
  const activeModelLabel = activeSummary.modelLabel;
  const activeReasoningLabel = activeSummary.reasoningLabel;
  const activeSpeedLabel = activeSummary.speedLabel;
  const activeSelection = activeSummary.selection;
  const selectedModel = useMemo(
    () =>
      models.find((model) =>
        isSameRunModel(model, draftModel, draftModelProvider),
      ) ?? null,
    [draftModel, draftModelProvider, models],
  );
  const supportedEfforts = selectedModel
    ? getSupportedReasoningEfforts(selectedModel)
    : [];
  const serviceTiers = selectedModel ? getModelServiceTiers(selectedModel) : [];
  const canApply = isRunConfigApplyEnabled({
    disabled: disabled || isApplying,
    draftReasoningEffort,
    draftServiceTier,
    selectedModel,
    selectedThread,
  });
  const hasChanged =
    selectedThread != null &&
    (draftModel !==
      (activeSelection ? activeSelection.model : selectedThread.model) ||
      draftModelProvider !==
        (activeSelection
          ? activeSelection.modelProvider
          : selectedThread.modelProvider) ||
      draftReasoningEffort !==
        (activeSelection
          ? activeSelection.reasoningEffort
          : selectedThread.reasoningEffort) ||
      draftServiceTier !== (selectedThread.serviceTier ?? null));

  useLayoutEffect(() => {
    if (!isOpen) return;
    const body = popoverRef.current?.querySelector<HTMLElement>(".run-config-popover-body");
    const selected = body?.querySelector<HTMLElement>('.run-config-model-list [aria-checked="true"]');
    if (!body || !selected) return;
    const viewport = body.getBoundingClientRect();
    const item = selected.getBoundingClientRect();
    const heading = selected.previousElementSibling?.tagName === "H4"
      ? selected.previousElementSibling.getBoundingClientRect() : null;
    const top = heading && item.bottom - heading.top <= viewport.height ? heading.top : item.top;
    if (top < viewport.top) body.scrollTop += top - viewport.top;
    else if (item.bottom > viewport.bottom) body.scrollTop += heading && top === heading.top
      ? top - viewport.top : item.bottom - viewport.bottom;
  }, [isOpen, draftModel, draftModelProvider, layout?.maxHeight]);

  useEffect(() => {
    if (!isOpen) {
      return;
    }
    openThreadIdRef.current = selectedThread?.id ?? null;
    if (activeSelection) {
      syncDraftForSelection(
        activeSelection,
        selectedThread?.reasoningEffort ?? null,
        selectedThread?.serviceTier ?? null,
      );
    } else {
      setFallbackKinds([]);
      setDraftModel(selectedThread?.model ?? null);
      setDraftModelProvider(selectedThread?.modelProvider ?? null);
      setDraftReasoningEffort(selectedThread?.reasoningEffort ?? null);
      setDraftServiceTier(selectedThread?.serviceTier ?? null);
    }
  }, [isOpen]);

  useEffect(() => {
    const finishedLoading = modelsLoadingRef.current && !modelsLoading;
    modelsLoadingRef.current = modelsLoading;
    if (!isOpen || !finishedLoading || !activeSelection) {
      return;
    }
    if (hasChanged && selectedModel && !selectedModel.current) {
      syncDraftForModel(selectedModel, draftReasoningEffort, draftServiceTier);
      return;
    }
    syncDraftForSelection(
      activeSelection,
      selectedThread?.reasoningEffort ?? null,
      selectedThread?.serviceTier ?? null,
    );
  }, [
    activeSelection,
    isOpen,
    modelsLoading,
    hasChanged,
    selectedModel,
    draftReasoningEffort,
    draftServiceTier,
    selectedThread?.reasoningEffort,
    selectedThread?.serviceTier,
  ]);

  useEffect(() => {
    if (!isOpen || !activeSelection) {
      return;
    }
    const draftIsRawInheritedState =
      selectedThread?.model == null &&
      selectedThread?.reasoningEffort == null &&
      draftModel == null &&
      draftReasoningEffort == null;
    if (!draftIsRawInheritedState) {
      return;
    }
    syncDraftForSelection(
      activeSelection,
      selectedThread?.reasoningEffort ?? null,
      selectedThread?.serviceTier ?? null,
    );
  }, [
    activeSelection?.model,
    activeSelection?.modelProvider,
    activeSelection?.reasoningEffort,
    activeSelection?.serviceTier,
    draftModel,
    draftReasoningEffort,
    isOpen,
    selectedThread?.model,
    selectedThread?.reasoningEffort,
    selectedThread?.serviceTier,
  ]);

  useEffect(() => {
    if (!isOpen || openThreadIdRef.current === selectedThread?.id) {
      return;
    }
    closePopover(false);
  }, [isOpen, selectedThread?.id]);

  useEffect(() => {
    if (!isOpen) {
      return;
    }

    function handlePointerDown(event: MouseEvent) {
      const target = event.target;
      if (!(target instanceof Node)) {
        return;
      }
      if (
        popoverRef.current?.contains(target) ||
        triggerRef.current?.contains(target)
      ) {
        return;
      }
      closePopover(false);
    }

    function handleKeyDown(event: KeyboardEvent) {
      if (event.key === "Escape") {
        event.preventDefault();
        closePopover();
        return;
      }
      if (event.key !== "Tab") {
        return;
      }
      const focusableElements = getPopoverFocusableElements(popoverRef.current);
      if (focusableElements.length === 0) {
        event.preventDefault();
        return;
      }
      const firstElement = focusableElements[0];
      const lastElement = focusableElements.at(-1);
      if (!firstElement || !lastElement) {
        return;
      }
      if (
        event.shiftKey &&
        (document.activeElement === firstElement ||
          document.activeElement === popoverRef.current)
      ) {
        event.preventDefault();
        lastElement.focus();
        return;
      }
      if (!event.shiftKey && document.activeElement === lastElement) {
        event.preventDefault();
        firstElement.focus();
      }
    }

    document.addEventListener("mousedown", handlePointerDown);
    document.addEventListener("keydown", handleKeyDown);
    window.setTimeout(() => popoverRef.current?.focus(), 0);

    return () => {
      document.removeEventListener("mousedown", handlePointerDown);
      document.removeEventListener("keydown", handleKeyDown);
    };
  }, [isOpen]);

  function closePopover(restoreFocus = true) {
    setIsOpen(false);
    if (restoreFocus) triggerRef.current?.focus();
  }

  function syncDraftForModel(
    model: RunModel,
    currentEffort: string | null,
    currentTier: string | null,
  ) {
    const selection = resolveSelectionForModel(
      model,
      currentEffort,
      currentTier,
    );
    syncDraftForSelection(selection, currentEffort, currentTier);
  }

  function syncDraftForSelection(
    selection: RunConfigSelection,
    currentEffort: string | null,
    currentTier: string | null,
  ) {
    setDraftModel(selection.model);
    setDraftModelProvider(selection.modelProvider);
    setDraftReasoningEffort(selection.reasoningEffort);
    setDraftServiceTier(selection.serviceTier);
    const fallbackMessages: Array<"reasoningFallback" | "speedFallback"> = [];
    if (currentEffort && currentEffort !== selection.reasoningEffort) {
      fallbackMessages.push("reasoningFallback");
    }
    if (currentTier && currentTier !== selection.serviceTier) {
      fallbackMessages.push("speedFallback");
    }
    setFallbackKinds(fallbackMessages);
  }

  function selectModel(model: RunModel) {
    if (model.current) {
      setDraftModel(model.model);
      setDraftModelProvider(model.modelProvider ?? null);
      setDraftReasoningEffort(selectedThread?.reasoningEffort ?? null);
      setDraftServiceTier(selectedThread?.serviceTier ?? null);
      setFallbackKinds([]);
      return;
    }
    syncDraftForModel(model, draftReasoningEffort, draftServiceTier);
  }

  function applySelection() {
    if (
      !canApply ||
      selectedModel == null ||
      draftModel == null ||
      draftReasoningEffort == null
    ) {
      return;
    }
    onApply({
      model: draftModel,
      modelProvider: draftModelProvider,
      reasoningEffort: draftReasoningEffort,
      serviceTier: draftServiceTier,
      contextWindow: selectedModel.contextWindow ?? null,
      maxContextWindow: selectedModel.maxContextWindow ?? null,
      autoCompactTokenLimit: selectedModel.autoCompactTokenLimit ?? null,
    });
    closePopover();
  }

  return (
    <div className="run-config-picker" ref={pickerRef}>
      <button
        ref={triggerRef}
        type="button"
        className="run-config-trigger"
        aria-label={configT("runConfigTrigger", { model: activeModelLabel, reasoning: activeReasoningLabel,
          speed: activeSpeedLabel ? configT("outputSpeedSuffix", { speed: activeSpeedLabel }) : "",
          applying: isApplying ? configT("applyingSuffix") : "" })}
        aria-busy={isApplying}
        title={spaceMessage ? configT("increaseTheAvailablePaneHeightToOpenConfiguration") : `${activeModelLabel} · ${activeReasoningLabel}${activeSpeedLabel ? ` · ${activeSpeedLabel}` : ""}`}
        aria-expanded={isOpen}
        aria-haspopup="dialog"
        disabled={!selectedThread || disabled || isApplying || modelsLoading}
        onClick={(event) => {
          event.stopPropagation();
          setIsOpen((current) => !current);
        }}
      >
        <span className="run-config-trigger-meta">
          {activeModelLabel} · {activeReasoningLabel}
          {activeSpeedLabel ? ` · ${activeSpeedLabel}` : ""}
          {isApplying ? configT("applyingBadge") : ""}
        </span>
        <ChevronDownIcon />
      </button>

      {isOpen ? (
        <div
          ref={popoverRef}
          className="run-config-popover"
          style={layout ?? undefined}
          role="dialog"
          aria-label={configT("runConfig")}
          tabIndex={-1}
          onClick={(event) => event.stopPropagation()}
        >
          <RunConfigPopoverContent
            canApply={canApply}
            disabled={disabled}
            draftModel={draftModel}
            draftModelProvider={draftModelProvider}
            draftReasoningEffort={draftReasoningEffort}
            draftServiceTier={draftServiceTier}
            fallbackMessage={fallbackMessage}
            hasChanged={hasChanged}
            isApplying={isApplying}
            isLoading={modelsLoading}
            loadError={modelsError}
            models={models}
            onApply={applySelection}
            onCancel={() => closePopover()}
            onSelectModel={selectModel}
            onSelectReasoningEffort={setDraftReasoningEffort}
            onSelectServiceTier={setDraftServiceTier}
            serviceTiers={serviceTiers}
            supportedEfforts={supportedEfforts}
          />
        </div>
      ) : null}
    </div>
  );
}

export function isRunConfigApplyEnabled({
  disabled,
  draftReasoningEffort,
  draftServiceTier,
  selectedModel,
  selectedThread,
}: {
  disabled: boolean;
  draftReasoningEffort: string | null;
  draftServiceTier: string | null;
  selectedModel: RunModel | null;
  selectedThread: Thread | null;
}) {
  return (
    selectedThread != null &&
    selectedModel != null &&
    !selectedModel.current &&
    draftReasoningEffort != null &&
    resolveServiceTierForModel(selectedModel, draftServiceTier) ===
      draftServiceTier &&
    !disabled
  );
}

export function RunConfigPopoverContent({
  canApply,
  disabled,
  draftModel,
  draftModelProvider,
  draftReasoningEffort,
  draftServiceTier,
  fallbackMessage,
  hasChanged,
  isApplying = false,
  isLoading,
  loadError,
  models,
  onApply,
  onCancel,
  onSelectModel,
  onSelectReasoningEffort,
  onSelectServiceTier,
  serviceTiers,
  supportedEfforts,
}: {
  canApply: boolean;
  disabled: boolean;
  draftModel: string | null;
  draftModelProvider: string | null;
  draftReasoningEffort: string | null;
  draftServiceTier: string | null;
  fallbackMessage: string | null;
  hasChanged: boolean;
  isApplying?: boolean;
  isLoading: boolean;
  loadError: string | null;
  models: RunModel[];
  onApply: () => void;
  onCancel: () => void;
  onSelectModel: (model: RunModel) => void;
  onSelectReasoningEffort: (effort: string) => void;
  onSelectServiceTier: (tier: string | null) => void;
  serviceTiers: ReturnType<typeof getModelServiceTiers>;
  supportedEfforts: string[];
}) {
  useI18n("config");
  return (
    <>
      <div className="run-config-popover-header">
        <span>{configT("runConfig")}</span>
      </div>

      <div className="run-config-popover-body">
      <p className="run-config-state">{configT("futureMessagesOnly")}</p>
      {isLoading ? (
        <div className="run-config-state">{configT("loadingModels")}</div>
      ) : null}

      {loadError ? (
        <div className="run-config-error">
          <span>{configT("modelListFailed")}{loadError}</span>
        </div>
      ) : null}

      {!isLoading && !loadError && models.length === 0 ? (
        <div className="run-config-state">{configT("noModels")}</div>
      ) : null}

      {!isLoading && !loadError && models.length > 0 ? (
        <>
          <div className="run-config-field">
            <div className="run-config-label-row">
              <span>{configT("model")}</span>
              <small>{configT("modelsFromCatalog")}</small>
            </div>
            <div className="run-config-model-list" role="radiogroup" aria-label={configT("model")}
              onKeyDown={(event) => {
                if (!["ArrowDown", "ArrowUp", "Home", "End"].includes(event.key)) return;
                const candidates = [...event.currentTarget.querySelectorAll<HTMLButtonElement>('button[role="radio"]')];
                const current = candidates.indexOf(document.activeElement as HTMLButtonElement);
                const index = event.key === "Home" ? 0 : event.key === "End" ? candidates.length - 1
                  : (current + (event.key === "ArrowUp" ? -1 : 1) + candidates.length) % candidates.length;
                event.preventDefault();
                candidates[index]?.focus();
                candidates[index]?.click();
              }}>
              {groupRunModelsByProvider(models).map((group) => (
                <div className="run-config-provider-group" key={JSON.stringify(group.provider)}>
                  <h4>{group.provider == null ? configT("unspecifiedProvider") : group.provider || configT("defaultProvider")}</h4>
              {group.models.map((model) => {
                const selected = isSameRunModel(
                  model,
                  draftModel,
                  draftModelProvider,
                );
                return (
                  <button
                    key={getRunModelKey(model)}
                    type="button"
                    className={selected ? "selected" : ""}
                    role="radio"
                    aria-label={`${group.provider == null ? configT("unspecifiedProvider") : group.provider || configT("defaultProvider")} · ${getRunModelLabel(model)}`}
                    title={`${getRunModelLabel(model)}${model.description ? ` — ${model.description}` : ""}`}
                    aria-checked={selected}
                    tabIndex={selected || (model === models[0] && !models.some((candidate) =>
                      isSameRunModel(candidate, draftModel, draftModelProvider))) ? 0 : -1}
                    onClick={() => onSelectModel(model)}
                  >
                    <span className="run-config-radio-dot" />
                    <span className="run-config-model-copy">
                      <span className="run-config-model-name">
                        <span className="run-config-model-name-text">
                          {getRunModelLabel(model)}
                        </span>
                        {model.current ? (
                          <span className="run-config-model-badge current">
                            {configT("current")}</span>
                        ) : null}
                        {model.configured ? (
                          <span className="run-config-model-badge">
                            {configT("configured")}</span>
                        ) : null}
                      </span>
                      <span className="run-config-model-description">
                        {model.description}
                      </span>
                    </span>
                    <span className="run-config-model-effort">
                      {model.defaultReasoningEffort}
                    </span>
                  </button>
                );
              })}
                </div>
              ))}
            </div>
          </div>

          <div className="run-config-field">
            <div className="run-config-label-row">
              <span>{configT("reasoning")}</span>
              <small>{configT("supportedByModel")}</small>
            </div>
            <div className="run-config-efforts" role="radiogroup">
              {supportedEfforts.map((effort) => (
                <button
                  key={effort}
                  type="button"
                  className={effort === draftReasoningEffort ? "selected" : ""}
                  role="radio"
                  aria-checked={effort === draftReasoningEffort}
                  onClick={() => onSelectReasoningEffort(effort)}
                >
                  {effort}
                </button>
              ))}
            </div>
          </div>

          {serviceTiers.length > 0 ? (
            <div className="run-config-field">
              <div className="run-config-label-row">
                <span>{configT("outputSpeed")}</span>
                <small>{configT("supportedByModel")}</small>
              </div>
              <div
                className="run-config-speed-tiers"
                role="radiogroup"
                aria-label={configT("outputSpeed")}
              >
                <button
                  type="button"
                  className={draftServiceTier == null ? "selected" : ""}
                  role="radio"
                  aria-checked={draftServiceTier == null}
                  onClick={() => onSelectServiceTier(null)}
                >
                  <span>{configT("standard")}</span>
                  <small>{configT("providerDefaultSpeed")}</small>
                </button>
                {serviceTiers.map((tier) => (
                  <button
                    key={tier.id}
                    type="button"
                    className={tier.id === draftServiceTier ? "selected" : ""}
                    role="radio"
                    aria-checked={tier.id === draftServiceTier}
                    aria-label={`${tier.name}：${tier.description}`}
                    onClick={() => onSelectServiceTier(tier.id)}
                  >
                    <span>{tier.name}</span>
                    <small>{tier.description}</small>
                  </button>
                ))}
              </div>
            </div>
          ) : null}

          {fallbackMessage ? (
            <div className="run-config-state">{fallbackMessage}</div>
          ) : null}
        </>
      ) : null}

      {isApplying ? (
        <div className="run-config-state">{configT("applyingRunConfig")}</div>
      ) : disabled ? (
        <div className="run-config-state">{configT("sendingBeforeApply")}</div>
      ) : null}
      </div>

      <div className="run-config-actions">
        <button type="button" onClick={onCancel}>
          {configT("cancel")}
        </button>
        <button
          type="button"
          className="primary"
          disabled={!canApply || !hasChanged}
          onClick={onApply}
        >
          {configT("apply")}
        </button>
      </div>
    </>
  );
}

function getPopoverFocusableElements(popover: HTMLDivElement | null) {
  if (!popover) {
    return [];
  }
  return Array.from(
    popover.querySelectorAll<HTMLButtonElement>(
      'button:not(:disabled):not([tabindex="-1"]), [tabindex]:not([tabindex="-1"])',
    ),
  );
}
