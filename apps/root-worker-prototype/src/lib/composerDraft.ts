import "../i18n/catalogs/composer";
import { getTranslator } from "../i18n";
import { UiError } from "./shared";
import type { ComposerFile, ComposerImage, DraftSkill } from "../types";
import type { ThreadGoalStatus } from "../types";
import type { ConversationAnnotationDraft } from "./browserAnnotation";

export type ComposerDraft = {
  text: string;
  skills: DraftSkill[];
  images: ComposerImage[];
  files?: ComposerFile[];
  annotations?: ConversationAnnotationDraft[];
};

export type ComposerDraftsByThreadId = Record<string, ComposerDraft>;

type SubmittedComposerDraftConsumption = {
  remainingDraft: ComposerDraft | null;
  consumedImages: ComposerImage[];
  consumedFiles: ComposerFile[];
  consumedAnnotations: ConversationAnnotationDraft[];
};

type ComposerDraftStoreConsumption = {
  draftsByThreadId: ComposerDraftsByThreadId;
  consumedImages: ComposerImage[];
  consumedFiles: ComposerFile[];
  consumedAnnotations: ConversationAnnotationDraft[];
};

export type GoalComposerCommand =
  | {
      type: "set";
      objective: string;
      status: Extract<ThreadGoalStatus, "active">;
    }
  | {
      type: "status";
      status: Extract<ThreadGoalStatus, "active" | "paused">;
    }
  | {
      type: "clear";
    }
  | {
      type: "invalid";
      message: string | UiError;
    };

export function annotationOnlyComposerDraft(
  annotation: ConversationAnnotationDraft,
): ComposerDraft {
  return {
    text: "",
    skills: [],
    images: [],
    annotations: [annotation],
  };
}

const EMPTY_COMPOSER_DRAFT: ComposerDraft = {
  text: "",
  skills: [],
  images: [],
  annotations: [],
};

export function getComposerDraft(
  draftsByThreadId: ComposerDraftsByThreadId,
  threadId: string | null,
) {
  if (!threadId) {
    return EMPTY_COMPOSER_DRAFT;
  }
  return draftsByThreadId[threadId] ?? EMPTY_COMPOSER_DRAFT;
}

export function updateComposerDraft(
  draftsByThreadId: ComposerDraftsByThreadId,
  threadId: string | null,
  update: (draft: ComposerDraft) => ComposerDraft,
) {
  if (!threadId) {
    return draftsByThreadId;
  }
  const nextDraft = update(getComposerDraft(draftsByThreadId, threadId));
  return {
    ...draftsByThreadId,
    [threadId]: {
      text: nextDraft.text,
      skills: nextDraft.skills,
      images: nextDraft.images,
      ...(nextDraft.files ? { files: nextDraft.files } : {}),
      annotations: nextDraft.annotations ?? [],
    },
  };
}

export function clearComposerDraft(
  draftsByThreadId: ComposerDraftsByThreadId,
  threadId: string | null,
) {
  if (!threadId || !draftsByThreadId[threadId]) {
    return draftsByThreadId;
  }
  const next = { ...draftsByThreadId };
  delete next[threadId];
  return next;
}

export function planSubmittedComposerDraftConsumption(
  currentDraft: ComposerDraft,
  submittedDraft: ComposerDraft,
): SubmittedComposerDraftConsumption {
  const currentAnnotations = currentDraft.annotations ?? [];
  const submittedAnnotations = submittedDraft.annotations ?? [];
  const submittedFileIds = new Set((submittedDraft.files ?? []).map((file) => file.id));
  const consumedFiles = (currentDraft.files ?? []).filter((file) => submittedFileIds.has(file.id));
  const remainingFiles = (currentDraft.files ?? []).filter((file) => !submittedFileIds.has(file.id));
  const consumesText = currentDraft.text.startsWith(submittedDraft.text);
  const consumesSkills = hasSkillPrefix(
    currentDraft.skills,
    submittedDraft.skills,
  );
  const consumesImages = hasImagePrefix(
    currentDraft.images,
    submittedDraft.images,
  );
  const consumedAnnotationKeys = new Set(
    submittedAnnotations.map(annotationSnapshotKey),
  );
  const consumedAnnotations = currentAnnotations.filter((annotation) =>
    consumedAnnotationKeys.has(annotationSnapshotKey(annotation)),
  );
  const remainingAnnotations = currentAnnotations.filter(
    (annotation) =>
      !consumedAnnotationKeys.has(annotationSnapshotKey(annotation)),
  );
  const didConsumeText = consumesText && submittedDraft.text.length > 0;
  const didConsumeSkills =
    consumesSkills && submittedDraft.skills.length > 0;
  const didConsumeImages =
    consumesImages && submittedDraft.images.length > 0;
  if (
    !didConsumeText &&
    !didConsumeSkills &&
    !didConsumeImages &&
    consumedFiles.length === 0 &&
    consumedAnnotations.length === 0
  ) {
    return {
      remainingDraft: currentDraft,
      consumedImages: [],
      consumedFiles: [],
      consumedAnnotations: [],
    };
  }
  const remainingDraft = {
    text: consumesText
      ? currentDraft.text.slice(submittedDraft.text.length)
      : currentDraft.text,
    skills: consumesSkills
      ? currentDraft.skills.slice(submittedDraft.skills.length)
      : currentDraft.skills,
    images: consumesImages
      ? currentDraft.images.slice(submittedDraft.images.length)
      : currentDraft.images,
    ...(currentDraft.files || submittedDraft.files ? { files: remainingFiles } : {}),
    ...(currentDraft.annotations || submittedDraft.annotations
      ? {
          annotations: remainingAnnotations,
        }
      : {}),
  };
  const consumedImages = consumesImages
    ? currentDraft.images.slice(0, submittedDraft.images.length)
    : [];

  return {
    remainingDraft:
      remainingDraft.text.length === 0 &&
      remainingDraft.skills.length === 0 &&
      remainingDraft.images.length === 0 &&
      (remainingDraft.files?.length ?? 0) === 0 &&
      (remainingDraft.annotations?.length ?? 0) === 0
        ? null
        : remainingDraft,
    consumedImages,
    consumedFiles,
    consumedAnnotations,
  };
}

