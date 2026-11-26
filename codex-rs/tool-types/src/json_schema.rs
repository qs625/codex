use serde::Deserialize;
use serde::Serialize;
use serde_json::Value as JsonValue;
use serde_json::json;
use std::collections::BTreeMap;
use std::collections::BTreeSet;

/// Primitive JSON Schema type names we support in tool definitions.
///
/// This mirrors the OpenAI Structured Outputs subset for JSON Schema `type`:
/// string, number, boolean, integer, object, array, and null.
/// Keywords such as `enum`, `const`, and `anyOf` are modeled separately.
/// See <https://developers.openai.com/api/docs/guides/structured-outputs#supported-schemas>.
#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum JsonSchemaPrimitiveType {
    String,
    Number,
    Boolean,
    Integer,
    Object,
    Array,
    Null,
}

/// JSON Schema `type` supports either a single type name or a union of names.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(untagged)]
pub enum JsonSchemaType {
    Single(JsonSchemaPrimitiveType),
    Multiple(Vec<JsonSchemaPrimitiveType>),
}

/// Generic JSON-Schema subset needed for our tool definitions.
#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
pub struct JsonSchema {
    #[serde(rename = "type", skip_serializing_if = "Option::is_none")]
    pub schema_type: Option<JsonSchemaType>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub description: Option<String>,
    #[serde(rename = "enum", skip_serializing_if = "Option::is_none")]
    pub enum_values: Option<Vec<JsonValue>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub items: Option<Box<JsonSchema>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub properties: Option<BTreeMap<String, JsonSchema>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub required: Option<Vec<String>>,
    #[serde(
        rename = "additionalProperties",
        skip_serializing_if = "Option::is_none"
    )]
    pub additional_properties: Option<AdditionalProperties>,
    #[serde(rename = "anyOf", skip_serializing_if = "Option::is_none")]
    pub any_of: Option<Vec<JsonSchema>>,
}

impl JsonSchema {
    /// Construct a scalar/object/array schema with a single JSON Schema type.
    fn typed(schema_type: JsonSchemaPrimitiveType, description: Option<String>) -> Self {
        Self {
            schema_type: Some(JsonSchemaType::Single(schema_type)),
            description,
            ..Default::default()
        }
    }

    pub fn any_of(variants: Vec<JsonSchema>, description: Option<String>) -> Self {
        Self {
            description,
            any_of: Some(variants),
            ..Default::default()
        }
    }

    pub fn boolean(description: Option<String>) -> Self {
        Self::typed(JsonSchemaPrimitiveType::Boolean, description)
    }

    pub fn string(description: Option<String>) -> Self {
        Self::typed(JsonSchemaPrimitiveType::String, description)
    }

    pub fn number(description: Option<String>) -> Self {
        Self::typed(JsonSchemaPrimitiveType::Number, description)
    }

    pub fn integer(description: Option<String>) -> Self {
        Self::typed(JsonSchemaPrimitiveType::Integer, description)
    }

    pub fn string_enum(values: Vec<JsonValue>, description: Option<String>) -> Self {
        Self {
            schema_type: Some(JsonSchemaType::Single(JsonSchemaPrimitiveType::String)),
            description,
            enum_values: Some(values),
            ..Default::default()
        }
    }

    pub fn array(items: JsonSchema, description: Option<String>) -> Self {
        Self {
            schema_type: Some(JsonSchemaType::Single(JsonSchemaPrimitiveType::Array)),
            description,
            items: Some(Box::new(items)),
            ..Default::default()
        }
    }

    pub fn object(
        properties: BTreeMap<String, JsonSchema>,
        required: Option<Vec<String>>,
        additional_properties: Option<AdditionalProperties>,
    ) -> Self {
        Self {
            schema_type: Some(JsonSchemaType::Single(JsonSchemaPrimitiveType::Object)),
            properties: Some(properties),
            required,
            additional_properties,
            ..Default::default()
        }
    }
}

/// Whether additional properties are allowed, and if so, any required schema.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(untagged)]
pub enum AdditionalProperties {
    Boolean(bool),
    Schema(Box<JsonSchema>),
}

