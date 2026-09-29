export const CONVERSATION_STICK_TO_BOTTOM_THRESHOLD_PX = 24;

export type ConversationScrollMetrics = {
  scrollHeight: number;
  clientHeight: number;
  scrollTop: number;
};

export type ConversationHeightChangeScrollPlan = {
  scrollTopAdjustment: number;
  shouldStickToBottom: boolean;
};

export type ConversationContentChangeScrollPlan = {
  shouldStickToBottom: boolean;
};

export type ConversationBottomFollowUpdate = {
  shouldFollowBottom: boolean;
};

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
