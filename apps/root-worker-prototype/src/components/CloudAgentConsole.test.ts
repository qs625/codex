import test from "node:test";
import assert from "node:assert/strict";
import { readFileSync } from "node:fs";

// Design contract (global-visual-direction §3/§7): status colour lives in a
// 7px dot plus text, never in a filled block. These two states used to be the
// only cloud-agent surfaces that still painted a full amber/red background.
const css = readFileSync(
  new URL("./CloudAgentConsole.css", import.meta.url),
  "utf8",
);

function ruleBody(source: string, selector: string): string {
  const start = source.indexOf(`${selector} {`);
  assert.ok(start >= 0, `missing rule ${selector}`);
  const end = source.indexOf("}", start);
  return source.slice(start, end + 1);
}

test("auth-expired alert is a dot + text line, not a filled amber block", () => {
  const body = ruleBody(css, ".cloud-agent-auth-alert");
  assert.match(body, /background:\s*transparent;/);
  assert.match(body, /padding:\s*0;/);
  assert.match(body, /border-radius:\s*0;/);
  assert.match(body, /color:\s*var\(--mx-wait\);/);
  assert.doesNotMatch(body, /#fffbeb/);

  const dot = ruleBody(css, ".cloud-agent-auth-alert::before");
  assert.match(dot, /width:\s*7px;/);
  assert.match(dot, /height:\s*7px;/);
  assert.match(dot, /background:\s*var\(--mx-wait\);/);

  // The alert is a direct child of `.cloud-agent-auth-expired`, whose `> p`
  // rule is (0,1,1) and comes later — it would win over the alert's own
  // (0,1,0) `color`. It must therefore exclude the alert, otherwise the amber
  // text silently renders grey (this exact bug shipped once).
  assert.match(
    css,
    /\.cloud-agent-auth-expired > p:not\(\.cloud-agent-auth-alert\) \{/,
    "the muted description rule must not clobber the alert text colour",
  );
  assert.doesNotMatch(
    css,
    /\.cloud-agent-auth-expired > p \{/,
    "a bare `> p` rule would override the alert colour again",
  );
});

test("load-failed empty state uses a neutral surface with red text only", () => {
  const body = ruleBody(css, ".cloud-agent-failed");
  assert.match(body, /background:\s*var\(--mx-surface\);/);
  assert.match(body, /border-color:\s*var\(--mx-line\);/);
  assert.doesNotMatch(body, /#fef2f2/);

  const heading = ruleBody(css, ".cloud-agent-failed h2");
  assert.match(heading, /color:\s*var\(--mx-fail\);/);
});
