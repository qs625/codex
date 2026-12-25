import test from "node:test";
import assert from "node:assert/strict";
import ts from "typescript";
import {
  assertCssDeclarations,
  hasCssSelector,
  readCss,
} from "../test/cssSource";
import {
  assertIdentifiersAbsent,
  compactText,
  findNodes,
  jsxElements,
  jsxPropExpression,
  namedCalls,
  parseSourceFile,
  assertMarkerOrder,
} from "../test/tsxSource";
import React from "react";
import { renderToStaticMarkup } from "react-dom/server";

import {
  isRunConfigApplyEnabled,
  nextRunConfigStepAfterReasoning,
  previousRunConfigStep,
  RunConfigPicker,
  RunConfigPopoverContent,
} from "./RunConfigPicker";
import type { RunModel, Thread } from "../types";

function makeModel(overrides: Partial<RunModel> = {}): RunModel {
  return {
    id: "gpt-5",
    model: "gpt-5",
    displayName: "GPT-5",
    description: "Balanced model",
    hidden: false,
    supportedReasoningEfforts: [
      { reasoningEffort: "low", description: "" },
      { reasoningEffort: "medium", description: "" },
    ],
    defaultReasoningEffort: "medium",
    isDefault: true,
    ...overrides,
  };
}

function makeThread(overrides: Partial<Thread> = {}): Thread {
  return {
    id: "thread-1",
    sessionId: "session-1",
    forkedFromId: null,
    preview: "",
    ephemeral: false,
    modelProvider: "openai",
    model: null,
    reasoningEffort: null,
    createdAt: 1,
    updatedAt: 1,
    lifecycleStatus: { type: "final", result: { type: "completed" } },
    path: null,
    cwd: "/tmp",
    cliVersion: "test",
    source: "appServer",
    threadSource: null,
    agentNickname: null,
    agentRole: null,
    gitInfo: null,
    name: null,
    skills: [],
    turns: [],
    ...overrides,
  };
}

function renderPopover(
  overrides: Partial<React.ComponentProps<typeof RunConfigPopoverContent>> = {},
) {
  return renderToStaticMarkup(
    <RunConfigPopoverContent
      canApply
      disabled={false}
      draftModel="gpt-5"
      draftModelProvider={null}
      draftReasoningEffort="medium"
      draftServiceTier={null}
      hasChanged
      isLoading={false}
      loadError={null}
      models={[makeModel()]}
      onApply={() => {}}
      onCancel={() => {}}
      onSelectModel={() => {}}
      onSelectReasoningEffort={() => {}}
      onSelectServiceTier={() => {}}
      serviceTiers={[]}
      supportedEfforts={["low", "medium"]}
      {...overrides}
    />,
  );
}

test("run config popover starts on the provider step with no explanatory copy", () => {
  const markup = renderPopover({
    models: [
      makeModel({ modelProvider: "openai", model: "gpt-5", id: "openai:gpt-5" }),
      makeModel({ modelProvider: "corp", model: "corp-model", id: "corp-model" }),
    ],
  });

  assert.match(markup, /<span>Provider<\/span>/);
  assert.match(markup, /role="radiogroup" aria-label="Provider"/);
  assert.match(markup, /aria-label="openai"/);
  assert.match(markup, /aria-label="corp"/);
  assert.doesNotMatch(markup, /Changes apply to subsequent messages/);
  assert.doesNotMatch(markup, /From model\/list/);
  assert.doesNotMatch(markup, /Supported by the selected model/);
  assert.doesNotMatch(markup, /Use Provider default speed/);
  assert.doesNotMatch(markup, /run-config-model-description/);
  assert.doesNotMatch(markup, /run-config-model-effort/);
  assert.doesNotMatch(markup, /Balanced model/);
});

test("provider step groups models under one provider radio group", () => {
  const markup = renderPopover({
    models: [
      makeModel({ modelProvider: "provider-a", model: "same", id: "a" }),
      makeModel({ modelProvider: "provider-b", model: "same", id: "b" }),
    ],
  });

  assert.equal((markup.match(/role="radiogroup"/g) ?? []).length, 1);
  assert.match(markup, /aria-label="provider-a"/);
  assert.match(markup, /aria-label="provider-b"/);
  assert.equal((markup.match(/aria-checked="true"/g) ?? []).length, 0);
});

