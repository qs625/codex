function findAppAnnotationAcknowledgementInThread(record, thread, acknowledgedAt) {
  if (
    !record ||
    record.destinationPath !== "/self" ||
    typeof record.requestId !== "string" ||
    !record.requestId ||
    typeof record.selfThreadId !== "string" ||
    !record.selfThreadId
  ) {
    throw new Error("Pending annotation delivery identity is invalid.");
  }
  if (!thread || thread.id !== record.selfThreadId) {
    throw new Error("Pending annotation delivery is not bound to exact /self.");
  }
  for (const turn of thread.turns ?? []) {
    for (const item of turn?.items ?? []) {
      const matched =
        item?.type === "userMessage" &&
        (item.content ?? []).some(
          (input) =>
            input?.type === "appAnnotation" &&
            input.requestId === record.requestId &&
            input.destinationPath === "/self",
        );
      if (
        matched &&
        turnIsCompleted(turn) &&
        typeof turn.id === "string" &&
        turn.id
      ) {
        return {
          type: "SEND_ACKNOWLEDGED",
          requestId: record.requestId,
          destinationPath: "/self",
          threadId: thread.id,
          ackId: turn.id,
          selectionCount: record.payload.selections.length,
          acknowledgedAt,
        };
      }
    }
  }
  return null;
}

function turnIsCompleted(turn) {
  return (
    turn?.status === "completed" ||
    turn?.status?.type === "completed"
  );
}

module.exports = { findAppAnnotationAcknowledgementInThread };
