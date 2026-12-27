import test from "node:test";
import assert from "node:assert/strict";
// readFileSync here loads a JSON *fixture* (Rust-serialized compact usage), not
// source text: no source-text assertions remain in this file.
import { readFileSync } from "node:fs";

import {
  buildComposerContextUsage,
  buildContextUsageAnalysis,
  contextCategoryColor,
} from "./contextUsage";
import type { Thread } from "../types";

function makeThread(
  items: Thread["turns"][number]["items"],
  skills: Thread["skills"] = [],
): Thread {
  return {
    id: "thread-1",
    sessionId: "session-1",
    forkedFromId: null,
    preview: "",
    ephemeral: false,
    modelProvider: "openai",
    model: "gpt-5",
    reasoningEffort: null,
    createdAt: 1,
    updatedAt: 1,
    lifecycleStatus: { type: "active" as const, activeFlags: [] },
    path: null,
    cwd: "/tmp",
    cliVersion: "test",
    source: "cli",
    threadSource: null,
    agentNickname: null,
    agentRole: null,
    gitInfo: null,
    name: null,
    skills,
    turns: [
      {
        id: "turn-1",
        items,
        itemsView: "full",
        status: "completed",
        error: null,
        startedAt: 1,
        completedAt: 1,
        durationMs: 0,
      },
    ],
  };
}

test("registered metadata distinguishes an unobserved legacy value from known empty", () => {
  const thread = makeThread([]);
  thread.contextUsage = {
    totalBytes: 100, budgetUsedPercent: null,
    categories: { compact: 0, skillsMetadata: 0, concreteSkills: 0,
      toolsMetadata: 60, toolCalls: 0, userMessages: 40, llmMessages: 0, reasoning: 0 },
    loadedSkills: { loadedCount: 0, totalCount: 0, skills: [] },
  };
  const unknown = buildComposerContextUsage(thread);
  assert.equal(unknown.toolsMetadataKnown, false);
  assert.equal(unknown.categories.some((category) => category.id === "toolsMetadata"), false);
  assert.equal(unknown.categories.reduce((sum, category) => sum + category.fraction, 0), 1);
  thread.contextUsage.toolsMetadataSource = "registeredTools";
  const known = buildComposerContextUsage(thread);
  assert.equal(known.toolsMetadataKnown, true);
  assert.equal(known.categories.find((category) => category.id === "toolsMetadata")?.fraction, 0.6);
  thread.contextUsage.categories.toolsMetadata = 0;
  thread.contextUsage.totalBytes = 40;
  const empty = buildComposerContextUsage(thread);
  assert.equal(empty.toolsMetadataKnown, true);
  assert.equal(empty.categories.some((category) => category.id === "toolsMetadata"), false);
});

test("context category colors share the --ctx token mapping and fallback", () => {
  assert.equal(contextCategoryColor("compact"), "var(--ctx-compact)");
  assert.equal(contextCategoryColor("reasoning"), "var(--ctx-reasoning)");
  assert.equal(contextCategoryColor("unknown"), "var(--ctx-other-tools)");

  const thread = makeThread([]);
  thread.contextUsage = {
    totalBytes: 2,
    budgetUsedPercent: null,
    categories: {
      compact: 1,
      skillsMetadata: 0,
      concreteSkills: 0,
      toolsMetadata: 0,
      toolCalls: 0,
      userMessages: 0,
      llmMessages: 0,
      reasoning: 1,
    },
    loadedSkills: { loadedCount: 0, totalCount: 0, skills: [] },
  };
  const composer = buildComposerContextUsage(thread);
  assert.deepEqual(
    composer.categories.map((category) => category.color),
    ["var(--ctx-compact)", "var(--ctx-reasoning)"],
  );
});

test("builds empty analysis when no thread is selected", () => {
  const analysis = buildContextUsageAnalysis(null, 9);

  assert.equal(analysis.hasBudgetData, false);
  assert.equal(analysis.budgetUsedPercent, 0);
  assert.equal(analysis.usedTokens, null);
  assert.equal(analysis.contextWindowTokens, null);
  assert.equal(analysis.loadedSkills, 0);
  assert.equal(analysis.totalSkills, 9);
  assert.deepEqual(analysis.loadedConcreteSkills, []);
  assert.equal(analysis.categories.length, 8);
  assert.equal(
    analysis.categories.find((category) => category.id === "compact")?.sharePercent,
    0,
  );
});