impl From<bool> for AdditionalProperties {
    fn from(value: bool) -> Self {
        Self::Boolean(value)
    }
}

impl From<JsonSchema> for AdditionalProperties {
    fn from(value: JsonSchema) -> Self {
        Self::Schema(Box::new(value))
    }
}

/// Parse the tool `input_schema` or return an error for invalid schema.
pub fn parse_tool_input_schema(input_schema: &JsonValue) -> Result<JsonSchema, serde_json::Error> {
    let mut input_schema = input_schema.clone();
    sanitize_json_schema(&mut input_schema)?;
    let schema: JsonSchema = serde_json::from_value(input_schema)?;
    if matches!(
        schema.schema_type,
        Some(JsonSchemaType::Single(JsonSchemaPrimitiveType::Null))
    ) {
        return Err(singleton_null_schema_error());
    }
    Ok(schema)
}

/// Sanitize a JSON Schema (as serde_json::Value) so it can fit our limited
/// schema representation. This function:
/// - Ensures every typed schema object has a `"type"` when required.
/// - Preserves explicit `anyOf`.
/// - Normalizes `oneOf` to `anyOf` only when required string-valued
///   discriminators prove that the branches are mutually exclusive.
/// - Collapses `const` into single-value `enum`.
/// - Fills required child fields for object/array schema types, including
///   nullable unions, with permissive defaults when absent.
fn sanitize_json_schema(value: &mut JsonValue) -> Result<(), serde_json::Error> {
    match value {
        JsonValue::Bool(_) => {
            // JSON Schema boolean form: true/false. Coerce to an accept-all string.
            *value = json!({ "type": "string" });
        }
        JsonValue::Array(values) => {
            for value in values {
                sanitize_json_schema(value)?;
            }
        }
        JsonValue::Object(map) => {
            if map.contains_key("anyOf") && map.contains_key("oneOf") {
                return Err(invalid_schema_error(
                    "tool input schema must not contain both anyOf and oneOf at the same node",
                ));
            }

            if let Some(properties) = map.get_mut("properties")
                && let Some(properties_map) = properties.as_object_mut()
            {
                for value in properties_map.values_mut() {
                    sanitize_json_schema(value)?;
                }
            }
            if let Some(items) = map.get_mut("items") {
                sanitize_json_schema(items)?;
            }
            if let Some(additional_properties) = map.get_mut("additionalProperties")
                && !matches!(additional_properties, JsonValue::Bool(_))
            {
                sanitize_json_schema(additional_properties)?;
            }
            if let Some(value) = map.get_mut("prefixItems") {
                sanitize_json_schema(value)?;
            }
            if let Some(value) = map.get_mut("anyOf") {
                sanitize_json_schema(value)?;
            }
            if let Some(value) = map.get_mut("oneOf") {
                sanitize_json_schema(value)?;
            }

            if let Some(const_value) = map.remove("const") {
                map.insert("enum".to_string(), JsonValue::Array(vec![const_value]));
            }

            normalize_disjoint_one_of(map)?;

            let mut schema_types = normalized_schema_types(map);

            if schema_types.is_empty() && map.contains_key("anyOf") {
                return Ok(());
            }

            if schema_types.is_empty() {
                if map.contains_key("properties")
                    || map.contains_key("required")
                    || map.contains_key("additionalProperties")
                {
                    schema_types.push(JsonSchemaPrimitiveType::Object);
                } else if map.contains_key("items") || map.contains_key("prefixItems") {
                    schema_types.push(JsonSchemaPrimitiveType::Array);
                } else if map.contains_key("enum") || map.contains_key("format") {
                    schema_types.push(JsonSchemaPrimitiveType::String);
                } else if map.contains_key("minimum")
                    || map.contains_key("maximum")
                    || map.contains_key("exclusiveMinimum")
                    || map.contains_key("exclusiveMaximum")
                    || map.contains_key("multipleOf")
                {
                    schema_types.push(JsonSchemaPrimitiveType::Number);
                } else {
                    schema_types.push(JsonSchemaPrimitiveType::String);
                }
            }

            write_schema_types(map, &schema_types);
            ensure_default_children_for_schema_types(map, &schema_types);
        }
        _ => {}
    }

    Ok(())
}