function annotationSnapshotKey(annotation: ConversationAnnotationDraft) {
  return `${annotation.threadId}\u0000${annotation.id}\u0000${annotation.revision}`;
}

export function consumeSubmittedComposerDraft(
  draftsByThreadId: ComposerDraftsByThreadId,
  threadId: string,
  submittedDraft: ComposerDraft,
): ComposerDraftStoreConsumption {
  const currentDraft = draftsByThreadId[threadId];
  if (!currentDraft) {
    return {
      draftsByThreadId,
      consumedImages: [],
      consumedFiles: [],
      consumedAnnotations: [],
    };
  }

  const consumption = planSubmittedComposerDraftConsumption(
    currentDraft,
    submittedDraft,
  );
  if (consumption.remainingDraft === currentDraft) {
    return {
      draftsByThreadId,
      consumedImages: [],
      consumedFiles: [],
      consumedAnnotations: [],
    };
  }

  return {
    draftsByThreadId: consumption.remainingDraft
      ? {
          ...draftsByThreadId,
          [threadId]: consumption.remainingDraft,
        }
      : clearComposerDraft(draftsByThreadId, threadId),
    consumedImages: consumption.consumedImages,
    consumedFiles: consumption.consumedFiles,
    consumedAnnotations: consumption.consumedAnnotations,
  };
}

export function removeConversationAnnotationSnapshot(
  draftsByThreadId: ComposerDraftsByThreadId,
  threadId: string,
  annotation: ConversationAnnotationDraft,
): ComposerDraftsByThreadId {
  const currentDraft = draftsByThreadId[threadId];
  if (!currentDraft) {
    return draftsByThreadId;
  }
  const currentAnnotations = currentDraft.annotations ?? [];
  const annotations = currentAnnotations.filter(
    (candidate) =>
      candidate.id !== annotation.id ||
      candidate.threadId !== annotation.threadId ||
      candidate.revision !== annotation.revision,
  );
  if (annotations.length === currentAnnotations.length) {
    return draftsByThreadId;
  }
  const nextDraft = { ...currentDraft, annotations };
  if (
    !nextDraft.text &&
    nextDraft.skills.length === 0 &&
    nextDraft.images.length === 0 &&
    (nextDraft.files?.length ?? 0) === 0 &&
    annotations.length === 0
  ) {
    return clearComposerDraft(draftsByThreadId, threadId);
  }
  return { ...draftsByThreadId, [threadId]: nextDraft };
}

function hasSkillPrefix(current: DraftSkill[], submitted: DraftSkill[]) {
  return submitted.every(
    (skill, index) =>
      current[index]?.name === skill.name &&
      current[index]?.path === skill.path,
  );
}

function hasImagePrefix(current: ComposerImage[], submitted: ComposerImage[]) {
  return submitted.every(
    (image, index) => current[index]?.id === image.id,
  );
}

export function isClearComposerCommand(draft: ComposerDraft) {
  return (
    draft.text.trim() === "/clear" &&
    draft.skills.length === 0 &&
    draft.images.length === 0 &&
    (draft.files?.length ?? 0) === 0 &&
    (draft.annotations?.length ?? 0) === 0
  );
}

/// Shared emptiness check: trailing whitespace alone is not content.
export function hasComposerContent(
  draft: Pick<ComposerDraft, "text" | "images" | "files" | "skills" | "annotations">,
) {
  return (
    draft.text.trim().length > 0 ||
    draft.images.length > 0 ||
    draft.skills.length > 0 ||
    (draft.files?.length ?? 0) > 0 ||
    (draft.annotations?.length ?? 0) > 0
  );
}

export function isCompactComposerCommand(draft: ComposerDraft) {
  return (
    draft.text.trim() === "/compact" &&
    draft.skills.length === 0 &&
    draft.images.length === 0 &&
    (draft.files?.length ?? 0) === 0 &&
    (draft.annotations?.length ?? 0) === 0
  );
}

export function parseGoalComposerCommand(
  draft: ComposerDraft,
): GoalComposerCommand | null {
  if (
    draft.skills.length > 0 ||
    draft.images.length > 0 ||
    (draft.files?.length ?? 0) > 0 ||
    (draft.annotations?.length ?? 0) > 0
  ) {
    return null;
  }

  const text = draft.text.trim();
  const command = text.toLowerCase();
  if (command === "/goal") {
    return { type: "invalid", message: new UiError("Enter a goal objective.",
      () => getTranslator("composer")("enterGoal")) };
  }
  if (command === "/cancel-goal") {
    return { type: "clear" };
  }

  return (
    parseExactGoalAction(command) ??
    parseGoalObjective(text)
  );
}

function parseExactGoalAction(command: string): GoalComposerCommand | null {
  switch (command) {
    case "/goal pause":
      return { type: "status", status: "paused" };
    case "/goal resume":
      return { type: "status", status: "active" };
    case "/goal cancel":
    case "/goal clear":
      return { type: "clear" };
    default:
      return null;
  }
}

function parseGoalObjective(text: string): GoalComposerCommand | null {
  if (!text.toLowerCase().startsWith("/goal ")) {
    return null;
  }

  const objective = text.slice("/goal ".length).trim();
  if (!objective) {
    return null;
  }

  return { type: "set", objective, status: "active" };
}
