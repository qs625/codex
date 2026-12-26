import React, { useEffect } from "react";
import ReactDOM from "react-dom/client";
import "@xterm/xterm/css/xterm.css";
import App from "./App";
import { LocaleProvider } from "./i18n/react";
import {
  AppErrorBoundary,
  installRootMountErrorFallback,
  rendererGenerationFromLocation,
} from "./components/AppErrorBoundary";
import "./theme.css";
import "./styles.css";
import "./ui-primitives.css";
import "./components/ThreadAnalysis.css";
import "./lib/themePreference";

const rootElement = document.getElementById("root");

function RendererHealthySignal() {
  useEffect(() => {
    const generation = rendererGenerationFromLocation();
    if (generation !== null) {
      void window.codexDesktop
        ?.reportRendererHealthy({ generation })
        .catch(() => {});
    }
  }, []);
  return null;
}

if (!rootElement) {
  const error = new Error("The renderer root element is missing.");
  console.error("Root Worker renderer failed to mount", error);
  installRootMountErrorFallback(document, error);
} else {
  try {
    ReactDOM.createRoot(rootElement).render(
      <React.StrictMode>
        <AppErrorBoundary>
          <LocaleProvider>
            <RendererHealthySignal />
            <App />
          </LocaleProvider>
        </AppErrorBoundary>
      </React.StrictMode>,
    );
  } catch (error) {
    const mountError =
      error instanceof Error ? error : new Error(String(error));
    console.error("Root Worker renderer failed to mount", mountError);
    installRootMountErrorFallback(document, mountError);
  }
}
