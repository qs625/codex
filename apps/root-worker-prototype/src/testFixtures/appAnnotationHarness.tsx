import React, { useState } from "react";
import { createRoot } from "react-dom/client";

import { AppAnnotation } from "../components/AppAnnotation";
import "../styles.css";

declare global {
  interface Window {
    appAnnotationHarness: {
      pointerDownCount: () => number;
      removeTarget: () => void;
      submitCount: () => number;
    };
  }
}

let pointerDownCount = 0;
let submitCount = 0;

Object.defineProperty(window, "codexDesktop", {
  value: {
    probeAppAnnotation: async () => ({
      ok: true,
      destinationPath: "/self",
      workspace: "/workspace",
    }),
    reconcileAppAnnotation: async () => ({
      ok: true,
      deliveries: [],
      acknowledgements: [],
    }),
    submitAppAnnotation: async () => {
      submitCount += 1;
      return {
        ok: true,
        acknowledgement: {
          type: "SEND_ACKNOWLEDGED",
          requestId: "request-1",
          destinationPath: "/self",
          threadId: "self-thread",
          ackId: "turn-1",
          annotationCount: 1,
          acknowledgedAt: new Date().toISOString(),
        },
      };
    },
    destroyAppAnnotationDelivery: async () => ({
      ok: true,
      destroyed: true,
    }),
  },
});

function Harness() {
  const [targetVisible, setTargetVisible] = useState(true);
  window.appAnnotationHarness = {
    pointerDownCount: () => pointerDownCount,
    removeTarget: () => setTargetVisible(false),
    submitCount: () => submitCount,
  };
  return (
    <main>
      <AppAnnotation />
      {targetVisible ? (
        <button
          data-testid="business-target"
          onPointerDown={() => {
            pointerDownCount += 1;
          }}
          type="button"
        >
          Business action
        </button>
      ) : null}
    </main>
  );
}

createRoot(document.getElementById("root")!).render(<Harness />);
