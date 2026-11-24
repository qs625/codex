import test from "node:test";
import assert from "node:assert/strict";

import {
  appendClientArtifact,
  buildClientArtifactEntries,
  clientArtifactsForThread,
  type ClientArtifactsByThread,
} from "./clientArtifacts";

const inlineArtifact = {
  title: "Chart",
  source: {
    type: "inline" as const,
    content: "<h1>hi</h1>",
    mimeType: "text/html",
  },
  mimeType: "text/html",
  content: "<h1>hi</h1>",
};

test("appending an artifact keeps other threads untouched", () => {
  const initial: ClientArtifactsByThread = new Map();
  const next = appendClientArtifact(initial, {
    threadId: "thread-a",
    callId: "call-1",
    artifact: inlineArtifact,
  });

  assert.deepEqual(clientArtifactsForThread(next, "thread-a"), [inlineArtifact]);
  assert.deepEqual(clientArtifactsForThread(next, "thread-b"), []);
  // The input map is not mutated, so React state updates stay pure.
  assert.deepEqual(clientArtifactsForThread(initial, "thread-a"), []);
});

test("appending ignores events without a thread id", () => {
  const initial: ClientArtifactsByThread = new Map();
  const next = appendClientArtifact(initial, {
    threadId: "  ",
    callId: "call-1",
    artifact: inlineArtifact,
  });
  assert.equal(next, initial);
});

test("builds artifact entries that carry the existing artifact row shape", () => {
  const entries = buildClientArtifactEntries("thread-a", [inlineArtifact]);
  assert.equal(entries.length, 1);
  const entry = entries[0]!;
  assert.equal(entry.kind, "artifact");
  assert.equal(entry.role, "agent");
  assert.equal(entry.id, "client-artifact:thread-a:0");
  assert.deepEqual(entry.artifact, {
    title: "Chart",
    source: inlineArtifact.source,
    mimeType: "text/html",
    content: "<h1>hi</h1>",
  });
});

test("no artifacts yields no entries", () => {
  assert.deepEqual(buildClientArtifactEntries("thread-a", []), []);
  assert.deepEqual(buildClientArtifactEntries(null, [inlineArtifact]), []);
});
