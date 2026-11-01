import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import test from "node:test";

import {
  cleanupVoiceTransportResources,
  createVoiceFinalTranscriptWaiters,
  voiceNotificationMatchesSession,
} from "./useVoiceRealtimeController";

test("final transcript waiters resolve exactly once on notification", async () => {
  const timerState: { scheduled: (() => void) | null } = { scheduled: null };
  let clearCount = 0;
  let resolutionCount = 0;
  const waiters = createVoiceFinalTranscriptWaiters({
    clearTimeout: () => {
      clearCount += 1;
    },
    setTimeout: (callback) => {
      timerState.scheduled = callback;
      return 1;
    },
  });

  const pending = waiters.wait("thread-1", true, 3_500).then(() => {
    resolutionCount += 1;
  });
  waiters.resolve("thread-1");
  waiters.resolve("thread-1");
  timerState.scheduled?.();
  await pending;

  assert.equal(resolutionCount, 1);
  assert.equal(clearCount, 1);
});

test("final transcript waiters resolve exactly once on timeout", async () => {
  const timerState: { scheduled: (() => void) | null } = { scheduled: null };
  let resolutionCount = 0;
  const waiters = createVoiceFinalTranscriptWaiters({
    clearTimeout: () => {},
    setTimeout: (callback) => {
      timerState.scheduled = callback;
      return 1;
    },
  });

  const pending = waiters.wait("thread-1", true, 3_500).then(() => {
    resolutionCount += 1;
  });
  assert.ok(timerState.scheduled);
  timerState.scheduled();
  timerState.scheduled();
  await pending;

  assert.equal(resolutionCount, 1);
});

test("final transcript wait skips timers without a live segment", async () => {
  let scheduled = false;
  const waiters = createVoiceFinalTranscriptWaiters({
    clearTimeout: () => {},
    setTimeout: () => {
      scheduled = true;
      return 1;
    },
  });

  await waiters.wait("thread-1", false, 3_500);
  assert.equal(scheduled, false);
});

test("voice transport cleanup closes the peer and stops every media track", () => {
  let peerCloseCount = 0;
  const stoppedTracks: string[] = [];

  cleanupVoiceTransportResources(
    {
      close: () => {
        peerCloseCount += 1;
      },
    },
    {
      getTracks: () =>
        [
          { stop: () => stoppedTracks.push("audio-1") },
          { stop: () => stoppedTracks.push("audio-2") },
        ],
    },
  );
  cleanupVoiceTransportResources(null, null);

  assert.equal(peerCloseCount, 1);
  assert.deepEqual(stoppedTracks, ["audio-1", "audio-2"]);
});

test("voice notifications are fenced to the active session thread", () => {
  assert.equal(
    voiceNotificationMatchesSession(
      { threadId: "thread-1", status: "listening" },
      "thread-1",
    ),
    true,
  );
  assert.equal(
    voiceNotificationMatchesSession(
      { threadId: "thread-1", status: "listening" },
      "thread-2",
    ),
    false,
  );
  assert.equal(voiceNotificationMatchesSession(null, "thread-1"), false);
});

test("App keeps one global subscription and delegates typed realtime events", () => {
  const appSource = readFileSync(new URL("../App.tsx", import.meta.url), "utf8");
  const controllerSource = readFileSync(
    new URL("./useVoiceRealtimeController.ts", import.meta.url),
    "utf8",
  );

  assert.equal(
    appSource.match(/window\.codexDesktop\.subscribe\(\(payload\)/g)?.length,
    1,
  );
  for (const method of [
    "started",
    "sdp",
    "transcript/delta",
    "transcript/done",
    "error",
    "closed",
  ]) {
    assert.match(
      appSource,
      new RegExp(
        `case "thread/realtime/${method}"[\\s\\S]*handleVoiceRealtimeNotification\\(\\{[\\s\\S]*method: "thread/realtime/${method}"`,
      ),
    );
  }
  assert.match(
    appSource,
    /function handleDraftChange\(value: string\)[\s\S]*updateSelectedComposerDraft\([\s\S]*handleVoiceDraftChanged\(value\)/,
  );
  assert.doesNotMatch(controllerSource, /codexDesktop\.subscribe\(/);
  assert.match(
    controllerSource,
    /const syncDraftState[\s\S]*onApplyDraftTextRef\.current\(threadId, buildVoiceDraft\(nextState\)\)/,
  );
  assert.match(
    controllerSource,
    /case "thread\/realtime\/transcript\/delta"[\s\S]*appendVoiceTranscriptDelta\(/,
  );
  assert.match(
    controllerSource,
    /finalizeVoiceTranscriptSegment\([\s\S]*finalTranscriptWaitersRef\.current\.resolve/,
  );
});
