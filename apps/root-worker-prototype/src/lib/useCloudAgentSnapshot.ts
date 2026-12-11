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
  reload: () => void;
};

export function useCloudAgentSnapshot(api: CloudAgentApi): CloudAgentSnapshot {
  const [rows, setRows] = useState<CloudAgentRow[]>([]);
  const [state, setState] = useState<"loading" | "ready" | "error">("loading");
  const [failure, setFailure] = useState<CloudAgentFailure | null>(null);
  const requestRef = useRef(0);

  const reload = useCallback(() => {
    const request = ++requestRef.current;
    setState("loading");
    void api.listInstances().then((result) => {
      if (request !== requestRef.current) {
        return;
      }
      if (result.ok) {
        setRows(result.data);
        setFailure(null);
        setState("ready");
      } else {
        setRows([]);
        setFailure(result);
        setState("error");
      }
    });
  }, [api]);

  useEffect(() => {
    reload();
  }, [reload]);

  return { rows, state, failure, reload };
}