test("reasoning knownness is independent of zero and composition keeps window allocation", () => {
  const thread = makeThread([]);
  const breakdown = { totalTokens: 430423, inputTokens: 430423, cachedInputTokens: 0, outputTokens: 0, reasoningOutputTokens: 0 };
  thread.tokenUsage = { total: breakdown, last: breakdown, modelContextWindow: 500000 };
  thread.contextUsage = {
    totalBytes: 1384638,
    toolsMetadataSource: "registeredTools",
    budgetUsedPercent: null,
    categories: {
      compact: 5984, skillsMetadata: 69426, concreteSkills: 13624, toolsMetadata: 252358,
      toolCalls: 1017706, userMessages: 9153, llmMessages: 16387, reasoning: 0,
    },
    loadedSkills: { loadedCount: 0, totalCount: 0, skills: [] },
  };
  const unknown = buildContextUsageAnalysis(thread, 0);
  assert.equal(unknown.categories.find((row) => row.id === "reasoning")?.unknown, true);
  assert.equal(unknown.categories.find((row) => row.id === "toolsMetadata")?.sharePercent, 15.7);
  thread.contextUsage.reasoningBytesKnown = true;
  const zero = buildContextUsageAnalysis(thread, 0);
  assert.equal(zero.categories.find((row) => row.id === "reasoning")?.unknown, undefined);
  assert.equal(zero.categories.find((row) => row.id === "reasoning")?.sharePercent, 0);
  thread.contextUsage.categories.reasoning = 147636;
  thread.contextUsage.totalBytes += 147636;
  const visible = buildContextUsageAnalysis(thread, 0);
  assert.ok((visible.categories.find((row) => row.id === "reasoning")?.sharePercent ?? 0) > 0);
  thread.contextUsage.reasoningBytesKnown = false;
  assert.equal(buildContextUsageAnalysis(thread, 0).categories.find((row) => row.id === "reasoning")?.unknown, true);
});

test("existing thread without either context snapshot keeps reasoning unknown", () => {
  const thread = makeThread([]);
  delete thread.contextUsage;
  delete thread.threadUsage;
  const analysis = buildContextUsageAnalysis(thread, 0);
  assert.equal(analysis.categories.find((row) => row.id === "reasoning")?.unknown, true);
  assert.equal(analysis.categories.find((row) => row.id === "reasoning")?.sharePercent, 0);
});

test("composer context geometry uses unrounded history mix within last/window fill", () => {
  const thread = makeThread([]);
  const breakdown = { totalTokens: 220800, inputTokens: 1, cachedInputTokens: 0, outputTokens: 0, reasoningOutputTokens: 0 };
  thread.tokenUsage = { total: { ...breakdown, totalTokens: 999999 }, last: breakdown, modelContextWindow: 500000 };
  thread.contextUsage = {
    toolsMetadataSource: "registeredTools",
    totalBytes: 3,
    budgetUsedPercent: 99,
    categories: {
      compact: 0, skillsMetadata: 1, concreteSkills: 1, toolsMetadata: 1,
      toolCalls: 0, userMessages: 0, llmMessages: 0, reasoning: 0,
    },
    loadedSkills: { loadedCount: 0, totalCount: 0, skills: [] },
  };
  const result = buildComposerContextUsage(thread);
  assert.equal(result.percent, 44.16);
  assert.equal(result.fillPercent, 44.16);
  assert.deepEqual(result.categories.map((category) => category.fraction), [1 / 3, 1 / 3, 1 / 3]);
  assert.ok(Math.abs(result.categories.reduce((sum, category) => sum + category.fraction * result.fillPercent, 0) - result.fillPercent) < 1e-10);
  thread.cacheUsage = { epochId: "unrelated", reportedRequests: "1", endedRequests: "1", result: {
    status: "known", inputTokens: "1", cachedInputTokens: "1",
  } };
  assert.deepEqual(buildComposerContextUsage(thread), result, "cache totals do not affect context");
  delete thread.contextUsage;
  const unknownMix = buildComposerContextUsage(thread);
  assert.equal(unknownMix.fillPercent, 44.16);
  assert.equal(unknownMix.categories.length, 0);
  delete thread.tokenUsage;
  assert.equal(buildComposerContextUsage(thread, 500000).percent, null, "window alone cannot invent zero usage");
});

