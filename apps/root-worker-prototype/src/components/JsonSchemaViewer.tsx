import type { ReactNode } from "react";

const MAX_SCHEMA_NODES = 500;
const MAX_SCHEMA_DEPTH = 12;

type SchemaRecord = Record<string, unknown>;
type RenderBudget = { remaining: number; omissionRendered: boolean };

export function JsonSchemaViewer({ schema }: { schema: unknown }) {
  const budget: RenderBudget = {
    remaining: MAX_SCHEMA_NODES,
    omissionRendered: false,
  };
  return (
    <div className="json-schema-viewer" aria-label="Input JSON Schema">
      {renderStructuredValue("Schema", schema, 0, budget, true)}
    </div>
  );
}

function renderSchemaNode(
  schema: SchemaRecord,
  depth: number,
  budget: RenderBudget,
  name?: string,
  required = false,
): ReactNode {
  if (!consumeBudget(budget)) return renderOmission(budget);
  if (depth > MAX_SCHEMA_DEPTH) {
    return <SchemaLimit copy="Nested schema depth limit reached." />;
  }

  const properties = isRecord(schema.properties) ? schema.properties : null;
  const requiredNames = new Set(
    Array.isArray(schema.required)
      ? schema.required.filter((value): value is string => typeof value === "string")
      : [],
  );
  const knownKeys = new Set([
    "$id", "$ref", "$schema", "additionalProperties", "allOf", "anyOf", "const",
    "default", "deprecated", "description", "enum", "examples", "format", "items",
    "maxItems", "maxLength", "maximum", "minItems", "minLength", "minimum",
    "multipleOf", "oneOf", "pattern", "properties", "required", "title", "type",
    "uniqueItems",
  ]);
  const factKeys = [
    "format", "default", "const", "enum", "examples", "minimum", "maximum",
    "multipleOf", "minLength", "maxLength", "pattern", "minItems", "maxItems",
    "uniqueItems", "$ref",
  ];

  return (
    <section className="json-schema-node">
      <header>
        <strong>{name ?? stringValue(schema.title) ?? "Schema"}</strong>
        <span className="json-schema-type">{schemaTypeLabel(schema)}</span>
        {required ? <span className="json-schema-required">required</span> : null}
      </header>
      {typeof schema.description === "string" ? <p>{schema.description}</p> : null}
      <div className="json-schema-facts">
        {renderEntries(schema, factKeys, depth + 1, budget)}
      </div>
      {properties
        ? renderGroup(
            "Properties",
            Object.keys(properties)
              .sort((left, right) => left.localeCompare(right))
              .map((propertyName) => () =>
                renderStructuredValue(
                  propertyName,
                  properties[propertyName],
                  depth + 1,
                  budget,
                  true,
                  requiredNames.has(propertyName),
                ),
              ),
            budget,
          )
        : null}
      {schema.items !== undefined
        ? renderGroup(
            "Array items",
            Array.isArray(schema.items)
              ? schema.items.map((item, index) => () =>
                  renderStructuredValue(`Item ${index + 1}`, item, depth + 1, budget, true),
                )
              : [() => renderStructuredValue("Items", schema.items, depth + 1, budget, true)],
            budget,
          )
        : null}
      {(["allOf", "anyOf", "oneOf"] as const).map((keyword) => {
        const value = schema[keyword];
        if (value === undefined) return null;
        const branches = Array.isArray(value) ? value : [value];
        return renderGroup(
          schemaKeywordLabel(keyword),
          branches.map((branch, index) => () =>
            renderStructuredValue(`Option ${index + 1}`, branch, depth + 1, budget, true),
          ),
          budget,
          keyword,
        );
      })}
      {schema.additionalProperties !== undefined
        ? renderGroup(
            "Additional properties",
            [() =>
              renderStructuredValue(
                "Allowed",
                schema.additionalProperties,
                depth + 1,
                budget,
                true,
              )],
            budget,
          )
        : null}
      {renderEntries(
        schema,
        Object.keys(schema)
          .filter((key) => !knownKeys.has(key))
          .sort((left, right) => left.localeCompare(right)),
        depth + 1,
        budget,
      )}
    </section>
  );
}

