
use crate::config::Config;
use crate::config::skill_config_layer_stack_from_config_layer_stack;
use crate::session::session::Session;
use crate::session::turn_context::TurnContext;
use analytics_api::InvocationType;
use analytics_api::SkillInvocation;
use analytics_api::build_track_events_context;
use utils_absolute_path::AbsolutePathBuf;
use plugin_service_api::PluginSkillRoot;
use protocol::protocol::EventMsg;
use protocol::protocol::SkillScope;
use protocol::protocol::ThreadSkill;
use protocol::protocol::ThreadSkillKind;
use protocol::protocol::ThreadSkillsUpdatedEvent;
use skill_service_api::SkillsLoadInput;
use skill_service_api::detect_implicit_skill_invocation_for_command;

pub(crate) fn build_skill_service_input_from_config(
    config: &Config,
    effective_skill_roots: Vec<PluginSkillRoot>,
) -> SkillsLoadInput {
    SkillsLoadInput::new(
        config.cwd.clone(),
        effective_skill_roots,
        skill_config_layer_stack_from_config_layer_stack(&config.config_layer_stack),
        config.bundled_skills_enabled(),
    )
    .with_allowlist_patterns(config.agent_skill_patterns.clone())
}

pub(crate) async fn maybe_emit_implicit_skill_invocation(
    sess: &Session,
    turn_context: &TurnContext,
    command: &str,
    workdir: &AbsolutePathBuf,
) {
    maybe_emit_bound_implicit_skill_invocation(sess, turn_context, turn_context, command, workdir).await;
}

pub(crate) async fn maybe_emit_bound_implicit_skill_invocation(
    sess: &Session,
    turn_context: &TurnContext,
    execution_owner: &TurnContext,
    command: &str,
    workdir: &AbsolutePathBuf,
) {
    let Some(candidate) = detect_implicit_skill_invocation_for_command(
        turn_context.turn_skills.outcome.as_ref(),
        command,
        workdir,
    ) else {
        return;
    };
    let invocation = SkillInvocation {
        skill_name: candidate.name,
        skill_scope: candidate.scope,
        skill_path: candidate.path_to_skills_md.to_path_buf(),
        plugin_id: candidate.plugin_id,
        invocation_type: InvocationType::Implicit,
    };
    let skill_scope = match invocation.skill_scope {
        SkillScope::User => "user",
        SkillScope::Repo => "repo",
        SkillScope::System => "system",
        SkillScope::Admin => "admin",
    };
    let skill_path = invocation.skill_path.to_string_lossy();
    let skill_name = invocation.skill_name.clone();
    let seen_key = format!("{skill_scope}:{skill_path}:{skill_name}");
    let inserted = {
        let mut seen_skills = execution_owner
            .turn_skills
            .implicit_invocation_seen_skills
            .lock()
            .await;
        seen_skills.insert(seen_key)
    };
    if !inserted {
        return;
    }

    turn_context.session_telemetry.counter(
        "codex.skill.injected",
        /*inc*/ 1,
        &[
            ("status", "ok"),
            ("skill", skill_name.as_str()),
            ("invoke_type", "implicit"),
        ],
    );
    sess.services
        .analytics_events_client
        .track_skill_invocations(
            build_track_events_context(
                turn_context.model_info.slug.clone(),
                sess.conversation_id.to_string(),
                execution_owner.sub_id.clone(),
            ),
            vec![invocation.clone()],
        );
    emit_thread_skills_update(sess, execution_owner, &[invocation]).await;
}

pub(crate) async fn emit_thread_skills_update(
    sess: &Session,
    turn_context: &TurnContext,
    invocations: &[SkillInvocation],
) {
    if invocations.is_empty() {
        return;
    }

    let next_skills = sess
        .merge_thread_skills(
            invocations
                .iter()
                .map(|invocation| ThreadSkill {
                    name: invocation.skill_name.clone(),
                    path: invocation.skill_path.to_string_lossy().into_owned(),
                    kind: match invocation.invocation_type {
                        InvocationType::Explicit => ThreadSkillKind::Explicit,
                        InvocationType::Implicit => ThreadSkillKind::Implicit,
                    },
                })
                .collect(),
        )
        .await;

    let Some(skills) = next_skills else {
        return;
    };

    sess.send_event(
        turn_context,
        EventMsg::ThreadSkillsUpdated(ThreadSkillsUpdatedEvent { skills }),
    )
    .await;
}