test("builds compact context usage analysis with loaded skill ratios", () => {
  const thread = makeThread(
    [
      {
        type: "userMessage",
        id: "user-1",
        content: [
          {
            type: "text",
            text: "Investigate tool selection and wire the new analysis panel.",
          },
          {
            type: "skill",
            name: "openai-docs",
            path: "/skills/openai-docs/SKILL.md",
          },
          {
            type: "skill",
            name: "openai-docs",
            path: "/skills/openai-docs/SKILL.md",
          },
        ],
      },
      {
        type: "agentMessage",
        id: "agent-1",
        text: "I reviewed the panel and will refactor the right rail content next.",
        phase: null,
        memoryCitation: null,
      },
      {
        type: "reasoning",
        id: "reasoning-1",
        summary: [
          "Need a compact budget section and a horizontal category ratio.",
        ],
        content: [],
      },
      {
        type: "builtinToolCall",
        id: "tool-1",
        tool: "view_image",
        arguments: { path: "/tmp/mock.png" },
        status: "completed",
        output: { ok: true },
      },
    ],
    [
      {
        name: "openai-docs",
        path: "/skills/openai-docs/SKILL.md",
        kind: "explicit",
      },
      {
        name: "skill-creator",
        path: "/skills/skill-creator/SKILL.md",
        kind: "implicit",
      },
    ],
  );

  const analysis = buildContextUsageAnalysis(thread, 12);

  assert.equal(analysis.loadedSkills, 2);
  assert.equal(analysis.totalSkills, 12);
  assert.equal(analysis.hasBudgetData, false);
  assert.equal(analysis.categories.length, 8);
  assert.equal(analysis.loadedConcreteSkills[0]?.name, "openai-docs");
  assert.equal(analysis.loadedConcreteSkills[0]?.loadCount, 2);
  assert.equal(analysis.loadedConcreteSkills[1]?.name, "skill-creator");
  assert.equal(analysis.loadedConcreteSkills[1]?.loadCount, 1);
  assert.equal(analysis.budgetUsedPercent, 0);
  assert.ok(
    analysis.categories.some(
      (category) => category.id === "toolCalls" && category.sharePercent === 0,
    ),
  );
});

test("uses threadUsage snapshot before legacy token and context usage fields", () => {
  const thread = makeThread([
    {
      type: "userMessage",
      id: "user-1",
      content: [{ type: "text", text: "Use current thread usage snapshot." }],
    },
  ]);
  thread.tokenUsage = {
    total: {
      totalTokens: 99_000,
      inputTokens: 80_000,
      cachedInputTokens: 0,
      outputTokens: 19_000,
      reasoningOutputTokens: 0,
    },
    last: {
      totalTokens: 99_000,
      inputTokens: 80_000,
      cachedInputTokens: 0,
      outputTokens: 19_000,
      reasoningOutputTokens: 0,
    },
    modelContextWindow: 100_000,
  };
  thread.contextUsage = {
    totalBytes: 100,
    budgetUsedPercent: null,
    categories: {
      compact: 100,
      skillsMetadata: 0,
      concreteSkills: 0,
      toolsMetadata: 0,
      toolCalls: 0,
      userMessages: 0,
      llmMessages: 0,
      reasoning: 0,
    },
    loadedSkills: {
      loadedCount: 0,
      totalCount: 1,
      skills: [],
    },
  };
  thread.threadUsage = {
    tokenUsage: {
      total: {
        totalTokens: 10_000,
        inputTokens: 8_000,
        cachedInputTokens: 0,
        outputTokens: 2_000,
        reasoningOutputTokens: 0,
      },
      last: {
        totalTokens: 5_000,
        inputTokens: 4_000,
        cachedInputTokens: 0,
        outputTokens: 1_000,
        reasoningOutputTokens: 0,
      },
      modelContextWindow: 50_000,
    },
    contextUsage: {
      totalBytes: 200,
      budgetUsedPercent: null,
      categories: {
        compact: 0,
        skillsMetadata: 0,
        concreteSkills: 0,
        toolsMetadata: 0,
        toolCalls: 0,
        userMessages: 200,
        llmMessages: 0,
        reasoning: 0,
      },
      loadedSkills: {
        loadedCount: 0,
        totalCount: 2,
        skills: [],
      },
    },
  };

  const analysis = buildContextUsageAnalysis(thread, 2);

  assert.equal(analysis.budgetUsedPercent, 10);
  assert.equal(analysis.usedTokens, 5_000);
  assert.equal(analysis.contextWindowTokens, 50_000);
  assert.equal(analysis.totalSkills, 2);
  assert.equal(
    analysis.categories.find((category) => category.id === "userMessages")
      ?.sharePercent,
    10,
  );
  assert.equal(
    analysis.categories.find((category) => category.id === "compact")?.sharePercent,
    0,
  );
});