function renderEntries(
  source: SchemaRecord,
  keys: string[],
  depth: number,
  budget: RenderBudget,
) {
  const rendered: ReactNode[] = [];
  for (const key of keys) {
    if (budget.remaining <= 0) break;
    if (source[key] === undefined) continue;
    rendered.push(
      <span key={key}>
        {renderStructuredValue(schemaFactLabel(key), source[key], depth, budget)}
      </span>,
    );
  }
  if (budget.remaining <= 0) {
    rendered.push(<span key="omission">{renderOmission(budget)}</span>);
  }
  return rendered;
}

function renderGroup(
  label: string,
  children: Array<() => ReactNode>,
  budget: RenderBudget,
  key?: string,
) {
  const rendered: ReactNode[] = [];
  for (let index = 0; index < children.length && budget.remaining > 0; index += 1) {
    rendered.push(<span key={index}>{children[index]()}</span>);
  }
  if (budget.remaining <= 0) {
    rendered.push(<span key="omission">{renderOmission(budget)}</span>);
  }
  if (rendered.length === 0) return null;
  return (
    <div key={key} className="json-schema-children">
      <span className="json-schema-group-label">{label}</span>
      {rendered}
    </div>
  );
}

function renderStructuredValue(
  label: string,
  value: unknown,
  depth: number,
  budget: RenderBudget,
  schemaObject = false,
  required = false,
): ReactNode {
  if (budget.remaining <= 0) return renderOmission(budget);
  if (depth > MAX_SCHEMA_DEPTH) {
    consumeBudget(budget);
    return <SchemaLimit copy="Nested schema depth limit reached." />;
  }
  if (isRecord(value)) {
    return schemaObject
      ? renderSchemaNode(value, depth, budget, label, required)
      : renderObjectValue(label, value, depth, budget);
  }
  if (Array.isArray(value)) {
    if (!consumeBudget(budget)) return renderOmission(budget);
    return renderGroup(
      label,
      value.map((item, index) => () =>
        renderStructuredValue(`Item ${index + 1}`, item, depth + 1, budget),
      ),
      budget,
    );
  }
  if (!consumeBudget(budget)) return renderOmission(budget);
  return <SchemaValue label={label} value={value} />;
}

function renderObjectValue(
  label: string,
  value: SchemaRecord,
  depth: number,
  budget: RenderBudget,
) {
  if (!consumeBudget(budget)) return renderOmission(budget);
  return renderGroup(
    label,
    Object.keys(value)
      .sort((left, right) => left.localeCompare(right))
      .map((key) => () => renderStructuredValue(key, value[key], depth + 1, budget)),
    budget,
  );
}

function consumeBudget(budget: RenderBudget) {
  if (budget.remaining <= 0) return false;
  budget.remaining -= 1;
  return true;
}

function renderOmission(budget: RenderBudget) {
  if (budget.omissionRendered) return null;
  budget.omissionRendered = true;
  return <SchemaLimit copy="Remaining schema omitted from this view." />;
}

function SchemaValue({ label, value }: { label: string; value: unknown }) {
  return (
    <div className="json-schema-value">
      <span>{label}</span>
      <code>{displayPrimitive(value)}</code>
    </div>
  );
}

function SchemaLimit({ copy }: { copy: string }) {
  return <p className="json-schema-limit">{copy}</p>;
}

function schemaTypeLabel(schema: SchemaRecord) {
  if (Array.isArray(schema.type)) return schema.type.map(String).join(" | ");
  if (typeof schema.type === "string") return schema.type;
  if (schema.properties !== undefined) return "object";
  if (schema.items !== undefined) return "array";
  if (schema.$ref !== undefined) return "reference";
  return "schema";
}

function schemaKeywordLabel(keyword: string) {
  return keyword.replace(/([a-z])([A-Z])/g, "$1 $2").replace(/^./, (value) => value.toUpperCase());
}

function schemaFactLabel(keyword: string) {
  if (keyword === "enum") return "Allowed values";
  if (keyword === "const") return "Constant";
  if (keyword === "$ref") return "Reference";
  return schemaKeywordLabel(keyword);
}

function displayPrimitive(value: unknown) {
  if (typeof value === "string") return value;
  if (value === undefined) return "undefined";
  if (value === null) return "null";
  return String(value);
}

function stringValue(value: unknown) {
  return typeof value === "string" ? value : null;
}

function isRecord(value: unknown): value is SchemaRecord {
  return typeof value === "object" && value !== null && !Array.isArray(value);
}
