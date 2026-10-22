import test from "node:test";
import assert from "node:assert/strict";

import {
  LEFT_PANEL_WIDTH_RATIO,
  RIGHT_PANEL_WIDTH_RATIO,
  clampPanelWidth,
  widthFromRatio,
} from "./panelSizing";

test("right panel clamps to the wider half-viewport maximum", () => {
  const viewportWidth = 1_728;

  assert.equal(clampPanelWidth(800, viewportWidth, "right"), 800);
  assert.equal(clampPanelWidth(864, viewportWidth, "right"), 864);
  assert.equal(clampPanelWidth(1_000, viewportWidth, "right"), 864);
  assert.equal(clampPanelWidth(865, 1_729, "right"), 865);
  assert.equal(clampPanelWidth(866, 1_729, "right"), 865);
});

test("right panel keeps its minimum and reclamps when the viewport shrinks", () => {
  assert.equal(clampPanelWidth(100, 1_728, "right"), 380);
  assert.equal(clampPanelWidth(864, 1_200, "right"), 600);
});

test("left panel sizing remains independent", () => {
  const viewportWidth = 1_728;

  assert.equal(clampPanelWidth(100, viewportWidth, "left"), 225);
  assert.equal(clampPanelWidth(1_000, viewportWidth, "left"), 588);
});

test("default panel ratios remain unchanged", () => {
  assert.equal(LEFT_PANEL_WIDTH_RATIO, 0.17);
  assert.equal(RIGHT_PANEL_WIDTH_RATIO, 0.31);
  assert.equal(widthFromRatio(1_728, RIGHT_PANEL_WIDTH_RATIO), 536);
});
