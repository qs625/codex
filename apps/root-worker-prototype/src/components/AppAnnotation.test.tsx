import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import test from "node:test";
import { renderToStaticMarkup } from "react-dom/server";

import { AppAnnotation } from "./AppAnnotation";

test("App annotation exposes one global entry with no start modal", () => {
  const markup = renderToStaticMarkup(
    <AppAnnotation
      threadId="thread-1"
      onAddToPrompt={() => {}}
      onSendNow={async () => {}}
      reopenRequest={null}
    />,
  );
  assert.match(markup, /app-annotation-trigger/);
  assert.match(markup, /aria-label="Annotate Morpheus UI"/);
  assert.match(markup, /aria-pressed="false"/);
  assert.doesNotMatch(markup, />Annotate</);
  assert.doesNotMatch(markup, /Start annotation|aria-haspopup="dialog"/);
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
  assert.match(source, /nextOrdinalRef\.current \+= 1/);
  assert.match(source, /ordinal: selection\.ordinal > 0/);
  assert.match(source, /comment: selection\.comment \|\| batchComment/);
  assert.match(source, />\s*Cancel\s*</);
  assert.match(source, />\s*Add to prompt\s*</);
  assert.match(source, /"Send now"/);
  assert.doesNotMatch(source, /capturePage|canvas|PNG|blob|hash/);
});

test("production styles keep annotation UI out of document flow", () => {
  const styles = readFileSync(new URL("../styles.css", import.meta.url), "utf8");
  assert.match(
    styles,
    /\.app-annotation-mode-bar\s*\{[^}]*position:\s*fixed/s,
  );
  assert.match(
    styles,
    /\.app-annotation-highlight\s*\{[^}]*position:\s*fixed/s,
  );
  assert.match(
    styles,
    /\.app-annotation-highlight\s*\{[^}]*pointer-events:\s*none/s,
  );
  assert.match(
    styles,
    /\.app-annotation-comment-editor\s*\{[^}]*position:\s*fixed/s,
  );
  assert.doesNotMatch(styles, /\.app-annotation-modebar\b/);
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
