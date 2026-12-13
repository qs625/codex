use crate::AgentMetadata;
use crate::AgentMode;
use crate::SpawnReservation;
use protocol::ThreadId;
use protocol::error::ProtocolErr;
use protocol::protocol::AgentStatus;
use protocol::protocol::Op;
use protocol::protocol::SessionSource;
use protocol::protocol::SubAgentSource;
use protocol::protocol::ThreadLifecycleFinalStatus;
use protocol::protocol::ThreadLifecycleStatus;
use protocol::protocol::ThreadLifecycleWaitReason;
use protocol::protocol::TurnEnvironmentSelection;
use protocol::user_input::UserInput;
use std::collections::HashMap;

const AGENT_NAMES: &str = include_str!("agent_names.txt");

#[derive(Clone, Debug, Default)]
pub struct SpawnAgentOptions {
    pub environments: Option<Vec<TurnEnvironmentSelection>>,
    pub agent_mode: AgentMode,
}

#[derive(Clone, Debug)]
pub struct LiveAgent {
    pub thread_id: ThreadId,
    pub metadata: crate::AgentMetadata,
    pub status: AgentStatus,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LiveAgentShutdownAction {
    SubmitWithoutWait,
    SubmitAndWait,
    AlreadyShutdownWait,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct AgentThreadActivityInputs {
    pub manager_available: bool,
    pub active_event_subscription_count: usize,
    pub thread_found: bool,
    pub has_active_turn: bool,
    pub status: Option<AgentStatus>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ThreadLifecycleInputs {
    pub manager_available: bool,
    pub active_event_subscription_count: usize,
    pub thread_found: bool,
    pub has_active_turn: bool,
    pub live_agent_status: Option<AgentStatus>,
    pub persisted_final_agent_status: Option<AgentStatus>,
}

pub struct ThreadSpawnPlanInput<'a> {
    pub agent_role: Option<String>,
    pub agent_mode: AgentMode,
    pub configured_nickname_candidates: Option<&'a [String]>,
    pub preferred_agent_nickname: Option<&'a str>,
}

pub fn default_agent_nickname_list() -> Vec<&'static str> {
    AGENT_NAMES
        .lines()
        .map(str::trim)
        .filter(|name| !name.is_empty())
        .collect()
}

pub fn agent_nickname_candidates(configured_candidates: Option<&[String]>) -> Vec<String> {
    if let Some(candidates) = configured_candidates {
        return candidates.to_vec();
    }

    default_agent_nickname_list()
        .into_iter()
        .map(ToOwned::to_owned)
        .collect()
}

pub fn prepare_thread_spawn_plan(
    reservation: &mut SpawnReservation,
    input: ThreadSpawnPlanInput<'_>,
) -> protocol::error::ProtocolResult<(SessionSource, AgentMetadata)> {
    let ThreadSpawnPlanInput {
        agent_role,
        agent_mode,
        configured_nickname_candidates,
        preferred_agent_nickname,
    } = input;

    let candidate_names = agent_nickname_candidates(configured_nickname_candidates);
    let candidate_name_refs: Vec<&str> = candidate_names.iter().map(String::as_str).collect();
    let agent_nickname =
        Some(reservation.reserve_agent_nickname_with_preference(
            &candidate_name_refs,
            preferred_agent_nickname,
        )?);
    let session_source = SessionSource::SubAgent(SubAgentSource::ThreadSpawn {
        agent_nickname: agent_nickname.clone(),
        agent_role: agent_role.clone(),
    });
    let agent_metadata = AgentMetadata {
        agent_id: None,
        agent_path: None,
        agent_nickname,
        agent_role,
        agent_mode,
        last_task_message: None,
        counted: true,
    };
    Ok((session_source, agent_metadata))
}

pub fn should_release_agent_after_thread_request_error(error: &ProtocolErr) -> bool {
    matches!(error, ProtocolErr::InternalAgentDied)
}

pub fn live_agent_shutdown_action(
    thread_found: bool,
    status: Option<&AgentStatus>,
) -> LiveAgentShutdownAction {
    if !thread_found {
        return LiveAgentShutdownAction::SubmitWithoutWait;
    }
    if status.is_some_and(|status| matches!(status, AgentStatus::Shutdown)) {
        return LiveAgentShutdownAction::AlreadyShutdownWait;
    }
    LiveAgentShutdownAction::SubmitAndWait
}

pub fn should_ignore_descendant_shutdown_error(error: &ProtocolErr) -> bool {
    matches!(
        error,
        ProtocolErr::ThreadNotFound(_) | ProtocolErr::InternalAgentDied
    )
}

pub fn agent_thread_is_active_from_inputs(inputs: AgentThreadActivityInputs) -> bool {
    let lifecycle = normalized_thread_lifecycle_from_inputs(ThreadLifecycleInputs {
        manager_available: inputs.manager_available,
        active_event_subscription_count: inputs.active_event_subscription_count,
        thread_found: inputs.thread_found,
        has_active_turn: inputs.has_active_turn,
        live_agent_status: inputs.status,
        persisted_final_agent_status: None,
    });
    thread_lifecycle_is_active(&lifecycle)
}

pub fn normalized_thread_lifecycle_from_inputs(
    inputs: ThreadLifecycleInputs,
) -> ThreadLifecycleStatus {
    if !inputs.manager_available {
        return ThreadLifecycleStatus::SystemError {
            message: Some("thread manager unavailable".to_string()),
        };
    }

    let agent_status = match inputs.live_agent_status {
        Some(status) => status,
        None => match inputs.persisted_final_agent_status {
            Some(status) => status,
            None if inputs.active_event_subscription_count > 0 => {
                return ThreadLifecycleStatus::Waiting {
                    reason: ThreadLifecycleWaitReason::EventSubscription,
                };
            }
            None => {
                if !inputs.thread_found {
                    return ThreadLifecycleStatus::NotLoaded;
                }
                return ThreadLifecycleStatus::Active {
                    active_flags: Vec::new(),
                };
            }
        },
    };

    if crate::is_final(&agent_status) {
        return thread_lifecycle_from_final_agent_status(agent_status);
    }
    if inputs.active_event_subscription_count > 0 {
        return ThreadLifecycleStatus::Waiting {
            reason: ThreadLifecycleWaitReason::EventSubscription,
        };
    }
    if inputs.has_active_turn {
        return ThreadLifecycleStatus::Active {
            active_flags: Vec::new(),
        };
    }
    match agent_status {
        AgentStatus::PendingInit => ThreadLifecycleStatus::Initializing,
        AgentStatus::Running => ThreadLifecycleStatus::Active {
            active_flags: Vec::new(),
        },
        AgentStatus::NotFound => ThreadLifecycleStatus::NotLoaded,
        AgentStatus::Completed(_)
        | AgentStatus::Errored(_)
        | AgentStatus::Interrupted
        | AgentStatus::Shutdown => thread_lifecycle_from_final_agent_status(agent_status),
    }
}

pub fn thread_lifecycle_is_active(lifecycle: &ThreadLifecycleStatus) -> bool {
    matches!(
        lifecycle,
        ThreadLifecycleStatus::Initializing
            | ThreadLifecycleStatus::Active { .. }
            | ThreadLifecycleStatus::Waiting { .. }
    )
}

pub fn thread_lifecycle_from_final_agent_status(status: AgentStatus) -> ThreadLifecycleStatus {
    match status {
        AgentStatus::Completed(last_agent_message) => ThreadLifecycleStatus::Final {
            result: ThreadLifecycleFinalStatus::Completed { last_agent_message },
        },
        AgentStatus::Errored(message) => ThreadLifecycleStatus::Final {
            result: ThreadLifecycleFinalStatus::Errored {
                message: Some(message),
            },
        },
        AgentStatus::Interrupted => ThreadLifecycleStatus::Final {
            result: ThreadLifecycleFinalStatus::Interrupted,
        },
        AgentStatus::Shutdown => ThreadLifecycleStatus::Final {
            result: ThreadLifecycleFinalStatus::Shutdown,
        },
        AgentStatus::PendingInit | AgentStatus::Running => ThreadLifecycleStatus::Active {
            active_flags: Vec::new(),
        },
        AgentStatus::NotFound => ThreadLifecycleStatus::NotLoaded,
    }
}

pub fn thread_spawn_descendants(
    root_thread_id: ThreadId,
    mut children_by_parent: HashMap<ThreadId, Vec<(ThreadId, AgentMetadata)>>,
) -> Vec<ThreadId> {
    let mut descendants = Vec::new();
    let mut stack = children_by_parent
        .remove(&root_thread_id)
        .unwrap_or_default()
        .into_iter()
        .map(|(child_thread_id, _)| child_thread_id)
        .rev()
        .collect::<Vec<_>>();

    while let Some(thread_id) = stack.pop() {
        descendants.push(thread_id);
        if let Some(children) = children_by_parent.remove(&thread_id) {
            for (child_thread_id, _) in children.into_iter().rev() {
                stack.push(child_thread_id);
            }
        }
    }

    descendants
}

pub fn render_input_preview(initial_operation: &Op) -> String {
    match initial_operation {
        Op::UserInput { items, .. } => items
            .iter()
            .map(|item| match item {
                UserInput::Text { text, .. } => text.clone(),
                UserInput::Image { .. } => "[image]".to_string(),
                UserInput::LocalImage { path, .. } => {
                    format!("[local_image:{}]", path.display())
                }
                UserInput::Skill { name, path } => format!("[skill:${name}]({})", path.display()),
                UserInput::Mention { name, path } => format!("[mention:${name}]({path})"),
                UserInput::ConversationAnnotation {
                    id,
                    destination_thread_id,
                    source,
                    comment,
                    selections,
                } => protocol::user_input::ConversationAnnotationInput {
                    id: id.clone(),
                    destination_thread_id: destination_thread_id.clone(),
                    source: source.clone(),
                    comment: comment.clone(),
                    selections: selections.clone(),
                }
                .prompt_text(),
                _ => "[input]".to_string(),
            })
            .collect::<Vec<_>>()
            .join("\n"),
        Op::InterAgentCommunication { communication } => communication.content.clone(),
        _ => String::new(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn prepare_thread_spawn_plan_reserves_path_and_builds_metadata() {
        let registry = std::sync::Arc::new(crate::AgentRegistry::default());
        let mut reservation = registry.reserve_spawn_slot(None).expect("reservation");
        let candidates = vec!["Owner".to_string()];

        let (session_source, metadata) = prepare_thread_spawn_plan(
            &mut reservation,
            ThreadSpawnPlanInput {
                agent_role: Some("feature-owner".to_string()),
                agent_mode: AgentMode::Management,
                configured_nickname_candidates: Some(&candidates),
                preferred_agent_nickname: None,
            },
        )
        .expect("spawn plan");

        assert_eq!(
            session_source,
            SessionSource::SubAgent(SubAgentSource::ThreadSpawn {
                agent_nickname: Some("Owner".to_string()),
                agent_role: Some("feature-owner".to_string())
            })
        );
        assert_eq!(metadata.agent_path, None);
        assert_eq!(metadata.agent_nickname, Some("Owner".to_string()));
        assert_eq!(metadata.agent_role, Some("feature-owner".to_string()));
        assert_eq!(metadata.agent_mode, AgentMode::Management);
    }

    #[test]
    fn prepare_thread_spawn_plan_uses_preferred_nickname() {
        let registry = std::sync::Arc::new(crate::AgentRegistry::default());
        let mut reservation = registry.reserve_spawn_slot(None).expect("reservation");
        let candidates = vec!["Owner".to_string()];

        let (_, metadata) = prepare_thread_spawn_plan(
            &mut reservation,
            ThreadSpawnPlanInput {
                agent_role: None,
                agent_mode: AgentMode::Normal,
                configured_nickname_candidates: Some(&candidates),
                preferred_agent_nickname: Some("ResumedOwner"),
            },
        )
        .expect("spawn plan");

        assert_eq!(metadata.agent_nickname, Some("ResumedOwner".to_string()));
    }

    #[test]
    fn thread_request_error_policy_releases_only_internal_agent_died() {
        assert!(should_release_agent_after_thread_request_error(
            &ProtocolErr::InternalAgentDied
        ));
        assert!(!should_release_agent_after_thread_request_error(
            &ProtocolErr::UnsupportedOperation("nope".to_string())
        ));
    }

    #[test]
    fn live_agent_shutdown_action_uses_thread_presence_and_status() {
        assert_eq!(
            live_agent_shutdown_action(/*thread_found*/ false, None),
            LiveAgentShutdownAction::SubmitWithoutWait
        );
        assert_eq!(
            live_agent_shutdown_action(/*thread_found*/ true, Some(&AgentStatus::Shutdown)),
            LiveAgentShutdownAction::AlreadyShutdownWait
        );
        assert_eq!(
            live_agent_shutdown_action(/*thread_found*/ true, Some(&AgentStatus::Running)),
            LiveAgentShutdownAction::SubmitAndWait
        );
    }

    #[test]
    fn descendant_shutdown_error_policy_ignores_missing_or_dead_agents() {
        assert!(should_ignore_descendant_shutdown_error(
            &ProtocolErr::InternalAgentDied
        ));
        assert!(should_ignore_descendant_shutdown_error(
            &ProtocolErr::ThreadNotFound(fixed_thread_id(1))
        ));
        assert!(!should_ignore_descendant_shutdown_error(
            &ProtocolErr::UnsupportedOperation("blocked".to_string())
        ));
    }

    #[test]
    fn agent_thread_activity_uses_runtime_facts_in_order() {
        assert!(!agent_thread_is_active_from_inputs(
            AgentThreadActivityInputs::default()
        ));
        assert!(agent_thread_is_active_from_inputs(
            AgentThreadActivityInputs {
                manager_available: true,
                thread_found: true,
                active_event_subscription_count: 1,
                ..AgentThreadActivityInputs::default()
            }
        ));
        assert!(agent_thread_is_active_from_inputs(
            AgentThreadActivityInputs {
                manager_available: true,
                thread_found: false,
                active_event_subscription_count: 1,
                ..AgentThreadActivityInputs::default()
            }
        ));
        assert!(!agent_thread_is_active_from_inputs(
            AgentThreadActivityInputs {
                manager_available: true,
                thread_found: true,
                active_event_subscription_count: 1,
                status: Some(AgentStatus::Completed(None)),
                ..AgentThreadActivityInputs::default()
            }
        ));
        assert!(!agent_thread_is_active_from_inputs(
            AgentThreadActivityInputs {
                manager_available: true,
                thread_found: true,
                has_active_turn: true,
                status: Some(AgentStatus::Completed(None)),
                ..AgentThreadActivityInputs::default()
            }
        ));
        assert!(agent_thread_is_active_from_inputs(
            AgentThreadActivityInputs {
                manager_available: true,
                thread_found: true,
                status: Some(AgentStatus::Running),
                ..AgentThreadActivityInputs::default()
            }
        ));
        assert!(!agent_thread_is_active_from_inputs(
            AgentThreadActivityInputs {
                manager_available: true,
                thread_found: true,
                status: Some(AgentStatus::Completed(None)),
                ..AgentThreadActivityInputs::default()
            }
        ));
    }

    #[test]
    fn normalized_thread_lifecycle_projects_runtime_facts() {
        let waiting = || ThreadLifecycleStatus::Waiting {
            reason: ThreadLifecycleWaitReason::EventSubscription,
        };
        let active = || ThreadLifecycleStatus::Active {
            active_flags: Vec::new(),
        };
        let interrupted = || ThreadLifecycleStatus::Final {
            result: ThreadLifecycleFinalStatus::Interrupted,
        };
        let shutdown = || ThreadLifecycleStatus::Final {
            result: ThreadLifecycleFinalStatus::Shutdown,
        };
        let assert_projection =
            |name: &str, inputs: ThreadLifecycleInputs, expected: ThreadLifecycleStatus| {
                let lifecycle = normalized_thread_lifecycle_from_inputs(inputs);
                assert_eq!(lifecycle, expected, "{name}");
                assert_eq!(
                    thread_lifecycle_is_active(&lifecycle),
                    thread_lifecycle_is_active(&expected),
                    "{name} activity"
                );
            };

        assert_projection(
            "manager unavailable overrides subscription",
            ThreadLifecycleInputs {
                active_event_subscription_count: 1,
                ..ThreadLifecycleInputs::default()
            },
            ThreadLifecycleStatus::system_error(Some("thread manager unavailable".to_string())),
        );
        assert_projection(
            "missing thread without live facts",
            ThreadLifecycleInputs {
                manager_available: true,
                ..ThreadLifecycleInputs::default()
            },
            ThreadLifecycleStatus::NotLoaded,
        );
        assert_projection(
            "missing thread with subscription",
            ThreadLifecycleInputs {
                manager_available: true,
                active_event_subscription_count: 1,
                ..ThreadLifecycleInputs::default()
            },
            waiting(),
        );
        assert_projection(
            "missing thread with persisted final and subscription",
            ThreadLifecycleInputs {
                manager_available: true,
                active_event_subscription_count: 1,
                persisted_final_agent_status: Some(AgentStatus::Shutdown),
                ..ThreadLifecycleInputs::default()
            },
            shutdown(),
        );
        assert_projection(
            "missing thread with persisted interruption and subscription",
            ThreadLifecycleInputs {
                manager_available: true,
                active_event_subscription_count: 1,
                persisted_final_agent_status: Some(AgentStatus::Interrupted),
                ..ThreadLifecycleInputs::default()
            },
            waiting(),
        );
        assert_projection(
            "live pending init with persisted final and subscription",
            ThreadLifecycleInputs {
                manager_available: true,
                thread_found: true,
                active_event_subscription_count: 1,
                live_agent_status: Some(AgentStatus::PendingInit),
                persisted_final_agent_status: Some(AgentStatus::Completed(Some(
                    "done".to_string(),
                ))),
                ..ThreadLifecycleInputs::default()
            },
            waiting(),
        );
        assert_projection(
            "live pending init overrides persisted final",
            ThreadLifecycleInputs {
                manager_available: true,
                thread_found: true,
                live_agent_status: Some(AgentStatus::PendingInit),
                persisted_final_agent_status: Some(AgentStatus::Completed(Some(
                    "done".to_string(),
                ))),
                ..ThreadLifecycleInputs::default()
            },
            ThreadLifecycleStatus::Initializing,
        );
        assert_projection(
            "pending init without persisted final",
            ThreadLifecycleInputs {
                manager_available: true,
                thread_found: true,
                live_agent_status: Some(AgentStatus::PendingInit),
                ..ThreadLifecycleInputs::default()
            },
            ThreadLifecycleStatus::Initializing,
        );

        for (name, status, expected) in [
            (
                "live completed overrides subscription",
                AgentStatus::Completed(Some("done".to_string())),
                ThreadLifecycleStatus::completed(Some("done".to_string())),
            ),
            (
                "live errored overrides subscription",
                AgentStatus::Errored("failed".to_string()),
                ThreadLifecycleStatus::errored(Some("failed".to_string())),
            ),
            (
                "live shutdown overrides subscription",
                AgentStatus::Shutdown,
                shutdown(),
            ),
        ] {
            assert_projection(
                name,
                ThreadLifecycleInputs {
                    manager_available: true,
                    thread_found: true,
                    active_event_subscription_count: 1,
                    live_agent_status: Some(status),
                    ..ThreadLifecycleInputs::default()
                },
                expected,
            );
        }

        for (name, status, subscription_count, has_active_turn, expected) in [
            (
                "interrupted subscription",
                AgentStatus::Interrupted,
                1,
                true,
                waiting(),
            ),
            (
                "interrupted active turn",
                AgentStatus::Interrupted,
                0,
                true,
                active(),
            ),
            (
                "interrupted idle fallback",
                AgentStatus::Interrupted,
                0,
                false,
                interrupted(),
            ),
            (
                "running subscription",
                AgentStatus::Running,
                1,
                true,
                waiting(),
            ),
            (
                "running active turn",
                AgentStatus::Running,
                0,
                true,
                active(),
            ),
            ("running idle", AgentStatus::Running, 0, false, active()),
        ] {
            assert_projection(
                name,
                ThreadLifecycleInputs {
                    manager_available: true,
                    thread_found: true,
                    active_event_subscription_count: subscription_count,
                    has_active_turn,
                    live_agent_status: Some(status),
                    ..ThreadLifecycleInputs::default()
                },
                expected,
            );
        }
    }

    #[test]
    fn render_input_preview_joins_text_items() {
        let op = Op::UserInput {
            items: vec![
                UserInput::Text {
                    text: "first".to_string(),
                    text_elements: Vec::new(),
                },
                UserInput::Image {
                    image_url: "https://example.com/image.png".to_string(),
                    attachment_id: None,
                },
                UserInput::Text {
                    text: "second".to_string(),
                    text_elements: Vec::new(),
                },
            ],
            environments: None,
            final_output_json_schema: None,
            responsesapi_client_metadata: None,
        };

        assert_eq!(render_input_preview(&op), "first\n[image]\nsecond");
    }

    #[test]
    fn render_input_preview_ignores_non_message_ops() {
        let op = Op::Interrupt;

        assert_eq!(render_input_preview(&op), "");
    }

    fn fixed_thread_id(value: u128) -> ThreadId {
        ThreadId::from_string(&format!("{value:032x}")).expect("thread id")
    }
}
