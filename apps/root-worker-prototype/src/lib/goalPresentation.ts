import type { ThreadGoal } from "../types";

export type GoalActionKind = "set" | "pause" | "resume" | "clear";

export type GoalKey =
  | "pause"
  | "pauseGoal"
  | "resume"
  | "resumeGoal"
  | "setting"
  | "pausing"
  | "resuming"
  | "cancelling"
  | "goalActive"
  | "goalPaused"
  | "budgetLimited"
  | "goalComplete";

export type GoalTranslator = (key: GoalKey) => string;

export function getGoalPrimaryAction(goal: ThreadGoal | null, t: GoalTranslator) {
  if (!goal) {
    return null;
  }

  switch (goal.status) {
    case "active":
      return {
        kind: "pause" as const,
        label: t("pause"),
        title: t("pauseGoal"),
      };
    case "paused":
      return {
        kind: "resume" as const,
        label: t("resume"),
        title: t("resumeGoal"),
      };
    case "budgetLimited":
    case "complete":
      return null;
  }
}

export function formatGoalActionProgress(
  action: GoalActionKind,
  t: GoalTranslator,
) {
  switch (action) {
    case "set":
      return t("setting");
    case "pause":
      return t("pausing");
    case "resume":
      return t("resuming");
    case "clear":
      return t("cancelling");
  }
}

export function formatGoalStatus(
  status: ThreadGoal["status"],
  t: GoalTranslator,
) {
  switch (status) {
    case "active":
      return t("goalActive");
    case "paused":
      return t("goalPaused");
    case "budgetLimited":
      return t("budgetLimited");
    case "complete":
      return t("goalComplete");
  }
}
