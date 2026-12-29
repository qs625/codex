export type ResizeSize = {
  width: number;
  height: number;
};

export function readResizeSize(
  element: Pick<HTMLElement, "clientWidth" | "clientHeight">,
): ResizeSize {
  return { width: element.clientWidth, height: element.clientHeight };
}

export function sameResizeSize(
  left: ResizeSize | null | undefined,
  right: ResizeSize | null | undefined,
): boolean {
  return Boolean(
    left &&
      right &&
      left.width === right.width &&
      left.height === right.height,
  );
}

export function createResizeFrameScheduler({
  readSize,
  onResize,
  initialSize = null,
  requestFrame = (callback) => window.requestAnimationFrame(callback),
  cancelFrame = (frameId) => window.cancelAnimationFrame(frameId),
}: {
  readSize: () => ResizeSize;
  onResize: () => void;
  initialSize?: ResizeSize | null;
  requestFrame?: (callback: FrameRequestCallback) => number;
  cancelFrame?: (frameId: number) => void;
}) {
  let frameId = 0;
  let lastSize = initialSize;

  const schedule = () => {
    if (frameId !== 0) {
      return;
    }
    frameId = requestFrame(() => {
      frameId = 0;
      const nextSize = readSize();
      if (sameResizeSize(lastSize, nextSize)) {
        return;
      }
      lastSize = nextSize;
      onResize();
    });
  };

  const cancel = () => {
    if (frameId !== 0) {
      cancelFrame(frameId);
      frameId = 0;
    }
  };

  return { schedule, cancel };
}
