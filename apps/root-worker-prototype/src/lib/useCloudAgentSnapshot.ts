// Snapshot hook for the cloud agent list.
//
// Kept out of the lazily loaded create wizard so App can read the sidebar tree
// without pulling the wizard (and its QR-code dependency) into the first-paint
// bundle.

import { useCallback, useEffect, useRef, useState } from "react";

import type { CloudAgentApi, CloudAgentRow } from "./cloudAgent";

type CloudAgentSnapshot = {
  rows: CloudAgentRow[];
  state: "loading" | "ready" | "error";
  /// Refetches the list. Resolves with the fresh rows (or null on failure) so
  /// callers that must wait for a status transition (e.g. resume) can.
  reload: () => Promise<CloudAgentRow[] | null>;
};

export function useCloudAgentSnapshot(api: CloudAgentApi): CloudAgentSnapshot {
  const [rows, setRows] = useState<CloudAgentRow[]>([]);
  const [state, setState] = useState<"loading" | "ready" | "error">("loading");
  const requestRef = useRef(0);

  const reload = useCallback(async () => {
    const request = ++requestRef.current;
    setState("loading");
    const result = await api.listInstances();
    if (request !== requestRef.current) {
      return null;
    }
    if (result.ok) {
      setRows(result.data);
      setState("ready");
      return result.data;
    }
    setRows([]);
    setState("error");
    return null;
  }, [api]);

  useEffect(() => {
    void reload();
  }, [reload]);

  return { rows, state, reload };
}
