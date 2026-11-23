import test from "node:test";
import assert from "node:assert/strict";

import { createTerminalReplayInputGate } from "./terminalReplayInputGate";

/**
 * Minimal stand-in for the parts of xterm the gate interacts with: `write`
 * parses asynchronously, emits any query answers (OSC 11 / DA1 / CPR) through
 * `onData` while parsing, and only then runs its completion callback.
 */
function fakeTerminal(replayWithQueries: string) {
  const forwarded: string[] = [];
  let onData: ((data: string) => void) | null = null;
  const gate = createTerminalReplayInputGate();
  const terminal = {
    write(data: string | Uint8Array, callback?: () => void) {
      const text =
        typeof data === "string" ? data : new TextDecoder().decode(data);
      // Emulate xterm answering terminal queries embedded in parsed input.
      const answers: string[] = [];
      if (text.includes("\u001b]11;?")) {
        answers.push("\u001b]11;rgb:fbfb/fafa/f8f8\u001b\\");
      }
      if (text.includes("\u001b[c")) {
        answers.push("\u001b[?1;2c");
      }
      if (text.includes("\u001b[6n")) {
        answers.push("\u001b[3;3R");
      }
      for (const answer of answers) {
        onData?.(answer);
      }
      callback?.();
    },
    subscribeData(handler: (data: string) => void) {
      onData = handler;
    },
    // Emit like a real keystroke/paste: through the same onData path.
    type(text: string) {
      onData?.(text);
    },
  };
  return { terminal, gate, forwarded, replayWithQueries };
}

function writeThroughGate(
  harness: ReturnType<typeof fakeTerminal>,
  data: string,
) {
  // Mirrors TerminalPanel: gate before forwarding, release in the callback.
  harness.terminal.subscribeData((data) => {
    if (harness.gate.isReplaying()) {
      return;
    }
    harness.forwarded.push(data);
  });
  const release = harness.gate.beginReplay();
  harness.terminal.write(data, release);
}

test("xterm query answers during replay are not forwarded to the PTY", () => {
  const harness = fakeTerminal("");
  writeThroughGate(
    harness,
    "\u001b]11;?\u001b\\\u001b[c\u001b[6nreplayed history",
  );
  assert.equal(
    harness.forwarded.length,
    0,
    "OSC 11 / DA1 / CPR answers produced while replaying must be swallowed",
  );

  // Real user input after replay is forwarded exactly once, unchanged.
  harness.terminal.type("x");
  assert.deepEqual(harness.forwarded, ["x"]);
});

test("multi-chunk replay stays gated until the last chunk's callback", () => {
  const harness = fakeTerminal("");
  harness.terminal.subscribeData((data) => {
    if (harness.gate.isReplaying()) {
      return;
    }
    harness.forwarded.push(data);
  });

  const releaseFirst = harness.gate.beginReplay();
  const releaseSecond = harness.gate.beginReplay();
  assert.equal(harness.gate.isReplaying(), true);

  // First chunk finishes parsing while the second is still in flight.
  harness.terminal.write("\u001b]11;?\u001b\\", releaseFirst);
  assert.equal(
    harness.gate.isReplaying(),
    true,
    "gate must remain closed until every replay chunk completes",
  );
  assert.equal(harness.forwarded.length, 0);

  harness.terminal.write("\u001b[c", releaseSecond);
  assert.equal(harness.gate.isReplaying(), false);

  harness.terminal.type("y");
  assert.deepEqual(harness.forwarded, ["y"]);
});

test("cancelled replay does not leave the gate stuck for the next terminal", () => {
  const first = fakeTerminal("");
  const release = first.gate.beginReplay();
  assert.equal(first.gate.isReplaying(), true);

  // Simulate an interrupted replay: the write callback never fires, but the
  // terminal is disposed and the gate reset.
  first.gate.reset();
  assert.equal(first.gate.isReplaying(), false);
  // A late release after reset must not underflow the shared counter.
  release();

  const next = fakeTerminal("");
  next.terminal.subscribeData((data) => {
    if (next.gate.isReplaying()) {
      return;
    }
    next.forwarded.push(data);
  });
  next.terminal.type("z");
  assert.deepEqual(next.forwarded, ["z"]);
});
