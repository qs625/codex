import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import test from "node:test";
import { renderToStaticMarkup } from "react-dom/server";

import { AppAnnotation } from "./AppAnnotation";

test("App annotation exposes one global entry with no start modal", () => {
  const markup = renderToStaticMarkup(<AppAnnotation />);
  assert.match(markup, /app-annotate-trigger/);
  assert.match(markup, />Annotate</);
  assert.doesNotMatch(markup, /Start annotation|aria-haspopup="dialog"/);
});

test("App annotation uses live DOM targets and structured review", () => {
  const source = readFileSync(
    new URL("./AppAnnotation.tsx", import.meta.url),
    "utf8",
  );
  assert.match(source, /appAnnotationTargetFromEvent/);
  assert.match(source, /describeAppAnnotationElement/);
  assert.match(source, /MutationObserver/);
  assert.match(source, /element\.isConnected/);
  assert.match(source, /Complete annotations/);
  assert.match(source, /Send to \/self/);
  assert.match(source, /APP_ANNOTATION_OWNER_ATTRIBUTE/);
  assert.doesNotMatch(
    source,
    /capturePage|canvas|drawRect|screenshot|pixel|startAppAnnotation/,
  );
});

test("App and BrowserPanel annotations keep distinct ownership", () => {
  const appSource = readFileSync(
    new URL("./AppAnnotation.tsx", import.meta.url),
    "utf8",
  );
  const browserSource = readFileSync(
    new URL("./BrowserPanel.tsx", import.meta.url),
    "utf8",
  );
  assert.doesNotMatch(appSource, /BrowserAnnotationDraft|browserTabId/);
  assert.doesNotMatch(browserSource, /AppAnnotation|appAnnotation/);
});

test("App annotation IPC cannot supply a destination or capture surface", () => {
  const preload = readFileSync(
    new URL("../../electron/preload.cjs", import.meta.url),
    "utf8",
  );
  const main = readFileSync(
    new URL("../../electron/main.cjs", import.meta.url),
    "utf8",
  );
  const controller = readFileSync(
    new URL("../../electron/appAnnotation.cjs", import.meta.url),
    "utf8",
  );
  assert.match(preload, /submitAppAnnotation:appAnnotation:submit/);
  assert.doesNotMatch(preload, /startAppAnnotation|cancelAppAnnotation/);
  assert.doesNotMatch(controller, /captureWindow|capturePage|screenshot|rect/);
  assert.match(controller, /APP_ANNOTATION_DESTINATION = "\/self"/);
  assert.doesNotMatch(main, /appAnnotationController[\\s\\S]{0,300}capturePage/);
});
