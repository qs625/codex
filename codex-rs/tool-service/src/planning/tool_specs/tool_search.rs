use crate::JsonSchema;
use crate::TOOL_SEARCH_TOOL_NAME;
use crate::ToolSearchSourceInfo;
use crate::ToolSpec;
use std::collections::BTreeMap;

pub fn create_tool_search_tool(
    searchable_sources: &[ToolSearchSourceInfo],
    default_limit: usize,
) -> ToolSpec {
    let properties = BTreeMap::from([
        (
            "query".to_string(),
            JsonSchema::string(Some("Search query for deferred tools.".to_string())),
        ),
        (
            "limit".to_string(),
            JsonSchema::number(Some(format!(
                "Maximum number of tools to return (defaults to {default_limit})."
            ))),
        ),
        (
            "server".to_string(),
            JsonSchema::string(Some(
                "Load every tool from one deferred MCP server by name. Takes precedence over `query`."
                    .to_string(),
            )),
        ),
    ]);

    let mut source_descriptions = BTreeMap::new();
    for source in searchable_sources {
        source_descriptions
            .entry(source.name.clone())
            .and_modify(|existing: &mut Option<String>| {
                if existing.is_none() {
                    *existing = source.description.clone();
                }
            })
            .or_insert(source.description.clone());
    }

    let source_descriptions = if source_descriptions.is_empty() {
        "None currently enabled.".to_string()
    } else {
        source_descriptions
            .into_iter()
            .map(|(name, description)| match description {
                Some(description) => format!("- {name}: {description}"),
                None => format!("- {name}"),
            })
            .collect::<Vec<_>>()
            .join("\n")
    };

    // Deferred MCP servers that can be loaded in full by passing `server`. The
    // instructions are the raw MCP `initialize` text (empty stays empty; it is
    // never synthesized).
    let loadable_servers = searchable_sources
        .iter()
        .filter_map(|source| source.server.as_deref().map(|server| (server, source)))
        .map(|(server, source)| match source.description.as_deref() {
            Some(description) if !description.trim().is_empty() => {
                format!("- {server}: {description}")
            }
            _ => format!("- {server}"),
        })
        .collect::<Vec<_>>();
    let loadable_section = if loadable_servers.is_empty() {
        String::new()
    } else {
        format!(
            "\n\nLoad an entire MCP server at once by passing `server` (this ignores `query`). \
             Available servers:\n{}",
            loadable_servers.join("\n")
        )
    };

    let description = format!(
        "# Tool discovery\n\nSearches over deferred tool metadata with BM25 and exposes matching tools for the next model call.\n\nYou have access to tools from the following sources:\n{source_descriptions}\nSome of the tools may not have been provided to you upfront, and you should use this tool (`{TOOL_SEARCH_TOOL_NAME}`) to search for the required tools. For MCP tool discovery, always use `{TOOL_SEARCH_TOOL_NAME}` instead of `list_mcp_resources` or `list_mcp_resource_templates`.{loadable_section}"
    );

    ToolSpec::ToolSearch {
        execution: "client".to_string(),
        description,
        parameters: JsonSchema::object(
            properties,
            // `query` and `server` are both optional at the schema level; the
            // runtime rejects an empty call so the model always supplies one.
            None,
            Some(false.into()),
        ),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::JsonSchema;
    use pretty_assertions::assert_eq;
    use std::collections::BTreeMap;

    #[test]
    fn create_tool_search_tool_deduplicates_and_renders_enabled_sources() {
        assert_eq!(
            create_tool_search_tool(
                &[
                    ToolSearchSourceInfo {
                        name: "Google Drive".to_string(),
                        description: Some(
                            "Use Google Drive as the single entrypoint for Drive, Docs, Sheets, and Slides work."
                                .to_string(),
                        ),
                        server: None,
                    },
                    ToolSearchSourceInfo {
                        name: "Google Drive".to_string(),
                        description: None,
                        server: None,
                    },
                    ToolSearchSourceInfo {
                        name: "docs".to_string(),
                        description: None,
                        server: None,
                    },
                ],
                /*default_limit*/ 8,
            ),
            ToolSpec::ToolSearch {
                execution: "client".to_string(),
                description: "# Tool discovery\n\nSearches over deferred tool metadata with BM25 and exposes matching tools for the next model call.\n\nYou have access to tools from the following sources:\n- Google Drive: Use Google Drive as the single entrypoint for Drive, Docs, Sheets, and Slides work.\n- docs\nSome of the tools may not have been provided to you upfront, and you should use this tool (`tool_search`) to search for the required tools. For MCP tool discovery, always use `tool_search` instead of `list_mcp_resources` or `list_mcp_resource_templates`.".to_string(),
                parameters: JsonSchema::object(BTreeMap::from([
                        (
                            "limit".to_string(),
                            JsonSchema::number(Some(
                                    "Maximum number of tools to return (defaults to 8)."
                                        .to_string(),
                                ),),
                        ),
                        (
                            "query".to_string(),
                            JsonSchema::string(Some("Search query for deferred tools.".to_string()),),
                        ),
                        (
                            "server".to_string(),
                            JsonSchema::string(Some(
                                "Load every tool from one deferred MCP server by name. Takes precedence over `query`."
                                    .to_string(),
                            ),),
                        ),
                    ]), None, Some(false.into())),
            }
        );
    }

    #[test]
    fn tool_search_description_lists_loadable_deferred_servers() {
        let spec = create_tool_search_tool(
            &[
                ToolSearchSourceInfo {
                    name: "rea".to_string(),
                    description: Some("Reverse-engineering tools for local artifacts.".to_string()),
                    server: Some("rea".to_string()),
                },
                ToolSearchSourceInfo {
                    name: "notes".to_string(),
                    description: None,
                    server: Some("notes".to_string()),
                },
            ],
            /*default_limit*/ 8,
        );
        let ToolSpec::ToolSearch { description, .. } = spec else {
            panic!("expected tool_search spec");
        };
        assert!(
            description.contains(
                "Available servers:\n- rea: Reverse-engineering tools for local artifacts.\n- notes"
            ),
            "loadable server catalog must be present: {description}"
        );
    }
}
