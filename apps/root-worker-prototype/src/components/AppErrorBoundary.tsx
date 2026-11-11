import React from "react";
import { useI18n } from "../i18n/react";
import { shellText } from "../i18n/catalogs/shell";

type AppErrorBoundaryProps = {
  children: React.ReactNode;
};

type AppErrorBoundaryState = {
  error: Error | null;
};

export const APP_ERROR_DIAGNOSTICS_STORAGE_KEY =
  "morpheus.rootWorker.rendererCrashDiagnostics";
export const APP_ERROR_DIAGNOSTICS_LIMIT = 5;
const MAX_DIAGNOSTIC_TEXT_LENGTH = 4000;

type AppErrorDiagnosticContext = {
  selectedThreadId?: string | null;
  rightPanelView?: string | null;
  activeWorkspaceTabId?: string | null;
  workspaceTabCount?: number;
  conversationCellCount?: number;
  conversationFirstCellKind?: string | null;
  conversationFirstCellId?: string | null;
  conversationLastCellKind?: string | null;
  conversationLastCellId?: string | null;
  isLoadingThread?: boolean;
};

type AppErrorDiagnosticRecord = {
  timestamp: string;
  message: string;
  stack: string | null;
  componentStack: string | null;
  location: string | null;
  context: AppErrorDiagnosticContext | null;
};

type AppErrorDiagnosticContextProvider = () => AppErrorDiagnosticContext | null;

let diagnosticContextProvider: AppErrorDiagnosticContextProvider | null = null;

export function registerAppErrorDiagnosticContextProvider(
  provider: AppErrorDiagnosticContextProvider | null,
) {
  diagnosticContextProvider = provider;
}

export function formatErrorBoundaryMessage(error: Error | null) {
  return error?.message?.trim() || "The renderer hit an unexpected error.";
}

export function rootMountErrorFallbackHtml(message: string) {
  const t = shellText();
  const escapedMessage = message
    .replaceAll("&", "&amp;")
    .replaceAll("<", "&lt;")
    .replaceAll(">", "&gt;")
    .replaceAll('"', "&quot;")
    .replaceAll("'", "&#39;");
  return `<main class="app-error-boundary" role="alert"><div class="app-error-boundary-panel"><p class="app-error-boundary-eyebrow">${t("rendererError")}</p><h1>${t("needsRefresh")}</h1><p>${escapedMessage}</p><button type="button" onclick="window.location.reload()">${t("reload")}</button></div></main>`;
}

export function installRootMountErrorFallback(
  documentRef: Pick<Document, "body">,
  error: Error,
) {
  persistAppErrorDiagnostic(error, null);
  reportRendererFatal(error);
  documentRef.body.innerHTML = rootMountErrorFallbackHtml(
    error.message?.trim() ? formatErrorBoundaryMessage(error) : shellText()("unexpectedError"),
  );
}

export function buildAppErrorDiagnosticRecord(
  error: Error,
  errorInfo: React.ErrorInfo | null,
  options: {
    now?: Date;
    location?: string | null;
    context?: AppErrorDiagnosticContext | null;
  } = {},
): AppErrorDiagnosticRecord {
  return {
    timestamp: (options.now ?? new Date()).toISOString(),
    message: truncateRequiredDiagnosticText(formatErrorBoundaryMessage(error)),
    stack: truncateDiagnosticText(error.stack ?? null),
    componentStack: truncateDiagnosticText(
      errorInfo?.componentStack?.trim() || null,
    ),
    location: truncateDiagnosticText(options.location ?? readLocationHref()),
    context: sanitizeDiagnosticContext(
      options.context ?? readDiagnosticContext(),
    ),
  };
}

export function persistAppErrorDiagnostic(
  error: Error,
  errorInfo: React.ErrorInfo | null,
  storage: Pick<Storage, "getItem" | "setItem"> | null = readLocalStorage(),
) {
  if (!storage) {
    return;
  }

  try {
    const previous = parseDiagnosticRecords(
      storage.getItem(APP_ERROR_DIAGNOSTICS_STORAGE_KEY),
    );
    const next = [
      buildAppErrorDiagnosticRecord(error, errorInfo),
      ...previous,
    ].slice(0, APP_ERROR_DIAGNOSTICS_LIMIT);
    storage.setItem(APP_ERROR_DIAGNOSTICS_STORAGE_KEY, JSON.stringify(next));
  } catch {
    // Diagnostics are best-effort evidence capture and must never crash recovery.
  }
}

