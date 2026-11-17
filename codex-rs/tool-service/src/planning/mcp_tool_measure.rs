//! Opt-in, process-isolated measurement of the conversion shared by MCP and
//! discovery specs. Input stays outside the repository. This does not measure
//! discovery search-text construction, runtime setup, or retained session state.
use crate::planning::mcp_tool_to_deferred_responses_api_tool;
use crate::planning::mcp_tool_to_responses_api_tool;
use mcp_types::McpTool;
use std::hint::black_box;
use std::time::Instant;
use tool_service_api::ToolName;

#[test]
#[ignore = "requires private tools/list JSON and explicit measurement configuration"]
fn measure_real_schema_conversion() {
    let path = std::env::var("SCHEMA_MEASURE_INPUT").expect("SCHEMA_MEASURE_INPUT");
    let mode = std::env::var("SCHEMA_MEASURE_MODE").expect("mcp, discovery, or paired");
    assert!(matches!(mode.as_str(), "mcp" | "discovery" | "paired"));
    let rounds: usize = std::env::var("SCHEMA_MEASURE_ROUNDS")
        .expect("SCHEMA_MEASURE_ROUNDS")
        .parse()
        .expect("positive integer");
    assert!((1..=1000).contains(&rounds));
    let bytes = std::fs::read(path).expect("read tools/list array");
    let tools: Vec<McpTool> = serde_json::from_slice(&bytes).expect("tools/list array");
    assert!(!tools.is_empty());
    let schema_bytes: usize = tools
        .iter()
        .map(|tool| serde_json::to_vec(&tool.input_schema).unwrap().len())
        .sum();
    let names: Vec<_> = tools
        .iter()
        .map(|tool| ToolName {
            namespace: Some("mcp__rea__".to_owned()),
            name: tool.name.clone(),
        })
        .collect();
    let passes = if mode == "paired" { 2 } else { 1 };
    let mut durations = Vec::with_capacity(rounds);
    let mut accepted = 0;
    let mut rejected = 0;
    // Warm-up is deliberately separate from timed rounds.
    for round in 0..=rounds {
        let start = Instant::now();
        let mut ok = 0;
        let mut err = 0;
        for pass in 0..passes {
            // Retain the whole result collection until this pass ends, as specs
            // construction does, rather than dropping each tool immediately.
            let specs: Vec<_> = tools
                .iter()
                .zip(&names)
                .filter_map(|(tool, name)| {
                    let result = if mode == "mcp" || (mode == "paired" && pass == 0) {
                        mcp_tool_to_responses_api_tool(name, tool)
                    } else {
                        mcp_tool_to_deferred_responses_api_tool(name, tool)
                    };
                    match result {
                        Ok(spec) => {
                            ok += 1;
                            Some(spec)
                        }
                        Err(_) => {
                            err += 1;
                            None
                        }
                    }
                })
                .collect();
            black_box(&specs);
        }
        if round > 0 {
            durations.push(start.elapsed().as_nanos());
            accepted += ok;
            rejected += err;
        }
    }
    durations.sort_unstable();
    eprintln!(
        "schema_measure mode={mode} input_bytes={} input_schema_bytes={schema_bytes} tools={} rounds={rounds} passes={passes} conversions={} accepted={accepted} rejected={rejected} wall_total_ns={} wall_median_ns={} wall_max_ns={} allocation_count=unavailable",
        bytes.len(),
        tools.len(),
        tools.len() * rounds * passes,
        durations.iter().sum::<u128>(),
        durations[durations.len() / 2],
        durations[durations.len() - 1],
    );
}
