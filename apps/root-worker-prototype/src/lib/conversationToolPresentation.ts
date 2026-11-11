import type { ThreadItem } from "../types";
import "../i18n/catalogs/conversation";
import { getTranslator } from "../i18n";
import { formatScheduleArgument } from "./scheduleDisplay";
import { trimPath } from "./thread";
import {
  formatMillisecondsDuration,
  formatSecondsDuration,
  formatToolStatusLabel,
  safeJson,
  stringOrNull,
} from "./conversationFormatting";

type CommandExecutionItem = Extract<ThreadItem, { type: "commandExecution" }>;
type CommandWaitItem = Extract<ThreadItem, { type: "commandWait" }>;
type CommandWriteStdinItem = Extract<ThreadItem, { type: "commandWriteStdin" }>;
type EventCommandCallItem = Extract<ThreadItem, { type: "eventCommandCall" }>;
type EventCommandEventItem = Extract<ThreadItem, { type: "eventCommandEvent" }>;

export function summarizeCommandExecution(item: CommandExecutionItem) {
  return new CommandExecutionPresentation(item).summary();
}

function displayCommandExecutionStatus(status: string | null | undefined) {
  if (!status) {
    return getTranslator("conversation")("commandRunning");
  }
  const normalized = status.trim().toLowerCase().replace(/[_-]/g, "");
  return normalized === "inprogress" || normalized === "running"
    ? getTranslator("conversation")("commandRunning")
    : formatToolStatusLabel(status);
}

export function formatCommandExecutionDetails(item: CommandExecutionItem) {
  return new CommandExecutionPresentation(item).details();
}

export function isLegacyOrphanCommandOutputPlaceholder(
  item: CommandExecutionItem,
) {
  return (
    item.command === "Command output" &&
    item.cwd === "cwd pending" &&
    (item.status === "running" || item.status === "inProgress") &&
    item.exitCode === null
  );
}

export function summarizeCommandWait(item: CommandWaitItem) {
  return new CommandWaitPresentation(item).summary();
}

export function summarizeCommandWriteStdin(item: CommandWriteStdinItem) {
  return new CommandWriteStdinPresentation(item).summary();
}

export function summarizeEventCommandCall(item: EventCommandCallItem) {
  return new EventCommandCallPresentation(item).summary();
}

export function summarizeEventCommandEvent(item: EventCommandEventItem) {
  return new EventCommandEventPresentation(item).summary();
}

export function formatStructuredToolDetails(input: unknown, output: unknown) {
  return new StructuredToolDetailsPresentation(input, output).details();
}

export function formatEventCommandCallDetails(item: EventCommandCallItem) {
  return new EventCommandCallPresentation(item).details();
}

export function extractEventDrivenSummaryDetails(tool: string, args: unknown) {
  return EventDrivenToolSummary.from(tool, args);
}

export function toolCategoryForName(tool: string, namespace?: string | null) {
  return ToolCategoryClassifier.categoryFor(tool, namespace);
}

class CommandExecutionPresentation {
  constructor(private readonly item: CommandExecutionItem) {}

  summary() {
    const cwd = trimPath(this.item.cwd);
    const exitCode =
      this.item.exitCode === null || this.item.exitCode === undefined
        ? displayCommandExecutionStatus(this.item.status)
        : getTranslator("conversation")("exit", { code: this.item.exitCode });
    return `${cwd} • ${exitCode}`;
  }

  details() {
    const sections = [
      `${getTranslator("conversation")("command")}\n${this.item.command}`,
      `${getTranslator("conversation")("cwd")}\n${this.item.cwd}`,
      `${getTranslator("conversation")("status")}\n${this.item.status}`,
    ];

    if (
      this.item.initialWaitMs !== null &&
      this.item.initialWaitMs !== undefined
    ) {
      sections.push(`${getTranslator("conversation")("initialWait")}\n${this.item.initialWaitMs} ms`);
    }

    if (this.item.notifyOn) {
      sections.push(`${getTranslator("conversation")("notifyOn")}\n${this.item.notifyOn}`);
    }

    if (this.item.durationMs !== null && this.item.durationMs !== undefined) {
      sections.push(`${getTranslator("conversation")("duration")}\n${this.item.durationMs} ms`);
    }

    if (this.item.exitCode !== null && this.item.exitCode !== undefined) {
      sections.push(`${getTranslator("conversation")("exitCode")}\n${this.item.exitCode}`);
    }

    return sections.join("\n\n");
  }
}

class CommandWaitPresentation {
  constructor(private readonly item: CommandWaitItem) {}

  summary() {
    const t = getTranslator("conversation");
    const sections = [t("waitedCommand", {
      id: this.item.commandId, status: formatToolStatusLabel(this.item.status),
    })];
    if (Number.isFinite(this.item.waitTimeoutMs)) {
      sections.push(t("waitTimeout", {
        duration: formatMillisecondsDuration(this.item.waitTimeoutMs),
      }));
    }
    if (this.item.notification) {
      sections.push(t("waitNotification", { notification: this.item.notification }));
    }
    if (this.item.exitCode !== null && this.item.exitCode !== undefined) {
      sections.push(t("waitExit", { code: this.item.exitCode }));
    }
    if (Number.isFinite(this.item.wallTimeSeconds)) {
      sections.push(t("waitDuration", {
        duration: formatSecondsDuration(this.item.wallTimeSeconds),
      }));
    }
    return sections.join(" ");
  }
}

