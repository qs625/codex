import { useEffect, useMemo, useRef, useState } from "react";

import { ChevronDownIcon } from "./icons";
import {
  ensureCurrentModelVisible,
  getModelServiceTiers,
  getRunModelLabel,
  getRunModelKey,
  getSupportedReasoningEfforts,
  isSameRunModel,
  normalizeModelListResponse,
  resolveRunConfigDisplaySummary,
  resolveServiceTierForModel,
  resolveSelectionForModel,
} from "../lib/runConfig";
import { toErrorMessage } from "../lib/shared";
import type { RunConfigSelection } from "../lib/runConfig";
import type { RunModel, RunModelListResponse, Thread } from "../types";

export function RunConfigPicker({
  disabled,
  initialModelsForTest = [],
  isApplying = false,
  onApply,
  selectedThread,
}: {
  disabled: boolean;
  initialModelsForTest?: RunModel[];
  isApplying?: boolean;
  onApply: (selection: RunConfigSelection) => void;
  selectedThread: Thread | null;
}) {
  const [isOpen, setIsOpen] = useState(false);
  const [models, setModels] = useState<RunModel[]>(() => initialModelsForTest);
  const [hasRequestedModels, setHasRequestedModels] = useState(
    () => initialModelsForTest.length > 0,
  );
  const [isLoading, setIsLoading] = useState(false);
  const [loadError, setLoadError] = useState<string | null>(null);
  const [draftModel, setDraftModel] = useState<string | null>(null);
  const [draftModelProvider, setDraftModelProvider] = useState<string | null>(
    null,
  );
  const [draftReasoningEffort, setDraftReasoningEffort] = useState<
    string | null
  >(null);
  const [draftServiceTier, setDraftServiceTier] = useState<string | null>(null);
  const [fallbackMessage, setFallbackMessage] = useState<string | null>(null);
  const triggerRef = useRef<HTMLButtonElement | null>(null);
  const popoverRef = useRef<HTMLDivElement | null>(null);
  const openThreadIdRef = useRef<string | null>(null);

  const activeSummary = useMemo(
    () => resolveRunConfigDisplaySummary(selectedThread, models),
    [models, selectedThread],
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
      setFallbackMessage(null);
      setDraftModel(selectedThread?.model ?? null);
      setDraftModelProvider(selectedThread?.modelProvider ?? null);
      setDraftReasoningEffort(selectedThread?.reasoningEffort ?? null);
      setDraftServiceTier(selectedThread?.serviceTier ?? null);
    }
  }, [isOpen]);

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
    closePopover();
  }, [isOpen, selectedThread?.id]);

  useEffect(() => {
    if (!selectedThread || hasRequestedModels || isLoading) {
      return;
    }
    void loadModels();
  }, [hasRequestedModels, isLoading, selectedThread?.id]);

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
      closePopover();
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

  async function loadModels() {
    setHasRequestedModels(true);
    setIsLoading(true);
    setLoadError(null);
    try {
      const response =
        (await window.codexDesktop.listModels()) as RunModelListResponse;
      const normalizedModels = ensureCurrentModelVisible(
        normalizeModelListResponse(response),
        selectedThread?.model ?? null,
        selectedThread?.modelProvider ?? null,
        selectedThread?.reasoningEffort ?? null,
      );
      setModels(normalizedModels);
      const resolvedSummary = resolveRunConfigDisplaySummary(
        selectedThread ?? null,
        normalizedModels,
      );
      if (resolvedSummary.selection) {
        syncDraftForSelection(
          resolvedSummary.selection,
          selectedThread?.reasoningEffort ?? null,
          selectedThread?.serviceTier ?? null,
        );
      }
    } catch (error) {
      setLoadError(toErrorMessage(error));
    } finally {
      setIsLoading(false);
    }
  }

  function closePopover() {
    setIsOpen(false);
    triggerRef.current?.focus();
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
    const fallbackMessages: string[] = [];
    if (currentEffort && currentEffort !== selection.reasoningEffort) {
      fallbackMessages.push("已回退到该模型默认 reasoning");
    }
    if (currentTier && currentTier !== selection.serviceTier) {
      fallbackMessages.push("输出速度已回退到标准");
    }
    setFallbackMessage(fallbackMessages.join("；") || null);
  }

  function selectModel(model: RunModel) {
    if (model.current) {
      setDraftModel(model.model);
      setDraftModelProvider(model.modelProvider ?? null);
      setDraftReasoningEffort(selectedThread?.reasoningEffort ?? null);
      setDraftServiceTier(selectedThread?.serviceTier ?? null);
      setFallbackMessage(null);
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
    <div className="run-config-picker">
      <button
        ref={triggerRef}
        type="button"
        className="run-config-trigger"
        aria-label={`运行配置，当前模型 ${activeModelLabel}，reasoning ${activeReasoningLabel}${
          activeSpeedLabel ? `，输出速度 ${activeSpeedLabel}` : ""
        }${isApplying ? "，应用中" : ""}`}
        aria-busy={isApplying}
        aria-expanded={isOpen}
        aria-haspopup="dialog"
        disabled={!selectedThread || isApplying}
        onClick={(event) => {
          event.stopPropagation();
          setIsOpen((current) => !current);
        }}
      >
        <span className="run-config-trigger-title">运行配置</span>
        <span className="run-config-trigger-meta">
          {activeModelLabel} · {activeReasoningLabel}
          {activeSpeedLabel ? ` · ${activeSpeedLabel}` : ""}
          {isApplying ? " · 应用中" : ""}
        </span>
        <ChevronDownIcon />
      </button>

      {isOpen ? (
        <div
          ref={popoverRef}
          className="run-config-popover"
          role="dialog"
          aria-label="运行配置"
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
            isLoading={isLoading}
            loadError={loadError}
            models={models}
            onApply={applySelection}
            onCancel={closePopover}
            onRetry={() => void loadModels()}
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
  onRetry,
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
  onRetry: () => void;
  onSelectModel: (model: RunModel) => void;
  onSelectReasoningEffort: (effort: string) => void;
  onSelectServiceTier: (tier: string | null) => void;
  serviceTiers: ReturnType<typeof getModelServiceTiers>;
  supportedEfforts: string[];
}) {
  return (
    <>
      <div className="run-config-popover-header">
        <span>运行配置</span>
        <small>更改后仅影响当前 thread 的后续消息</small>
      </div>

      {isLoading ? (
        <div className="run-config-state">正在加载模型...</div>
      ) : null}

      {loadError ? (
        <div className="run-config-error">
          <span>模型列表加载失败，当前配置未受影响。{loadError}</span>
          <button type="button" onClick={onRetry}>
            重试
          </button>
        </div>
      ) : null}

      {!isLoading && !loadError && models.length === 0 ? (
        <div className="run-config-state">暂无可用模型，当前配置未受影响。</div>
      ) : null}

      {!isLoading && !loadError && models.length > 0 ? (
        <>
          <div className="run-config-field">
            <div className="run-config-label-row">
              <span>模型</span>
              <small>来自 model/list</small>
            </div>
            <div className="run-config-model-list" role="radiogroup">
              {models.map((model) => {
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
                    aria-checked={selected}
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
                            Current
                          </span>
                        ) : null}
                        {model.configured ? (
                          <span className="run-config-model-badge">
                            Configured
                          </span>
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
          </div>

          <div className="run-config-field">
            <div className="run-config-label-row">
              <span>Reasoning</span>
              <small>随所选模型支持项变化</small>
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
                <span>输出速度</span>
                <small>随所选模型支持项变化</small>
              </div>
              <div
                className="run-config-speed-tiers"
                role="radiogroup"
                aria-label="输出速度"
              >
                <button
                  type="button"
                  className={draftServiceTier == null ? "selected" : ""}
                  role="radio"
                  aria-checked={draftServiceTier == null}
                  onClick={() => onSelectServiceTier(null)}
                >
                  <span>标准</span>
                  <small>使用服务商默认速度</small>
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
        <div className="run-config-state">正在应用运行配置...</div>
      ) : disabled ? (
        <div className="run-config-state">正在发送消息，稍后可应用切换</div>
      ) : null}

      <div className="run-config-actions">
        <button type="button" onClick={onCancel}>
          取消
        </button>
        <button
          type="button"
          className="primary"
          disabled={!canApply || !hasChanged}
          onClick={onApply}
        >
          应用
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
      'button:not(:disabled), [tabindex]:not([tabindex="-1"])',
    ),
  );
}
