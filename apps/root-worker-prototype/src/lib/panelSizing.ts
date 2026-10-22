export type ResizablePanel = "left" | "right";

export const LEFT_PANEL_WIDTH_RATIO = 0.17;
export const RIGHT_PANEL_WIDTH_RATIO = 0.31;

const LEFT_PANEL_MIN_RATIO = 0.13;
const LEFT_PANEL_MAX_RATIO = 0.34;
const RIGHT_PANEL_MIN_RATIO = 0.22;
const RIGHT_PANEL_MAX_RATIO = 0.5;

export function widthFromRatio(viewportWidth: number, ratio: number) {
  return Math.round(viewportWidth * ratio);
}

export function clampPanelWidth(
  value: number,
  viewportWidth: number,
  panel: ResizablePanel,
) {
  const min =
    panel === "left"
      ? widthFromRatio(viewportWidth, LEFT_PANEL_MIN_RATIO)
      : widthFromRatio(viewportWidth, RIGHT_PANEL_MIN_RATIO);
  const max =
    panel === "left"
      ? widthFromRatio(viewportWidth, LEFT_PANEL_MAX_RATIO)
      : widthFromRatio(viewportWidth, RIGHT_PANEL_MAX_RATIO);
  return Math.min(max, Math.max(min, value));
}
