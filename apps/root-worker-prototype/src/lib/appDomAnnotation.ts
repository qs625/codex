export const APP_ANNOTATION_OWNER_ATTRIBUTE = "data-app-annotation-owner";

const MAX_DESCRIPTOR_TEXT = 512;
const MAX_ANCESTRY_HINTS = 5;

export function normalizeAppAnnotationComment(comment: string): string {
  return comment.trim();
}

export function normalizeLegacyAppDomSelectionIdentity(
  selection: { ordinal?: number; comment?: string },
  index: number,
  batchComment: string,
): { ordinal: number; comment: string } {
  return {
    ordinal:
      typeof selection.ordinal === "number" && selection.ordinal > 0
        ? selection.ordinal
        : index + 1,
    comment: selection.comment || batchComment,
  };
}

export function appAnnotationBatchComment(
  selections: Array<{ ordinal: number; comment: string }>,
): string {
  return selections
    .flatMap((selection) => {
      const comment = normalizeAppAnnotationComment(selection.comment);
      return comment ? [`#${selection.ordinal} ${comment}`] : [];
    })
    .join("\n")
    .slice(0, 1_200);
}

export function appAnnotationSnapshotKey(
  selections: Array<{
    id: string;
    ordinal: number;
    summary: string;
    comment: string;
    descriptor: AppDomAnnotationDescriptor;
  }>,
): string {
  return JSON.stringify(
    [...selections]
      .sort((left, right) => left.ordinal - right.ordinal)
      .map((selection) => ({
        ...selection,
        comment: normalizeAppAnnotationComment(selection.comment),
      })),
  );
}

type AppAnnotationSnapshotIdentity = {
  threadId: string;
  id: string;
  revision: number;
  selections: Parameters<typeof appAnnotationSnapshotKey>[0];
};

export function resolveAppAnnotationConfirmedConsumption({
  editingDraft,
  liveSnapshotKey,
  snapshotPresent,
  consumedAnnotations,
}: {
  editingDraft: AppAnnotationSnapshotIdentity | null;
  liveSnapshotKey: string;
  snapshotPresent: boolean;
  consumedAnnotations: AppAnnotationSnapshotIdentity[];
}): "close" | "detach-snapshot" | "ignore" {
  if (!editingDraft) {
    return "ignore";
  }
  const consumed = consumedAnnotations.some(
    (annotation) =>
      annotation.threadId === editingDraft.threadId &&
      annotation.id === editingDraft.id &&
      annotation.revision === editingDraft.revision,
  );
  if (!consumed) {
    return "ignore";
  }
  return snapshotPresent &&
    appAnnotationSnapshotKey(editingDraft.selections) === liveSnapshotKey
    ? "close"
    : "detach-snapshot";
}

export type AppDomAnnotationDescriptor = {
  surface: "morpheus_app";
  region: "conversation" | "projects" | "workspace" | "app_chrome";
  tag: string;
  role: string | null;
  label: string | null;
  textExcerpt: string | null;
  ancestryHints: string[];
};

export function appAnnotationTargetFromEvent(
  event: Pick<Event, "composedPath">,
  documentRef: Document = document,
): HTMLElement | null {
  const path = event.composedPath();
  if (path.some(isProtectedAnnotationNode)) {
    return null;
  }
  const target = path.find(
    (value): value is HTMLElement =>
      value instanceof documentRef.defaultView!.HTMLElement,
  );
  return target && isAnnotatableElement(target) ? target : null;
}

export function appAnnotationTargetFromPoint(
  x: number,
  y: number,
  documentRef: Document = document,
): HTMLElement | null {
  let target = documentRef.elementFromPoint(x, y);
  while (target instanceof documentRef.defaultView!.HTMLElement) {
    if (isProtectedAnnotationNode(target)) {
      return null;
    }
    if (isAnnotatableElement(target)) {
      return target;
    }
    target = target.parentElement;
  }
  return null;
}

