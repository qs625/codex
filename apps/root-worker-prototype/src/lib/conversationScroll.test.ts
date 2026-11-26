import test from "node:test";
import assert from "node:assert/strict";

import {
  conversationMaxScrollTop,
  decideConversationScroll,
  isConversationNearBottom,
  planConversationContentChangeScroll,
  planConversationHeightChangeScroll,
  shouldTrackConversationScroll,
  updateConversationBottomFollow,
} from "./conversationScroll";

test("treats the conversation as sticky only within the bottom threshold", () => {
  assert.equal(
    isConversationNearBottom({
      scrollHeight: 1000,
      clientHeight: 400,
      scrollTop: 576,
    }),
    true,
  );
  assert.equal(
    isConversationNearBottom({
      scrollHeight: 1000,
      clientHeight: 400,
      scrollTop: 575,
    }),
    false,
  );
});

test("keeps sticky conversations pinned when a measured cell height changes", () => {
  assert.deepEqual(
    planConversationHeightChangeScroll({
      cellTop: 100,
      heightDelta: -80,
      metrics: {
        scrollHeight: 1000,
        clientHeight: 400,
        scrollTop: 590,
      },
    }),
    {
      scrollTopAdjustment: 0,
      shouldStickToBottom: true,
    },
  );
});

test("preserves the viewport when a non-sticky cell above it changes height", () => {
  assert.deepEqual(
    planConversationHeightChangeScroll({
      cellTop: 100,
      heightDelta: 64,
      metrics: {
        scrollHeight: 1000,
        clientHeight: 400,
        scrollTop: 500,
      },
    }),
    {
      scrollTopAdjustment: 64,
      shouldStickToBottom: false,
    },
  );
});

test("does not move a non-sticky viewport for height changes below the viewport top", () => {
  assert.deepEqual(
    planConversationHeightChangeScroll({
      cellTop: 520,
      heightDelta: 64,
      metrics: {
        scrollHeight: 1000,
        clientHeight: 400,
        scrollTop: 500,
      },
    }),
    {
      scrollTopAdjustment: 0,
      shouldStickToBottom: false,
    },
  );
});

test("keeps bottom-following conversations sticky across content replacement", () => {
  assert.deepEqual(
    planConversationContentChangeScroll({
      hasPriorityScrollRequest: false,
      shouldFollowBottom: true,
    }),
    {
      shouldStickToBottom: true,
    },
  );
});

test("lets focused conversation scroll requests win over bottom following", () => {
  assert.deepEqual(
    planConversationContentChangeScroll({
      hasPriorityScrollRequest: true,
      shouldFollowBottom: true,
    }),
    {
      shouldStickToBottom: false,
    },
  );
});

test("only explicit user scroll intent disables bottom following", () => {
  assert.deepEqual(
    updateConversationBottomFollow({
      hadUserScrollIntent: false,
      metrics: {
        scrollHeight: 18432,
        clientHeight: 827,
        scrollTop: 7191.5,
      },
      shouldFollowBottom: true,
    }),
    {
      shouldFollowBottom: true,
    },
  );

  assert.deepEqual(
    updateConversationBottomFollow({
      hadUserScrollIntent: true,
      metrics: {
        scrollHeight: 18432,
        clientHeight: 827,
        scrollTop: 7191.5,
      },
      shouldFollowBottom: true,
    }),
    {
      shouldFollowBottom: false,
    },
  );
});

test("reaching the bottom reenables bottom following", () => {
  assert.deepEqual(
    updateConversationBottomFollow({
      hadUserScrollIntent: false,
      metrics: {
        scrollHeight: 1000,
        clientHeight: 400,
        scrollTop: 590,
      },
      shouldFollowBottom: false,
    }),
    {
      shouldFollowBottom: true,
    },
  );
});

test("restoring a thread left at the bottom keeps following new content", () => {
  assert.deepEqual(
    decideConversationScroll({
      hasMemory: true,
      rememberedScrollTop: 600,
      shouldStick: true,
      scrollHeight: 1000,
      clientHeight: 400,
    }),
    {
      scrollTop: 600,
      shouldStick: true,
    },
  );
});

test("restoring a thread left mid-conversation returns to the same offset", () => {
  assert.deepEqual(
    decideConversationScroll({
      hasMemory: true,
      rememberedScrollTop: 250,
      shouldStick: false,
      scrollHeight: 1000,
      clientHeight: 400,
    }),
    {
      scrollTop: 250,
      shouldStick: false,
    },
  );
});

test("threads without scroll memory start pinned to the bottom", () => {
  assert.deepEqual(
    decideConversationScroll({
      hasMemory: false,
      rememberedScrollTop: 0,
      shouldStick: false,
      scrollHeight: 1000,
      clientHeight: 400,
    }),
    {
      scrollTop: 600,
      shouldStick: true,
    },
  );
});

test("a remembered offset clamps when the thread content got shorter", () => {
  assert.deepEqual(
    decideConversationScroll({
      hasMemory: true,
      rememberedScrollTop: 2500,
      shouldStick: false,
      scrollHeight: 800,
      clientHeight: 400,
    }),
    {
      scrollTop: 400,
      // A transient shrink must not re-enable bottom following.
      shouldStick: false,
    },
  );
});

test("a remembered offset that still fits stays non-sticky after clamping", () => {
  assert.deepEqual(
    decideConversationScroll({
      hasMemory: true,
      rememberedScrollTop: 100,
      shouldStick: false,
      scrollHeight: 800,
      clientHeight: 400,
    }),
    {
      scrollTop: 100,
      shouldStick: false,
    },
  );
});

test("conversation max scroll top never goes negative", () => {
  assert.equal(
    conversationMaxScrollTop({ scrollHeight: 200, clientHeight: 400 }),
    0,
  );
  assert.equal(
    conversationMaxScrollTop({ scrollHeight: 1000, clientHeight: 400 }),
    600,
  );
});

test("hydration placeholders do not let scroll events rewrite stickiness", () => {
  // A thread that needs re-hydration renders a short placeholder; the browser
  // clamps its scrollTop to 0 and fires scroll. That must not be treated as the
  // user scrolling, or a mid-conversation thread gets pulled to the bottom.
  assert.equal(
    shouldTrackConversationScroll({
      selectedThreadId: "thread-mid",
      isHydrationStale: true,
    }),
    false,
  );
  assert.equal(
    shouldTrackConversationScroll({
      selectedThreadId: "thread-mid",
      isHydrationStale: false,
    }),
    true,
  );
  assert.equal(
    shouldTrackConversationScroll({
      selectedThreadId: null,
      isHydrationStale: false,
    }),
    false,
  );
});
