use codex_workflow_api::WorkflowRegistry;
use codex_workflow_api::render_available_workflows;

use super::ContextualUserFragment;

#[derive(Debug, Clone, PartialEq)]
pub struct AvailableWorkflowsInstructions {
    body: String,
    workflows: Vec<protocol::protocol::InitContextWorkflowFact>,
    omitted_count: usize,
}

impl AvailableWorkflowsInstructions {
    pub fn from_registry(registry: &WorkflowRegistry) -> Option<Self> {
        render_available_workflows(registry).map(|rendered| Self {
            body: rendered.body,
            omitted_count: rendered.omitted_count,
            workflows: rendered
                .workflows
                .iter()
                .map(|workflow| protocol::protocol::InitContextWorkflowFact {
                    id: workflow.id.clone(),
                    name: workflow.name.clone(),
                    description: workflow.description.clone(),
                    source: format!("{:?}", workflow.source).to_lowercase(),
                    when_to_use: workflow.when_to_use.clone(),
                })
                .collect(),
        })
    }

    pub fn structured_fact(&self) -> protocol::protocol::InitContextWorkflowsFact {
        protocol::protocol::InitContextWorkflowsFact {
            workflows: self.workflows.clone(),
            omitted_count: self.omitted_count,
        }
    }
}

impl ContextualUserFragment for AvailableWorkflowsInstructions {
    const ROLE: &'static str = "developer";
    const START_MARKER: &'static str = "<workflows_instructions>";
    const END_MARKER: &'static str = "</workflows_instructions>";

    fn body(&self) -> String {
        self.body.clone()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use codex_workflow_api::WorkflowInputSpec;
    use codex_workflow_api::WorkflowSource;
    use codex_workflow_api::WorkflowSummary;
    use std::collections::BTreeMap;

    #[test]
    fn renders_available_workflows_fragment() {
        let registry = WorkflowRegistry {
            workflows: vec![WorkflowSummary {
                id: "feature-dev".to_string(),
                name: "Feature Development".to_string(),
                description: "Research, implement, review, and verify.".to_string(),
                source: WorkflowSource::Project,
                path: "/repo/.morpheus/workflows/feature-dev".to_string(),
                entry: "workflow.ts".to_string(),
                version: Some("0.1.0".to_string()),
                when_to_use: vec!["feature work".to_string()],
                inputs: BTreeMap::from([(
                    "objective".to_string(),
                    WorkflowInputSpec {
                        input_type: "string".to_string(),
                        description: Some("Goal".to_string()),
                    },
                )]),
                instructions: "Follow the feature development workflow.".to_string(),
            }],
            diagnostics: Vec::new(),
        };

        let fragment = AvailableWorkflowsInstructions::from_registry(&registry).expect("fragment");
        let rendered = fragment.render();

        assert!(rendered.starts_with("<workflows_instructions>"));
        assert!(rendered.contains("- feature-dev (project)"));
        assert!(rendered.contains("Name: Feature Development"));
        assert!(rendered.contains("Inputs: objective"));
        assert!(!rendered.contains("Instructions:"));
        assert!(rendered.ends_with("</workflows_instructions>"));
    }
}