test("uses last token usage for budget percent and context usage ratios for token distribution", () => {
  const thread = makeThread(
    [
      {
        type: "userMessage",
        id: "user-1",
        content: [
          {
            type: "text",
            text: "Load the openai-docs skill and inspect the current thread context usage.",
          },
        ],
      },
      {
        type: "agentMessage",
        id: "agent-1",
        text: "Skill loaded. I am checking the panel state now.",
        phase: null,
        memoryCitation: null,
      },
    ],
    [
      {
        name: "openai-docs",
        path: "/skills/openai-docs/SKILL.md",
        kind: "explicit",
      },
    ],
  );

  thread.contextUsage = {
    toolsMetadataSource: "registeredTools",
    totalBytes: 128430,
    budgetUsedPercent: 64,
    categories: {
      compact: 0,
      skillsMetadata: 18210,
      concreteSkills: 22563,
      toolsMetadata: 10398,
      toolCalls: 19565,
      userMessages: 24145,
      llmMessages: 25484,
      reasoning: 7865,
    },
    loadedSkills: {
      loadedCount: 0,
      totalCount: 12,
      skills: [],
    },
    toolBreakdown: {
      applyPatch: { input: 1200, output: 300 },
      fileOperations: { input: 600, output: 400 },
      commands: { input: 500, output: 1500 },
      interAgent: { input: 250, output: 250 },
      searchMedia: { input: 0, output: 0 },
      otherTools: { input: 0, output: 0 },
    },
  };
  thread.tokenUsage = {
    total: {
      totalTokens: 100000,
      inputTokens: 76000,
      cachedInputTokens: 12000,
      outputTokens: 24000,
      reasoningOutputTokens: 8000,
    },
    last: {
      totalTokens: 18000,
      inputTokens: 13000,
      cachedInputTokens: 2000,
      outputTokens: 5000,
      reasoningOutputTokens: 1500,
    },
    modelContextWindow: 200000,
  };

  const analysis = buildContextUsageAnalysis(thread, 12);

  assert.equal(analysis.hasBudgetData, true);
  assert.equal(analysis.budgetUsedPercent, 9);
  assert.equal(analysis.usedTokens, 18000);
  assert.equal(analysis.contextWindowTokens, 200000);
  assert.equal(analysis.loadedSkills, 0);
  assert.equal(analysis.loadedConcreteSkills.length, 0);
  assert.equal(
    analysis.categories.find((row) => row.id === "llmMessages")?.sharePercent,
    1.8,
  );
  assert.equal(
    analysis.categories.find((row) => row.id === "toolCalls"),
    undefined,
  );
  assert.deepEqual(
    analysis.categories
      .filter((row) =>
        [
          "fileWrites",
          "fileReads",
          "commands",
          "interAgent",
          "searchMedia",
          "otherTools",
        ].includes(row.id),
      )
      .map((row) => row.id),
    [
      "fileWrites",
      "fileReads",
      "commands",
      "interAgent",
      "searchMedia",
      "otherTools",
    ],
  );
  assert.equal(
    analysis.categories.find((row) => row.id === "fileWrites")?.label,
    "File Writes",
  );
  assert.equal(
    analysis.categories.find((row) => row.id === "fileReads")?.label,
    "File Reads",
  );
  assert.equal(
    analysis.categories.find((row) => row.id === "commands")?.sharePercent,
    0.5,
  );
  assert.equal(
    analysis.categories.find((row) => row.id === "interAgent")?.sharePercent,
    0.1,
  );
  assert.equal(
    analysis.categories.find((row) => row.id === "searchMedia")?.sharePercent,
    0,
  );
  assert.equal(
    analysis.categories.find((row) => row.id === "otherTools")?.sharePercent,
    0,
  );
});

test("six tool buckets retain uneven small-total rounding and final-bucket remainder", () => {
  const thread = makeThread([]);
  thread.contextUsage = {
    totalBytes: 11, budgetUsedPercent: null,
    categories: {
      compact: 0, skillsMetadata: 0, concreteSkills: 0, toolsMetadata: 0,
      toolCalls: 11, userMessages: 0, llmMessages: 0, reasoning: 0,
    },
    loadedSkills: { loadedCount: 0, totalCount: 0, skills: [] },
    toolBreakdown: {
      applyPatch: { input: 1, output: 0 }, fileOperations: { input: 1, output: 1 },
      commands: { input: 0, output: 3 }, interAgent: { input: 2, output: 2 },
      searchMedia: { input: 5, output: 0 }, otherTools: { input: 3, output: 3 },
    },
  };
  const result = buildComposerContextUsage(thread);
  assert.deepEqual(result.categories.map(({ id, fraction }) => [id, fraction]), [
    ["fileWrites", 1 / 11], ["fileReads", 1 / 11], ["commands", 2 / 11],
    ["interAgent", 2 / 11], ["searchMedia", 3 / 11], ["otherTools", 2 / 11],
  ]);
  assert.equal(result.percent, null);
});

test("backend explicit empty loaded skills overrides stale thread skill state", () => {
  const thread = makeThread(
    [
      {
        type: "userMessage",
        id: "user-1",
        content: [
          {
            type: "skill",
            name: "old-skill",
            path: "/skills/old-skill/SKILL.md",
          },
        ],
      },
      {
        type: "injectedContext",
        id: "ctx-1",
        title: "old-skill",
        preview: "Old skill preview",
        sections: [
          {
            label: "Skill: old-skill",
            text: "Old concrete skill body",
          },
        ],
      },
      {
        type: "contextCompaction",
        id: "compact-1",
      },
    ],
    [
      {
        name: "old-skill",
        path: "/skills/old-skill/SKILL.md",
        kind: "explicit",
      },
    ],
  );
  thread.contextUsage = {
    totalBytes: 100,
    budgetUsedPercent: null,
    categories: {
      compact: 100,
      skillsMetadata: 0,
      concreteSkills: 0,
      toolsMetadata: 0,
      toolCalls: 0,
      userMessages: 0,
      llmMessages: 0,
      reasoning: 0,
    },
    loadedSkills: {
      loadedCount: 0,
      totalCount: 8,
      skills: [],
    },
  };

  const analysis = buildContextUsageAnalysis(thread, 8);

  assert.equal(analysis.loadedSkills, 0);
  assert.equal(analysis.totalSkills, 8);
  assert.deepEqual(analysis.loadedConcreteSkills, []);
});