fn normalize_disjoint_one_of(
    map: &mut serde_json::Map<String, JsonValue>,
) -> Result<(), serde_json::Error> {
    let Some(one_of) = map.remove("oneOf") else {
        return Ok(());
    };
    let Some(variants) = one_of.as_array() else {
        return Err(invalid_schema_error(
            "tool input schema oneOf must be an array",
        ));
    };
    if !has_disjoint_string_discriminator(variants) {
        return Err(invalid_schema_error(
            "tool input schema oneOf is unsupported unless every branch has a required, distinct single-string discriminator",
        ));
    }
    map.insert("anyOf".to_string(), one_of);
    Ok(())
}

/// How many jointly-required properties we are willing to combine when proving
/// that `oneOf` branches cannot overlap.
const MAX_DISCRIMINATOR_PROPERTIES: usize = 3;

/// Prove that `oneOf` branches are mutually exclusive.
///
/// A property is only usable when *every* branch guarantees it is present, so
/// we first intersect the required sets of all branches. For each combination
/// of up to [`MAX_DISCRIMINATOR_PROPERTIES`] such properties we compute, per
/// branch, the set of string tuples the branch permits (`enum` or `const`, and
/// for a nested `anyOf` branch the union over its alternatives). If the
/// per-branch tuple sets are pairwise disjoint, no instance can satisfy two
/// branches at once, which is exactly mutual exclusivity.
///
/// This is a conservative proof: any non-string value, missing value, or
/// unconstrained property makes the branch's tuple set unavailable, so the
/// combination is rejected rather than assumed disjoint.
fn has_disjoint_string_discriminator(variants: &[JsonValue]) -> bool {
    if variants.is_empty() {
        return false;
    }
    // The proof only holds for object instances: `required`/`properties` do not
    // constrain non-objects, so a nullable or otherwise non-object branch could
    // be satisfied without the discriminator and overlap another branch. Reject
    // those shapes instead of proving exclusivity for them.
    if !variants.iter().all(is_exactly_object_schema) {
        return false;
    }

    let mut common_required: Option<Vec<&str>> = None;
    for variant in variants {
        let required = guaranteed_required_properties(variant);
        common_required = Some(match common_required {
            None => required,
            Some(existing) => existing
                .into_iter()
                .filter(|name| required.contains(name))
                .collect(),
        });
        if common_required.as_ref().is_some_and(Vec::is_empty) {
            return false;
        }
    }
    let Some(common_required) = common_required else {
        return false;
    };
    if common_required.is_empty() {
        return false;
    }

    let max_size = MAX_DISCRIMINATOR_PROPERTIES.min(common_required.len());
    for size in 1..=max_size {
        for combination in property_combinations(&common_required, size) {
            if combination_proves_disjoint(variants, &combination) {
                return true;
            }
        }
    }
    false
}

/// Whether every instance accepted by `schema` is a JSON object.
///
/// A nested `anyOf` accepts any of its alternatives, so it is object-only when
/// all alternatives are. An explicit `type` of `"object"` or `["object"]`
/// qualifies; anything else (including nullable unions) does not.
fn is_exactly_object_schema(schema: &JsonValue) -> bool {
    if let Some(alternatives) = schema.get("anyOf").and_then(JsonValue::as_array) {
        return !alternatives.is_empty() && alternatives.iter().all(is_exactly_object_schema);
    }
    match schema.get("type") {
        Some(JsonValue::String(schema_type)) => schema_type == "object",
        Some(JsonValue::Array(schema_types)) => {
            schema_types.len() == 1 && schema_types[0].as_str() == Some("object")
        }
        _ => false,
    }
}

