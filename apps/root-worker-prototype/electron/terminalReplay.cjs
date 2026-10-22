const MAX_TERMINAL_REPLAY_BYTES = 1024 * 1024;

function createBoundedTerminalReplay(initial = Buffer.alloc(0)) {
  const bytes = Buffer.isBuffer(initial) ? initial : Buffer.from(initial);
  const tail =
    bytes.length > MAX_TERMINAL_REPLAY_BYTES
      ? bytes.subarray(bytes.length - MAX_TERMINAL_REPLAY_BYTES)
      : bytes;
  return {
    chunks: tail.length > 0 ? [tail] : [],
    headIndex: 0,
    byteLength: tail.length,
  };
}

function createTerminalReplayState(initial = Buffer.alloc(0)) {
  const bytes = Buffer.isBuffer(initial) ? initial : Buffer.from(initial);
  return {
    replay: createBoundedTerminalReplay(bytes),
    replayTruncated: bytes.length > MAX_TERMINAL_REPLAY_BYTES,
  };
}

function appendBoundedTerminalReplay(replay, delta) {
  if (delta.length === 0) {
    return false;
  }
  if (delta.length >= MAX_TERMINAL_REPLAY_BYTES) {
    replay.chunks = [
      delta.subarray(delta.length - MAX_TERMINAL_REPLAY_BYTES),
    ];
    replay.headIndex = 0;
    replay.byteLength = MAX_TERMINAL_REPLAY_BYTES;
    return true;
  }

  replay.chunks.push(delta);
  replay.byteLength += delta.length;
  let excess = replay.byteLength - MAX_TERMINAL_REPLAY_BYTES;
  while (excess > 0) {
    const head = replay.chunks[replay.headIndex];
    if (head.length <= excess) {
      replay.headIndex += 1;
      replay.byteLength -= head.length;
      excess -= head.length;
      continue;
    }
    replay.chunks[replay.headIndex] = head.subarray(excess);
    replay.byteLength -= excess;
    excess = 0;
  }
  if (
    replay.headIndex > 64 &&
    replay.headIndex * 2 >= replay.chunks.length
  ) {
    replay.chunks = replay.chunks.slice(replay.headIndex);
    replay.headIndex = 0;
  }
  return replay.byteLength === MAX_TERMINAL_REPLAY_BYTES;
}

function materializeTerminalReplay(replay) {
  if (!replay || replay.byteLength === 0) {
    return Buffer.alloc(0);
  }
  const chunks =
    replay.headIndex === 0
      ? replay.chunks
      : replay.chunks.slice(replay.headIndex);
  return chunks.length === 1
    ? chunks[0]
    : Buffer.concat(chunks, replay.byteLength);
}

function replayBufferFromDescriptor(descriptor) {
  const replay = descriptor.replayBase64
    ? Buffer.from(descriptor.replayBase64, "base64")
    : Buffer.alloc(0);
  if (!descriptor.replayTruncated) {
    return replay;
  }
  return terminalSafeTruncatedReplay(replay);
}

function terminalSafeTruncatedReplay(replay) {
  if (!Buffer.isBuffer(replay) || replay.length === 0) {
    return Buffer.alloc(0);
  }
  const cr = replay.indexOf(0x0d);
  const lf = replay.indexOf(0x0a);
  const boundary = cr === -1 ? lf : lf === -1 ? cr : Math.min(cr, lf);
  if (boundary === -1) {
    return Buffer.alloc(0);
  }
  let start = boundary + 1;
  if (replay[boundary] === 0x0d && replay[start] === 0x0a) {
    start += 1;
  }
  return replay.subarray(start);
}

function appendTerminalOutput(tab, deltaBase64, sequence) {
  if (Number.isInteger(sequence)) {
    if (Number.isInteger(tab.lastSequence) && sequence <= tab.lastSequence) {
      return false;
    }
    if (Number.isInteger(tab.lastSequence) && sequence > tab.lastSequence + 1) {
      tab.hasSequenceGap = true;
      tab.replayTruncated = true;
    }
    tab.lastSequence = sequence;
  }
  const delta = Buffer.from(deltaBase64, "base64");
  if (delta.length === 0) {
    return false;
  }
  const previousReplayLength = tab.replay.byteLength;
  appendBoundedTerminalReplay(tab.replay, delta);
  if (previousReplayLength + delta.length > MAX_TERMINAL_REPLAY_BYTES) {
    tab.replayTruncated = true;
  }
  if (tab.status === "starting") {
    tab.status = "running";
  }
  tab.backgroundActivity = true;
  return true;
}

