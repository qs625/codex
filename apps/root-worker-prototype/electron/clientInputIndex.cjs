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

  // Contextual user messages (goal continuation, environment context, …) are
  // model-only context, not client input. Mirrors
  // `codex-rs/context-manager/src/contextual_user_message.rs`.
  const CONTEXTUAL_MARKERS = [
    ["<agents_instructions>", "</agents_instructions>"],
    ["<environment_context>", "</environment_context>"],
    ["<multiagent_context>", "</multiagent_context>"],
    ["<runtime_activity>", "</runtime_activity>"],
    ["<skill>", "</skill>"],
    ["<user_shell_command>", "</user_shell_command>"],
    ["<turn_aborted>", "</turn_aborted>"],
    ["<subagent_notification>", "</subagent_notification>"],
    ["<goal_context>", "</goal_context>"],
    ["<async_event>", "</async_event>"],
  ];

  function isWrappedMarker(text, start, end) {
    if (typeof text !== "string" || !start || !end) return false;
    const trimmedStart = text.trimStart();
    const trimmedEnd = trimmedStart.trimEnd();
    return (
      trimmedStart.slice(0, start.length).toLowerCase() === start.toLowerCase() &&
      trimmedEnd.slice(trimmedEnd.length - end.length).toLowerCase() ===
        end.toLowerCase()
    );
  }

  function isContextualUserMessage(content) {
    if (!Array.isArray(content)) return false;
    return content.some(
      (part) =>
        part &&
        part.type === "text" &&
        CONTEXTUAL_MARKERS.some(([start, end]) =>
          isWrappedMarker(part.text, start, end),
        ),
    );
  }

  function rememberItem(threadId, item) {
    if (typeof threadId !== "string" || !threadId) return;
    if (!item) return;

    // Client-authored user message: the backend-generated `UserMessageItem.id`
    // is the stable `input_id`. Contextual model-only messages are excluded.
    if (item.type === "userMessage") {
      const inputId = typeof item.id === "string" ? item.id : "";
      if (!inputId) return;
      if (isContextualUserMessage(item.content)) return;
      threadEntry(threadId).set(inputId, {
        source: { kind: "client" },
        ref: null,
      });
      return;
    }

    if (item.type !== "mcpInput") return;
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
