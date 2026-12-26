// Web client entry point.
//
// Reuses the exact same React tree as the Electron renderer (`App`), with the
// browser bridge installed on `window.codexDesktop`. The web build
// (`vite build --mode web`) defines `__MORPHEUS_WEB__ = true`, which switches
// the shell to cloud-only mode (local tabs/entries hidden).

import React from "react";
import ReactDOM from "react-dom/client";
import "@xterm/xterm/css/xterm.css";
import App from "./App";
import { LocaleProvider } from "./i18n/react";
import {
  AppErrorBoundary,
  installRootMountErrorFallback,
} from "./components/AppErrorBoundary";
import { createWebBridge } from "./lib/webBridge";
import "./theme.css";
import "./styles.css";
import "./ui-primitives.css";
import "./components/ThreadAnalysis.css";
import "./lib/themePreference";

const { bridge } = createWebBridge();
(window as unknown as { codexDesktop: unknown }).codexDesktop = bridge;

const rootElement = document.getElementById("root");

if (!rootElement) {
  const error = new Error("The renderer root element is missing.");
  console.error("Morpheus web client failed to mount", error);
  installRootMountErrorFallback(document, error);
} else {
  try {
    ReactDOM.createRoot(rootElement).render(
      <React.StrictMode>
        <AppErrorBoundary>
          <LocaleProvider>
            <App />
          </LocaleProvider>
        </AppErrorBoundary>
      </React.StrictMode>,
    );
  } catch (error) {
    const mountError = error instanceof Error ? error : new Error(String(error));
    console.error("Morpheus web client failed to mount", mountError);
    installRootMountErrorFallback(document, mountError);
  }
}
