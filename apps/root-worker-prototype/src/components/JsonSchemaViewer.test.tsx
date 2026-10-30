import assert from "node:assert/strict";
import test from "node:test";
import React from "react";
import { renderToStaticMarkup } from "react-dom/server";

import { JsonSchemaViewer } from "./JsonSchemaViewer";

test("renders nested object properties, required fields, enums, defaults, and arrays", () => {
  const markup = renderToStaticMarkup(
    <JsonSchemaViewer
      schema={{
        type: "object",
        description: "Root arguments",
        required: ["mode", "targets"],
        properties: {
          enabled: { type: "boolean", default: true },
          mode: {
            type: "string",
            description: "Execution mode",
            enum: ["safe", "fast"],
          },
          targets: {
            type: "array",
            items: {
              type: "object",
              required: ["id"],
              properties: { id: { type: "string" } },
            },
          },
        },
      }}
    />,
  );

  assert.match(markup, /Root arguments/);
  assert.match(markup, />mode</);
  assert.match(markup, /required/);
  assert.match(markup, /Allowed values/);
  assert.match(markup, />safe</);
  assert.match(markup, />fast</);
  assert.match(markup, /Default/);
  assert.match(markup, /Array items/);
  assert.match(markup, />id</);
});

test("renders composition keywords and additionalProperties without raw JSON dumping", () => {
  const markup = renderToStaticMarkup(
    <JsonSchemaViewer
      schema={{
        oneOf: [{ type: "string" }, { type: "number" }],
        anyOf: [{ const: "auto" }],
        allOf: [{ type: "object", properties: { value: { type: "string" } } }],
        additionalProperties: { type: "integer", minimum: 0 },
      }}
    />,
  );

  assert.match(markup, /One Of/);
  assert.match(markup, /Any Of/);
  assert.match(markup, /All Of/);
  assert.match(markup, /Additional properties/);
  assert.match(markup, /Minimum/);
  assert.doesNotMatch(markup, /<pre>/);
});

test("renders unknown schema keywords as bounded generic facts", () => {
  const markup = renderToStaticMarkup(
    <JsonSchemaViewer
      schema={{ type: "string", futureKeyword: { strategy: "opaque" } }}
    />,
  );

  assert.match(markup, /Future Keyword/);
  assert.match(markup, /strategy/);
  assert.doesNotMatch(markup, /\{&quot;strategy&quot;/);
});

test("bounds wide schemas with one omission marker", () => {
  const properties = Object.fromEntries(
    Array.from({ length: 700 }, (_, index) => [
      `field-${index}`,
      { type: "string" },
    ]),
  );
  const markup = renderToStaticMarkup(
    <JsonSchemaViewer schema={{ type: "object", properties }} />,
  );

  assert.equal(
    markup.match(/Remaining schema omitted from this view\./g)?.length,
    1,
  );
  assert.doesNotMatch(markup, /field-699/);
});

test("bounds deeply nested unknown keyword values", () => {
  let nested: unknown = "leaf";
  for (let depth = 0; depth < 20; depth += 1) {
    nested = { child: nested };
  }
  const markup = renderToStaticMarkup(
    <JsonSchemaViewer schema={{ type: "object", futureKeyword: nested }} />,
  );

  assert.equal(markup.match(/Nested schema depth limit reached\./g)?.length, 1);
  assert.doesNotMatch(markup, /\{&quot;child&quot;/);
});
