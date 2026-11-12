import React from "react";
import { createRoot } from "react-dom/client";
import { BrowserPanel } from "../components/BrowserPanel";
import { localeStore } from "../i18n";
import "../styles.css";

const tabs = [
  { id: "raw", title: "Original 网站 title", url: "https://example.com" },
  { id: "empty", title: null, url: null },
].map((tab) => ({
  ...tab, loading: false, canGoBack: false, canGoForward: false, error: null,
}));
let state = { ...tabs[0], revision: 1, activeTabId: "raw" as string | null, tabs };
const calls: string[] = [];
const listeners = new Set<(value: typeof state) => void>();
type AnnotationEvent = Parameters<Parameters<Window["codexDesktop"]["subscribeBrowserAnnotation"]>[0]>[0];
const annotationListeners = new Set<(event: AnnotationEvent) => void>();
let generation = 0;
let finishDevTools: (() => void) | null = null;
const result = async () => state;
const api = {
  browserGoBack: result, browserGoForward: result, captureBrowserView: result,
  closeBrowserTab: result,
  createBrowserTab: async () => { calls.push("create"); throw new Error(""); },
  hideBrowserView: result, navigateBrowserView: async ({ target }: { target: string }) => {
    calls.push(`navigate:${target}`); return state;
  }, openLink: result,
  reloadBrowserView: async () => { calls.push("reload"); return state; }, selectBrowserTab: result,
  openBrowserDevTools: async () => {
    calls.push("devtools");
    await new Promise<void>((resolve) => { finishDevTools = resolve; });
    return state;
  },
  setBrowserAnnotationMode: async ({ tabId, enabled }: { tabId: string; enabled: boolean }) => {
    calls.push(`annotate:${enabled}`);
    const nextGeneration = ++generation;
    if (enabled) queueMicrotask(() => {
      for (const listener of annotationListeners) listener({ tabId, event: { version: 1, type: "ready", generation: nextGeneration, url: "https://example.com" } });
    });
    return { tabId, enabled, generation: nextGeneration };
  },
  setBrowserAnnotationSelections: async () => ({}),
  setBrowserViewBounds: result, showBrowserView: result, stopBrowserView: result,
  subscribeBrowserState: (listener: (value: typeof state) => void) => {
    listeners.add(listener);
    queueMicrotask(() => listener(state));
    return () => { listeners.delete(listener); };
  },
  subscribeBrowserAnnotation: (listener: (event: AnnotationEvent) => void) => {
    annotationListeners.add(listener);
    return () => { annotationListeners.delete(listener); };
  },
};
window.codexDesktop = api as unknown as Window["codexDesktop"];
declare global {
  interface Window {
    browserI18nHarness: {
      setLocale: (locale: "en" | "zh-CN") => void;
      calls: () => string[];
      setLoading: (loading: boolean) => void;
      clearTabs: () => void;
      finishDevTools: () => void;
    };
  }
}
window.browserI18nHarness = {
  setLocale: (locale) => { localeStore.setPreference(locale); },
  calls: () => [...calls],
  setLoading: (loading) => {
    state = { ...state, revision: state.revision + 1, loading, tabs: state.tabs.map((tab) => ({ ...tab, loading })) };
    for (const listener of listeners) listener(state);
  },
  clearTabs: () => {
    state = { ...state, revision: state.revision + 1, activeTabId: null, tabs: [] };
    for (const listener of listeners) listener(state);
  },
  finishDevTools: () => { finishDevTools?.(); finishDevTools = null; },
};
localeStore.setPreference("en");
createRoot(document.getElementById("root")!).render(
  <BrowserPanel nativeOverlayActive={false} resizing={false} navigationRequest={null}
    variant={new URLSearchParams(location.search).has("workspace") ? "workspace" : "manager"}
    activeBrowserTabId="raw" />,
);