export function AppErrorFallback({ error }: { error: Error | null }) {
  const { t } = useI18n("shell");
  return (
    <main className="app-error-boundary" role="alert">
      <div className="app-error-boundary-panel">
        <p className="app-error-boundary-eyebrow">{t("rendererError")}</p>
        <h1>{t("needsRefresh")}</h1>
        <p>{error?.message?.trim() ? formatErrorBoundaryMessage(error) : t("unexpectedError")}</p>
        <button type="button" onClick={() => window.location.reload()}>
          {t("reload")}
        </button>
      </div>
    </main>
  );
}

export class AppErrorBoundary extends React.Component<
  AppErrorBoundaryProps,
  AppErrorBoundaryState
> {
  state: AppErrorBoundaryState = {
    error: null,
  };

  static getDerivedStateFromError(error: Error): AppErrorBoundaryState {
    return { error };
  }

  componentDidCatch(error: Error, errorInfo: React.ErrorInfo) {
    persistAppErrorDiagnostic(error, errorInfo);
    reportRendererFatal(error);
    console.error("Root Worker renderer crashed", error, errorInfo);
  }

  render() {
    if (this.state.error) {
      return <AppErrorFallback error={this.state.error} />;
    }

    return this.props.children;
  }
}

export function rendererGenerationFromLocation(
  search?: string,
) {
  const resolvedSearch =
    search ??
    (typeof window === "undefined" ? "" : window.location.search);
  const generation = Number(
    new URLSearchParams(resolvedSearch).get("rendererGeneration"),
  );
  return Number.isSafeInteger(generation) && generation > 0 ? generation : null;
}

export function reportRendererFatal(error: Error) {
  if (typeof window === "undefined") {
    return;
  }
  const generation = rendererGenerationFromLocation();
  if (generation === null) {
    return;
  }
  void window.codexDesktop
    ?.reportRendererFatal({
      generation,
      reason: formatErrorBoundaryMessage(error),
    })
    .catch(() => {});
}

function truncateDiagnosticText(value: string | null) {
  if (!value) {
    return null;
  }
  return truncateRequiredDiagnosticText(value);
}

function truncateRequiredDiagnosticText(value: string) {
  return value.length > MAX_DIAGNOSTIC_TEXT_LENGTH
    ? `${value.slice(0, MAX_DIAGNOSTIC_TEXT_LENGTH)}...`
    : value;
}

function parseDiagnosticRecords(value: string | null) {
  if (!value) {
    return [];
  }
  try {
    const parsed = JSON.parse(value);
    return Array.isArray(parsed)
      ? parsed
          .filter(isAppErrorDiagnosticRecord)
          .slice(0, APP_ERROR_DIAGNOSTICS_LIMIT)
      : [];
  } catch {
    return [];
  }
}

function isAppErrorDiagnosticRecord(
  value: unknown,
): value is AppErrorDiagnosticRecord {
  if (!value || typeof value !== "object") {
    return false;
  }
  const record = value as Partial<AppErrorDiagnosticRecord>;
  return (
    typeof record.timestamp === "string" && typeof record.message === "string"
  );
}

function sanitizeDiagnosticContext(
  context: AppErrorDiagnosticContext | null,
): AppErrorDiagnosticContext | null {
  if (!context) {
    return null;
  }
  return {
    selectedThreadId: truncateDiagnosticText(context.selectedThreadId ?? null),
    rightPanelView: truncateDiagnosticText(context.rightPanelView ?? null),
    activeWorkspaceTabId: truncateDiagnosticText(
      context.activeWorkspaceTabId ?? null,
    ),
    workspaceTabCount: finiteNumberOrUndefined(context.workspaceTabCount),
    conversationCellCount: finiteNumberOrUndefined(
      context.conversationCellCount,
    ),
    conversationFirstCellKind: truncateDiagnosticText(
      context.conversationFirstCellKind ?? null,
    ),
    conversationFirstCellId: truncateDiagnosticText(
      context.conversationFirstCellId ?? null,
    ),
    conversationLastCellKind: truncateDiagnosticText(
      context.conversationLastCellKind ?? null,
    ),
    conversationLastCellId: truncateDiagnosticText(
      context.conversationLastCellId ?? null,
    ),
    isLoadingThread:
      typeof context.isLoadingThread === "boolean"
        ? context.isLoadingThread
        : undefined,
  };
}

function finiteNumberOrUndefined(value: number | undefined) {
  return Number.isFinite(value) ? value : undefined;
}

function readDiagnosticContext() {
  try {
    return diagnosticContextProvider?.() ?? null;
  } catch {
    return null;
  }
}

function readLocalStorage() {
  if (typeof window === "undefined") {
    return null;
  }
  try {
    return window.localStorage;
  } catch {
    return null;
  }
}

function readLocationHref() {
  if (typeof window === "undefined") {
    return null;
  }
  try {
    return window.location.href;
  } catch {
    return null;
  }
}
