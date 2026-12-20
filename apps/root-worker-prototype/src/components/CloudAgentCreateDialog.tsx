import { useEffect, useRef } from "react";
import { createPortal } from "react-dom";
import type { CloudAgentApi, CloudAgentFailure } from "../lib/cloudAgent";
import { CloudAgentCreateWizard } from "./CloudAgentConsole";

/// Modal wrapper around the existing three-step cloud create wizard, used by
/// the sidebar "/" root "+". It is separate from the local New Thread dialog
/// and renders in a portal so it can sit over any workspace tab.
export function CloudAgentCreateDialog({
  api,
  onClose,
  onCreated,
}: {
  api: CloudAgentApi;
  onClose: () => void;
  onCreated: (failure?: CloudAgentFailure, threadId?: string) => void;
}) {
  const openerRef = useRef<HTMLElement | null>(null);
  useEffect(() => {
    openerRef.current =
      document.activeElement instanceof HTMLElement
        ? document.activeElement
        : null;
    return () => {
      const opener = openerRef.current;
      openerRef.current = null;
      if (opener?.isConnected) {
        window.setTimeout(() => opener.focus(), 0);
      }
    };
  }, []);
  if (typeof document === "undefined") {
    return (
      <div className="cloud-agent-create-dialog-root">
        <CloudAgentCreateWizard
          api={api}
          onClose={onClose}
          onCreated={onCreated}
        />
      </div>
    );
  }
  return createPortal(
    <div className="cloud-agent-create-dialog-root">
      <CloudAgentCreateWizard
        api={api}
        onClose={onClose}
        onCreated={onCreated}
      />
    </div>,
    document.body,
  );
}
