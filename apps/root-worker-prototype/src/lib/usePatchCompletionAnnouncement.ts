import { useEffect, useRef, useState } from "react";

const ANNOUNCED_PATCH_STATUSES = new Set(["completed", "failed", "declined"]);

export function usePatchCompletionAnnouncement(status: string, label: string) {
  const previousStatus = useRef(status);
  const announced = useRef(false);
  const [announcement, setAnnouncement] = useState("");

  useEffect(() => {
    if (
      previousStatus.current === "inProgress" &&
      ANNOUNCED_PATCH_STATUSES.has(status) &&
      !announced.current
    ) {
      announced.current = true;
      setAnnouncement(`apply_patch · ${label}`);
    }
    previousStatus.current = status;
  }, [status, label]);

  return announcement;
}
