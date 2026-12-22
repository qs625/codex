import test from "node:test";
import assert from "node:assert/strict";
import React from "react";
import { renderToStaticMarkup } from "react-dom/server";

import { assertCatalogParity, localeStore } from "../i18n";
import { en, zhCN } from "../i18n/catalogs/cloudAgent";
import type { CloudAgentBuiltinModel } from "../lib/cloudAgent";
import { StepModel } from "./CloudAgentCreateWizard";

(globalThis as typeof globalThis & { React: typeof React }).React = React;

const model: CloudAgentBuiltinModel = {
  id: "trae-pro",
  displayName: "TRAE Pro",
  contextWindow: 128000,
  maxContextWindow: 256000,
};

function renderStepModel(
  selectedModel: CloudAgentBuiltinModel | null,
  showContextError = false,
) {
  return renderToStaticMarkup(
    <StepModel
      draft={{
        name: "客服助手",
        description: "",
        builtinModel: "trae-pro",
        reasoningEffort: "high",
        contextWindow: "",
      }}
      models={[model]}
      modelsLoading={false}
      modelsFailure={null}
      selectedModel={selectedModel}
      contextTrimmed=""
      contextInvalid={false}
      showContextError={showContextError}
      onChange={() => {}}
      onContextBlur={() => {}}
      onRetryModels={() => {}}
    />,
  );
}

test("cloudAgent catalog keeps en/zh parity without the dead identity key", () => {
  assertCatalogParity(en, zhCN);
  assert.equal("identity" in en, false);
  assert.equal("identity" in zhCN, false);
});

test("model step restores the context max hint without bringing back removed explainers", () => {
  const previousLocale = localeStore.getSnapshot().preference;
  try {
    localeStore.setPreference("zh-CN");
    const withMax = renderStepModel(model);
    assert.match(withMax, /正整数，最大 256,000；留空使用模型默认值。/);
    assert.doesNotMatch(withMax, /context 不能超过/);
    assert.doesNotMatch(withMax, /modelCardBody|modelNote|reasoningHint/);

    const withoutMax = renderStepModel({
      ...model,
      maxContextWindow: null,
    });
    assert.match(withoutMax, /正整数；留空使用模型默认值。/);

    const withError = renderStepModel(model, true);
    assert.doesNotMatch(withError, /正整数，最大 256,000；留空使用模型默认值。/);
    assert.match(withError, /class="cloud-agent-field-error"/);
  } finally {
    localeStore.setPreference(previousLocale);
  }
});

test("model step renders the context max hint in English", () => {
  const previousLocale = localeStore.getSnapshot().preference;
  try {
    localeStore.setPreference("en");
    const markup = renderStepModel(model);
    assert.match(
      markup,
      /A positive integer, up to 256,000\. Leave empty to use the model default\./,
    );
  } finally {
    localeStore.setPreference(previousLocale);
  }
});