/// Properties that a schema value guarantees to require.
///
/// For a nested `anyOf` branch the instance picks one alternative, so a
/// property is only guaranteed when every alternative requires it.
fn guaranteed_required_properties(schema: &JsonValue) -> Vec<&str> {
    if let Some(alternatives) = schema.get("anyOf").and_then(JsonValue::as_array) {
        let mut guaranteed: Option<Vec<&str>> = None;
        for alternative in alternatives {
            let required = guaranteed_required_properties(alternative);
            guaranteed = Some(match guaranteed {
                None => required,
                Some(existing) => existing
                    .into_iter()
                    .filter(|name| required.contains(name))
                    .collect(),
            });
            if guaranteed.as_ref().is_some_and(Vec::is_empty) {
                break;
            }
        }
        return guaranteed.unwrap_or_default();
    }
    schema
        .get("required")
        .and_then(JsonValue::as_array)
        .map(|required| required.iter().filter_map(JsonValue::as_str).collect())
        .unwrap_or_default()
}

fn property_combinations<'a>(properties: &[&'a str], size: usize) -> Vec<Vec<&'a str>> {
    fn collect<'a>(
        properties: &[&'a str],
        size: usize,
        start: usize,
        current: &mut Vec<&'a str>,
        out: &mut Vec<Vec<&'a str>>,
    ) {
        if current.len() == size {
            out.push(current.clone());
            return;
        }
        for index in start..properties.len() {
            current.push(properties[index]);
            collect(properties, size, index + 1, current, out);
            current.pop();
        }
    }
    let mut out = Vec::new();
    let mut current = Vec::with_capacity(size);
    collect(properties, size, 0, &mut current, &mut out);
    out
}

fn combination_proves_disjoint(variants: &[JsonValue], properties: &[&str]) -> bool {
    let mut per_branch = Vec::with_capacity(variants.len());
    for variant in variants {
        let mut value_sets = Vec::with_capacity(properties.len());
        for property in properties {
            match possible_string_values(variant, property) {
                Some(values) if !values.is_empty() => value_sets.push(values),
                _ => return false,
            }
        }
        let tuples = cartesian_product(&value_sets);
        if tuples.is_empty() {
            return false;
        }
        per_branch.push(tuples);
    }
    for left in 0..per_branch.len() {
        for right in (left + 1)..per_branch.len() {
            if !per_branch[left].is_disjoint(&per_branch[right]) {
                return false;
            }
        }
    }
    true
}

/// Every string value the branch allows for `property`.
///
/// A nested `anyOf` branch may satisfy any one alternative, so the result is the
/// union of the alternatives' value sets. This over-approximates the branch,
/// which keeps the disjointness proof conservative.
fn possible_string_values(schema: &JsonValue, property: &str) -> Option<BTreeSet<String>> {
    if let Some(alternatives) = schema.get("anyOf").and_then(JsonValue::as_array) {
        let mut union = BTreeSet::new();
        for alternative in alternatives {
            union.extend(possible_string_values(alternative, property)?);
        }
        return Some(union);
    }
    let property_schema = schema
        .get("properties")
        .and_then(JsonValue::as_object)?
        .get(property)?;
    string_value_set(property_schema)
}

fn string_value_set(schema: &JsonValue) -> Option<BTreeSet<String>> {
    if let Some(values) = schema.get("enum").and_then(JsonValue::as_array) {
        if values.is_empty() {
            return None;
        }
        let mut set = BTreeSet::new();
        for value in values {
            set.insert(value.as_str()?.to_string());
        }
        return Some(set);
    }
    let value = schema.get("const")?.as_str()?;
    Some(BTreeSet::from([value.to_string()]))
}

fn cartesian_product(value_sets: &[BTreeSet<String>]) -> BTreeSet<Vec<String>> {
    let mut product: BTreeSet<Vec<String>> = BTreeSet::from([Vec::new()]);
    for value_set in value_sets {
        let mut next = BTreeSet::new();
        for prefix in &product {
            for value in value_set {
                let mut tuple = prefix.clone();
                tuple.push(value.clone());
                next.insert(tuple);
            }
        }
        product = next;
    }
    product
}

fn ensure_default_children_for_schema_types(
    map: &mut serde_json::Map<String, JsonValue>,
    schema_types: &[JsonSchemaPrimitiveType],
) {
    if schema_types.contains(&JsonSchemaPrimitiveType::Object) && !map.contains_key("properties") {
        map.insert(
            "properties".to_string(),
            JsonValue::Object(serde_json::Map::new()),
        );
    }

    if schema_types.contains(&JsonSchemaPrimitiveType::Array) && !map.contains_key("items") {
        map.insert("items".to_string(), json!({ "type": "string" }));
    }
}

