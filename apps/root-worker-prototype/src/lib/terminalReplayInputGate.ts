/**
 * Explicit "history is being replayed" state for the terminal input path.
 *
 * xterm answers terminal queries (OSC 10/11 color reports, CPR, DA1, …) by
 * emitting them through `onData`/`onBinary`. When those query sequences arrive
 * inside replayed history, xterm's answers must not be forwarded to the PTY as
 * if the user typed them. The gate is a reference count so multi-chunk replays
 * stay closed until the *last* chunk has been parsed.
 *
 * The gate is bound to a single terminal instance: it is reset when that
 * terminal is created and disposed, so a cancelled/interrupted replay can never
 * leave a later terminal permanently stuck in the "replaying" state.
 */
export type TerminalReplayInputGate = {
  /** True while at least one replay write is still being parsed by xterm. */
  isReplaying: () => boolean;
  /**
   * Mark a replay write as in flight. Call the returned release exactly once
   * from the xterm `write` callback. Repeated releases are ignored so a
   * misbehaving callback cannot drive the count negative.
   */
  beginReplay: () => () => void;
  /** Drop any in-flight replay marks, e.g. when the terminal is disposed. */
  reset: () => void;
};

export function createTerminalReplayInputGate(): TerminalReplayInputGate {
  let pending = 0;
  return {
    isReplaying: () => pending > 0,
    beginReplay: () => {
      pending += 1;
      let released = false;
      return () => {
        if (released) {
          return;
        }
        released = true;
        pending = Math.max(0, pending - 1);
      };
    },
    reset: () => {
      pending = 0;
    },
  };
}