test("run config popover renders a model radio group with no explanatory copy", () => {
  const markup = renderPopover({
    draftModelProvider: null,
    initialStep: "model",
    models: [
      makeModel({ modelProvider: null }),
      makeModel({ model: "gpt-6", id: "gpt-6", displayName: "GPT-6", description: "Cheap model" }),
    ],
  });

  assert.match(markup, /<span>Model<\/span>/);
  assert.match(markup, /role="radiogroup" aria-label="Model"/);
  assert.match(markup, /GPT-5/);
  assert.match(markup, /GPT-6/);
  assert.doesNotMatch(markup, /Cheap model/);
  assert.doesNotMatch(markup, /Balanced model/);
  assert.doesNotMatch(markup, /run-config-model-effort/);
  assert.match(markup, /aria-checked="true"[^>]*>[\s\S]*GPT-5/);
});

test("run config popover renders reasoning radio group without the supported-by hint", () => {
  const markup = renderPopover({ initialStep: "reasoning" });

  assert.match(markup, /<span>Reasoning<\/span>/);
  assert.match(markup, /role="radiogroup" aria-label="Reasoning"/);
  assert.match(markup, /aria-checked="true"[^>]*>medium/);
  assert.doesNotMatch(markup, /Supported by the selected model/);
});

test("run config popover renders authoritative service tier names without descriptions", () => {
  const serviceTiers = [
    { id: "fast", name: "快速", description: "优先生成输出" },
    { id: "burst", name: "极速", description: "最快可用输出" },
  ];
  const markup = renderPopover({
    draftServiceTier: "fast",
    initialStep: "speed",
    models: [makeModel({ serviceTiers })],
    serviceTiers,
  });

  assert.match(markup, /<span>Output speed<\/span>/);
  assert.match(markup, /Standard/);
  assert.match(markup, /快速/);
  assert.match(markup, /极速/);
  assert.doesNotMatch(markup, /优先生成输出/);
  assert.doesNotMatch(markup, /最快可用输出/);
  assert.doesNotMatch(markup, /Use Provider default speed/);
  assert.match(markup, /aria-checked="true"[^>]*>[\s\S]*快速/);
});

test("run config popover hides output speed when the model has no service tiers", () => {
  const markup = renderPopover({ initialStep: "reasoning", serviceTiers: [] });

  assert.doesNotMatch(markup, /aria-label="Output speed"/);
  assert.equal(
    nextRunConfigStepAfterReasoning([]),
    "reasoning",
  );
});

test("run config step order moves provider to model to reasoning to speed and back", () => {
  assert.equal(nextRunConfigStepAfterReasoning([]), "reasoning");
  assert.equal(
    nextRunConfigStepAfterReasoning([{ id: "priority", name: "快速", description: "" }]),
    "speed",
  );
  assert.equal(previousRunConfigStep("model"), "provider");
  assert.equal(previousRunConfigStep("reasoning"), "model");
  assert.equal(previousRunConfigStep("speed"), "reasoning");
});

test("run config popover renders a back button outside the provider step", () => {
  const providerStep = renderPopover();
  const modelStep = renderPopover({ initialStep: "model" });

  assert.doesNotMatch(providerStep, /run-config-back/);
  assert.match(modelStep, /class="run-config-back"/);
  assert.match(modelStep, /aria-label="Back"/);
});

test("run config trigger resolves inherited provider default with catalog", () => {
  const markup = renderToStaticMarkup(
    <RunConfigPicker
      disabled={false}
      models={[
        makeModel({
          model: "gpt-5.6",
          displayName: "GPT-5.6",
          modelProvider: "openai",
          defaultReasoningEffort: "high",
          supportedReasoningEfforts: [
            { reasoningEffort: "medium", description: "" },
            { reasoningEffort: "high", description: "" },
          ],
          isDefault: true,
        }),
      ]}
      modelsError={null}
      modelsLoading={false}
      onApply={() => {}}
      selectedThread={makeThread()}
    />,
  );

  assert.match(markup, /GPT-5\.6 · openai · high/);
  assert.match(
    markup,
    /aria-label="Run configuration, model GPT-5\.6 · openai, reasoning high"/,
  );
  assert.doesNotMatch(markup, /openai · default/);
});

test("run config trigger reports inherited provider default without catalog", () => {
  const markup = renderToStaticMarkup(
    <RunConfigPicker
      disabled={false}
      models={[]}
      modelsError={null}
      modelsLoading={false}
      onApply={() => {}}
      selectedThread={makeThread()}
    />,
  );

  assert.match(markup, /openai · default/);
});

