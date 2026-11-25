import { useEffect, useLayoutEffect, useRef, useState } from "react";

import {
  LEFT_PANEL_WIDTH_RATIO,
  RIGHT_PANEL_WIDTH_RATIO,
  clampPanelWidth,
  type ResizablePanel,
  widthFromRatio,
} from "../lib/panelSizing";

type PointerCaptureTarget = {
  hasPointerCapture: (pointerId: number) => boolean;
  releasePointerCapture: (pointerId: number) => void;
  setPointerCapture: (pointerId: number) => void;
};

type PanelResizeEventTarget = {
  addEventListener: (type: string, listener: (event: any) => void) => void;
  removeEventListener: (type: string, listener: (event: any) => void) => void;
};

type PanelResizeBody = {
  classList: {
    add: (name: string) => void;
    remove: (name: string) => void;
  };
};

type ActiveResize = {
  panel: ResizablePanel;
  startWidth: number;
  startX: number;
};

export function createPanelResizeLifecycle({
  getPanelWidth,
  getViewportWidth,
  setPanelWidth,
  setRightPanelResizing,
}: {
  getPanelWidth: (panel: ResizablePanel) => number;
  getViewportWidth: () => number;
  setPanelWidth: (panel: ResizablePanel, width: number) => void;
  setRightPanelResizing: (resizing: boolean) => void;
}) {
  let activeResize: ActiveResize | null = null;
  let pointerCapture: {
    element: PointerCaptureTarget;
    pointerId: number;
  } | null = null;
  let body: PanelResizeBody | null = null;

  function handlePointerMove(event: { clientX: number }) {
    if (!activeResize) {
      return;
    }
    const delta =
      activeResize.panel === "left"
        ? event.clientX - activeResize.startX
        : activeResize.startX - event.clientX;
    setPanelWidth(
      activeResize.panel,
      clampPanelWidth(
        activeResize.startWidth + delta,
        getViewportWidth(),
        activeResize.panel,
      ),
    );
  }

  function finishResize() {
    activeResize = null;
    const capture = pointerCapture;
    pointerCapture = null;
    if (capture?.element.hasPointerCapture(capture.pointerId)) {
      capture.element.releasePointerCapture(capture.pointerId);
    }
    setRightPanelResizing(false);
    body?.classList.remove("is-resizing-panels");
  }

  function bind(
    eventTarget: PanelResizeEventTarget,
    nextBody: PanelResizeBody,
  ) {
    body = nextBody;
    eventTarget.addEventListener("pointermove", handlePointerMove);
    eventTarget.addEventListener("pointerup", finishResize);
    eventTarget.addEventListener("pointercancel", finishResize);
    eventTarget.addEventListener("blur", finishResize);

    return () => {
      eventTarget.removeEventListener("pointermove", handlePointerMove);
      eventTarget.removeEventListener("pointerup", finishResize);
      eventTarget.removeEventListener("pointercancel", finishResize);
      eventTarget.removeEventListener("blur", finishResize);
      finishResize();
      if (body === nextBody) {
        body = null;
      }
    };
  }

  function beginResize(
    panel: ResizablePanel,
    clientX: number,
    pointerTarget: PointerCaptureTarget,
    pointerId: number,
  ) {
    activeResize = {
      panel,
      startWidth: getPanelWidth(panel),
      startX: clientX,
    };
    pointerTarget.setPointerCapture(pointerId);
    pointerCapture = {
      element: pointerTarget,
      pointerId,
    };
    setRightPanelResizing(panel === "right");
    body?.classList.add("is-resizing-panels");
  }

  return {
    beginResize,
    bind,
    finishResize,
  };
}

function getViewportWidth() {
  return window.innerWidth;
}

export function usePanelResizeController() {
  const [viewportWidth, setViewportWidth] = useState(getViewportWidth);
  const [sidebarWidth, setSidebarWidth] = useState(() =>
    widthFromRatio(getViewportWidth(), LEFT_PANEL_WIDTH_RATIO),
  );
  const [rightPanelWidth, setRightPanelWidth] = useState(() =>
    widthFromRatio(getViewportWidth(), RIGHT_PANEL_WIDTH_RATIO),
  );
  const [isRightPanelResizing, setIsRightPanelResizing] = useState(false);
  const viewportWidthRef = useRef(viewportWidth);
  const sidebarWidthRef = useRef(sidebarWidth);
  const rightPanelWidthRef = useRef(rightPanelWidth);

  const lifecycleRef = useRef<ReturnType<
    typeof createPanelResizeLifecycle
  > | null>(null);
  if (!lifecycleRef.current) {
    lifecycleRef.current = createPanelResizeLifecycle({
      getPanelWidth: (panel) =>
        panel === "left" ? sidebarWidthRef.current : rightPanelWidthRef.current,
      getViewportWidth: () => viewportWidthRef.current,
      setPanelWidth: (panel, width) => {
        if (panel === "left") {
          setSidebarWidth(width);
        } else {
          setRightPanelWidth(width);
        }
      },
      setRightPanelResizing: setIsRightPanelResizing,
    });
  }
  const lifecycle = lifecycleRef.current;

  useLayoutEffect(() => {
    viewportWidthRef.current = viewportWidth;
    sidebarWidthRef.current = sidebarWidth;
    rightPanelWidthRef.current = rightPanelWidth;
  }, [viewportWidth, sidebarWidth, rightPanelWidth]);

  useEffect(
    () => lifecycle.bind(window as PanelResizeEventTarget, document.body),
    [lifecycle, viewportWidth],
  );

  useEffect(() => {
    function handleResize() {
      setViewportWidth(window.innerWidth);
    }

    window.addEventListener("resize", handleResize);
    return () => window.removeEventListener("resize", handleResize);
  }, []);

  useEffect(() => {
    setSidebarWidth((current) =>
      clampPanelWidth(current, viewportWidth, "left"),
    );
    setRightPanelWidth((current) =>
      clampPanelWidth(current, viewportWidth, "right"),
    );
  }, [viewportWidth]);

  return {
    beginResize: lifecycle.beginResize,
    isRightPanelResizing,
    rightPanelWidth,
    // Controlled width write used by panels that need a temporary widened
    // state (e.g. the project task board). Always clamped like a drag.
    setRightPanelWidth: (width: number) =>
      setRightPanelWidth(clampPanelWidth(width, viewportWidthRef.current, "right")),
    sidebarWidth,
  };
}
