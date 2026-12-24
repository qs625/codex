// Snapshot hook for the cloud agent list.
//
// Kept out of the lazily loaded create wizard so App can read the sidebar tree
// without pulling the wizard (and its QR-code dependency) into the first-paint
// bundle.

import { useCallback, useEffect, useRef, useState } from "react";

import type { CloudAgentApi, CloudAgentRow } from "./cloudAgent";
import {
  shouldPollCloudAgentSnapshot,
  startCloudAgentSnapshotPoll,
  type CloudAgentSnapshotActivity,
} from "./cloudAgentSnapshotPoll";

type CloudAgentSnapshot = {
  rows: CloudAgentRow[];
  state: "loading" | "ready" | "error";
  /// Refetches the list. Resolves with the fresh rows (or null on failure) so
  /// callers that must wait for a status transition (e.g. resume) can.
  reload: () => Promise<CloudAgentRow[] | null>;
};

export type CloudAgentSnapshotOptions = {
  /// True while the cloud sidebar is the visible tab. The list also refreshes
  /// when the window is focused, because instances can be created elsewhere
  /// (e.g. a Lark message) while another sidebar tab is open.
  sidebarVisible?: boolean;
  pollIntervalMs?: number;
};

function readWindowActivity(): Pick<
  CloudAgentSnapshotActivity,
  "documentVisible" | "windowFocused"
> {
  if (typeof document === "undefined") {
    return { documentVisible: true, windowFocused: false };
  }
  const documentVisible = document.visibilityState !== "hidden";
  const windowFocused =
    typeof document.hasFocus === "function" ? document.hasFocus() : true;
  return { documentVisible, windowFocused };
}

export function useCloudAgentSnapshot(
  api: CloudAgentApi,
  options: CloudAgentSnapshotOptions = {},
): CloudAgentSnapshot {
  const [rows, setRows] = useState<CloudAgentRow[]>([]);
  const [state, setState] = useState<"loading" | "ready" | "error">("loading");
  const requestRef = useRef(0);
  const inFlightRef = useRef(0);
  const [windowActivity, setWindowActivity] = useState(readWindowActivity);

  const load = useCallback(
    async (silent: boolean): Promise<CloudAgentRow[] | null> => {
      // A background refresh must never supersede an explicit reload that a
      // caller (e.g. the resume flow) is awaiting.
      if (silent && inFlightRef.current > 0) {
        return null;
      }
      const request = ++requestRef.current;
      inFlightRef.current += 1;
      if (!silent) {
        setState("loading");
      }
      try {
        const result = await api.listInstances();
        if (request !== requestRef.current) {
          return null;
        }
        if (result.ok) {
          setRows(result.data);
          setState("ready");
          return result.data;
        }
        if (!silent) {
          setRows([]);
          setState("error");
          return null;
        }
        // A silent background refresh keeps the last known rows on a
        // transient failure so the sidebar does not flash empty; the next
        // successful refresh (or manual reload) corrects it.
        setState("error");
        return null;
      } finally {
        inFlightRef.current -= 1;
      }
    },
    [api],
  );

  const reload = useCallback(() => load(false), [load]);
  const refreshSilently = useCallback(() => load(true), [load]);

  useEffect(() => {
    void reload();
  }, [reload]);

  useEffect(() => {
    if (typeof window === "undefined") {
      return;
    }
    function onFocus() {
      setWindowActivity((current) =>
        current.windowFocused ? current : { ...current, windowFocused: true },
      );
      // Coming back to the window is the most likely moment for a new row
      // (created elsewhere) to have appeared: refresh immediately.
      void refreshSilently();
    }
    function onBlur() {
      setWindowActivity((current) =>
        current.windowFocused ? { ...current, windowFocused: false } : current,
      );
    }
    function onVisibilityChange() {
      const documentVisible = document.visibilityState !== "hidden";
      setWindowActivity((current) =>
        current.documentVisible === documentVisible
          ? current
          : { ...current, documentVisible },
      );
      if (documentVisible) {
        void refreshSilently();
      }
    }
    window.addEventListener("focus", onFocus);
    window.addEventListener("blur", onBlur);
    document.addEventListener("visibilitychange", onVisibilityChange);
    return () => {
      window.removeEventListener("focus", onFocus);
      window.removeEventListener("blur", onBlur);
      document.removeEventListener("visibilitychange", onVisibilityChange);
    };
  }, [refreshSilently]);

  const pollActive = shouldPollCloudAgentSnapshot({
    sidebarVisible: options.sidebarVisible ?? false,
    ...windowActivity,
  });

  useEffect(() => {
    if (!pollActive) {
      return;
    }
    return startCloudAgentSnapshotPoll({
      refresh: refreshSilently,
      intervalMs: options.pollIntervalMs,
      // Never stack a poll tick on top of a manual reload or another poll.
      canRefresh: () => inFlightRef.current === 0,
    });
  }, [pollActive, options.pollIntervalMs, refreshSilently]);

  return { rows, state, reload };
}