fn normalized_schema_types(
    map: &serde_json::Map<String, JsonValue>,
) -> Vec<JsonSchemaPrimitiveType> {
    let Some(schema_type) = map.get("type") else {
        return Vec::new();
    };

    match schema_type {
        JsonValue::String(schema_type) => schema_type_from_str(schema_type).into_iter().collect(),
        JsonValue::Array(schema_types) => schema_types
            .iter()
            .filter_map(JsonValue::as_str)
            .filter_map(schema_type_from_str)
            .collect(),
        _ => Vec::new(),
    }
}

fn write_schema_types(
    map: &mut serde_json::Map<String, JsonValue>,
    schema_types: &[JsonSchemaPrimitiveType],
) {
    match schema_types {
        [] => {
            map.remove("type");
        }
        [schema_type] => {
            map.insert(
                "type".to_string(),
                JsonValue::String(schema_type_name(*schema_type).to_string()),
            );
        }
        _ => {
            map.insert(
                "type".to_string(),
                JsonValue::Array(
                    schema_types
                        .iter()
                        .map(|schema_type| {
                            JsonValue::String(schema_type_name(*schema_type).to_string())
                        })
                        .collect(),
                ),
            );
        }
    }
}

fn schema_type_from_str(schema_type: &str) -> Option<JsonSchemaPrimitiveType> {
    match schema_type {
        "string" => Some(JsonSchemaPrimitiveType::String),
        "number" => Some(JsonSchemaPrimitiveType::Number),
        "boolean" => Some(JsonSchemaPrimitiveType::Boolean),
        "integer" => Some(JsonSchemaPrimitiveType::Integer),
        "object" => Some(JsonSchemaPrimitiveType::Object),
        "array" => Some(JsonSchemaPrimitiveType::Array),
        "null" => Some(JsonSchemaPrimitiveType::Null),
        _ => None,
    }
}

fn schema_type_name(schema_type: JsonSchemaPrimitiveType) -> &'static str {
    match schema_type {
        JsonSchemaPrimitiveType::String => "string",
        JsonSchemaPrimitiveType::Number => "number",
        JsonSchemaPrimitiveType::Boolean => "boolean",
        JsonSchemaPrimitiveType::Integer => "integer",
        JsonSchemaPrimitiveType::Object => "object",
        JsonSchemaPrimitiveType::Array => "array",
        JsonSchemaPrimitiveType::Null => "null",
    }
}

fn singleton_null_schema_error() -> serde_json::Error {
    invalid_schema_error("tool input schema must not be a singleton null type")
}

fn invalid_schema_error(message: &'static str) -> serde_json::Error {
    serde_json::Error::io(std::io::Error::new(
        std::io::ErrorKind::InvalidInput,
        message,
    ))
}

#[cfg(test)]
mod tests {
    use pretty_assertions::assert_eq;
    use serde_json::json;

    use super::parse_tool_input_schema;

    #[test]
    fn normalizes_one_of_object_variants_to_provider_supported_any_of() {
        let schema = parse_tool_input_schema(&json!({
            "type": "object",
            "properties": {
                "schedule": {
                    "oneOf": [
                        {
                            "type": "object",
                            "properties": {
                                "kind": { "const": "once_after" },
                                "delay_ms": { "type": "integer" }
                            },
                            "required": ["kind", "delay_ms"],
                            "additionalProperties": false
                        },
                        {
                            "type": "object",
                            "properties": {
                                "kind": { "const": "every_interval" },
                                "interval_ms": { "type": "integer" }
                            },
                            "required": ["kind", "interval_ms"],
                            "additionalProperties": false
                        }
                    ]
                }
            },
            "required": ["schedule"],
            "additionalProperties": false
        }))
        .expect("oneOf schema should parse");

        assert_eq!(
            serde_json::to_value(schema).expect("schema should serialize"),
            json!({
                "type": "object",
                "properties": {
                    "schedule": {
                        "anyOf": [
                            {
                                "type": "object",
                                "properties": {
                                    "delay_ms": { "type": "integer" },
                                    "kind": {
                                        "type": "string",
                                        "enum": ["once_after"]
                                    }
                                },
                                "required": ["kind", "delay_ms"],
                                "additionalProperties": false
                            },
                            {
                                "type": "object",
                                "properties": {
                                    "interval_ms": { "type": "integer" },
                                    "kind": {
                                        "type": "string",
                                        "enum": ["every_interval"]
                                    }
                                },
                                "required": ["kind", "interval_ms"],
                                "additionalProperties": false
                            }
                        ]
                    }
                },
                "required": ["schedule"],
                "additionalProperties": false
            })
        );
    }

