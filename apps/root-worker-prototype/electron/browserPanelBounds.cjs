function normalizeBrowserBoundsUpdate(bounds, currentSequence = null) {
  const sequence = normalizeBrowserBoundsSequence(bounds?.sequence);
  if (
    sequence !== null &&
    currentSequence !== null &&
    sequence < currentSequence
  ) {
    return {
      apply: false,
      bounds: null,
      sequence: currentSequence,
    };
  }

  return {
    apply: true,
    bounds: {
      x: normalizeBrowserBoundValue(bounds?.x),
      y: normalizeBrowserBoundValue(bounds?.y),
      width: normalizeBrowserBoundValue(bounds?.width),
      height: normalizeBrowserBoundValue(bounds?.height),
    },
    sequence: sequence ?? currentSequence,
  };
}

// Infinity and NaN must never reach Electron's setBounds (it throws
// RangeError); non-finite input falls back to 0.
function normalizeBrowserBoundValue(value) {
  const number = Number(value);
  return Number.isFinite(number) ? Math.max(0, Math.round(number)) : 0;
}

function normalizeBrowserBoundsSequence(sequence) {
  const value = Number(sequence);
  return Number.isSafeInteger(value) && value > 0 ? value : null;
}

function browserPanelBoundsAreVisible(bounds) {
  return (
    Number(bounds?.width) > 0 &&
    Number(bounds?.height) > 0
  );
}

module.exports = {
  browserPanelBoundsAreVisible,
  normalizeBrowserBoundsUpdate,
};