test("skill load inference only counts skills after latest compact", () => {
  const thread = makeThread([]);
  thread.turns = [
    {
      id: "turn-1",
      items: [
        {
          type: "userMessage",
          id: "user-1",
          content: [
            {
              type: "skill",
              name: "old-skill",
              path: "/skills/old-skill/SKILL.md",
            },
          ],
        },
        {
          type: "contextCompaction",
          id: "compact-1",
        },
        {
          type: "userMessage",
          id: "user-2",
          content: [
            {
              type: "skill",
              name: "new-skill",
              path: "/skills/new-skill/SKILL.md",
            },
          ],
        },
      ],
      itemsView: "full",
      status: "completed",
      error: null,
      startedAt: 1,
      completedAt: 2,
      durationMs: 1_000,
    },
  ];
  thread.skills = [
    {
      name: "old-skill",
      path: "/skills/old-skill/SKILL.md",
      kind: "explicit",
    },
  ];

  const analysis = buildContextUsageAnalysis(thread, 8);

  assert.equal(analysis.loadedSkills, 1);
  assert.deepEqual(
    analysis.loadedConcreteSkills.map((skill) => skill.name),
    ["new-skill"],
  );
});

test("keeps tool I/O fallback when backend context usage has no breakdown data", () => {
  const thread = makeThread([
    {
      type: "builtinToolCall",
      id: "tool-1",
      tool: "apply_patch",
      arguments: { patch: "*** Begin Patch" },
      status: "completed",
      output: { ok: true },
    },
  ]);
  thread.contextUsage = {
    totalBytes: 10,
    budgetUsedPercent: null,
    categories: {
      compact: 0,
      skillsMetadata: 0,
      concreteSkills: 0,
      toolsMetadata: 0,
      toolCalls: 10,
      userMessages: 0,
      llmMessages: 0,
      reasoning: 0,
    },
    loadedSkills: {
      loadedCount: 0,
      totalCount: 0,
      skills: [],
    },
  };

  const analysis = buildContextUsageAnalysis(thread, 0);

  assert.equal(
    analysis.categories.find((row) => row.id === "toolCalls")?.label,
    "Tool Inputs & Results",
  );
  assert.equal(
    analysis.categories.find((row) => row.id === "toolCalls")?.sharePercent,
    100,
  );
  assert.equal(
    analysis.categories.find((row) => row.id === "commands"),
    undefined,
  );
});

test("does not synthesize tool buckets when top-level tool usage is zero", () => {
  const thread = makeThread([]);
  thread.contextUsage = {
    toolsMetadataSource: "registeredTools",
    totalBytes: 100,
    budgetUsedPercent: null,
    categories: {
      compact: 0,
      skillsMetadata: 0,
      concreteSkills: 0,
      toolsMetadata: 100,
      toolCalls: 0,
      userMessages: 0,
      llmMessages: 0,
      reasoning: 0,
    },
    loadedSkills: {
      loadedCount: 0,
      totalCount: 0,
      skills: [],
    },
    toolBreakdown: {
      applyPatch: { input: 100, output: 50 },
      fileOperations: { input: 25, output: 25 },
      commands: { input: 200, output: 100 },
      interAgent: { input: 0, output: 0 },
      searchMedia: { input: 0, output: 0 },
      otherTools: { input: 0, output: 0 },
    },
  };

  const analysis = buildContextUsageAnalysis(thread, 0);

  assert.equal(
    analysis.categories.find((row) => row.id === "toolCalls")?.sharePercent,
    0,
  );
  assert.equal(
    analysis.categories.find((row) => row.id === "fileWrites"),
    undefined,
  );
  assert.equal(
    analysis.categories.find((row) => row.id === "commands"),
    undefined,
  );
});

