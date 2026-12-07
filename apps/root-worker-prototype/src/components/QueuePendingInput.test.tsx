import test from "node:test";
import assert from "node:assert/strict";
import React from "react";
import { renderToStaticMarkup } from "react-dom/server";

import { formatQueuedAge, QueuePendingInput } from "./QueuePendingInput";
import type { ThreadPendingInput } from "../types";
import { localeStore } from "../i18n";

(globalThis as typeof globalThis & { React: typeof React }).React = React;


function pending(count: number, previews: string[]): ThreadPendingInput {
  return {
    count,
    items: previews.map((preview, index) => ({
      id: `q-${index}`,
      preview,
      queuedAtMs: Date.now(),
    })),
  };
}

function render(value: ThreadPendingInput | null) {
  const previousLocale = localeStore.getSnapshot().preference;
  localeStore.setPreference("en");
  try {
    return renderToStaticMarkup(<QueuePendingInput pending={value} />);
  } finally {
    localeStore.setPreference(previousLocale);
  }
}

test("formatQueuedAge shows now, seconds, then minutes", () => {
  assert.equal(formatQueuedAge(0), "now");
  assert.equal(formatQueuedAge(12_000), "12s");
  assert.equal(formatQueuedAge(61_000), "1m");
  assert.equal(formatQueuedAge(-5), "now");
});

test("renders nothing for an empty or missing queue", () => {
  assert.equal(render(null), "");
  assert.equal(render(pending(0, [])), "");
});

test("renders count, ordered rows, and relative time", () => {
  const markup = render(pending(2, ["first queued", "second queued"]));
  assert.match(markup, /queue-pending__count">2</);
  assert.match(markup, /first queued/);
  assert.match(markup, /second queued/);
  assert.equal((markup.match(/queue-pending__ordinal/g) ?? []).length, 2);
});

test("collapses to three rows plus the remaining count", () => {
  const markup = render(
    pending(6, ["a", "b", "c", "d", "e", "f"]),
  );
  assert.equal((markup.match(/queue-pending__item/g) ?? []).length, 3);
  assert.match(markup, /queue-pending__count">6</);
  assert.match(markup, /3 more waiting/);
});

test("has list semantics and a single polite live region with no focusable controls", () => {
  const markup = render(pending(1, ["only"]));
  assert.match(markup, /role="list"/);
  assert.match(markup, /role="listitem"/);
  assert.equal((markup.match(/aria-live="polite"/g) ?? []).length, 1);
  assert.doesNotMatch(markup, /<button/);
  assert.doesNotMatch(markup, /tabindex/i);
});
