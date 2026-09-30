import test from "node:test";
import assert from "node:assert/strict";
import React from "react";
import { renderToStaticMarkup } from "react-dom/server";

import {
  APP_ERROR_DIAGNOSTICS_LIMIT,
  APP_ERROR_DIAGNOSTICS_STORAGE_KEY,
  AppErrorBoundary,
  AppErrorFallback,
  buildAppErrorDiagnosticRecord,
  formatErrorBoundaryMessage,
  installRootMountErrorFallback,
  persistAppErrorDiagnostic,
  registerAppErrorDiagnosticContextProvider,
  rootMountErrorFallbackHtml,
} from "./AppErrorBoundary";

test("app error fallback renders a recoverable renderer crash message", () => {
  const markup = renderToStaticMarkup(
    <AppErrorFallback error={new Error("render exploded")} />,
  );

  assert.match(markup, /role="alert"/);
  assert.match(markup, /Root Worker needs a refresh/);
  assert.match(markup, /render exploded/);
  assert.match(markup, /Reload/);
});

test("formatErrorBoundaryMessage falls back when the error has no message", () => {
  assert.equal(
    formatErrorBoundaryMessage(new Error("")),
    "The renderer hit an unexpected error.",
  );
});

test("root mount fallback renders a visible escaped error outside React", () => {
  const markup = rootMountErrorFallbackHtml("missing <root> & renderer");

  assert.match(markup, /role="alert"/);
  assert.match(markup, /Root Worker needs a refresh/);
  assert.match(markup, /missing &lt;root&gt; &amp; renderer/);
  assert.doesNotMatch(markup, /missing <root>/);
});

test("installRootMountErrorFallback writes a recoverable page into body", () => {
  const documentRef = { body: { innerHTML: "" } } as Pick<Document, "body">;

  installRootMountErrorFallback(documentRef, new Error("no root"));

  assert.match(documentRef.body.innerHTML, /Root Worker needs a refresh/);
  assert.match(documentRef.body.innerHTML, /no root/);
});

test("buildAppErrorDiagnosticRecord bounds crash evidence and safe context", () => {
  registerAppErrorDiagnosticContextProvider(() => ({
    selectedThreadId: "thread-1",
    rightPanelView: "terminal",
    activeWorkspaceTabId: "conversation:thread-1",
    workspaceTabCount: 3,
    conversationCellCount: 2,
    conversationFirstCellKind: "compact",
    conversationFirstCellId: "compact-1",
    conversationLastCellKind: "message",
    conversationLastCellId: "live-tail",
    isLoadingThread: false,
  }));
  const longStack = "s".repeat(5000);
  const record = buildAppErrorDiagnosticRecord(
    Object.assign(new Error("Maximum update depth exceeded"), {
      stack: longStack,
    }),
    { componentStack: "component\n".repeat(600) },
    {
      now: new Date("2026-09-30T01:02:03.000Z"),
      location: "app://runtime-launcher/artifacts/release/index.html",
    },
  );
  registerAppErrorDiagnosticContextProvider(null);

  assert.equal(record.timestamp, "2026-09-30T01:02:03.000Z");
  assert.equal(record.message, "Maximum update depth exceeded");
  assert.equal(record.stack?.length, 4003);
  assert.equal(record.componentStack?.length, 4003);
  assert.equal(record.context?.conversationFirstCellKind, "compact");
  assert.equal(record.context?.conversationLastCellId, "live-tail");
});

test("componentDidCatch persists bounded diagnostics and storage failure is safe", () => {
  const writes: string[] = [];
  const storage = {
    getItem: () =>
      JSON.stringify(
        Array.from({ length: APP_ERROR_DIAGNOSTICS_LIMIT }, (_, index) => ({
          timestamp: `old-${index}`,
          message: `old ${index}`,
        })),
      ),
    setItem: (key: string, value: string) => {
      assert.equal(key, APP_ERROR_DIAGNOSTICS_STORAGE_KEY);
      writes.push(value);
    },
  };
  persistAppErrorDiagnostic(new Error("crashed"), null, storage);

  const records = JSON.parse(writes[0]!) as Array<{ message: string }>;
  assert.equal(records.length, APP_ERROR_DIAGNOSTICS_LIMIT);
  assert.equal(records[0]?.message, "crashed");

  assert.doesNotThrow(() =>
    persistAppErrorDiagnostic(new Error("again"), null, {
      getItem: () => {
        throw new Error("storage denied");
      },
      setItem: () => {
        throw new Error("storage denied");
      },
    }),
  );

  const originalConsoleError = console.error;
  console.error = () => {};
  try {
    const boundary = new AppErrorBoundary({ children: null });
    assert.doesNotThrow(() =>
      boundary.componentDidCatch(new Error("boundary"), { componentStack: "" }),
    );
  } finally {
    console.error = originalConsoleError;
  }
});