test("keeps aggregate tool fallback when backend tool breakdown has no usage", () => {
  const thread = makeThread([]);
  thread.contextUsage = {
    totalBytes: 100,
    budgetUsedPercent: null,
    categories: {
      compact: 0,
      skillsMetadata: 0,
      concreteSkills: 0,
      toolsMetadata: 0,
      toolCalls: 100,
      userMessages: 0,
      llmMessages: 0,
      reasoning: 0,
    },
    loadedSkills: {
      loadedCount: 0,
      totalCount: 0,
      skills: [],
    },
    toolBreakdown: {
      applyPatch: { input: 0, output: 0 },
      fileOperations: { input: 0, output: 0 },
      commands: { input: 0, output: 0 },
      interAgent: { input: 0, output: 0 },
      searchMedia: { input: 0, output: 0 },
      otherTools: { input: 0, output: 0 },
    },
  };

  const analysis = buildContextUsageAnalysis(thread, 0);

  assert.equal(
    analysis.categories.find((row) => row.id === "toolCalls")?.label,
    "Tool Inputs & Results",
  );
  assert.equal(
    analysis.categories.find((row) => row.id === "toolCalls")?.sharePercent,
    100,
  );
  assert.equal(
    analysis.categories.find((row) => row.id === "interAgent"),
    undefined,
  );
  assert.equal(
    analysis.categories.find((row) => row.id === "searchMedia"),
    undefined,
  );
  assert.equal(
    analysis.categories.find((row) => row.id === "otherTools"),
    undefined,
  );
});

test("server context window takes precedence over the picker fallback", () => {
  const thread = makeThread([]);
  thread.tokenUsage = {
    total: {
      totalTokens: 100000,
      inputTokens: 76000,
      cachedInputTokens: 12000,
      outputTokens: 24000,
      reasoningOutputTokens: 8000,
    },
    last: {
      totalTokens: 18000,
      inputTokens: 13000,
      cachedInputTokens: 2000,
      outputTokens: 5000,
      reasoningOutputTokens: 1500,
    },
    modelContextWindow: 200000,
  };

  const analysis = buildContextUsageAnalysis(
    thread,
    /*totalSkillMetadataCount*/ 0,
    100000,
  );

  assert.equal(analysis.hasBudgetData, true);
  assert.equal(analysis.budgetUsedPercent, 9);
  assert.equal(analysis.contextWindowTokens, 200000);
  thread.tokenUsage.modelContextWindow = null;
  const fallback = buildContextUsageAnalysis(thread, 0, 100000);
  assert.equal(fallback.budgetUsedPercent, 18);
  assert.equal(fallback.contextWindowTokens, 100000);
});

test("Rust-serialized compact observation drives percent, count and window together", () => {
  const thread = makeThread([]);
  thread.tokenUsage = {
    total: { totalTokens: 9000000, inputTokens: 0, cachedInputTokens: 0,
      outputTokens: 0, reasoningOutputTokens: 0 },
    last: { totalTokens: 241249, inputTokens: 240867, cachedInputTokens: 0,
      outputTokens: 382, reasoningOutputTokens: 0 },
    modelContextWindow: 500000,
  };
  thread.contextUsage = JSON.parse(readFileSync(
    new URL("../testFixtures/compactBudgetUsage.json", import.meta.url), "utf8",
  ));
  const analysis = buildContextUsageAnalysis(thread, 0, 872000);
  const composer = buildComposerContextUsage(thread, 872000);
  assert.equal(analysis.usedTokens, 242375);
  assert.equal(analysis.contextWindowTokens, 500000);
  assert.equal(analysis.budgetUsedPercent, 48);
  assert.equal(composer.usedTokens, analysis.usedTokens);
  assert.equal(composer.windowTokens, analysis.contextWindowTokens);
  assert.equal(composer.percent, analysis.budgetUsedPercent);
  assert.equal(thread.tokenUsage.last.totalTokens, 241249, "API billing remains untouched");
  for (const invalid of [0, -1, null, undefined, NaN, Infinity]) {
    thread.contextUsage!.budgetContextWindow = invalid;
    const fallback = buildComposerContextUsage(thread, 872000);
    assert.equal(fallback.usedTokens, 241249);
    assert.equal(fallback.windowTokens, 500000);
  }
  thread.contextUsage!.budgetContextWindow = 500000;
  thread.contextUsage!.budgetTokens = 0;
  thread.contextUsage!.budgetUsedPercent = 0;
  assert.equal(buildComposerContextUsage(thread).usedTokens, 0);
  assert.equal(buildComposerContextUsage(thread).percent, 0);
  thread.contextUsage!.budgetTokens = null;
  assert.equal(buildComposerContextUsage(thread).usedTokens, 241249);
});

