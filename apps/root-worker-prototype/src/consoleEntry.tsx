// Console (non-Electron) entry for the client conversation view.
//
// This is the library entry built by `vite.config.console.ts`. It renders the
// exact same `ConversationVirtualList` + `projectCloudAgentConversation` the
// desktop client uses, and imports the same `styles.css` source, so the console
// never forks conversation rendering or styling.
//
// Build:  pnpm --dir apps/root-worker-prototype run build:console
// Output: dist-console/console.js + dist-console/console.css

import { useCallback, useEffect, useRef, useState } from "react";
import { createRoot, type Root } from "react-dom/client";

import "./styles.css";

import { ConversationVirtualList } from "./components/ConversationVirtualList";
import { LocaleProvider } from "./i18n/react";
import {
  loadStateFromThreadResult,
  type ConsoleConversationLoadState,
  type ConsoleThreadLoadResult,
} from "./lib/consoleConversationLoad";

/**
 * Electron capabilities the conversation view reaches for. In the desktop
 * renderer these are served by the preload bridge; in a browser the console
 * supplies adapters (or the defaults below).
 */
export type ConsoleConversationApi = {
  /**
   * Load one raw thread snapshot for the console.
   *
   * The host calls the control plane's
   * `GET /api/instances/:thread_id/turns?raw=1` and returns its envelope:
   * `{ ok: true, data: <app-server thread/read thread> }` on success, or
   * `{ ok: false, error: { code, message } }` on failure. The bundle never
   * knows the control-plane URL; every network access goes through this adapter.
   */
  loadThread: (threadId: string) => Promise<ConsoleThreadLoadResult>;
  /** Open an external URL. Defaults to `window.open`. */
  openLink?: (url: string) => void | Promise<unknown>;
  /** Read a local image referenced by the conversation. Defaults to rejecting. */
  readLocalImage?: (target: string) => Promise<{
    path: string;
    name: string;
    mimeType: string;
    byteSize: number;
    bytes: ArrayBuffer;
  }>;
  /** Read a markdown image. Defaults to a typed "unsupported" result. */
  readMarkdownImage?: (payload: { target: string; cwd: string }) => Promise<
    | {
        ok: true;
        image: {
          path: string;
          name: string;
          mimeType: "image/png" | "image/jpeg" | "image/webp" | "image/gif";
          byteSize: number;
          bytes: ArrayBuffer;
        };
      }
    | { ok: false; error: { code: string; message: string } }
  >;
};

export type MountConversationOptions = {
  threadId: string;
  api: ConsoleConversationApi;
};

type ShimWindow = Window & {
  codexDesktop?: Record<string, unknown>;
};

const EMPTY_MATCHES: Set<string> = new Set();

/**
 * Best-effort message from a thrown adapter. Prefers `Error.message` and a
 * plain `{ message }` object over `String(value)`, which would print
 * "[object Object]" for non-Error rejections.
 */
function errorMessage(error: unknown): string {
  if (error instanceof Error) return error.message;
  if (
    error !== null &&
    typeof error === "object" &&
    "message" in error &&
    typeof (error as { message?: unknown }).message === "string"
  ) {
    return (error as { message: string }).message;
  }
  return String(error);
}

/**
 * Installs the minimum `window.codexDesktop` surface the conversation view
 * touches, routed to the injected adapters. Anything already present (e.g. the
 * real preload bridge) is preserved, so this is safe to call in Electron too.
 */
function installDesktopShim(api: ConsoleConversationApi) {
  const target = window as ShimWindow;
  const existing = (target.codexDesktop ?? {}) as Record<string, unknown>;
  const openLink = api.openLink ?? ((url: string) => {
    window.open(url, "_blank", "noopener,noreferrer");
  });
  const readLocalImage = api.readLocalImage ?? (async () => {
    throw new Error("Local images are unavailable in the console conversation view.");
  });
  const readMarkdownImage = api.readMarkdownImage ?? (async () => ({
    ok: false as const,
    error: {
      code: "unsupportedTarget",
      message: "Markdown images are unavailable in the console conversation view.",
    },
  }));
  // Build a plain record so the injected adapters do not have to match the full
  // preload-bridge type; the conversation view only calls these four methods.
  (target as unknown as { codexDesktop: Record<string, unknown> }).codexDesktop = {
    // Locale changes are a desktop-shell concern; the console is a no-op.
    setUiLocale: async (locale: string) => ({ locale }),
    ...existing,
    openLink,
    readLocalImage,
    readMarkdownImage,
  };
}

type LoadState = { status: "loading" } | ConsoleConversationLoadState;

function ConversationView({
  threadId,
  api,
}: {
  threadId: string;
  api: ConsoleConversationApi;
}) {
  const scrollRef = useRef<HTMLDivElement | null>(null);
  const [state, setState] = useState<LoadState>({ status: "loading" });
  const [reloadToken, setReloadToken] = useState(0);

  useEffect(() => {
    let cancelled = false;
    setState({ status: "loading" });
    void api
      .loadThread(threadId)
      .then((payload) => {
        if (cancelled) return;
        setState(loadStateFromThreadResult(payload));
      })
      .catch((error: unknown) => {
        if (cancelled) return;
        // A thrown adapter (network error, host bug) still becomes a visible
        // error state rather than an unhandled rejection / blank view.
        setState(
          loadStateFromThreadResult({
            ok: false,
            error: { message: errorMessage(error) },
          }),
        );
      });
    return () => {
      cancelled = true;
    };
  }, [api, threadId, reloadToken]);

  const noop = useCallback(() => {}, []);

  return (
    <div className="conversation-panel" data-console-thread={threadId}>
      <div className="conversation-scroll" ref={scrollRef}>
        {state.status === "ready" ? (
          <ConversationVirtualList
            cells={state.cells}
            conversationKey={threadId}
            containerRef={scrollRef}
            focusedItem={null}
            onOpenLocalFile={noop}
            onOpenArtifactUrl={noop}
            searchCurrentCellId={null}
            searchMatchCellIds={EMPTY_MATCHES}
          />
        ) : state.status === "error" ? (
          <div className="console-conversation-status" role="alert">
            <p>{state.message}</p>
            <button
              type="button"
              onClick={() => setReloadToken((token) => token + 1)}
            >
              Retry
            </button>
          </div>
        ) : (
          <p className="console-conversation-status" aria-busy="true">
            {state.status === "empty" ? "No messages yet." : "Loading conversation…"}
          </p>
        )}
      </div>
    </div>
  );
}

/**
 * Mounts the client conversation view for one thread into `container`.
 * Returns an unmount function that tears down the React root.
 */
export function mountConversation(
  container: HTMLElement,
  options: MountConversationOptions,
): () => void {
  installDesktopShim(options.api);
  const root: Root = createRoot(container);
  root.render(
    <LocaleProvider>
      <ConversationView threadId={options.threadId} api={options.api} />
    </LocaleProvider>,
  );
  return () => root.unmount();
}
