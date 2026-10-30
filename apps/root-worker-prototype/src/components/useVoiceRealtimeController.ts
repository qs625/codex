import {
  useCallback,
  useEffect,
  useLayoutEffect,
  useRef,
  useState,
} from "react";

import {
  appendVoiceTranscriptDelta,
  buildVoiceDraft,
  finalizeVoiceTranscriptSegment,
  type VoiceDraftState,
} from "../lib/voiceInput";
import {
  beginVoiceCaptureStop,
  type ActiveVoiceSession,
} from "../lib/voiceCaptureState";
import type {
  ThreadRealtimeClosedNotification,
  ThreadRealtimeErrorNotification,
  ThreadRealtimeSdpNotification,
  ThreadRealtimeStartedNotification,
  ThreadRealtimeTranscriptDeltaNotification,
  ThreadRealtimeTranscriptDoneNotification,
  VoiceCaptureStatus,
} from "../types";

export type VoiceRealtimeNotification =
  | {
      method: "thread/realtime/started";
      notification: ThreadRealtimeStartedNotification;
    }
  | {
      method: "thread/realtime/sdp";
      notification: ThreadRealtimeSdpNotification;
    }
  | {
      method: "thread/realtime/transcript/delta";
      notification: ThreadRealtimeTranscriptDeltaNotification;
    }
  | {
      method: "thread/realtime/transcript/done";
      notification: ThreadRealtimeTranscriptDoneNotification;
    }
  | {
      method: "thread/realtime/error";
      notification: ThreadRealtimeErrorNotification;
    }
  | {
      method: "thread/realtime/closed";
      notification: ThreadRealtimeClosedNotification;
    };

type VoiceFinalTranscriptTimer = {
  clearTimeout: (timer: ReturnType<typeof window.setTimeout>) => void;
  setTimeout: (
    callback: () => void,
    timeoutMs: number,
  ) => ReturnType<typeof window.setTimeout>;
};

export function createVoiceFinalTranscriptWaiters(
  timer: VoiceFinalTranscriptTimer,
) {
  const waiters = new Map<string, Set<() => void>>();

  const resolve = (threadId: string) => {
    const pending = waiters.get(threadId);
    if (!pending) {
      return;
    }
    waiters.delete(threadId);
    for (const finish of pending) {
      finish();
    }
  };

  const wait = (
    threadId: string,
    hasLiveTranscript: boolean,
    timeoutMs: number,
  ) => {
    if (!hasLiveTranscript) {
      return Promise.resolve();
    }

    return new Promise<void>((resolveWait) => {
      let settled = false;
      const finish = () => {
        if (settled) {
          return;
        }
        settled = true;
        timer.clearTimeout(timeout);
        const pending = waiters.get(threadId);
        pending?.delete(finish);
        if (pending?.size === 0) {
          waiters.delete(threadId);
        }
        resolveWait();
      };
      const timeout = timer.setTimeout(finish, timeoutMs);
      const pending = waiters.get(threadId) ?? new Set<() => void>();
      pending.add(finish);
      waiters.set(threadId, pending);
    });
  };

  return { resolve, wait };
}

export function cleanupVoiceTransportResources(
  peerConnection: Pick<RTCPeerConnection, "close"> | null,
  mediaStream: Pick<MediaStream, "getTracks"> | null,
) {
  peerConnection?.close();
  if (mediaStream) {
    for (const track of mediaStream.getTracks()) {
      track.stop();
    }
  }
}

export function voiceNotificationMatchesSession(
  session: ActiveVoiceSession | null,
  threadId: string,
) {
  return session?.threadId === threadId;
}