test("compact trigger tokens pass through when positive and are filtered otherwise", () => {
  const thread = makeThread([]);
  thread.tokenUsage = {
    total: { totalTokens: 9000000, inputTokens: 0, cachedInputTokens: 0,
      outputTokens: 0, reasoningOutputTokens: 0 },
    last: { totalTokens: 241249, inputTokens: 240867, cachedInputTokens: 0,
      outputTokens: 382, reasoningOutputTokens: 0 },
    modelContextWindow: 500000,
  };
  thread.contextUsage = {
    ...JSON.parse(readFileSync(
      new URL("../testFixtures/compactBudgetUsage.json", import.meta.url), "utf8",
    )),
    compactTriggerTokens: 450000,
  };

  // A valid positive integer is surfaced by both projections.
  assert.equal(buildComposerContextUsage(thread, 872000).compactTriggerTokens, 450000);
  assert.equal(buildContextUsageAnalysis(thread, 0, 872000).compactTriggerTokens, 450000);

  // Anything that is not a positive safe integer is treated as absent.
  for (const invalid of [0, -1, null, undefined, NaN, Infinity, 1.5]) {
    thread.contextUsage!.compactTriggerTokens = invalid as number | null | undefined;
    assert.equal(
      buildComposerContextUsage(thread, 872000).compactTriggerTokens,
      null,
      `composer must drop invalid compact trigger ${String(invalid)}`,
    );
    assert.equal(
      buildContextUsageAnalysis(thread, 0, 872000).compactTriggerTokens,
      null,
      `analysis must drop invalid compact trigger ${String(invalid)}`,
    );
  }
});

test("compactMarkerPercent maps trigger over window and clamps to 0..100", () => {
  const thread = makeThread([]);
  thread.tokenUsage = {
    total: { totalTokens: 0, inputTokens: 0, cachedInputTokens: 0, outputTokens: 0, reasoningOutputTokens: 0 },
    last: { totalTokens: 0, inputTokens: 0, cachedInputTokens: 0, outputTokens: 0, reasoningOutputTokens: 0 },
    modelContextWindow: 500000,
  };
  thread.contextUsage = {
    ...JSON.parse(readFileSync(
      new URL("../testFixtures/compactBudgetUsage.json", import.meta.url), "utf8",
    )),
    compactTriggerTokens: 450000,
  };

  // 450000 / 500000 = 90%
  assert.equal(buildComposerContextUsage(thread).compactMarkerPercent, 90);
  // A trigger above the window clamps to 100, never overflows the bar.
  thread.contextUsage!.compactTriggerTokens = 600000;
  assert.equal(buildComposerContextUsage(thread).compactMarkerPercent, 100);
  // No threshold means no marker.
  thread.contextUsage!.compactTriggerTokens = null;
  assert.equal(buildComposerContextUsage(thread).compactMarkerPercent, null);
  // A non-positive/NaN window yields no marker (no divide-by-zero). Drop the
  // backend budget first, since its valid budgetContextWindow would otherwise
  // win over the token-usage window.
  thread.contextUsage!.compactTriggerTokens = 450000;
  const budgetless = thread.contextUsage as unknown as Record<string, unknown>;
  budgetless.budgetTokens = undefined;
  budgetless.budgetContextWindow = undefined;
  budgetless.budgetUsedPercent = undefined;
  for (const badWindow of [0, -1, NaN, Infinity]) {
    thread.tokenUsage!.modelContextWindow = badWindow;
    assert.equal(
      buildComposerContextUsage(thread, badWindow).compactMarkerPercent,
      null,
      `window ${String(badWindow)} must yield no marker`,
    );
  }
});

test("uses last token usage instead of cumulative token usage for budget percent", () => {
  const thread = makeThread([]);

  thread.contextUsage = {
    totalBytes: 128430,
    budgetUsedPercent: 91,
    categories: {
      compact: 0,
      skillsMetadata: 0,
      concreteSkills: 0,
      toolsMetadata: 0,
      toolCalls: 0,
      userMessages: 0,
      llmMessages: 0,
      reasoning: 0,
    },
    loadedSkills: {
      loadedCount: 0,
      totalCount: 0,
      skills: [],
    },
  };
  thread.tokenUsage = {
    total: {
      totalTokens: 25000,
      inputTokens: 16000,
      cachedInputTokens: 5000,
      outputTokens: 9000,
      reasoningOutputTokens: 2000,
    },
    last: {
      totalTokens: 4000,
      inputTokens: 2500,
      cachedInputTokens: 700,
      outputTokens: 1500,
      reasoningOutputTokens: 400,
    },
    modelContextWindow: 100000,
  };

  const analysis = buildContextUsageAnalysis(thread, 0);

  assert.equal(analysis.hasBudgetData, true);
  assert.equal(analysis.budgetUsedPercent, 4);
  assert.equal(analysis.usedTokens, 4000);
  assert.equal(analysis.contextWindowTokens, 100000);
});