    #[test]
    fn rejects_one_of_without_a_disjoint_discriminator() {
        let error = parse_tool_input_schema(&json!({
            "oneOf": [
                {"type": "string"},
                {"type": "string", "enum": ["fixed"]}
            ]
        }))
        .expect_err("ambiguous oneOf should be rejected");

        assert!(
            error
                .to_string()
                .contains("required, distinct single-string discriminator")
        );
    }

    #[test]
    fn rejects_numeric_one_of_discriminators() {
        let error = parse_tool_input_schema(&json!({
            "oneOf": [
                {
                    "type": "object",
                    "properties": {"kind": {"const": 1}},
                    "required": ["kind"]
                },
                {
                    "type": "object",
                    "properties": {"kind": {"const": 1.0}},
                    "required": ["kind"]
                }
            ]
        }))
        .expect_err("numeric discriminator equality must not be approximated");

        assert!(
            error
                .to_string()
                .contains("required, distinct single-string discriminator")
        );
    }

    #[test]
    fn rejects_schema_node_with_any_of_and_one_of() {
        let error = parse_tool_input_schema(&json!({
            "anyOf": [{"type": "string"}],
            "oneOf": [{"type": "number"}]
        }))
        .expect_err("colliding union keywords should be rejected");

        assert!(
            error
                .to_string()
                .contains("must not contain both anyOf and oneOf")
        );
    }

    #[test]
    fn accepts_multi_value_enum_against_const_discriminator() {
        // The real REA `subject.format` shape: one branch is a multi-value enum,
        // the other a single `const`. The sets are disjoint even though the
        // first is not a singleton enum.
        let schema = parse_tool_input_schema(&json!({
            "oneOf": [
                {
                    "type": "object",
                    "properties": {
                        "format": {"enum": ["hopper", "sections", "entitlements"]}
                    },
                    "required": ["format"]
                },
                {
                    "type": "object",
                    "properties": {"format": {"const": "raw-binary"}},
                    "required": ["format"]
                }
            ]
        }))
        .expect("multi-value enum vs const should be disjoint");

        assert!(schema.any_of.is_some(), "oneOf should become anyOf");
    }

    #[test]
    fn accepts_two_property_combination_discriminator() {
        // Neither `kind` nor `collection` alone is disjoint, but the pair is.
        let schema = parse_tool_input_schema(&json!({
            "oneOf": [
                {
                    "type": "object",
                    "properties": {
                        "kind": {"const": "item"},
                        "collection": {"const": "modules"}
                    },
                    "required": ["kind", "collection"]
                },
                {
                    "type": "object",
                    "properties": {
                        "kind": {"const": "item"},
                        "collection": {"enum": ["sections", "symbols"]}
                    },
                    "required": ["kind", "collection"]
                }
            ]
        }))
        .expect("joint kind+collection discriminator should be disjoint");

        assert!(schema.any_of.is_some());
    }

    #[test]
    fn accepts_nested_single_key_one_of_branch() {
        // The `inspect_analysis_view.view` shape: an outer branch is itself a
        // bare `oneOf`, which must be flattened before proving disjointness.
        let schema = parse_tool_input_schema(&json!({
            "oneOf": [
                {
                    "type": "object",
                    "properties": {"kind": {"const": "summary"}},
                    "required": ["kind"]
                },
                {
                    "oneOf": [
                        {
                            "type": "object",
                            "properties": {
                                "kind": {"const": "inventory"},
                                "collection": {"const": "occurrences"}
                            },
                            "required": ["kind", "collection"]
                        },
                        {
                            "type": "object",
                            "properties": {
                                "kind": {"const": "inventory"},
                                "collection": {"enum": ["nodes", "edges"]}
                            },
                            "required": ["kind", "collection"]
                        }
                    ]
                }
            ]
        }))
        .expect("nested single-key oneOf should flatten and prove disjoint");

        assert!(schema.any_of.is_some());
    }

