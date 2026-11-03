"use strict";

function appendBoundedLineFrames(
  remainder,
  chunk,
  maxFrameBytes,
  errorMessage,
) {
  const previous = Buffer.isBuffer(remainder)
    ? remainder
    : Buffer.from(remainder ?? "");
  const incoming = Buffer.isBuffer(chunk) ? chunk : Buffer.from(chunk);
  const combined =
    previous.length === 0
      ? incoming
      : Buffer.concat([previous, incoming], previous.length + incoming.length);
  const frames = [];
  let offset = 0;
  while (true) {
    const newline = combined.indexOf(10, offset);
    if (newline < 0) {
      break;
    }
    const length = newline - offset;
    if (length > maxFrameBytes) {
      throw new Error(errorMessage);
    }
    frames.push(combined.subarray(offset, newline));
    offset = newline + 1;
  }
  const nextRemainder = combined.subarray(offset);
  if (nextRemainder.length > maxFrameBytes) {
    throw new Error(errorMessage);
  }
  return { frames, remainder: nextRemainder };
}

module.exports = {
  appendBoundedLineFrames,
};
