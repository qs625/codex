import { configT } from "../i18n/catalogs/config";
import type { RunModel, RunModelListResponse, Thread } from "../types";

export function groupRunModelsByProvider(models: RunModel[]) {
  const groups = new Map<string | null, RunModel[]>();
  for (const model of models) {
    const provider = model.modelProvider ?? null;
    const group = groups.get(provider);
    if (group) group.push(model);
    else groups.set(provider, [model]);
  }
  return [...groups].map(([provider, models]) => ({ provider, models }));
}

export type RunConfigSelection = {
  model: string;
  modelProvider: string | null;
  reasoningEffort: string;
  serviceTier: string | null;
  contextWindow: number | null;
  maxContextWindow: number | null;
  autoCompactTokenLimit: number | null;
};

type RunConfigDisplaySummary = {
  modelLabel: string;
  reasoningLabel: string;
  speedLabel: string | null;
  selection: RunConfigSelection | null;
};

export function normalizeModelListResponse(
  response: RunModelListResponse,
): RunModel[] {
  return RunModelCatalog.fromResponse(response).models();
}

export function ensureCurrentModelVisible(
  models: RunModel[],
  currentModel: string | null,
  currentModelProvider: string | null,
  currentReasoningEffort: string | null,
): RunModel[] {
  return RunModelCatalog.fromModels(models)
    .ensureCurrentModel({
      model: currentModel,
      modelProvider: currentModelProvider,
      reasoningEffort: currentReasoningEffort,
    })
    .models();
}

export function getRunModelLabel(model: RunModel) {
  const label = model.displayName || model.model || model.id;
  return model.modelProvider ? `${label} · ${model.modelProvider}` : label;
}

export function getRunModelKey(model: RunModel) {
  return `${model.modelProvider ?? ""}:${model.model}`;
}

function compareRunModels(left: RunModel, right: RunModel) {
  if (Boolean(left.current) !== Boolean(right.current)) {
    return left.current ? -1 : 1;
  }
  if (left.isDefault !== right.isDefault) {
    return left.isDefault ? -1 : 1;
  }
  if (Boolean(left.configured) !== Boolean(right.configured)) {
    return left.configured ? -1 : 1;
  }
  return getRunModelLabel(left).localeCompare(getRunModelLabel(right));
}

function isConfiguredModel(model: RunModel) {
  return (
    model.id.startsWith("configured:") || model.description.includes("当前配置")
  );
}

function makeCurrentModel(
  model: string,
  currentModelProvider: string | null,
  currentReasoningEffort: string | null,
): RunModel {
  const reasoningEffort = currentReasoningEffort ?? "unknown";
  return {
    id: `current:${currentModelProvider ?? ""}:${model}`,
    model,
    modelProvider: currentModelProvider,
    displayName: model,
    description: configT("currentModelNotListed"),
    hidden: false,
    supportedReasoningEfforts: currentReasoningEffort
      ? [{ reasoningEffort: currentReasoningEffort, description: "" }]
      : [],
    defaultReasoningEffort: reasoningEffort,
    serviceTiers: [],
    isDefault: false,
    current: true,
  };
}

export function getSupportedReasoningEfforts(model: RunModel): string[] {
  return RunModelEffortOptions.fromModel(model).supportedEfforts();
}

export function resolveReasoningEffortForModel(
  model: RunModel,
  currentEffort: string | null,
) {
  return RunModelEffortOptions.fromModel(model).resolve(currentEffort);
}

export function getModelServiceTiers(model: RunModel) {
  return model.serviceTiers ?? [];
}

export function resolveServiceTierForModel(
  model: RunModel,
  currentTier: string | null,
) {
  if (
    currentTier &&
    getModelServiceTiers(model).some((tier) => tier.id === currentTier)
  ) {
    return currentTier;
  }
  return null;
}

export function resolveSelectionForModel(
  model: RunModel,
  currentEffort: string | null,
  currentTier: string | null = null,
): RunConfigSelection {
  return {
    model: model.model,
    modelProvider: model.modelProvider ?? null,
    reasoningEffort: resolveReasoningEffortForModel(model, currentEffort),
    serviceTier: resolveServiceTierForModel(model, currentTier),
    contextWindow: model.contextWindow ?? null,
    maxContextWindow: model.maxContextWindow ?? null,
    autoCompactTokenLimit: model.autoCompactTokenLimit ?? null,
  };
}

