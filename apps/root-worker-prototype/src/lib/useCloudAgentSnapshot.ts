// Snapshot hook for the cloud agent list.
//
// Kept out of CloudAgentConsole so App can read the list without pulling the
// console module (and the conversation renderer it statically imports) into the
// first-paint bundle.

import { useCallback, useEffect, useRef, useState } from "react";

import type { CloudAgentApi, CloudAgentFailure, CloudAgentRow } from "./cloudAgent";

export type CloudAgentSnapshot = {
  rows: CloudAgentRow[];
  state: "loading" | "ready" | "error";
  failure: CloudAgentFailure | null;
  /// Refetches the list. Resolves with the fresh rows (or null on failure) so
  /// callers that must wait for a status transition (e.g. resume) can.
  reload: () => Promise<CloudAgentRow[] | null>;
};

export function useCloudAgentSnapshot(api: CloudAgentApi): CloudAgentSnapshot {
  const [rows, setRows] = useState<CloudAgentRow[]>([]);
  const [state, setState] = useState<"loading" | "ready" | "error">("loading");
  const [failure, setFailure] = useState<CloudAgentFailure | null>(null);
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
      setFailure(null);
      setState("ready");
      return result.data;
    }
    setRows([]);
    setFailure(result);
    setState("error");
    return null;
  }, [api]);

  useEffect(() => {
    void reload();
  }, [reload]);

  return { rows, state, failure, reload };
}