export function useVoiceRealtimeController({
  draft,
  formatError,
  onApplyDraftText,
  onStart,
  selectedThreadId,
}: {
  draft: string;
  formatError: (error: unknown) => string;
  onApplyDraftText: (threadId: string, text: string) => void;
  onStart: () => void;
  selectedThreadId: string | null;
}) {
  const [status, setStatus] = useState<VoiceCaptureStatus>("idle");
  const [message, setMessage] = useState<string | null>(null);
  const sessionRef = useRef<ActiveVoiceSession | null>(null);
  const draftStateRef = useRef<VoiceDraftState | null>(null);
  const peerConnectionRef = useRef<RTCPeerConnection | null>(null);
  const mediaStreamRef = useRef<MediaStream | null>(null);
  const eventsChannelRef = useRef<RTCDataChannel | null>(null);
  const onApplyDraftTextRef = useRef(onApplyDraftText);
  const onStartRef = useRef(onStart);
  const finalTranscriptWaitersRef = useRef(
    createVoiceFinalTranscriptWaiters({
      clearTimeout: (timer) => window.clearTimeout(timer),
      setTimeout: (callback, timeoutMs) =>
        window.setTimeout(callback, timeoutMs),
    }),
  );

  useLayoutEffect(() => {
    onApplyDraftTextRef.current = onApplyDraftText;
    onStartRef.current = onStart;
  }, [onApplyDraftText, onStart]);

  const cleanupTransport = useCallback(() => {
    eventsChannelRef.current = null;
    cleanupVoiceTransportResources(
      peerConnectionRef.current,
      mediaStreamRef.current,
    );
    peerConnectionRef.current = null;
    mediaStreamRef.current = null;
  }, []);

  const clearSession = useCallback(
    (nextStatus: VoiceCaptureStatus, nextMessage: string | null) => {
      const threadId = sessionRef.current?.threadId;
      cleanupTransport();
      sessionRef.current = null;
      draftStateRef.current = null;
      if (threadId) {
        finalTranscriptWaitersRef.current.resolve(threadId);
      }
      setStatus(nextStatus);
      setMessage(nextMessage);
    },
    [cleanupTransport],
  );

  const syncDraftState = useCallback((nextState: VoiceDraftState) => {
    draftStateRef.current = nextState;
    const threadId = sessionRef.current?.threadId;
    if (threadId) {
      onApplyDraftTextRef.current(threadId, buildVoiceDraft(nextState));
    }
  }, []);

  const waitForFinalTranscript = useCallback(
    (threadId: string, timeoutMs: number) =>
      finalTranscriptWaitersRef.current.wait(
        threadId,
        Boolean(draftStateRef.current?.liveSegment.trim()),
        timeoutMs,
      ),
    [],
  );

  const start = useCallback(async () => {
    if (
      !selectedThreadId ||
      sessionRef.current ||
      !navigator.mediaDevices?.getUserMedia ||
      typeof RTCPeerConnection === "undefined"
    ) {
      if (
        !navigator.mediaDevices?.getUserMedia ||
        typeof RTCPeerConnection === "undefined"
      ) {
        setStatus("error");
        setMessage("Voice input is not supported in this renderer.");
      }
      return;
    }

    onStartRef.current();
    setStatus("requesting");
    setMessage("Requesting microphone access…");
    const threadId = selectedThreadId;

    try {
      const microphoneAccess =
        await window.codexDesktop.requestMicrophoneAccess();
      if (!microphoneAccess.granted) {
        setStatus("error");
        setMessage(
          `Microphone access is ${microphoneAccess.status}. Enable it in System Settings.`,
        );
        return;
      }

      const mediaStream = await navigator.mediaDevices.getUserMedia({
        audio: true,
      });
      const peerConnection = new RTCPeerConnection();

      mediaStreamRef.current = mediaStream;
      peerConnectionRef.current = peerConnection;
      sessionRef.current = {
        threadId,
        status: "connecting",
      };
      draftStateRef.current = {
        baseDraft: draft,
        committedSegments: [],
        liveSegment: "",
      };

      peerConnection.onconnectionstatechange = () => {
        if (!voiceNotificationMatchesSession(sessionRef.current, threadId)) {
          return;
        }
        if (peerConnection.connectionState === "connected") {
          setStatus("listening");
          setMessage("Listening… tap stop when finished.");
          return;
        }
        if (
          peerConnection.connectionState === "failed" ||
          peerConnection.connectionState === "disconnected"
        ) {
          clearSession(
            "error",
            `Voice connection ${peerConnection.connectionState}.`,
          );
        }
      };

      for (const track of mediaStream.getAudioTracks()) {
        peerConnection.addTrack(track, mediaStream);
      }

      const eventsChannel = peerConnection.createDataChannel("oai-events");
      eventsChannelRef.current = eventsChannel;

      const offer = await peerConnection.createOffer();
      await peerConnection.setLocalDescription(offer);

      const sdp = peerConnection.localDescription?.sdp;
      if (!sdp) {
        throw new Error("Failed to prepare a realtime voice session.");
      }

      setStatus("connecting");
      setMessage("Connecting voice input…");

      await window.codexDesktop.startRealtime({
        threadId,
        outputModality: "text",
        transport: {
          type: "webrtc",
          sdp,
        },
      });
    } catch (voiceError) {
      clearSession("error", formatError(voiceError));
    }
  }, [clearSession, draft, formatError, selectedThreadId]);

  const stop = useCallback(
    async (
      threadId = sessionRef.current?.threadId,
      silent = false,
    ) => {
      const pendingStop = beginVoiceCaptureStop(threadId, silent);
      if (!pendingStop) {
        return;
      }

      sessionRef.current = pendingStop.nextSession;
      setStatus(pendingStop.nextStatus);
      setMessage(pendingStop.nextMessage);

      const eventsChannel = eventsChannelRef.current;
      if (eventsChannel?.readyState === "open") {
        try {
          const finalTranscript = waitForFinalTranscript(
            pendingStop.nextSession.threadId,
            3500,
          );
          eventsChannel.send(
            JSON.stringify({ type: "input_audio_buffer.commit" }),
          );
          await finalTranscript;
        } catch (commitError) {
          clearSession("error", formatError(commitError));
          return;
        }
      }

      try {
        await window.codexDesktop.stopRealtime({
          threadId: pendingStop.nextSession.threadId,
        });
        cleanupTransport();
      } catch (stopError) {
        clearSession("error", formatError(stopError));
      }
    },
    [clearSession, cleanupTransport, formatError, waitForFinalTranscript],
  );

  const toggle = useCallback(() => {
    if (sessionRef.current) {
      void stop();
      return;
    }
    void start();
  }, [start, stop]);

  const onDraftChanged = useCallback(
    (value: string) => {
      if (
        voiceNotificationMatchesSession(
          sessionRef.current,
          selectedThreadId ?? "",
        )
      ) {
        draftStateRef.current = {
          baseDraft: value,
          committedSegments: [],
          liveSegment: "",
        };
      }
    },
    [selectedThreadId],
  );

  const handleNotification = useCallback(
    (event: VoiceRealtimeNotification) => {
      const { notification } = event;
      if (
        !voiceNotificationMatchesSession(
          sessionRef.current,
          notification.threadId,
        )
      ) {
        return;
      }

      switch (event.method) {
        case "thread/realtime/started":
          sessionRef.current = {
            threadId: notification.threadId,
            status: "connecting",
          };
          setStatus("connecting");
          setMessage("Voice session started. Finalizing connection…");
          return;
        case "thread/realtime/sdp": {
          const peerConnection = peerConnectionRef.current;
          if (!peerConnection) {
            return;
          }
          void peerConnection
            .setRemoteDescription({
              type: "answer",
              sdp: event.notification.sdp,
            })
            .then(() => {
              if (
                !voiceNotificationMatchesSession(
                  sessionRef.current,
                  event.notification.threadId,
                )
              ) {
                return;
              }
              sessionRef.current = {
                threadId: event.notification.threadId,
                status: "listening",
              };
              setStatus("listening");
              setMessage("Listening… tap stop when finished.");
            })
            .catch((voiceError) => {
              clearSession("error", formatError(voiceError));
            });
          return;
        }
        case "thread/realtime/transcript/delta":
          if (
            event.notification.role !== "user" ||
            !draftStateRef.current
          ) {
            return;
          }
          syncDraftState(
            appendVoiceTranscriptDelta(
              draftStateRef.current,
              event.notification.delta,
            ),
          );
          return;
        case "thread/realtime/transcript/done":
          if (
            event.notification.role !== "user" ||
            !draftStateRef.current
          ) {
            return;
          }
          syncDraftState(
            finalizeVoiceTranscriptSegment(
              draftStateRef.current,
              event.notification.text,
            ),
          );
          finalTranscriptWaitersRef.current.resolve(
            event.notification.threadId,
          );
          return;
        case "thread/realtime/error":
          clearSession("error", event.notification.message);
          return;
        case "thread/realtime/closed":
          clearSession(
            "idle",
            event.notification.reason
              ? `Voice input ended: ${event.notification.reason}`
              : null,
          );
      }
    },
    [clearSession, formatError, syncDraftState],
  );

  useEffect(
    () => () => {
      cleanupTransport();
    },
    [cleanupTransport],
  );

  useEffect(() => {
    const activeSession = sessionRef.current;
    if (!activeSession || selectedThreadId === activeSession.threadId) {
      return;
    }
    void stop(activeSession.threadId, true);
  }, [selectedThreadId, stop]);

  return {
    handleNotification,
    message,
    onDraftChanged,
    status,
    toggle,
  };
}