export function resolveRunConfigDisplaySummary(
  thread: Thread | null,
  models: RunModel[],
): RunConfigDisplaySummary {
  if (!thread) {
    return {
      modelLabel: configT("unresolvedModel"),
      reasoningLabel: configT("unresolvedReasoning"),
      speedLabel: null,
      selection: null,
    };
  }

  const matchedModel = resolveDisplayModelForThread(thread, models);
  if (matchedModel) {
    return {
      modelLabel: getRunModelLabel(matchedModel),
      reasoningLabel: resolveReasoningEffortForModel(
        matchedModel,
        thread.reasoningEffort,
      ),
      speedLabel: resolveServiceTierLabel(
        matchedModel,
        thread.serviceTier ?? null,
      ),
      selection: resolveSelectionForModel(
        matchedModel,
        thread.reasoningEffort,
        thread.serviceTier ?? null,
      ),
    };
  }

  if (!thread.model) {
    return {
      modelLabel: thread.modelProvider ?? configT("providerDefault"),
      reasoningLabel: thread.reasoningEffort ?? configT("default"),
      speedLabel: thread.serviceTier ?? null,
      selection: null,
    };
  }

  if (thread.model) {
    return {
      modelLabel: thread.modelProvider
        ? `${thread.model} · ${thread.modelProvider}`
        : thread.model,
      reasoningLabel: thread.reasoningEffort ?? configT("unresolvedReasoning"),
      speedLabel: thread.serviceTier ?? null,
      selection: null,
    };
  }

  return {
    modelLabel: configT("providerDefault"),
    reasoningLabel: configT("default"),
    speedLabel: thread.serviceTier ?? null,
    selection: null,
  };
}

export function resolveModelContextWindow(
  thread: Thread | null,
  models: RunModel[],
  explicitContextWindow?: number | null,
): number | null {
  if (explicitContextWindow != null && explicitContextWindow > 0) {
    return explicitContextWindow;
  }
  return resolveDisplayModelForThread(thread, models)?.contextWindow ?? null;
}

function resolveServiceTierLabel(model: RunModel, serviceTier: string | null) {
  if (!serviceTier) {
    return null;
  }
  return (
    getModelServiceTiers(model).find((tier) => tier.id === serviceTier)?.name ??
    serviceTier
  );
}

export function isSameRunModel(
  model: RunModel,
  currentModel: string | null,
  currentModelProvider: string | null,
) {
  return (
    model.model === currentModel &&
    (model.modelProvider ?? null) === currentModelProvider
  );
}

function resolveDisplayModelForThread(
  thread: Thread | null,
  models: RunModel[],
) {
  if (!thread) {
    return null;
  }

  if (thread.model) {
    return (
      models.find((model) =>
        isSameRunModel(model, thread.model, thread.modelProvider),
      ) ?? null
    );
  }

  return (
    models.find(
      (model) =>
        model.isDefault &&
        (model.modelProvider ?? null) === (thread.modelProvider ?? null),
    ) ?? null
  );
}

type CurrentRunModelTarget = {
  model: string | null;
  modelProvider: string | null;
  reasoningEffort: string | null;
};

class RunModelCatalog {
  private constructor(private readonly values: RunModel[]) {}

  static fromResponse(response: RunModelListResponse) {
    return new RunModelCatalog(response.data ?? []).normalized();
  }

  static fromModels(models: RunModel[]) {
    return new RunModelCatalog(models);
  }

  models() {
    return this.values;
  }

  ensureCurrentModel(target: CurrentRunModelTarget) {
    if (!target.model || this.hasModel(target.model, target.modelProvider)) {
      return this;
    }

    return new RunModelCatalog([
      makeCurrentModel(
        target.model,
        target.modelProvider,
        target.reasoningEffort,
      ),
      ...this.values,
    ]).sorted();
  }

  private normalized() {
    return new RunModelCatalog(
      this.values
        .map((model) => ({
          ...model,
          configured: model.configured ?? isConfiguredModel(model),
          serviceTiers: model.serviceTiers ?? [],
        }))
        .filter((model) => !model.hidden),
    ).sorted();
  }

  private hasModel(model: string, modelProvider: string | null) {
    return this.values.some((entry) =>
      isSameRunModel(entry, model, modelProvider),
    );
  }

  private sorted() {
    return new RunModelCatalog([...this.values].sort(compareRunModels));
  }
}

class RunModelEffortOptions {
  private constructor(
    private readonly defaultEffort: string,
    private readonly efforts: string[],
  ) {}

  static fromModel(model: RunModel) {
    const efforts = model.supportedReasoningEfforts
      .map((option) => option.reasoningEffort)
      .filter((effort): effort is string => Boolean(effort));
    return new RunModelEffortOptions(
      model.defaultReasoningEffort,
      efforts.length > 0 ? efforts : [model.defaultReasoningEffort],
    );
  }

  supportedEfforts() {
    return this.efforts;
  }

  resolve(currentEffort: string | null) {
    if (currentEffort && this.efforts.includes(currentEffort)) {
      return currentEffort;
    }
    if (this.efforts.includes(this.defaultEffort)) {
      return this.defaultEffort;
    }
    return this.efforts[0] ?? this.defaultEffort;
  }
}