test("run config trigger appends the active server speed label", () => {
  const markup = renderToStaticMarkup(
    <RunConfigPicker
      disabled={false}
      models={[
        makeModel({
          modelProvider: "openai",
          serviceTiers: [
            { id: "priority", name: "快速", description: "更快返回输出" },
          ],
        }),
      ]}
      modelsError={null}
      modelsLoading={false}
      onApply={() => {}}
      selectedThread={makeThread({
        model: "gpt-5",
        serviceTier: "priority",
      })}
    />,
  );

  assert.match(markup, /GPT-5 · openai · medium · 快速/);
  assert.match(markup, /output speed 快速/);
});

test("run config trigger is disabled and reports progress while applying", () => {
  const markup = renderToStaticMarkup(
    <RunConfigPicker
      disabled={false}
      isApplying
      models={[]}
      modelsError={null}
      modelsLoading={false}
      onApply={() => {}}
      selectedThread={makeThread()}
    />,
  );

  assert.match(markup, /aria-label="[^"]*applying"/);
  assert.match(markup, /aria-busy="true"/);
  assert.match(markup, /disabled=""/);
});

test("run config popover marks configured provider models without their description", () => {
  const markup = renderPopover({
    initialStep: "model",
    models: [
      makeModel({
        id: "configured:corp:corp-model",
        model: "corp-model",
        displayName: "corp-model",
        modelProvider: null,
        description: "当前配置中的模型 · Corp Gateway",
        configured: true,
      }),
    ],
    draftModel: "corp-model",
  });

  assert.match(markup, /corp-model/);
  assert.match(markup, /Configured/);
  assert.doesNotMatch(markup, /当前配置中的模型 · Corp Gateway/);
});

test("run config popover marks current models missing from model list", () => {
  const markup = renderPopover({
    initialStep: "model",
    models: [
      makeModel({
        id: "current:thread-model",
        model: "thread-model",
        displayName: "thread-model",
        modelProvider: null,
        description: "当前 thread 的模型，未出现在 model/list",
        current: true,
        isDefault: false,
      }),
    ],
    draftModel: "thread-model",
  });

  assert.match(markup, /thread-model/);
  assert.match(markup, /Current/);
  assert.doesNotMatch(markup, /当前 thread 的模型，未出现在 model\/list/);
});

test("run config popover keeps current-only models from being applied", () => {
  const markup = renderPopover({
    canApply: false,
    hasChanged: false,
    initialStep: "model",
    models: [
      makeModel({
        id: "current:thread-model",
        model: "thread-model",
        displayName: "thread-model",
        modelProvider: null,
        description: "当前 thread 的模型，未出现在 model/list",
        current: true,
        supportedReasoningEfforts: [],
        defaultReasoningEffort: "unknown",
        isDefault: false,
      }),
    ],
    draftModel: "thread-model",
    draftReasoningEffort: null,
    supportedEfforts: [],
  });

  assert.match(markup, /Current/);
  assert.match(markup, /disabled="">Apply/);
});

test("run config popover renders shared model catalog errors", () => {
  const markup = renderPopover({
    canApply: false,
    hasChanged: false,
    loadError: "network down",
    models: [],
  });

  assert.match(markup, /Model list could not load\. Current configuration is unchanged\.network down/);
  assert.doesNotMatch(markup, />重试</);
  assert.match(markup, /disabled="">Apply/);
});

test("run config popover renders empty model state", () => {
  const markup = renderPopover({
    canApply: false,
    hasChanged: false,
    models: [],
  });

  assert.match(markup, /No available models\. Current configuration is unchanged\./);
  assert.match(markup, /disabled="">Apply/);
});

test("run config popover allows applying while a turn is running", () => {
  const activeThread = makeThread({
    lifecycleStatus: { type: "active", activeFlags: ["running"] },
  });
  const markup = renderPopover({ canApply: true, disabled: false });
  const panels = parseSourceFile(new URL("./Panels.tsx", import.meta.url));

  assert.doesNotMatch(markup, /当前 turn 正在运行，结束后可应用切换/);
  assert.match(markup, /<button type="button" class="primary">Apply<\/button>/);
  assert.equal(
    isRunConfigApplyEnabled({
      disabled: false,
      draftReasoningEffort: "medium",
      draftServiceTier: null,
      selectedModel: makeModel(),
      selectedThread: activeThread,
    }),
    true,
  );
  // The picker is disabled only while sending or applying — never merely
  // because a turn is active.
  const pickers = jsxElements(panels, "RunConfigPicker");
  assert.equal(pickers.length, 1);
  assert.equal(
    compactText(jsxPropExpression(pickers[0]!, "disabled")!),
    "isSending||isApplyingRunConfig",
  );
  assert.equal(
    compactText(pickers[0]!).includes("activeTurnId"),
    false,
    "an active turn does not disable the picker",
  );
});

