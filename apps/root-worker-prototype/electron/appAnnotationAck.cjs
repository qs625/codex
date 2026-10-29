function findAppAnnotationAcknowledgementInThread(
  record,
  thread,
  acknowledgedAt,
) {
  if (
    record?.destinationPath !== "/self" ||
    !record?.requestId ||
    !record?.selfThreadId ||
    thread?.id !== record.selfThreadId
  ) {
    throw new Error("Pending annotation delivery identity is invalid.");
  }
  const annotations = record.payload?.annotations;
  const expectedIds = new Set(
    Array.isArray(annotations)
      ? annotations.map((annotation) => annotation.id)
      : [],
  );
  if (!expectedIds.size || expectedIds.size !== annotations.length) {
    throw new Error("Pending annotation delivery payload is invalid.");
  }
  for (const turn of thread.turns ?? []) {
    const matchedIds = new Set();
    for (const item of turn?.items ?? []) {
      if (item?.type !== "userMessage") {
        continue;
      }
      for (const input of item.content ?? []) {
        if (
          input?.type === "appAnnotation" &&
          input.requestId === record.requestId &&
          expectedIds.has(input.annotationId)
        ) {
          matchedIds.add(input.annotationId);
        }
      }
    }
    if (
      matchedIds.size === expectedIds.size &&
      (turn?.status === "completed" || turn?.status?.type === "completed") &&
      typeof turn.id === "string" &&
      turn.id
    ) {
      return {
        type: "SEND_ACKNOWLEDGED",
        requestId: record.requestId,
        destinationPath: "/self",
        threadId: thread.id,
        ackId: turn.id,
        annotationCount: expectedIds.size,
        acknowledgedAt,
      };
    }
  }
  return null;
}

module.exports = { findAppAnnotationAcknowledgementInThread };
