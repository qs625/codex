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
const state = { ...tabs[0], revision: 1, activeTabId: "raw", tabs };
const calls: string[] = [];
const result = async () => state;
const api = {
  browserGoBack: result, browserGoForward: result, captureBrowserView: result,
  closeBrowserTab: result,
  createBrowserTab: async () => { calls.push("create"); throw new Error(""); },
  hideBrowserView: result, navigateBrowserView: result, openLink: result,
  reloadBrowserView: result, selectBrowserTab: result,
  setBrowserViewBounds: result, showBrowserView: result, stopBrowserView: result,
  subscribeBrowserState: (listener: (value: typeof state) => void) => {
    queueMicrotask(() => listener(state));
    return () => {};
  },
  subscribeBrowserAnnotation: () => () => {},
};
window.codexDesktop = api as unknown as Window["codexDesktop"];
declare global {
  interface Window {
    browserI18nHarness: {
      setLocale: (locale: "en" | "zh-CN") => void;
      calls: () => string[];
    };
  }
}
window.browserI18nHarness = {
  setLocale: (locale) => { localeStore.setPreference(locale); },
  calls: () => [...calls],
};
localeStore.setPreference("en");
createRoot(document.getElementById("root")!).render(
  <BrowserPanel nativeOverlayActive={false} resizing={false} navigationRequest={null} />,
);
