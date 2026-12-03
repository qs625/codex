use protocol::openai_models::ReasoningEffort;
use protocol::openai_models::ReasoningEffortPreset;

pub(crate) fn reasoning_effort_preset(effort: ReasoningEffort) -> ReasoningEffortPreset {
    ReasoningEffortPreset {
        effort,
        description: match effort {
            ReasoningEffort::None => "No reasoning",
            ReasoningEffort::Minimal => "Minimal reasoning",
            ReasoningEffort::Low => "Fast responses with lighter reasoning",
            ReasoningEffort::Medium => "Balances speed and reasoning depth for everyday tasks",
            ReasoningEffort::High => "Greater reasoning depth for complex problems",
            ReasoningEffort::XHigh => "Extra high reasoning depth for complex problems",
            ReasoningEffort::Max => "Maximum reasoning depth for complex problems",
            ReasoningEffort::Ultra => "Ultra reasoning depth for complex problems",
        }
        .to_string(),
    }
}
