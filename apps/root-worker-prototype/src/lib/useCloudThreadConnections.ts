// React binding for the cloud thread connection controller.
//
// Keeps the controller in a ref (created once per App instance) and exposes
// its snapshot as state so the shell re-renders when a connection changes.

import { useCallback, useEffect, useRef, useState } from "react";

import type {
  CloudThreadConnectionEvent,
  CloudThreadConnectionMap,
  CloudThreadConnectionState,
} from "./cloudThreadConnection";
import {
  createCloudThreadConnectionController,
  type CloudThreadBridge,
  type CloudThreadConnectOutcome,
  type CloudThreadConnectionSnapshot,
} from "./cloudThreadConnectionController";

const EMPTY_SNAPSHOT: CloudThreadConnectionSnapshot = {
  connections: {},
  threadIds: [],
};

export type CloudThreadConnections = {
  connections: CloudThreadConnectionMap;
  connectedThreadIds: string[];
  connectionFor: (threadId: string) => CloudThreadConnectionState | undefined;
  connect: (threadId: string) => Promise<CloudThreadConnectOutcome>;
  disconnect: (threadId: string) => Promise<void>;
  disconnectAll: () => Promise<void>;
  handleConnectionEvent: (event: CloudThreadConnectionEvent) => void;
  refreshStatus: () => Promise<void>;
};

function defaultBridge(): CloudThreadBridge {
  if (typeof window === "undefined") {
    return {};
  }
  return (window.codexDesktop ?? {}) as unknown as CloudThreadBridge;
}

export function useCloudThreadConnections(
  bridge?: CloudThreadBridge,
): CloudThreadConnections {
  const [snapshot, setSnapshot] =
    useState<CloudThreadConnectionSnapshot>(EMPTY_SNAPSHOT);
  const bridgeRef = useRef<CloudThreadBridge>(bridge ?? defaultBridge());
  const controllerRef = useRef<ReturnType<
    typeof createCloudThreadConnectionController
  > | null>(null);
  if (!controllerRef.current) {
    controllerRef.current = createCloudThreadConnectionController({
      bridge: bridgeRef.current,
      onChange: setSnapshot,
    });
  }
  const controller = controllerRef.current;

  useEffect(() => {
    void controller.refreshStatus();
  }, [controller]);

  const connectionFor = useCallback(
    (threadId: string) => controller.getSnapshot().connections[threadId],
    [controller],
  );
  const connect = useCallback(
    (threadId: string) => controller.connect(threadId),
    [controller],
  );
  const disconnect = useCallback(
    (threadId: string) => controller.disconnect(threadId),
    [controller],
  );
  const disconnectAll = useCallback(
    () => controller.disconnectAll(),
    [controller],
  );
  const handleConnectionEvent = useCallback(
    (event: CloudThreadConnectionEvent) => controller.handleConnectionEvent(event),
    [controller],
  );
  const refreshStatus = useCallback(async () => {
    await controller.refreshStatus();
  }, [controller]);

  return {
    connections: snapshot.connections,
    connectedThreadIds: snapshot.threadIds,
    connectionFor,
    connect,
    disconnect,
    disconnectAll,
    handleConnectionEvent,
    refreshStatus,
  };
}
