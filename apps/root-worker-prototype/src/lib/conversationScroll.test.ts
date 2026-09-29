import test from "node:test";
import assert from "node:assert/strict";

import {
  isConversationNearBottom,
  planConversationContentChangeScroll,
  planConversationHeightChangeScroll,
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
