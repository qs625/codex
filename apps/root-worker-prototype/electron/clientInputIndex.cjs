"use strict";

// Read-only `input_id -> { source, ref }` index for the `reply` MCP tool.
//
// The data comes from the thread items the client already receives
// (`mcpInput` items in `thread/read` responses and `item/started|completed`
// notifications). It is never part of a tool argument, and it never becomes an
// authority: if an input is missing, `reply` returns `input_not_found`.

function createClientInputIndex() {
  // threadId -> Map(inputId -> entry)
  const byThread = new Map();

  function threadEntry(threadId) {
    let entry = byThread.get(threadId);
    if (!entry) {
      entry = new Map();
      byThread.set(threadId, entry);
    }
    return entry;
  }

  function rememberItem(threadId, item) {
    if (typeof threadId !== "string" || !threadId) return;
    if (!item || item.type !== "mcpInput") return;
    const inputId = typeof item.inputId === "string" ? item.inputId : "";
    if (!inputId) return;
    const source =
      item.source && typeof item.source === "object" && !Array.isArray(item.source)
        ? item.source
        : null;
    if (!source) return;
    threadEntry(threadId).set(inputId, {
      source: {
        kind: source.kind,
        ...(typeof source.label === "string" ? { label: source.label } : {}),
        ...(typeof source.ref === "string" ? { ref: source.ref } : {}),
      },
      ref: typeof source.ref === "string" ? source.ref : null,
    });
  }

  function rememberThread(thread) {
    const threadId = typeof thread?.id === "string" ? thread.id : null;
    if (!threadId) return;
    for (const turn of thread.turns ?? []) {
      for (const item of turn?.items ?? []) {
        rememberItem(threadId, item);
      }
    }
  }

  function lookup(threadId, inputId) {
    if (typeof threadId !== "string" || typeof inputId !== "string") return null;
    const entry = byThread.get(threadId)?.get(inputId);
    if (!entry) return null;
    return {
      source: entry.source,
      ref: entry.ref,
    };
  }

  function clearThread(threadId) {
    byThread.delete(threadId);
  }

  return { rememberItem, rememberThread, lookup, clearThread };
}

module.exports = { createClientInputIndex };
