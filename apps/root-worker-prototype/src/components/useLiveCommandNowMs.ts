import { useEffect, useState } from "react";

/**
 * Re-renders while `enabled` so the Thread analysis "Live Commands" section can
 * re-evaluate the 10s threshold as commands age past it. The panel only shows
 * commands that outlive the `exec_command` wait window, so without a clock a
 * command that crosses the threshold while the panel is open would never show
 * up until the next thread event.
 */
export const LIVE_COMMAND_CLOCK_INTERVAL_MS = 1_000;

export function useLiveCommandNowMs(enabled: boolean): number {
  const [nowMs, setNowMs] = useState(() => Date.now());
  useEffect(() => {
    if (!enabled) {
      return;
    }
    setNowMs(Date.now());
    const timer = setInterval(() => setNowMs(Date.now()), LIVE_COMMAND_CLOCK_INTERVAL_MS);
    return () => clearInterval(timer);
  }, [enabled]);
  return nowMs;
}
