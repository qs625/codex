use tool_service_api::JsonSchema;
use tool_service_api::ResponsesApiNamespaceTool;
use tool_service_api::ToolSpec;

const MAX_DESCRIPTION_CHARS: usize = 240;
const MAX_NAME_CHARS: usize = 96;
const MAX_PARAMETER_NAME_CHARS: usize = 64;
const MAX_PARAMETER_NAMES: usize = 24;
const MAX_TOOL_LINE_CHARS: usize = 1_024;
const MAX_SECTION_CHARS: usize = 16_000;
const OMITTED_FOOTER_BUDGET_CHARS: usize = 96;

pub(crate) fn render_initial_tools_section(specs: &[ToolSpec]) -> String {
    let total_tools = specs
        .iter()
        .map(|spec| match spec {
            ToolSpec::Namespace(namespace) => namespace.tools.len(),
            _ => 1,
        })
        .sum::<usize>();
    let mut lines = vec![
        "# Tools".to_string(),
        String::new(),
        "This is the tool snapshot from thread initialization. Tools available on later turns may differ."
            .to_string(),
        String::new(),
    ];

    if total_tools == 0 {
        lines.push("No tools were available when this thread was initialized.".to_string());
        return lines.join("\n");
    }

    let mut rendered_tools = 0usize;
    'specs: for spec in specs {
        match spec {
            ToolSpec::Function(tool) => {
                if !push_tool_line(
                    &mut lines,
                    &tool.name,
                    &tool.description,
                    Some(&tool.parameters),
                ) {
                    break 'specs;
                }
                rendered_tools += 1;
            }
            ToolSpec::Namespace(namespace) => {
                for nested in &namespace.tools {
                    let ResponsesApiNamespaceTool::Function(tool) = nested;
                    if !push_tool_line(
                        &mut lines,
                        &format!("{}.{}", namespace.name, tool.name),
                        &tool.description,
                        Some(&tool.parameters),
                    ) {
                        break 'specs;
                    }
                    rendered_tools += 1;
                }
            }
            ToolSpec::ToolSearch {
                description,
                parameters,
                ..
            } => {
                if !push_tool_line(&mut lines, "tool_search", description, Some(parameters)) {
                    break 'specs;
                }
                rendered_tools += 1;
            }
            ToolSpec::ImageGeneration { .. } => {
                if !push_tool_line(&mut lines, "image_generation", "", None) {
                    break 'specs;
                }
                rendered_tools += 1;
            }
            ToolSpec::WebSearch { .. } => {
                if !push_tool_line(&mut lines, "web_search", "", None) {
                    break 'specs;
                }
                rendered_tools += 1;
            }
            ToolSpec::Freeform(tool) => {
                if !push_tool_line(&mut lines, &tool.name, &tool.description, None) {
                    break 'specs;
                }
                rendered_tools += 1;
            }
        }
    }

    let omitted = total_tools.saturating_sub(rendered_tools);
    if omitted > 0 {
        let footer = format!("- … {omitted} additional tools omitted by context budget");
        debug_assert!(footer.chars().count() + 1 <= OMITTED_FOOTER_BUDGET_CHARS);
        lines.push(footer);
    }
    let rendered = lines.join("\n");
    debug_assert!(rendered.chars().count() <= MAX_SECTION_CHARS);
    rendered
}

fn push_tool_line(
    lines: &mut Vec<String>,
    name: &str,
    description: &str,
    parameters: Option<&JsonSchema>,
) -> bool {
    let name = truncate_chars(&single_line(name), MAX_NAME_CHARS);
    let mut line = format!("- `{name}`");
    let description = truncate_chars(&single_line(description), MAX_DESCRIPTION_CHARS);
    if !description.is_empty() {
        line.push_str(": ");
        line.push_str(&description);
    }
    if let Some(parameter_summary) = parameter_summary(parameters) {
        line.push_str("; ");
        line.push_str(&parameter_summary);
    }
    let line = truncate_chars(&line, MAX_TOOL_LINE_CHARS);

    let current_chars = lines
        .iter()
        .map(|line| line.chars().count() + 1)
        .sum::<usize>();
    if current_chars + line.chars().count() + OMITTED_FOOTER_BUDGET_CHARS > MAX_SECTION_CHARS {
        return false;
    }
    lines.push(line);
    true
}

fn parameter_summary(schema: Option<&JsonSchema>) -> Option<String> {
    let schema = schema?;
    let properties = schema.properties.as_ref()?;
    if properties.is_empty() {
        return None;
    }
    let required = schema.required.as_deref().unwrap_or_default();
    let mut names = properties
        .keys()
        .take(MAX_PARAMETER_NAMES)
        .map(|name| {
            let is_required = required.iter().any(|required_name| required_name == name);
            let name = truncate_chars(&single_line(name), MAX_PARAMETER_NAME_CHARS);
            if is_required {
                format!("{name}*")
            } else {
                name
            }
        })
        .collect::<Vec<_>>();
    if properties.len() > names.len() {
        names.push(format!("… +{}", properties.len() - names.len()));
    }
    Some(format!("parameters: {}", names.join(", ")))
}