test("historical skill facts retain early loads and reset at each compact", () => {
  const thread = makeThread([], [{ name: "seed", path: "/seed", kind: "explicit" }]);
  const template = thread.turns[0]!;
  thread.turns = Array.from({ length: 40 }, (_, index) => ({
    ...template, id: `turn-${index + 1}`, items: [],
  }));
  const skill = (id: string, path: string): Thread["turns"][number]["items"][number] => ({
    type: "userMessage", id, content: [{ type: "skill", name: path, path }],
  });
  thread.turns[0]!.items.push(skill("old", "/old"));
  thread.turns[1]!.items.push(skill("repeat", "/old"));
  let analysis = buildContextUsageAnalysis(thread, 0);
  assert.deepEqual(analysis.loadedConcreteSkills.map(({ path, loadCount }) => [path, loadCount]),
    [["/old", 2], ["/seed", 1]]);
  thread.turns[2]!.items.push({ type: "contextCompaction", id: "compact-1" }, skill("middle", "/middle"));
  thread.turns[3]!.items.push({ type: "contextCompaction", id: "compact-2" }, skill("early", "/kept"));
  thread.turns[39]!.items.push(skill("late", "/kept"));
  analysis = buildContextUsageAnalysis(thread, 0);
  assert.deepEqual(analysis.loadedConcreteSkills.map(({ path, loadCount }) => [path, loadCount]),
    [["/kept", 2]]);
});

test("malformed contextUsage without categories falls back instead of crashing", () => {
  const thread = makeThread([]);
  thread.tokenUsage = {
    total: {
      totalTokens: 900,
      inputTokens: 700,
      cachedInputTokens: 0,
      outputTokens: 200,
      reasoningOutputTokens: 0,
    },
    last: {
      totalTokens: 120,
      inputTokens: 90,
      cachedInputTokens: 0,
      outputTokens: 30,
      reasoningOutputTokens: 0,
    },
    modelContextWindow: 2000,
  };
  thread.contextUsage = {
    totalBytes: 0,
    budgetUsedPercent: 6,
    loadedSkills: { skills: [] },
  } as unknown as Thread["contextUsage"];

  const analysis = buildContextUsageAnalysis(thread, 0);
  assert.equal(analysis.hasBudgetData, true);
  assert.equal(analysis.budgetUsedPercent, 6);
  assert.equal(analysis.usedTokens, 120);
  assert.equal(analysis.contextWindowTokens, 2000);
  assert.equal(analysis.categories.length, 8);
  assert.equal(
    analysis.categories.find((category) => category.id === "reasoning")?.unknown,
    true,
  );

  const composer = buildComposerContextUsage(thread);
  assert.equal(composer.percent, 6);
  assert.equal(composer.fillPercent, 6);
  assert.equal(composer.usedTokens, 120);
  assert.equal(composer.windowTokens, 2000);
  assert.deepEqual(composer.categories, []);

  const noLoadedSkills = makeThread([]);
  noLoadedSkills.contextUsage = {
    totalBytes: 0,
    budgetUsedPercent: null,
    categories: {
      compact: 0,
      skillsMetadata: 0,
      concreteSkills: 0,
      toolsMetadata: 0,
      toolCalls: 10,
      userMessages: 0,
      llmMessages: 0,
      reasoning: 0,
    },
  } as unknown as Thread["contextUsage"];
  assert.doesNotThrow(() => buildContextUsageAnalysis(noLoadedSkills, 0));
  assert.doesNotThrow(() => buildComposerContextUsage(noLoadedSkills));
});

test("ACP context usage shape renders percent and empty category mix", () => {
  const thread = makeThread([]);
  thread.tokenUsage = {
    total: {
      totalTokens: 100,
      inputTokens: 100,
      cachedInputTokens: 0,
      outputTokens: 0,
      reasoningOutputTokens: 0,
    },
    last: {
      totalTokens: 100,
      inputTokens: 100,
      cachedInputTokens: 0,
      outputTokens: 0,
      reasoningOutputTokens: 0,
    },
    modelContextWindow: 2000,
  };
  thread.contextUsage = {
    totalBytes: 0,
    budgetUsedPercent: 5,
    categories: {
      compact: 0,
      skillsMetadata: 0,
      concreteSkills: 0,
      toolsMetadata: 0,
      toolCalls: 0,
      userMessages: 0,
      llmMessages: 0,
      reasoning: 0,
    },
    loadedSkills: { loadedCount: 0, totalCount: null, skills: [] },
  };

  const analysis = buildContextUsageAnalysis(thread, 0);
  assert.equal(analysis.hasBudgetData, true);
  assert.equal(analysis.budgetUsedPercent, 5);
  assert.equal(analysis.usedTokens, 100);
  assert.equal(analysis.contextWindowTokens, 2000);
  assert.equal(analysis.categories.length, 8);
  assert.equal(analysis.categories.every((category) => category.sharePercent === 0), true);

  const composer = buildComposerContextUsage(thread);
  assert.equal(composer.percent, 5);
  assert.equal(composer.fillPercent, 5);
  assert.equal(composer.usedTokens, 100);
  assert.equal(composer.windowTokens, 2000);
  assert.deepEqual(composer.categories, []);
});
