"use strict";

function delay(milliseconds, { unref = false } = {}) {
  return new Promise((resolve) => {
    const timer = setTimeout(resolve, milliseconds);
    if (unref) {
      timer.unref?.();
    }
  });
}

module.exports = { delay };
