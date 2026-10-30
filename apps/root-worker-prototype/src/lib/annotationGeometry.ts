export const ANNOTATION_EDITOR_GAP = 8;
export const ANNOTATION_VIEWPORT_MARGIN = 12;

export type AnnotationRect = {
  x: number;
  y: number;
  width: number;
  height: number;
};

export type AnnotationEditorPlacement = {
  left: number;
  top: number;
  arrowLeft: number;
  placement: "above" | "below";
};

export function positionAnnotationEditor({
  target,
  editorWidth,
  editorHeight,
  viewportWidth,
  viewportHeight,
}: {
  target: AnnotationRect;
  editorWidth: number;
  editorHeight: number;
  viewportWidth: number;
  viewportHeight: number;
}): AnnotationEditorPlacement {
  const maxLeft = Math.max(
    ANNOTATION_VIEWPORT_MARGIN,
    viewportWidth - editorWidth - ANNOTATION_VIEWPORT_MARGIN,
  );
  const left = clamp(
    target.x,
    ANNOTATION_VIEWPORT_MARGIN,
    maxLeft,
  );
  const below = target.y + target.height + ANNOTATION_EDITOR_GAP;
  const fitsBelow =
    below + editorHeight <= viewportHeight - ANNOTATION_VIEWPORT_MARGIN;
  const placement = fitsBelow ? "below" : "above";
  const desiredTop = fitsBelow
    ? below
    : target.y - editorHeight - ANNOTATION_EDITOR_GAP;
  const maxTop = Math.max(
    ANNOTATION_VIEWPORT_MARGIN,
    viewportHeight - editorHeight - ANNOTATION_VIEWPORT_MARGIN,
  );
  const top = clamp(
    desiredTop,
    ANNOTATION_VIEWPORT_MARGIN,
    maxTop,
  );
  const targetCenter = target.x + target.width / 2;
  const arrowLeft = clamp(
    targetCenter - left - 8,
    ANNOTATION_VIEWPORT_MARGIN,
    Math.max(ANNOTATION_VIEWPORT_MARGIN, editorWidth - 28),
  );
  return { left, top, arrowLeft, placement };
}

function clamp(value: number, minimum: number, maximum: number) {
  return Math.max(minimum, Math.min(value, maximum));
}
