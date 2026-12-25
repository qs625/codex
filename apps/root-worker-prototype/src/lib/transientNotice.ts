// Framework-free timer helper for transient UI notices (e.g. the config
// "saved" confirmation). Keeps one timer at a time so re-showing resets the
// countdown, and lets callers cancel on edit / new save / unmount.
export const SAVED_NOTICE_DURATION_MS = 3500;

export type TimerHandle = ReturnType<typeof setTimeout>;

export type TransientNoticeTimer = {
  /** Start (or restart) the countdown; onExpire runs once it elapses. */
  show: () => void;
  /** Cancel a pending countdown without running onExpire. */
  clear: () => void;
  /** Cancel and release; safe to call on unmount. */
  dispose: () => void;
};

export function createTransientNoticeTimer(options: {
  onExpire: () => void;
  delayMs?: number;
  schedule?: (callback: () => void, ms: number) => TimerHandle;
  cancel?: (handle: TimerHandle) => void;
}): TransientNoticeTimer {
  const delayMs = options.delayMs ?? SAVED_NOTICE_DURATION_MS;
  const schedule = options.schedule ?? ((callback, ms) => setTimeout(callback, ms));
  const cancel = options.cancel ?? ((handle) => clearTimeout(handle));
  let timer: TimerHandle | null = null;

  const clear = () => {
    if (timer != null) {
      cancel(timer);
      timer = null;
    }
  };
  const show = () => {
    clear();
    timer = schedule(() => {
      timer = null;
      options.onExpire();
    }, delayMs);
  };
  return { show, clear, dispose: clear };
}
