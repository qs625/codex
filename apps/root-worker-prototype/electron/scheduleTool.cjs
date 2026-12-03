"use strict";

// Client-side `schedule_subscribe` / `schedule_unsubscribe` tools, published by
// the `morpheus_browser` MCP server.
//
// Scheduling moved out of the backend: the tool specs and execution now live in
// the desktop client and persist to the client-owned `ScheduleStore`. Thread
// identity comes from the MCP call's `_meta.threadId` (resolved by the server),
// never from the model.
//
// The spec shape, validation, and trigger text are preserved from the removed
// backend tool so the model sees identical behavior.

const { compileSchedule, normalizeScheduleMessage } = require("./scheduleSpec.cjs");

const SCHEDULE_SUBSCRIBE_TOOL_NAME = "schedule_subscribe";
const SCHEDULE_UNSUBSCRIBE_TOOL_NAME = "schedule_unsubscribe";
const SCHEDULE_LIST_TOOL_NAME = "schedule_list";

const scheduleSpecSchema = {
  type: "object",
  description: "Structured schedule rule describing when the reminder should fire.",
  oneOf: [
    {
      type: "object",
      properties: {
        kind: { const: "once_after" },
        delay_ms: { type: "integer", minimum: 1, description: "Trigger once after this many milliseconds." },
      },
      required: ["kind", "delay_ms"],
      additionalProperties: false,
    },
    {
      type: "object",
      properties: {
        kind: { const: "once_at" },
        run_at: { type: "string", description: "Trigger once at this RFC 3339 timestamp (must be in the future)." },
      },
      required: ["kind", "run_at"],
      additionalProperties: false,
    },
    {
      type: "object",
      properties: {
        kind: { const: "every_interval" },
        interval_ms: { type: "integer", minimum: 1, description: "Trigger repeatedly at this fixed interval in milliseconds." },
      },
      required: ["kind", "interval_ms"],
      additionalProperties: false,
    },
    {
      type: "object",
      properties: {
        kind: { const: "every_day_at" },
        time: { type: "string", description: "Local wall-clock time in HH:MM or HH:MM:SS format." },
        timezone: { type: "string", description: "IANA timezone name such as Asia/Shanghai or America/Los_Angeles." },
      },
      required: ["kind", "time", "timezone"],
      additionalProperties: false,
    },
    {
      type: "object",
      properties: {
        kind: { const: "every_week_at" },
        weekdays: {
          type: "array",
          minItems: 1,
          items: { type: "string", enum: ["mon", "tue", "wed", "thu", "fri", "sat", "sun"] },
          description: "One or more weekdays to trigger on.",
        },
        time: { type: "string", description: "Local wall-clock time in HH:MM or HH:MM:SS format." },
        timezone: { type: "string", description: "IANA timezone name such as Asia/Shanghai or America/Los_Angeles." },
      },
      required: ["kind", "weekdays", "time", "timezone"],
      additionalProperties: false,
    },
  ],
};

const scheduleSubscribeTool = {
  name: SCHEDULE_SUBSCRIBE_TOOL_NAME,
  description:
    "Subscribe to a structured schedule and inject a notification when it fires. " +
    "Use this for one-time reminders, recurring fixed intervals, daily reminders, or " +
    "weekly reminders on specific weekdays.\n\n" +
    "Parameters:\n" +
    "- `schedule`: the scheduling rule. Use `once_after` for a one-time relative delay, " +
    "`once_at` for a one-time absolute timestamp, `every_interval` for repeating fixed " +
    "intervals, `every_day_at` for a daily wall-clock reminder, or `every_week_at` for " +
    "weekly reminders on one or more weekdays.\n" +
    "- `label`: optional name included in future notifications so you can distinguish " +
    "multiple active schedules.\n" +
    "- `message`: optional natural-language task instructions to inject for the model " +
    "when the schedule fires. Use this for semantic recurring work; keep `label` as a " +
    "short identifier rather than an instruction.\n\n" +
    "Use this when:\n" +
    "- The user asks for a reminder in a fixed amount of time, such as \"remind me in two minutes\".\n" +
    "- The user asks for a one-time reminder at a specific future timestamp.\n" +
    "- The user asks for a repeating daily or weekly reminder at a wall-clock time.\n" +
    "- The user asks to poll or revisit something on a fixed interval.\n\n" +
    "Use `schedule_unsubscribe` when a recurring schedule is no longer needed. " +
    "One-shot schedules end automatically after they fire once. Schedules persist across " +
    "App restarts; a one-shot missed while the App was closed fires immediately on restart.",
  inputSchema: {
    type: "object",
    properties: {
      schedule: scheduleSpecSchema,
      label: { type: "string", description: "Optional short label included in future schedule notifications." },
      message: { type: "string", description: "Optional natural-language task instructions injected when the schedule fires." },
    },
    required: ["schedule"],
    additionalProperties: false,
  },
};