fn single_line(value: &str) -> String {
    value.split_whitespace().collect::<Vec<_>>().join(" ")
}

fn truncate_chars(value: &str, max_chars: usize) -> String {
    if value.chars().count() <= max_chars {
        return value.to_string();
    }
    let mut truncated = value
        .chars()
        .take(max_chars.saturating_sub(1))
        .collect::<String>();
    truncated.push('…');
    truncated
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::BTreeMap;
    use tool_service_api::FreeformTool;
    use tool_service_api::FreeformToolFormat;
    use tool_service_api::ResponsesApiNamespace;
    use tool_service_api::ResponsesApiNamespaceTool;
    use tool_service_api::ResponsesApiTool;

    fn function(name: &str, description: &str) -> ToolSpec {
        ToolSpec::Function(ResponsesApiTool {
            name: name.to_string(),
            description: description.to_string(),
            strict: false,
            defer_loading: None,
            parameters: JsonSchema::object(
                BTreeMap::from([
                    ("optional".to_string(), JsonSchema::string(None)),
                    ("required".to_string(), JsonSchema::string(None)),
                ]),
                Some(vec!["required".to_string()]),
                None,
            ),
            output_schema: None,
        })
    }

    #[test]
    fn renders_initialization_snapshot_with_required_parameters() {
        let rendered =
            render_initial_tools_section(&[function("sample", "first line\nsecond line")]);
        assert!(rendered.starts_with("# Tools\n\n"));
        assert!(rendered.contains("thread initialization"));
        assert!(rendered.contains("`sample`: first line second line"));
        assert!(rendered.contains("parameters: optional, required*"));
    }

    #[test]
    fn renders_all_hosted_and_freeform_variants_in_order() {
        let web_search = serde_json::from_value::<ToolSpec>(serde_json::json!({
            "type": "web_search"
        }))
        .expect("deserialize web search tool");
        let rendered = render_initial_tools_section(&[
            ToolSpec::ImageGeneration {
                output_format: "png".to_string(),
            },
            web_search,
            ToolSpec::Freeform(FreeformTool {
                name: "patch".to_string(),
                description: "apply changes".to_string(),
                format: FreeformToolFormat {
                    r#type: "grammar".to_string(),
                    syntax: "lark".to_string(),
                    definition: String::new(),
                },
            }),
        ]);
        let image = rendered.find("`image_generation`").unwrap();
        let web = rendered.find("`web_search`").unwrap();
        let patch = rendered.find("`patch`").unwrap();
        assert!(image < web && web < patch);
    }

    #[test]
    fn renders_namespace_and_tool_search_in_authoritative_order() {
        let nested_a = match function("a", "first") {
            ToolSpec::Function(tool) => ResponsesApiNamespaceTool::Function(tool),
            _ => unreachable!(),
        };
        let nested_b = match function("b", "second") {
            ToolSpec::Function(tool) => ResponsesApiNamespaceTool::Function(tool),
            _ => unreachable!(),
        };
        let rendered = render_initial_tools_section(&[
            ToolSpec::Namespace(ResponsesApiNamespace {
                name: "space".to_string(),
                description: "namespace".to_string(),
                tools: vec![nested_a, nested_b],
            }),
            ToolSpec::ToolSearch {
                execution: "server".to_string(),
                description: "find deferred tools".to_string(),
                parameters: JsonSchema::object(BTreeMap::new(), None, None),
            },
        ]);
        let a = rendered.find("`space.a`").unwrap();
        let b = rendered.find("`space.b`").unwrap();
        let search = rendered.find("`tool_search`").unwrap();
        assert!(a < b && b < search);
    }

    #[test]
    fn empty_surface_is_explicit() {
        let rendered = render_initial_tools_section(&[]);
        assert!(rendered.contains("No tools were available when this thread was initialized."));
    }

    #[test]
    fn truncation_is_unicode_safe_and_reports_omitted_tools() {
        let specs = (0..200)
            .map(|index| function(&format!("工具{index}"), &"界".repeat(400)))
            .collect::<Vec<_>>();
        let rendered = render_initial_tools_section(&specs);
        assert!(rendered.is_char_boundary(rendered.len()));
        assert!(rendered.contains("additional tools omitted by context budget"));
        assert!(rendered.chars().count() <= MAX_SECTION_CHARS);
    }

    #[test]
    fn bounds_tool_and_parameter_names() {
        let long_parameter = "参数".repeat(200);
        let spec = ToolSpec::Function(ResponsesApiTool {
            name: "工具".repeat(200),
            description: "description".to_string(),
            strict: false,
            defer_loading: None,
            parameters: JsonSchema::object(
                BTreeMap::from([(long_parameter.clone(), JsonSchema::string(None))]),
                Some(vec![long_parameter]),
                None,
            ),
            output_schema: None,
        });
        let rendered = render_initial_tools_section(&[spec]);
        assert!(rendered.contains('…'));
        assert!(
            rendered
                .lines()
                .all(|line| line.chars().count() <= MAX_TOOL_LINE_CHARS)
        );
        assert!(rendered.chars().count() <= MAX_SECTION_CHARS);
    }
}
