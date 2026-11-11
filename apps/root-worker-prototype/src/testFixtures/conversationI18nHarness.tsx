import React from "react";
import { createRoot } from "react-dom/client";
import { ContextRow } from "../components/Conversation";
import { useVoiceRealtimeController } from "../components/useVoiceRealtimeController";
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
let microphoneRequests = 0;
let deviceRequests = 0;
let goalRequests = 0;
Object.defineProperty(navigator, "mediaDevices", { configurable: true, value: {
  getUserMedia: async () => { deviceRequests++; throw new Error("Unexpected microphone request"); },
} });
Object.assign(window, {
  RTCPeerConnection: class { constructor() { throw new Error("Unexpected audio transport"); } },
  codexDesktop: {
    getThreadGoal: async () => { goalRequests++; return { goal: null }; },
    requestMicrophoneAccess: async () => {
      microphoneRequests++;
      return { granted: false, status: "denied" };
    },
  },
});
declare global {
  interface Window {
    conversationI18nHarness: {
      setLocale: (locale: "en" | "zh-CN") => void;
      audioCalls: () => { microphoneRequests: number; deviceRequests: number };
      goalCalls: () => number;
    };
  }
}
window.conversationI18nHarness = {
  setLocale: (locale) => { localeStore.setPreference(locale); },
  audioCalls: () => ({ microphoneRequests, deviceRequests }),
  goalCalls: () => goalRequests,
};
function Harness() {
  const goal = useThreadGoalController({
    selectedThreadId: "raw-thread", clearGlobalError: () => {},
    captureComposerDraftCleanup: () => () => { throw new Error("Invalid goal must preserve draft"); },
  });
  const voice = useVoiceRealtimeController({
    selectedThreadId: "raw-thread", draft: "RAW transcript draft",
    formatError: (error) => error instanceof Error ? error.message : String(error),
    onStart: () => {}, onApplyDraftText: () => { throw new Error("Unexpected transcript edit"); },
  });
  return <>
    <ContextRow entry={context} isSelected={false} />
    <button onClick={() => void voice.toggle()}>Stub voice</button>
    <output data-testid="voice-status">{voice.status}</output>
    <output data-testid="voice-message">{voice.message}</output>
    <button onClick={() => {
      const command = parseGoalComposerCommand({ text: "/goal", skills: [], images: [] });
      if (command) void goal.runCommand(command);
    }}>Empty goal</button>
    <output data-testid="goal-error">{goal.error}</output>
  </>;
}
localeStore.setPreference("en");
createRoot(document.getElementById("root")!).render(<Harness />);