const scheduleUnsubscribeTool = {
  name: SCHEDULE_UNSUBSCRIBE_TOOL_NAME,
  description:
    "Cancel a schedule subscription previously created with `schedule_subscribe`. " +
    "Use this when a recurring reminder is no longer needed, when the user cancels the " +
    "reminder, or when the watched workflow is complete and future schedule firings would " +
    "only create noise.",
  inputSchema: {
    type: "object",
    properties: {
      subscription_id: { type: "string", description: "The subscription ID returned by `schedule_subscribe`." },
    },
    required: ["subscription_id"],
    additionalProperties: false,
  },
};

const scheduleListTool = {
  name: SCHEDULE_LIST_TOOL_NAME,
  description:
    "List the active schedules for this thread, including their subscription IDs, " +
    "next fire time, and schedule summary. Use this to discover a subscription ID before " +
    "cancelling a reminder.",
  inputSchema: { type: "object", properties: {}, additionalProperties: false },
};

const SCHEDULE_TOOLS = [scheduleSubscribeTool, scheduleUnsubscribeTool, scheduleListTool];

function scheduleErrorResult(code, message) {
  return {
    isError: true,
    content: [{ type: "text", text: JSON.stringify({ ok: false, error: { code, message } }) }],
    structuredContent: { ok: false, error: { code, message } },
  };
}

function scheduleOkResult(payload) {
  return {
    isError: false,
    content: [{ type: "text", text: JSON.stringify({ ok: true, ...payload }) }],
    structuredContent: { ok: true, ...payload },
  };
}

function isScheduleToolName(name) {
  return (
    name === SCHEDULE_SUBSCRIBE_TOOL_NAME ||
    name === SCHEDULE_UNSUBSCRIBE_TOOL_NAME ||
    name === SCHEDULE_LIST_TOOL_NAME
  );
}

// Execute a schedule tool call. `store` is the ScheduleStore; `threadId` is the
// server-resolved owning thread. Returns a complete MCP CallToolResult.
function executeScheduleTool(name, input, { store, threadId }) {
  if (!store) {
    return scheduleErrorResult("store_unavailable", "The client schedule store is unavailable.");
  }
  if (typeof threadId !== "string" || !threadId) {
    return scheduleErrorResult("thread_required", "Core thread metadata is required.");
  }
  try {
    if (name === SCHEDULE_SUBSCRIBE_TOOL_NAME) {
      const spec = input?.schedule;
      let compiled;
      try {
        compiled = compileSchedule(spec);
      } catch (error) {
        return scheduleErrorResult("invalid_schedule", error.message);
      }
      const label = typeof input?.label === "string" && input.label.trim() ? input.label.trim() : null;
      const message = normalizeScheduleMessage(input?.message);
      const outcome = store.createSchedule({
        threadId,
        spec,
        compiled,
        label,
        message,
      });
      if (!outcome.ok) {
        return scheduleErrorResult(outcome.error.code, outcome.error.message);
      }
      return scheduleOkResult(outcome.schedule);
    }
    if (name === SCHEDULE_UNSUBSCRIBE_TOOL_NAME) {
      const subscriptionId = input?.subscription_id;
      if (typeof subscriptionId !== "string" || !subscriptionId) {
        return scheduleErrorResult("invalid_arguments", "subscription_id is required.");
      }
      const unsubscribed = store.unsubscribe(threadId, subscriptionId);
      return scheduleOkResult({ unsubscribed, subscription_id: subscriptionId });
    }
    if (name === SCHEDULE_LIST_TOOL_NAME) {
      const schedules = store.listForThread(threadId).map((entry) => ({
        subscription_id: entry.subscription_id,
        schedule: entry.spec,
        label: entry.label,
        next_fire_at: new Date(entry.next_fire_at_ms).toISOString(),
        pending_delivery: entry.pending_delivery,
      }));
      return scheduleOkResult({ schedules });
    }
    return scheduleErrorResult("unknown_tool", "Unknown schedule tool.");
  } catch (error) {
    return scheduleErrorResult("internal_error", error?.message ?? String(error));
  }
}

module.exports = {
  SCHEDULE_TOOLS,
  SCHEDULE_SUBSCRIBE_TOOL_NAME,
  SCHEDULE_UNSUBSCRIBE_TOOL_NAME,
  SCHEDULE_LIST_TOOL_NAME,
  isScheduleToolName,
  executeScheduleTool,
};
