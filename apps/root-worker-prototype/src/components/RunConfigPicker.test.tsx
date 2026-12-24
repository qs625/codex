import test from "node:test";
import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import React from "react";
import { renderToStaticMarkup } from "react-dom/server";

import {
  isRunConfigApplyEnabled,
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
      fallbackMessage={null}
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

test("run config popover renders model and reasoning radio groups", () => {
  const markup = renderPopover();

  assert.match(markup, /Run configuration/);
  assert.match(markup, /Changes apply to subsequent messages in the current Thread/);
  assert.match(markup, /role="radiogroup"/);
  assert.match(markup, /GPT-5/);
  assert.match(markup, /Balanced model/);
  assert.match(markup, /aria-checked="true"[^>]*>medium/);
});

test("run config popover renders authoritative service tier names and descriptions", () => {
  const serviceTiers = [
    {
      id: "fast",
      name: "快速",
      description: "优先生成输出",
    },
    {
      id: "burst",
      name: "极速",
      description: "最快可用输出",
    },
  ];
  const markup = renderPopover({
    draftServiceTier: "fast",
    models: [makeModel({ serviceTiers })],
    serviceTiers,
  });

  assert.match(markup, /Output speed/);
  assert.match(markup, /Standard/);
  assert.match(markup, /快速/);
  assert.match(markup, /优先生成输出/);
  assert.match(markup, /极速/);
  assert.match(markup, /最快可用输出/);
  assert.match(markup, /aria-label="快速：优先生成输出"/);
});

test("run config popover hides output speed when the model has no service tiers", () => {
  const markup = renderPopover({ serviceTiers: [] });

  assert.doesNotMatch(markup, /Output speed/);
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
            {
              id: "priority",
              name: "快速",
              description: "更快返回输出",
            },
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

test("run config renders provider headings inside one continuous model candidate group", () => {
  const markup = renderPopover({ models: [
    makeModel({ modelProvider: "provider-a", model: "same", id: "a" }),
    makeModel({ modelProvider: "provider-b", model: "same", id: "b" }),
  ] });
  assert.match(markup, /<h4>provider-a<\/h4>/);
  assert.match(markup, /<h4>provider-b<\/h4>/);
  assert.equal((markup.match(/aria-label="Model"/g) ?? []).length, 1);
  assert.equal((markup.match(/class="run-config-provider-group"/g) ?? []).length, 2);
});

test("run config popover marks configured provider models", () => {
  const markup = renderPopover({
    models: [
      makeModel({
        id: "configured:corp:corp-model",
        model: "corp-model",
        displayName: "corp-model",
        description: "当前配置中的模型 · Corp Gateway",
        configured: true,
      }),
    ],
    draftModel: "corp-model",
  });

  assert.match(markup, /corp-model/);
  assert.match(markup, /Configured/);
  assert.match(markup, /当前配置中的模型 · Corp Gateway/);
});

test("run config popover marks current models missing from model list", () => {
  const markup = renderPopover({
    models: [
      makeModel({
        id: "current:thread-model",
        model: "thread-model",
        displayName: "thread-model",
        description: "当前 thread 的模型，未出现在 model/list",
        current: true,
        isDefault: false,
      }),
    ],
    draftModel: "thread-model",
  });

  assert.match(markup, /thread-model/);
  assert.match(markup, /Current/);
  assert.match(markup, /当前 thread 的模型，未出现在 model\/list/);
});

test("run config popover keeps current-only models from being applied", () => {
  const markup = renderPopover({
    canApply: false,
    hasChanged: false,
    models: [
      makeModel({
        id: "current:thread-model",
        model: "thread-model",
        displayName: "thread-model",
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
  const markup = renderPopover({
    canApply: true,
    disabled: false,
    fallbackMessage: "已回退到该模型默认 reasoning",
  });
  const panelsSource = readFileSync(
    new URL("./Panels.tsx", import.meta.url),
    "utf8",
  );

  assert.match(markup, /已回退到该模型默认 reasoning/);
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
  assert.match(
    panelsSource,
    /<RunConfigPicker[\s\S]*disabled=\{isSending \|\| isApplyingRunConfig\}/,
  );
  assert.doesNotMatch(
    panelsSource,
    /<RunConfigPicker[\s\S]*disabled=\{isSending \|\| activeTurnId != null\}/,
  );
});

test("run config popover still disables apply while sending a message", () => {
  const markup = renderPopover({
    canApply: false,
    disabled: true,
  });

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
  const appSource = readFileSync(new URL("../App.tsx", import.meta.url), "utf8");
  const controllerSource = readFileSync(
    new URL("./useRunConfigController.ts", import.meta.url),
    "utf8",
  );
  const pickerSource = readFileSync(
    new URL("./RunConfigPicker.tsx", import.meta.url),
    "utf8",
  );
  const panelsSource = readFileSync(
    new URL("./Panels.tsx", import.meta.url),
    "utf8",
  );

  assert.doesNotMatch(appSource, /\.listModels\(/);
  assert.equal(controllerSource.match(/\.listModels\(/g)?.length, 1);
  assert.doesNotMatch(pickerSource, /\.listModels\(/);
  assert.doesNotMatch(panelsSource, /\.listModels\(/);
  assert.match(
    controllerSource,
    /const models = normalizeModelListResponse\(response\);\s*applyModels\(models\);/,
  );
  assert.match(pickerSource, /ensureCurrentModelVisible\(\s*sharedModels,/);
  assert.match(
    pickerSource,
    /const finishedLoading = modelsLoadingRef\.current && !modelsLoading;/,
  );
  assert.match(
    pickerSource,
    /if \(!isOpen \|\| !finishedLoading \|\| !activeSelection\) \{\s*return;/,
  );
});

test("run config popover reports an Apply already in progress", () => {
  const markup = renderPopover({
    canApply: false,
    isApplying: true,
  });

  assert.match(markup, /Applying run configuration/);
  assert.doesNotMatch(markup, /Sending a message/);
  assert.match(markup, /disabled="">Apply/);
});

test("run config apply rejects unsupported service tiers", () => {
  const model = makeModel({
    serviceTiers: [
      {
        id: "priority",
        name: "快速",
        description: "更快返回输出",
      },
    ],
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
