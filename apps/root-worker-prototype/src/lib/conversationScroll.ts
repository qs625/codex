const CONVERSATION_STICK_TO_BOTTOM_THRESHOLD_PX = 24;

type ConversationScrollMetrics = {
  scrollHeight: number;
  clientHeight: number;
  scrollTop: number;
};

type ConversationHeightChangeScrollPlan = {
  scrollTopAdjustment: number;
  shouldStickToBottom: boolean;
};

type ConversationContentChangeScrollPlan = {
  shouldStickToBottom: boolean;
};

type ConversationBottomFollowUpdate = {
  shouldFollowBottom: boolean;
};

type ConversationScrollDecisionInput = {
  hasMemory: boolean;
  rememberedScrollTop: number;
  shouldStick: boolean;
  scrollHeight: number;
  clientHeight: number;
};

export type ConversationScrollMemory = {
  scrollTop: number;
  shouldStick: boolean;
};

// Scroll events only carry meaning when the container actually holds this
// thread's conversation. While the hydration placeholder is shown (or no
// thread is selected) the browser just clamps scrollTop to 0; treating that as
// user scroll would overwrite the thread's remembered stickiness.
export function shouldTrackConversationScroll({
  selectedThreadId,
  isHydrationStale,
}: {
  selectedThreadId: string | null;
  isHydrationStale: boolean;
}) {
  return selectedThreadId !== null && !isHydrationStale;
}

type ConversationScrollDecision = ConversationScrollMemory;

export function isConversationNearBottom({
  scrollHeight,
  clientHeight,
  scrollTop,
}: ConversationScrollMetrics) {
  return (
    scrollHeight - clientHeight - scrollTop <=
    CONVERSATION_STICK_TO_BOTTOM_THRESHOLD_PX
  );
}

export function conversationMaxScrollTop({
  scrollHeight,
  clientHeight,
}: {
  scrollHeight: number;
  clientHeight: number;
}) {
  const safeScrollHeight = Number.isFinite(scrollHeight)
    ? Math.max(0, scrollHeight)
    : 0;
  const safeClientHeight = Number.isFinite(clientHeight)
    ? Math.max(0, clientHeight)
    : 0;
  return Math.max(0, safeScrollHeight - safeClientHeight);
}

// Decides where a conversation viewport should sit when it (re)mounts after a
// thread switch. A thread that was left at the bottom keeps following new
// content; a thread left mid-conversation returns to the same offset and stops
// following; a thread without memory starts at the bottom. A remembered offset
// that no longer fits the shorter content clamps to the new bottom, but keeps
// its remembered stickiness: a transient shrink (reload/re-measure) must not
// silently re-enable bottom following.
export function decideConversationScroll({
  hasMemory,
  rememberedScrollTop,
  shouldStick,
  scrollHeight,
  clientHeight,
}: ConversationScrollDecisionInput): ConversationScrollDecision {
  const maxScrollTop = conversationMaxScrollTop({ scrollHeight, clientHeight });
  if (!hasMemory || shouldStick) {
    return { scrollTop: maxScrollTop, shouldStick: true };
  }
  const safeScrollTop = Number.isFinite(rememberedScrollTop)
    ? Math.max(0, rememberedScrollTop)
    : 0;
  return {
    scrollTop: Math.min(safeScrollTop, maxScrollTop),
    shouldStick,
  };
}

// Mount-time decision for a conversation list: reuse the remembered position
// when the thread has one, otherwise start pinned to the bottom.
export function planConversationMountScroll({
  restoreScroll,
  scrollHeight,
  clientHeight,
}: {
  restoreScroll: ConversationScrollMemory | null;
  scrollHeight: number;
  clientHeight: number;
}): ConversationScrollMemory {
  return decideConversationScroll({
    hasMemory: restoreScroll !== null,
    rememberedScrollTop: restoreScroll?.scrollTop ?? 0,
    shouldStick: restoreScroll?.shouldStick ?? true,
    scrollHeight,
    clientHeight,
  });
}

export function planConversationHeightChangeScroll({
  cellTop,
  heightDelta,
  metrics,
}: {
  cellTop: number;
  heightDelta: number;
  metrics: ConversationScrollMetrics;
}): ConversationHeightChangeScrollPlan {
  const shouldStickToBottom = isConversationNearBottom(metrics);
  if (shouldStickToBottom) {
    return {
      scrollTopAdjustment: 0,
      shouldStickToBottom,
    };
  }

  return {
    scrollTopAdjustment: cellTop < metrics.scrollTop ? heightDelta : 0,
    shouldStickToBottom,
  };
}

export function planConversationContentChangeScroll({
  hasPriorityScrollRequest,
  shouldFollowBottom,
}: {
  hasPriorityScrollRequest: boolean;
  shouldFollowBottom: boolean;
}): ConversationContentChangeScrollPlan {
  return {
    shouldStickToBottom: shouldFollowBottom && !hasPriorityScrollRequest,
  };
}

export function updateConversationBottomFollow({
  hadUserScrollIntent,
  metrics,
  shouldFollowBottom,
}: {
  hadUserScrollIntent: boolean;
  metrics: ConversationScrollMetrics;
  shouldFollowBottom: boolean;
}): ConversationBottomFollowUpdate {
  if (isConversationNearBottom(metrics)) {
    return { shouldFollowBottom: true };
  }

  if (hadUserScrollIntent) {
    return { shouldFollowBottom: false };
  }

  return { shouldFollowBottom };
}