test("run config popover still disables apply while sending a message", () => {
  const markup = renderPopover({ canApply: false, disabled: true });

  assert.match(markup, /Sending a message\. Apply changes when it finishes\./);
  assert.match(markup, /disabled="">Apply/);
  assert.equal(
    isRunConfigApplyEnabled({
      disabled: true,
      draftReasoningEffort: "medium",
      draftServiceTier: null,
      selectedModel: makeModel(),
      selectedThread: makeThread(),
    }),
    false,
  );
});

test("run config controller owns the only renderer model catalog request", () => {
  const app = parseSourceFile(new URL("../App.tsx", import.meta.url));
  const controller = parseSourceFile(new URL("./useRunConfigController.ts", import.meta.url));
  const picker = parseSourceFile(new URL("./RunConfigPicker.tsx", import.meta.url));
  const panels = parseSourceFile(new URL("./Panels.tsx", import.meta.url));

  // Exactly one renderer-side catalog request, in the controller.
  const listModelsCalls = (file: typeof app) =>
    findNodes(file, ts.isCallExpression).filter(
      (call) => call.expression.getText().replace(/\s+/g, "").endsWith(".listModels"),
    );
  assert.equal(listModelsCalls(app).length, 0, "App does not list models");
  assert.equal(listModelsCalls(picker).length, 0, "picker does not list models");
  assert.equal(listModelsCalls(panels).length, 0, "Panels do not list models");
  assert.equal(listModelsCalls(controller).length, 1, "controller lists models once");

  assertMarkerOrder(controller, ["normalizeModelListResponse", "applyModels"]);
  assert.ok(
    namedCalls(picker, "ensureCurrentModelVisible").some((call) =>
      compactText(call).includes("sharedModels"),
    ),
  );
  const finishedLoading = findNodes(picker, ts.isVariableDeclaration).find(
    (declaration) => declaration.name.getText() === "finishedLoading",
  );
  assert.ok(finishedLoading, "finishedLoading guard");
  assert.equal(
    compactText(finishedLoading!.initializer!),
    "modelsLoadingRef.current&&!modelsLoading",
  );
  assert.ok(
    findNodes(picker, ts.isIfStatement).some((statement) =>
      compactText(statement.expression) === "!isOpen||!finishedLoading||!activeSelection" &&
      compactText(statement.thenStatement).includes("return"),
    ),
    "load completion requires open + finished loading + active selection",
  );
});

test("run config popover reports an Apply already in progress", () => {
  const markup = renderPopover({ canApply: false, isApplying: true });

  assert.match(markup, /Applying run configuration/);
  assert.doesNotMatch(markup, /Sending a message/);
  assert.match(markup, /disabled="">Apply/);
});

test("run config apply rejects unsupported service tiers", () => {
  const model = makeModel({
    serviceTiers: [{ id: "priority", name: "快速", description: "更快返回输出" }],
  });

  assert.equal(
    isRunConfigApplyEnabled({
      disabled: false,
      draftReasoningEffort: "medium",
      draftServiceTier: "unsupported",
      selectedModel: model,
      selectedThread: makeThread(),
    }),
    false,
  );
  assert.equal(
    isRunConfigApplyEnabled({
      disabled: false,
      draftReasoningEffort: "medium",
      draftServiceTier: "priority",
      selectedModel: model,
      selectedThread: makeThread(),
    }),
    true,
  );
});

test("run config picker styles keep the stepped list compact and drop description styles", () => {
  const css = readCss(new URL("../styles.css", import.meta.url));
  assert.ok(hasCssSelector(css, ".run-config-back"), ".run-config-back rule exists");
  for (const selector of [
    ".run-config-model-description",
    ".run-config-model-effort",
    ".run-config-provider-group",
  ]) {
    assert.equal(
      css.some((rule) => rule.selector.includes(selector)),
      false,
      `${selector} removed`,
    );
  }
});