class CommandWriteStdinPresentation {
  constructor(private readonly item: CommandWriteStdinItem) {}

  summary() {
    return getTranslator("conversation")(
      this.item.containsNewline ? "wroteCommandNewline" : "wroteCommand",
      { count: this.item.bytesWritten, id: this.item.commandId },
    );
  }
}

class EventCommandCallPresentation {
  constructor(private readonly item: EventCommandCallItem) {}

  summary() {
    const label = stringOrNull(this.item.label);
    return label ? `${label} • ${this.item.command}` : this.item.command;
  }

  details() {
    const sections = [`${getTranslator("conversation")("command")}\n${this.item.command}`];

    const cwd = stringOrNull(this.item.cwd);
    if (cwd) {
      sections.push(`${getTranslator("conversation")("directory")}\n${cwd}`);
    }

    const label = stringOrNull(this.item.label);
    if (label) {
      sections.push(`${getTranslator("conversation")("label")}\n${label}`);
    }

    sections.push(`${getTranslator("conversation")("subscription")}\n${this.item.subscriptionId}`);

    if (this.item.output !== null && this.item.output !== undefined) {
      sections.push(`${getTranslator("conversation")("output")}\n${safeJson(this.item.output)}`);
    }

    return sections.join("\n\n");
  }
}

class EventCommandEventPresentation {
  constructor(private readonly item: EventCommandEventItem) {}

  summary() {
    const label = stringOrNull(this.item.label) ?? this.item.command;
    switch (this.item.kind) {
      case "output":
        return this.item.line
          ? `${label}: ${this.item.line}`
          : getTranslator("conversation")("commandOutput", { label });
      case "exited": {
        if (this.item.signal) {
          return getTranslator("conversation")("commandSignal", { label, signal: this.item.signal });
        }
        const exitCode =
          this.item.exitCode === null || this.item.exitCode === undefined
            ? getTranslator("conversation")("unknownExit")
            : getTranslator("conversation")("exit", { code: this.item.exitCode });
        return `${label}: ${exitCode}.`;
      }
      case "cancelled":
        return getTranslator("conversation")("commandCancelled", { label });
      case "failedToStart":
        return this.item.message
          ? getTranslator("conversation")("commandStartFailedDetail", { label, detail: this.item.message })
          : getTranslator("conversation")("commandStartFailed", { label });
      default:
        return this.item.message
          ? `${label}: ${this.item.message}`
          : `${label}: ${this.item.kind}.`;
    }
  }
}

class StructuredToolDetailsPresentation {
  constructor(
    private readonly input: unknown,
    private readonly output: unknown,
  ) {}

  details() {
    const sections: string[] = [];

    if (this.input !== null && this.input !== undefined) {
      sections.push(`${getTranslator("conversation")("arguments")}\n${safeJson(this.input)}`);
    }

    if (this.output !== null && this.output !== undefined) {
      sections.push(`${getTranslator("conversation")("output")}\n${safeJson(this.output)}`);
    }

    return sections.join("\n\n");
  }
}

class EventDrivenToolSummary {
  static from(tool: string, args: unknown) {
    if (!args || typeof args !== "object" || Array.isArray(args)) {
      return null;
    }

    const record = args as Record<string, unknown>;
    const label =
      typeof record.label === "string" && record.label.trim().length > 0
        ? record.label.trim()
        : null;

    switch (tool) {
      case "process_exit_subscribe":
        if (label) {
          return getTranslator("conversation")("eventLabel", { label });
        }
        if (typeof record.session_id === "number") {
          return getTranslator("conversation")("eventSession", { id: record.session_id });
        }
        return null;
      case "fs_subscribe":
        if (label) {
          return `${label} • ${stringOrNull(record.path) ?? getTranslator("conversation")("watch")}`;
        }
        return stringOrNull(record.path);
      case "schedule_subscribe":
        const schedule = formatScheduleArgument(record.schedule);
        if (label) {
          return `${label} • ${schedule ?? getTranslator("conversation")("schedule")}`;
        }
        return schedule;
      default:
        return label;
    }
  }
}

class ToolCategoryClassifier {
  static categoryFor(tool: string, namespace?: string | null) {
    if (tool === "read_agent") {
      return "multiAgent" as const;
    }
    if (
      tool === "process_exit_subscribe" ||
      tool === "fs_subscribe" ||
      tool === "schedule_subscribe" ||
      tool === "process_exit_unsubscribe" ||
      tool === "fs_unsubscribe" ||
      tool === "schedule_unsubscribe"
    ) {
      return "eventDrivenSubscription" as const;
    }
    void namespace;
    return "external" as const;
  }
}