export function describeAppAnnotationElement(
  element: HTMLElement,
): AppDomAnnotationDescriptor {
  return {
    surface: "morpheus_app",
    region: annotationRegion(element),
    tag: element.tagName.toLowerCase().slice(0, 64),
    role: boundedNullable(element.getAttribute("role"), 100),
    label: accessibleLabel(element),
    textExcerpt: boundedNullable(
      element.innerText || element.textContent || "",
      MAX_DESCRIPTOR_TEXT,
    ),
    ancestryHints: ancestryHints(element),
  };
}

export function resolveAppAnnotationElement(
  descriptor: AppDomAnnotationDescriptor,
  documentRef: Document = document,
): HTMLElement | null {
  const candidates = Array.from(
    documentRef.querySelectorAll<HTMLElement>(descriptor.tag),
  ).filter((element) => {
    if (!isAnnotatableElement(element)) {
      return false;
    }
    const candidate = describeAppAnnotationElement(element);
    return (
      candidate.surface === descriptor.surface &&
      candidate.region === descriptor.region &&
      candidate.tag === descriptor.tag &&
      candidate.role === descriptor.role &&
      candidate.label === descriptor.label &&
      candidate.textExcerpt === descriptor.textExcerpt &&
      candidate.ancestryHints.length === descriptor.ancestryHints.length &&
      candidate.ancestryHints.every(
        (hint, index) => hint === descriptor.ancestryHints[index],
      )
    );
  });
  return candidates.length === 1 ? candidates[0] : null;
}

export function isProtectedAnnotationNode(value: EventTarget | null): boolean {
  if (!(value instanceof Element)) {
    return false;
  }
  return Boolean(value.closest(`[${APP_ANNOTATION_OWNER_ATTRIBUTE}]`));
}

export function isAnnotatableElement(element: HTMLElement): boolean {
  const documentRef = element.ownerDocument;
  if (
    isProtectedAnnotationNode(element) ||
    element === documentRef.documentElement ||
    element === documentRef.body
  ) {
    return false;
  }
  const style = element.ownerDocument.defaultView?.getComputedStyle(element);
  const rect = element.getBoundingClientRect();
  return (
    style?.display !== "none" &&
    style?.visibility !== "hidden" &&
    rect.width > 0 &&
    rect.height > 0
  );
}

function annotationRegion(
  element: HTMLElement,
): AppDomAnnotationDescriptor["region"] {
  if (
    element.closest(
      '[data-testid*="conversation"], [data-testid*="message"], .conversation, .message',
    )
  ) {
    return "conversation";
  }
  if (
    element.closest(
      '[data-testid*="project"], [data-testid*="sidebar"], .project-list, .sidebar',
    )
  ) {
    return "projects";
  }
  if (
    element.closest(
      '[data-testid*="workspace"], [role="tablist"], .workspace, .object-tabs',
    )
  ) {
    return "workspace";
  }
  return "app_chrome";
}

function accessibleLabel(element: HTMLElement): string | null {
  return boundedNullable(
    element.getAttribute("aria-label") ||
      element.getAttribute("title") ||
      (element instanceof HTMLInputElement ? element.value : "") ||
      "",
    256,
  );
}

function ancestryHints(element: HTMLElement): string[] {
  const hints: string[] = [];
  let current: HTMLElement | null = element;
  while (current && hints.length < MAX_ANCESTRY_HINTS) {
    const tag = current.tagName.toLowerCase();
    const role = current.getAttribute("role");
    const testId = current.getAttribute("data-testid");
    const hint = [
      tag,
      role ? `role=${bounded(role, 80)}` : "",
      testId ? `testid=${bounded(testId, 120)}` : "",
    ]
      .filter(Boolean)
      .join("[");
    hints.push(hint.endsWith("[") ? hint.slice(0, -1) : hint);
    current = current.parentElement;
  }
  return hints;
}

function boundedNullable(value: string | null, length: number): string | null {
  const normalized = (value ?? "").replace(/\s+/g, " ").trim();
  return normalized ? bounded(normalized, length) : null;
}

function bounded(value: string, length: number): string {
  return value.slice(0, length);
}
