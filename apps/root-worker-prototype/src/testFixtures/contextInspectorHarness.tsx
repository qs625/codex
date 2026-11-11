import React, { useRef, useState } from "react";
import { createRoot } from "react-dom/client";

import { ContextInspectorPanel } from "../components/RightPanel";
import type { InitContextStructured, ThreadItem } from "../types";
import "../styles.css";
import { localeStore } from "../i18n";

type ContextItem = Extract<ThreadItem, { type: "injectedContext" }>;

declare global {
  interface Window {
    contextInspectorHarness: {
      setItemId: (itemId: string) => void;
      setWidth: (width: number) => void;
      setLocale: (locale: "en" | "zh-CN") => void;
      snapshot: () => {
        itemId: string;
        selectedSectionIndex: number | null;
        rememberedScroll: number;
      };
    };
  }
}

function makeItem(itemId: string): ContextItem {
  return {
    type: "injectedContext",
    id: itemId,
    kind: "initialization",
    injectionReason: "initialization",
    title: "Ignored title",
    preview: "Interactive fixture",
    sections: [
      { id: "permissions", label: "Permissions", text: "exact permissions", structured: {
        type: "permissions", approvalPolicy: "never", approvalsReviewer: null,
        sandboxPolicy: "danger-full-access", writableRoots: [], networkAccess: true,
        execPermissionApprovals: false, requestPermissionsTool: true,
      } },
      { id: "apps", label: "Apps", text: "exact apps", structured: { type: "apps", available: false } },
      {
        id: "skills",
        label: "Skills",
        text: "exact skills",
        structured: {
          type: "skills",
          skills: [
            {
              name: "imagegen",
              description: "Create images",
              path: "/skills/imagegen/SKILL.md",
              scope: "system",
              pluginId: null,
            },
          ],
          rootAliases: ["r3"],
          totalCount: 1,
          omittedCount: 0,
          truncatedDescriptionChars: 0,
          truncatedDescriptionCount: 0,
        },
      },
      { id: "workflows", label: "Workflows", text: "exact workflows", structured: {
        type: "workflows", workflows: [{ id: "feature-dev", name: "Feature Development", description: "Ship a feature", source: "project", whenToUse: ["Develop features"] }], omittedCount: 2,
      } },
      { id: "agents", label: "Agents", text: "exact agents", structured: {
        type: "agents", agents: [{ name: "reviewer", description: "Independent review", source: null }], omittedCount: 1,
      } },
      { id: "plugins", label: "Plugins", text: "exact plugins", structured: {
        type: "plugins", plugins: [{ displayName: "GitHub", description: "Repository access" }],
      } },
      { id: "role", label: "Agent Role", text: "Full captured role document", structured: {
        type: "agentRole", name: "owner", source: null,
      } },
      { id: "environment", label: "Environment", text: "exact environment", structured: {
        type: "environment", currentDate: null, timezone: "Asia/Shanghai",
        environments: [{ id: "dev", cwd: "/a/very/long/path/which/must/wrap/without/losing/any/of/the/captured/characters", shell: "zsh" }],
        network: { allowedDomains: [], deniedDomains: ["example.test"] },
      } },
      { id: "multi", label: "Multi-agent Context", text: "exact multi", structured: {
        type: "multiAgentContext", currentThreadPath: "/self/owner", directSubagentPaths: [],
      } },
      { id: "runtime", label: "Runtime Activity", text: "exact runtime", structured: {
        type: "runtimeActivity", runningCommands: [{ commandId: 7, label: "Build", callId: "call7", tty: false, notifyOn: "exit", latestOutputTail: "", outputTruncated: true }],
        activeSubscriptionCount: 0, pendingPollEventSourceCount: 0, pendingPollEventItemCount: 0,
      } },
      { id: "instructions", label: "Custom Instructions", text: "\uFEFF  exact\r\nmixed\rlines\n  " },
      { id: "future", label: "Future captured section", text: "", structured: { type: "future" } as unknown as InitContextStructured },
      {
        id: "tools",
        label: "Tools",
        text: "exact tools",
        structured: {
          type: "tools",
          tools: [
            {
              namespace: "functions",
              name: "followup_task",
              description: "Send a follow-up message to another agent.",
              auditJson: { provider_shape: "opaque" },
              inputSchema: {
                status: "complete",
                schema: {
                  type: "object",
                  required: ["target", "content"],
                  properties: {
                    target: {
                      type: "string",
                      description: "Canonical agent path.",
                    },
                    content: {
                      type: "array",
                      items: {
                        type: "object",
                        properties: {
                          type: { type: "string", enum: ["text", "image_ref"] },
                          text: { type: "string", default: "" },
                        },
                        additionalProperties: false,
                      },
                    },
                  },
                  oneOf: [
                    { required: ["target"] },
                    { required: ["content"] },
                  ],
                },
                captured_bytes: 17,
              },
            },
            ...Array.from({ length: 20 }, (_, index) => ({
              namespace: "functions",
              name: `long_captured_tool_name_${index}_that_remains_readable_at_narrow_width`,
              description: "A captured tool description, not a live registry entry.",
              auditJson: { index },
              inputSchema: { status: "unavailable" as const },
            })),
          ],
        },
      },
    ],
  };
}

function Harness() {
  const [itemId, setItemId] = useState("context-1");
  const [selectedSectionIndex, setSelectedSectionIndex] = useState<
    number | null
  >(null);
  const [width, setWidth] = useState(440);
  const [visible, setVisible] = useState(true);
  const scrollMemory = useRef(new Map<string, number>());
  window.contextInspectorHarness = {
    setItemId,
    setWidth,
    setLocale: (locale) => localeStore.setPreference(locale),
    snapshot: () => ({ itemId, selectedSectionIndex, rememberedScroll: scrollMemory.current.get("fixture-thread") ?? 0 }),
  };
  return (
    <main
      style={{
        width: `min(${width}px, 100vw)`,
        height: 650,
        boxSizing: "border-box",
        display: "flex",
        flexDirection: "column",
      }}
    >
      <style>{`body{margin:0;min-width:0}main>.context-inspector-view{min-height:0;width:100%;flex:1}.context-inspector-panel{min-height:0}`}</style>
      <output data-testid="current-item-id">{itemId}</output>
      <button type="button" onClick={() => setVisible(value => !value)}>Toggle route</button>
      {visible ? <ContextInspectorPanel
        threadId="fixture-thread"
        scrollMemory={scrollMemory.current}
        requestedItemId={itemId}
        item={makeItem(itemId)}
        selectedSectionIndex={selectedSectionIndex}
        onSelectSection={setSelectedSectionIndex}
      /> : null}
    </main>
  );
}

createRoot(document.getElementById("root")!).render(<Harness />);