    #[test]
    fn rejects_overlapping_multi_value_discriminators() {
        let error = parse_tool_input_schema(&json!({
            "oneOf": [
                {
                    "type": "object",
                    "properties": {"format": {"enum": ["a", "b"]}},
                    "required": ["format"]
                },
                {
                    "type": "object",
                    "properties": {"format": {"enum": ["b", "c"]}},
                    "required": ["format"]
                }
            ]
        }))
        .expect_err("overlapping value sets must stay rejected");

        assert!(
            error
                .to_string()
                .contains("required, distinct single-string discriminator")
        );
    }

    #[test]
    fn rejects_non_string_enum_discriminator() {
        let error = parse_tool_input_schema(&json!({
            "oneOf": [
                {
                    "type": "object",
                    "properties": {"kind": {"enum": [1, 2]}},
                    "required": ["kind"]
                },
                {
                    "type": "object",
                    "properties": {"kind": {"const": 3}},
                    "required": ["kind"]
                }
            ]
        }))
        .expect_err("non-string discriminator values must stay rejected");

        assert!(
            error
                .to_string()
                .contains("required, distinct single-string discriminator")
        );
    }

    #[test]
    fn rejects_nullable_branch_before_proving_exclusivity() {
        // `required`/`properties` do not constrain `null`, so a nullable branch
        // can satisfy the discriminator-free `null` instance of another branch.
        // The discriminator proof must not be applied to non-object branches.
        let error = parse_tool_input_schema(&json!({
            "oneOf": [
                {
                    "type": ["object", "null"],
                    "properties": {"format": {"const": "a"}},
                    "required": ["format"]
                },
                {
                    "type": "object",
                    "properties": {"format": {"const": "b"}},
                    "required": ["format"]
                }
            ]
        }))
        .expect_err("nullable oneOf branches must not be proven disjoint");

        assert!(
            error
                .to_string()
                .contains("required, distinct single-string discriminator")
        );
    }

    #[test]
    fn real_rea_tool_schemas_all_convert() {
        let fixture: serde_json::Value =
            serde_json::from_str(include_str!("json_schema_rea_fixture.json"))
                .expect("fixture should parse");
        let schemas = fixture["schemas"]
            .as_object()
            .expect("fixture should have schemas");
        assert_eq!(schemas.len(), 37, "fixture should keep the regression set");

        let mut converted_one_of = 0usize;
        for (name, input_schema) in schemas {
            let mut probe = input_schema.clone();
            converted_one_of += count_one_of_nodes(&mut probe);
            parse_tool_input_schema(input_schema)
                .unwrap_or_else(|error| panic!("tool {name} failed to convert: {error}"));

            // `JsonSchema` silently drops unknown keys, so a leftover `oneOf`
            // would otherwise pass unnoticed. Assert the sanitizer actually
            // rewrote every node.
            let mut sanitized = input_schema.clone();
            super::sanitize_json_schema(&mut sanitized)
                .unwrap_or_else(|error| panic!("tool {name} failed to sanitize: {error}"));
            assert_eq!(
                count_one_of_nodes(&mut sanitized),
                0,
                "tool {name} still contains oneOf after sanitize"
            );
        }
        assert_eq!(
            converted_one_of, 201,
            "fixture should exercise every oneOf node"
        );
    }

    fn count_one_of_nodes(value: &mut serde_json::Value) -> usize {
        let mut count = 0;
        match value {
            serde_json::Value::Object(map) => {
                if map.contains_key("oneOf") {
                    count += 1;
                }
                for child in map.values_mut() {
                    count += count_one_of_nodes(child);
                }
            }
            serde_json::Value::Array(values) => {
                for child in values {
                    count += count_one_of_nodes(child);
                }
            }
            _ => {}
        }
        count
    }
}
