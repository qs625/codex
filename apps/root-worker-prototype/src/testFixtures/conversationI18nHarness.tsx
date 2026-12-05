import React from "react";
import { createRoot } from "react-dom/client";
import { ContextRow } from "../components/Conversation";
import { useThreadGoalController } from "../components/useThreadGoalController";
import { parseGoalComposerCommand } from "../lib/composerDraft";
import { localeStore } from "../i18n";
import type { ConversationEntry } from "../types";
import "../styles.css";

const context: ConversationEntry = {
  id: "raw-context-id", kind: "context", role: "system", author: "", text: "",
  timestamp: "12:34", attachments: [],
  injectedContext: { title: "Raw context title", preview: "原始 preview",
    sections: [{ label: "", text: "RAW section body" }] },
};
let goalRequests = 0;
Object.assign(window, {
  codexDesktop: {
    getThreadGoal: async () => { goalRequests++; return { goal: null }; },
  },
});
declare global {
  interface Window {
    conversationI18nHarness: {
      setLocale: (locale: "en" | "zh-CN") => void;
      goalCalls: () => number;
    };
  }
}
window.conversationI18nHarness = {
  setLocale: (locale) => { localeStore.setPreference(locale); },
  goalCalls: () => goalRequests,
};
function Harness() {
  const goal = useThreadGoalController({
    selectedThreadId: "raw-thread", clearGlobalError: () => {},
    captureComposerDraftCleanup: () => () => { throw new Error("Invalid goal must preserve draft"); },
  });
  return <>
    <ContextRow entry={context} isSelected={false} />
    <button onClick={() => {
      const command = parseGoalComposerCommand({ text: "/goal", skills: [], images: [] });
      if (command) void goal.runCommand(command);
    }}>Empty goal</button>
    <output data-testid="goal-error">{goal.error}</output>
  </>;
}
localeStore.setPreference("en");
createRoot(document.getElementById("root")!).render(<Harness />);
