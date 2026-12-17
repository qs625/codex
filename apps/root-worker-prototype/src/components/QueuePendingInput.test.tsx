import test from "node:test";
import assert from "node:assert/strict";
import React from "react";
import { renderToStaticMarkup } from "react-dom/server";

import {
  estimateQueuePendingInputHeight,
  formatQueuedAge,
  orderQueuedInputItems,
  QueuePendingInput,
} from "./QueuePendingInput";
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

test("orders rows by queuedAtMs while keeping backend order for ties", () => {
  const items = [
    { id: "late", preview: "third", queuedAtMs: 300 },
    { id: "first", preview: "first", queuedAtMs: 100 },
    { id: "tie-a", preview: "tie a", queuedAtMs: 200 },
    { id: "tie-b", preview: "tie b", queuedAtMs: 200 },
  ];
  assert.deepEqual(
    orderQueuedInputItems(items).map((item) => item.id),
    ["first", "tie-a", "tie-b", "late"],
  );

  const markup = render({ count: 4, items });
  const firstIndex = markup.indexOf("first");
  const tieAIndex = markup.indexOf("tie a");
  const tieBIndex = markup.indexOf("tie b");
  const lateIndex = markup.indexOf("third");
  assert.ok(firstIndex >= 0 && firstIndex < tieAIndex);
  assert.ok(tieAIndex < tieBIndex);
  assert.ok(tieBIndex < lateIndex);
  // Overflow is computed from the ordered list: the earliest row is kept and
  // the later one is the one collapsed.
  assert.equal((markup.match(/queue-pending__item/g) ?? []).length, 3);
  assert.match(markup, /1 more waiting/);
});

test("estimates the inline block height from the visible row count", () => {
  assert.equal(estimateQueuePendingInputHeight(null), 0);
  assert.equal(estimateQueuePendingInputHeight(pending(0, [])), 0);
  const one = estimateQueuePendingInputHeight(pending(1, ["a"]));
  const three = estimateQueuePendingInputHeight(pending(3, ["a", "b", "c"]));
  const six = estimateQueuePendingInputHeight(pending(6, ["a", "b", "c", "d", "e", "f"]));
  assert.ok(one < three);
  // The overflow line adds height beyond three rows.
  assert.ok(six > three);
});
