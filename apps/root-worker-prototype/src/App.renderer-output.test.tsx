import assert from "node:assert/strict";
import test from "node:test";
import { runInNewContext } from "node:vm";
import ts from "typescript";
import { parseSourceFile, findNodes } from "./test/tsxSource";
import { createOutputSummary, outputWitness } from "./lib/clientPerformance";
import { appendAgentDelta, updateThreadItemNotification, acceptAuthoritativeThreadSnapshot } from "./lib/thread";
import type { Thread } from "./types";

const appFile = parseSourceFile(new URL("./App.tsx", import.meta.url));
// The notification switch is executed from the real App source (transpiled),
// so these tests exercise the shipped case bodies instead of a reimplementation.
const between = (a: string, b: string) => {
  const start = appFile.text.indexOf(a);
  assert.ok(start >= 0, `missing source marker: ${a}`);
  const end = appFile.text.indexOf(b, start);
  assert.ok(end > start, `missing source marker after ${a}: ${b}`);
  return appFile.text.slice(start, end);
};

test("App notification cases prove append, dropped update and snapshot invalidation", () => {
  for (const kind of ["append", "drop", "snapshot", "wrong-turn", "wrong-thread", "non-agent", "repeat-start"]) {
    const result: any[] = [], timers: (() => void)[] = [];
    let ms = 0;
    const outputSummary = createOutputSummary(() => ms, (row) => result.push(row), (callback) => timers.push(callback));
    let thread = { id: "thread", lifecycleStatus: { type: "active", activeFlags: [] },
      turns: [{ id: "turn", items: [], status: "running", itemsView: "full" }] } as unknown as Thread;
    let drop = false;
    const context = {
      outputSummary, outputWitness, appendAgentDelta, updateThreadItemNotification,
      CLIENT_OUTPUT_TRACE_ENABLED: false, selectedThreadIdRef: { current: "thread" },
      loadedThreadIdsRef: { current: new Set(["thread"]) },
      markThreadLive() {}, convergeSelectedThreadAfterCompaction() {},
      getThreadItemNotificationTargetThreadIds: (id: string) => [id],
      getThreadItemNotificationSyntheticTurnStatus: () => "running",
      updateInitializedThreadLocally(_id: string, update: (value: Thread) => Thread) {
        if (!drop) thread = update(thread);
      },
    };
    const fn = runInNewContext(ts.transpile(
      `${between("  function readOutputItem(", "  const observedOutputId")}
       (method: string, params: unknown) => { switch (method) {
       ${between('        case "item/started":', '        case "item/retracted":')}
       ${between('        case "item/agentMessage/delta":', '        case "item/commandExecution/outputDelta":')}
       }}`
    ), context);
    const id = { threadId: "thread", turnId: "turn", itemId: "item" };
    const item = { type: "agentMessage", id: "item", text: "", phase: null, memoryCitation: null };
    const observe = (visible?: number) => {
      const current = thread.turns[0]?.items[0] as { [outputWitness]?: Parameters<typeof outputSummary.observe>[0] } | undefined;
      if (current?.[outputWitness]) outputSummary.observe(current[outputWitness], visible);
    };
    fn("item/started", { ...id, item });
    drop = kind === "drop";
    fn("item/agentMessage/delta", { ...id, delta: "abc" });
    drop = false;
    fn("item/agentMessage/delta", { ...id, itemId: "unrelated", delta: "unrelated" });
    if (kind === "wrong-turn") fn("item/agentMessage/delta", { ...id, turnId: "other", delta: "wrong route" });
    if (kind === "wrong-thread") fn("item/completed", { ...id, threadId: "other", item });
    if (kind === "non-agent") fn("item/completed", { ...id, item: { type: "reasoning", id: item.id } });
    if (kind === "repeat-start") fn("item/started", { ...id, item: { ...item, text: "duplicate" } });
    if (kind === "snapshot") {
      const replaceCall = between("      outputSummary?.invalidate(threadId);", "      if (measurement)");
      runInNewContext(replaceCall, { outputSummary, threadId: id.threadId, threadReadEpochRetryStateByThreadIdRef: { current: new Map() } });
      thread = acceptAuthoritativeThreadSnapshot(thread, structuredClone(thread), new Map());
    }
    if (kind === "append") observe(3);
    fn("item/completed", { ...id, item: { ...item, text: "abc" } });
    observe(3);
    if (!result.length) { ms = 600001; timers[0]!(); }
    assert.equal(result.length, 1, kind);
    assert.equal(result[0].sourceComplete, kind === "append", kind);
    assert.equal(result[0].ingressLength, 3, kind);
  }
});