function commandOutputCacheKey(threadId, commandItemId) {
  if (
    typeof threadId !== "string" ||
    threadId.length === 0 ||
    typeof commandItemId !== "string" ||
    commandItemId.length === 0
  ) {
    return null;
  }
  return `${threadId}\0${commandItemId}`;
}

function appendCommandOutputCache(
  state,
  threadId,
  commandItemId,
  deltaBase64,
  sequence,
) {
  const key = commandOutputCacheKey(threadId, commandItemId);
  if (!key || !deltaBase64) {
    return null;
  }
  let entry = state.commandOutputCache.get(key);
  if (!entry) {
    entry = {
      replay: createBoundedTerminalReplay(),
      firstSequence: null,
      lastSequence: null,
      replayTruncated: false,
      hasSequenceGap: false,
    };
    state.commandOutputCache.set(key, entry);
  }
  if (Number.isInteger(sequence) && !Number.isInteger(entry.firstSequence)) {
    entry.firstSequence = sequence;
  }
  if (!appendTerminalOutput(entry, deltaBase64, sequence)) {
    return entry;
  }
  return entry;
}

function applyCommandOutputCacheToDescriptor(state, descriptor) {
  const key = commandOutputCacheKey(
    descriptor.threadId,
    descriptor.commandItemId,
  );
  if (!key) {
    return descriptor;
  }
  const entry = state.commandOutputCache.get(key);
  if (!entry || entry.replay.byteLength === 0) {
    return descriptor;
  }
  const descriptorSequence = normalizeSequence(
    descriptor.replayThroughSequence,
  );
  const cacheSequence = normalizeSequence(entry.lastSequence);
  if (descriptor.replayBase64 && descriptorSequence >= cacheSequence) {
    return descriptor;
  }
  if (descriptor.replayBase64) {
    const cacheReplay = materializeTerminalReplay(entry.replay);
    const firstCacheSequence = Number.isInteger(entry.firstSequence)
      ? entry.firstSequence
      : null;
    if (firstCacheSequence === descriptorSequence + 1) {
      const descriptorReplay = Buffer.from(descriptor.replayBase64, "base64");
      const combinedReplay = createBoundedTerminalReplay(descriptorReplay);
      appendBoundedTerminalReplay(combinedReplay, cacheReplay);
      return {
        ...descriptor,
        replayBase64:
          materializeTerminalReplay(combinedReplay).toString("base64"),
        replayTruncated:
          Boolean(descriptor.replayTruncated) ||
          Boolean(entry.replayTruncated) ||
          descriptorReplay.length + cacheReplay.length >
            MAX_TERMINAL_REPLAY_BYTES,
        replayThroughSequence: cacheSequence,
      };
    }
    if (firstCacheSequence !== 1) {
      return descriptor;
    }
  }
  const cacheReplay = materializeTerminalReplay(entry.replay);
  return {
    ...descriptor,
    replayBase64: cacheReplay.toString("base64"),
    replayTruncated:
      Boolean(descriptor.replayTruncated) ||
      Boolean(entry.replayTruncated) ||
      (Number.isInteger(entry.firstSequence) && entry.firstSequence > 1),
    replayThroughSequence: cacheSequence,
  };
}

function deleteCommandOutputCache(state, threadId, commandItemId) {
  const key = commandOutputCacheKey(threadId, commandItemId);
  if (!key) {
    return false;
  }
  return state.commandOutputCache.delete(key);
}

function normalizeSequence(value) {
  return Number.isSafeInteger(value) && value >= 0 ? value : 0;
}

module.exports = {
  MAX_TERMINAL_REPLAY_BYTES,
  appendBoundedTerminalReplay,
  appendCommandOutputCache,
  appendTerminalOutput,
  applyCommandOutputCacheToDescriptor,
  createBoundedTerminalReplay,
  createTerminalReplayState,
  deleteCommandOutputCache,
  materializeTerminalReplay,
  normalizeSequence,
  replayBufferFromDescriptor,
  terminalSafeTruncatedReplay,
};
