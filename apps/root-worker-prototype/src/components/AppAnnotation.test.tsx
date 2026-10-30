import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import test from "node:test";

test("App annotation exposes one global entry with no start modal", () => {
  const source = readFileSync(
    new URL("./AppAnnotation.tsx", import.meta.url),
    "utf8",
  );
  assert.match(source, /useAppAnnotationController/);
  assert.match(source, /app-annotation-trigger/);
  assert.match(source, /"Annotate Morpheus UI"/);
  assert.match(source, /"Stop annotating Morpheus UI \(Esc\)"/);
  assert.doesNotMatch(
    source,
    /app-annotation-mode-bar|app-annotation-comment-editor|aria-haspopup="dialog"/,
  );
});

test("App annotation uses live DOM targets and saves into the composer", () => {
  const source = readFileSync(
    new URL("./AppAnnotation.tsx", import.meta.url),
    "utf8",
  );
  assert.match(source, /appAnnotationTargetFromEvent/);
  assert.match(source, /describeAppAnnotationElement/);
  assert.match(source, /ConversationAnnotationDraft/);
  assert.match(source, /onAddToPrompt/);
  assert.match(source, /onSendNow/);
  assert.match(source, /source: \{ type: "app_dom"/);
  assert.doesNotMatch(source, /Send to \/self|acknowledgement|reconcil/);
  assert.match(source, /APP_ANNOTATION_OWNER_ATTRIBUTE/);
  assert.doesNotMatch(
    source,
    /capturePage|canvas|drawRect|screenshot|pixel|startAppAnnotation/,
  );
});

test("App annotation owns monotonic ordinals and exact dual actions", () => {
  const source = readFileSync(
    new URL("./AppAnnotation.tsx", import.meta.url),
    "utf8",
  );
  assert.match(source, /nextOrdinalRef\.current = ordinal \+ 1/);
  assert.match(source, /ordinal: selection\.ordinal > 0/);
  assert.match(source, /comment: selection\.comment \|\| batchComment/);
  assert.match(source, />\s*Cancel\s*</);
  assert.match(source, />\s*Add to prompt\s*</);
  assert.match(source, /"Send now"/);
  assert.doesNotMatch(source, /capturePage|canvas|PNG|blob|hash/);
});

test("production styles use solid overlays and a normal-flow draft card", () => {
  const styles = readFileSync(new URL("../styles.css", import.meta.url), "utf8");
  assert.match(
    styles,
    /\.app-annotation-outline\.prospective\s*\{[^}]*border:\s*1\.5px solid #60a5fa/s,
  );
  assert.match(
    styles,
    /\.app-annotation-outline\.committed\s*\{[^}]*border:\s*2px solid #0b57d0/s,
  );
  assert.match(
    styles,
    /\.app-annotation-draft-card\s*\{[^}]*position:\s*static/s,
  );
  assert.doesNotMatch(
    styles,
    /\.app-annotation-outline\.(?:prospective|committed)\s*\{[^}]*dashed/s,
  );
});

test("App and BrowserPanel selection controllers keep distinct ownership", () => {
  const appSource = readFileSync(
    new URL("./AppAnnotation.tsx", import.meta.url),
    "utf8",
  );
  const browserSource = readFileSync(
    new URL("./BrowserPanel.tsx", import.meta.url),
    "utf8",
  );
  assert.doesNotMatch(appSource, /browserTabId/);
  assert.doesNotMatch(browserSource, /AppAnnotation|appAnnotation/);
});

test("App annotation has no dedicated delivery IPC", () => {
  const preload = readFileSync(
    new URL("../../electron/preload.cjs", import.meta.url),
    "utf8",
  );
  assert.doesNotMatch(
    preload,
    /probeAppAnnotation|submitAppAnnotation|reconcileAppAnnotation/,
  );
});
