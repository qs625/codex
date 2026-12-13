use protocol::openai_models::ReasoningEffort;
use protocol::openai_models::ReasoningEffortPreset;

pub(crate) fn reasoning_effort_preset(effort: ReasoningEffort) -> ReasoningEffortPreset {
    let description = match effort.as_str() {
        "none" => "No reasoning",
        "minimal" => "Minimal reasoning",
        "low" => "Fast responses with lighter reasoning",
        "medium" => "Balances speed and reasoning depth for everyday tasks",
        "high" => "Greater reasoning depth for complex problems",
        "xhigh" => "Extra high reasoning depth for complex problems",
        "max" => "Maximum reasoning depth for complex problems",
        "ultra" => "Ultra reasoning depth for complex problems",
        // Unknown levels are still surfaced verbatim; only the label is generic.
        _ => "Additional reasoning depth for complex problems",
    }
    .to_string();
    ReasoningEffortPreset { effort, description }
}
