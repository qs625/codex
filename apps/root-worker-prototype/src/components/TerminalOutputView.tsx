import { useEffect, useRef, useState } from "react";
import { useI18n } from "../i18n/react";
import "../i18n/catalogs/terminal";
import type { FitAddon as XTermFitAddon } from "@xterm/addon-fit";
import type { Terminal as XTermTerminal } from "@xterm/xterm";

type TerminalOutputWritePlan =
  | { kind: "append"; text: string }
  | { kind: "reset"; text: string }
  | { kind: "noop" };

export const TERMINAL_OUTPUT_PREVIEW_RESET_SEQUENCE = "\x1b[3J\x1b[H\x1b[2J";

export function planTerminalOutputPreviewWrite(
  previousText: string,
  nextText: string,
): TerminalOutputWritePlan {
  if (nextText === previousText) {
    return { kind: "noop" };
  }
  if (nextText.startsWith(previousText)) {
    return { kind: "append", text: nextText.slice(previousText.length) };
  }
  return { kind: "reset", text: nextText };
}

const INSPECTOR_OUTPUT_THEME = {
  background: "#1c1917",
  foreground: "#e7e5e4",
  black: "#292524",
  red: "#f87171",
  green: "#4ade80",
  yellow: "#facc15",
  blue: "#60a5fa",
  magenta: "#c084fc",
  cyan: "#22d3ee",
  white: "#d6d3d1",
  brightBlack: "#78716c",
  brightRed: "#fca5a5",
  brightGreen: "#86efac",
  brightYellow: "#fde047",
  brightBlue: "#93c5fd",
  brightMagenta: "#d8b4fe",
  brightCyan: "#67e8f9",
  brightWhite: "#fafaf9",
};

export function terminalOutputPresentation(
  variant: "conversation" | "inspector",
) {
  return variant === "conversation"
    ? {
        background: "#111827",
        convertEol: false,
        fontFamily:
          '"SFMono-Regular", "Consolas", "Liberation Mono", monospace',
        fontSize: 12,
        lineHeight: 1.45,
        theme: {
          background: "#111827",
          foreground: "#e7e5e4",
          cursor: "#111827",
          cursorAccent: "#111827",
          selectionBackground: "#0f766e66",
        },
      }
    : {
        background: "#1c1917",
        convertEol: true,
        fontFamily:
          '"SFMono-Regular", Consolas, "Liberation Mono", Menlo, monospace',
        fontSize: 11,
        lineHeight: 1.25,
        theme: INSPECTOR_OUTPUT_THEME,
      };
}

export function shouldScrollTerminalOutput(
  variant: "conversation" | "inspector",
  autoScroll: boolean,
) {
  return variant === "inspector" && autoScroll;
}

export function TerminalOutputView({
  ariaLabel,
  text,
  variant = "conversation",
}: {
  ariaLabel?: string;
  text: string;
  variant?: "conversation" | "inspector";
}) {
  const { t } = useI18n("terminal");
  const containerRef = useRef<HTMLDivElement | null>(null);
  const terminalRef = useRef<XTermTerminal | null>(null);
  const fitAddonRef = useRef<XTermFitAddon | null>(null);
  const latestTextRef = useRef(text);
  const writtenTextRef = useRef("");
  const plainTextFallbackRef = useRef(false);
  const [autoScroll, setAutoScroll] = useState(true);
  latestTextRef.current = text;

  useEffect(() => {
    const terminal = terminalRef.current;
    const previous = writtenTextRef.current;
    if (terminal) {
      const plan = planTerminalOutputPreviewWrite(previous, text);
      if (plan.kind === "reset") {
        terminal.write(`${TERMINAL_OUTPUT_PREVIEW_RESET_SEQUENCE}${plan.text}`);
      } else if (plan.kind === "append") {
        terminal.write(plan.text);
      }
      if (shouldScrollTerminalOutput(variant, autoScroll)) {
        terminal.scrollToBottom();
      }
      writtenTextRef.current = text;
      return;
    }
    if (plainTextFallbackRef.current && containerRef.current) {
      containerRef.current.textContent = text;
      writtenTextRef.current = text;
    }
  }, [autoScroll, text]);

  useEffect(() => {
    const container = containerRef.current;
    if (!container) {
      return undefined;
    }
    let disposed = false;
    let resizeObserver: ResizeObserver | null = null;
    const presentation = terminalOutputPresentation(variant);

    void Promise.all([import("@xterm/xterm"), import("@xterm/addon-fit")])
      .then(([{ Terminal }, { FitAddon }]) => {
        if (disposed) {
          return;
        }
        const terminal = new Terminal({
          allowProposedApi: false,
          convertEol: presentation.convertEol,
          cursorBlink: false,
          cursorStyle: "block",
          disableStdin: true,
          fontFamily: presentation.fontFamily,
          fontSize: presentation.fontSize,
          lineHeight: presentation.lineHeight,
          scrollback: 10_000,
          theme: presentation.theme,
        });
        const fitAddon = new FitAddon();
        terminal.loadAddon(fitAddon);
        terminal.open(container);
        terminalRef.current = terminal;
        fitAddonRef.current = fitAddon;
        const fit = () => {
          try {
            fitAddon.fit();
          } catch {
            // Hidden output is fitted again when its container resizes.
          }
        };
        fit();
        const initialText = latestTextRef.current;
        terminal.write(initialText);
        writtenTextRef.current = initialText;
        resizeObserver = new ResizeObserver(fit);
        resizeObserver.observe(container);
        queueMicrotask(fit);
      })
      .catch(() => {
        if (!disposed) {
          plainTextFallbackRef.current = true;
          const latestText = latestTextRef.current;
          container.textContent = latestText;
          writtenTextRef.current = latestText;
        }
      });

    return () => {
      disposed = true;
      resizeObserver?.disconnect();
      terminalRef.current?.dispose();
      terminalRef.current = null;
      fitAddonRef.current = null;
      plainTextFallbackRef.current = false;
      writtenTextRef.current = "";
    };
  }, [variant]);

  const viewport = (
    <div
      ref={containerRef}
      className="terminal-output-view"
      aria-label={ariaLabel ?? t("output")}
    />
  );
  if (variant === "conversation") {
    return viewport;
  }
  return (
    <div className="terminal-output-inspector">
      <div className="terminal-output-controls">
        <button
          type="button"
          aria-pressed={autoScroll}
          onClick={() => {
            setAutoScroll((current) => {
              const next = !current;
              if (next) {
                terminalRef.current?.scrollToBottom();
              }
              return next;
            });
          }}
        >
          {t(autoScroll ? "autoScrollOn" : "autoScrollPaused")}
        </button>
      </div>
      {viewport}
    </div>
  );
}
