use super::*;
use crate::live_thread_runtime::AppServerLiveThreadSteerRuntime;
use crate::memory_service_wiring::MemoryServiceHost;
use crate::request_processors::thread_processor::ThreadProcessorMetadataRuntime;
use crate::request_processors::thread_processor::apply_stored_agent_metadata_to_loaded_thread;
use crate::request_processors::thread_processor::build_thread_from_snapshot;
use crate::request_processors::thread_processor::load_resume_config_for_agent_role;
use crate::request_processors::thread_processor::merge_persisted_resume_metadata;
use crate::request_processors::thread_processor::native_agent_role_for_resume;
use crate::request_processors::thread_processor::restore_persisted_display_turns_from_rollout_items;
use crate::request_processors::thread_processor::stored_thread_root_agent_metadata_with_persisted;
use crate::request_processors::thread_processor::stored_thread_session_source_with_agent_metadata;
use crate::request_processors::thread_processor::thread_processor_new_thread;
use crate::request_processors::thread_processor::thread_store_resume_read_error;
use crate::request_processors::thread_processor::unsupported_external_root_active_op;
use app_server_protocol::ThreadNameUpdatedNotification;
use model_service_api::SharedModelServiceApi;
use thread_service::NativeDetachedReviewRuntime;
use thread_service::NativeMemoryStartupConfigRuntime;
use thread_service::NativeThreadCreationRuntime;
use thread_service::NativeThreadEnvironmentRuntime;
use thread_service_api::AppServerClientInfo;
use thread_service_api::ExternalRootThreadInputRoute;
use thread_service_api::ExternalRootThreadRuntime;
use thread_service_api::LiveThreadClientRecoveryRuntime;
use thread_service_api::LiveThreadCommandRuntime;
use thread_service_api::LiveThreadGoalRuntime;
use thread_service_api::LiveThreadHistoryRuntime;
use thread_service_api::LiveThreadInspectionRuntime;
use thread_service_api::LiveThreadListenerRuntime;
use thread_service_api::LiveThreadSkillWatchRuntime;
use thread_service_api::LiveThreadTurnRuntime;
use thread_service_api::LiveThreadUsageRuntime;
use thread_service_api::ThreadLifecycleRuntime;
use thread_store_api::ReadThreadParams as StoreReadThreadParams;
use thread_store_api::normalize_chat_thread_title;

#[derive(Clone)]
struct ChatTitleInitialization {
    title: String,
    initialization_id: u64,
    in_flight: bool,
}

struct ChatTitleReservation {
    title: String,
    initialization_id: u64,
    newly_registered: bool,
}

#[derive(Clone)]
pub(crate) struct TurnRequestProcessor {
    auth_manager: Arc<AuthManager>,
    detached_review_runtime: Arc<dyn NativeDetachedReviewRuntime>,
    native_thread_creation: Arc<dyn NativeThreadCreationRuntime>,
    environment_runtime: Arc<dyn NativeThreadEnvironmentRuntime>,
    memory_startup_config_runtime: Arc<dyn NativeMemoryStartupConfigRuntime>,
    live_thread_inspection: Arc<dyn LiveThreadInspectionRuntime>,
    live_thread_history: Arc<dyn LiveThreadHistoryRuntime>,
    thread_lifecycle_runtime: Arc<dyn ThreadLifecycleRuntime>,
    live_thread_command: Arc<dyn LiveThreadCommandRuntime>,
    live_thread_client_recovery: Arc<dyn LiveThreadClientRecoveryRuntime>,
    live_thread_steer: Arc<dyn AppServerLiveThreadSteerRuntime>,
    live_thread_turn: Arc<dyn LiveThreadTurnRuntime>,
    live_thread_skill_watch: Arc<dyn LiveThreadSkillWatchRuntime>,
    live_thread_listener: Arc<dyn LiveThreadListenerRuntime>,
    live_thread_usage: Arc<dyn LiveThreadUsageRuntime>,
    live_thread_goal: Arc<dyn LiveThreadGoalRuntime>,
    external_root_thread_runtime: Arc<dyn ExternalRootThreadRuntime>,
    thread_metadata_runtime: Arc<dyn ThreadProcessorMetadataRuntime>,
    memory_startup_host: Arc<dyn MemoryServiceHost>,
    model_service: SharedModelServiceApi,
    outgoing: Arc<OutgoingMessageSender>,
    analytics_events_client: AnalyticsEventsClient,
    arg0_paths: Arg0DispatchPaths,
    config: Arc<Config>,
    config_manager: ConfigManager,
    thread_store: Arc<dyn ThreadStore>,
    pending_thread_unloads: Arc<Mutex<HashSet<ThreadId>>>,
    chat_title_acceptance_locks: Arc<Mutex<std::collections::HashMap<ThreadId, Arc<Mutex<()>>>>>,
    chat_title_initializations:
        Arc<Mutex<std::collections::HashMap<ThreadId, ChatTitleInitialization>>>,
    next_chat_title_initialization_id: Arc<std::sync::atomic::AtomicU64>,
    thread_state_manager: ThreadStateManager,
    thread_watch_manager: ThreadWatchManager,
    thread_list_state_permit: Arc<Semaphore>,
    state_db: Option<StateDbHandle>,
    skills_watcher: Arc<SkillsWatcher>,
}

fn resolve_runtime_workspace_roots(
    workspace_roots: Vec<PathBuf>,
    base_cwd: &AbsolutePathBuf,
) -> Vec<AbsolutePathBuf> {
    let mut resolved_roots = Vec::new();
    for path in workspace_roots {
        let root = AbsolutePathBuf::resolve_path_against_base(path, base_cwd.as_path());
        if !resolved_roots.iter().any(|existing| existing == &root) {
            resolved_roots.push(root);
        }
    }
    resolved_roots
}

impl TurnRequestProcessor {
    async fn lock_chat_title_acceptance(
        &self,
        thread_id: ThreadId,
    ) -> tokio::sync::OwnedMutexGuard<()> {
        let mut locks = self.chat_title_acceptance_locks.lock().await;
        locks.retain(|_, lock| Arc::strong_count(lock) > 1);
        let lock = locks
            .entry(thread_id)
            .or_insert_with(|| Arc::new(Mutex::new(())))
            .clone();
        drop(locks);
        lock.lock_owned().await
    }

    fn plain_text_message(input: &[V2UserInput]) -> String {
        input
            .iter()
            .filter_map(|item| match item {
                V2UserInput::Text { text, .. } => Some(text.as_str()),
                _ => None,
            })
            .collect::<Vec<_>>()
            .join("\n")
    }

    fn chat_title_from_input(input: &[V2UserInput]) -> Option<String> {
        normalize_chat_thread_title(&Self::plain_text_message(input))
    }

    async fn initial_chat_title_candidate(
        &self,
        thread_id: ThreadId,
        title: Option<String>,
    ) -> Option<String> {
        if let Some(reserved_title) = self
            .chat_title_initializations
            .lock()
            .await
            .get(&thread_id)
            .map(|initialization| initialization.title.clone())
        {
            return Some(reserved_title);
        }
        let title = title?;
        match self
            .thread_store
            .read_thread(StoreReadThreadParams {
                thread_id,
                include_archived: false,
                include_history: false,
            })
            .await
        {
            Ok(stored)
                if stored.root_thread_mode == Some(protocol::protocol::RootThreadMode::Chat)
                    && !stored
                        .name
                        .as_deref()
                        .is_some_and(|name| !name.trim().is_empty()) =>
            {
                Some(title)
            }
            Ok(_) => None,
            Err(err) => {
                tracing::warn!(
                    "failed to inspect Chat title before accepting turn for {thread_id}; \
                     preserving the candidate for background reconciliation: {err}"
                );
                Some(title)
            }
        }
    }

    async fn reserve_initial_chat_title_before_accept(
        &self,
        thread_id: ThreadId,
        title: Option<String>,
    ) -> Option<ChatTitleReservation> {
        let title = title?;
        let mut initializations = self.chat_title_initializations.lock().await;
        if let Some(initialization) = initializations.get(&thread_id) {
            return Some(ChatTitleReservation {
                title: initialization.title.clone(),
                initialization_id: initialization.initialization_id,
                newly_registered: false,
            });
        }
        let initialization_id = self
            .next_chat_title_initialization_id
            .fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        initializations.insert(
            thread_id,
            ChatTitleInitialization {
                title: title.clone(),
                initialization_id,
                in_flight: false,
            },
        );
        drop(initializations);
        self.thread_store
            .register_thread_title_initialization(thread_id, title.clone(), initialization_id)
            .await;
        Some(ChatTitleReservation {
            title,
            initialization_id,
            newly_registered: true,
        })
    }

    async fn release_rejected_chat_title_reservation(
        &self,
        thread_id: ThreadId,
        reservation: Option<&ChatTitleReservation>,
    ) {
        let Some(reservation) = reservation.filter(|reservation| reservation.newly_registered)
        else {
            return;
        };
        let removed = {
            let mut initializations = self.chat_title_initializations.lock().await;
            if initializations
                .get(&thread_id)
                .is_some_and(|initialization| {
                    initialization.initialization_id == reservation.initialization_id
                        && !initialization.in_flight
                })
            {
                initializations.remove(&thread_id);
                true
            } else {
                false
            }
        };
        if removed {
            self.thread_store
                .clear_thread_title_initialization(
                    thread_id,
                    reservation.title.clone(),
                    reservation.initialization_id,
                )
                .await;
        }
    }

    async fn persist_initial_chat_title_after_accept(
        &self,
        thread_id: ThreadId,
        reservation: Option<ChatTitleReservation>,
    ) {
        let Some(reservation) = reservation else {
            return;
        };
        let title = reservation.title;
        let initialization_id = reservation.initialization_id;
        let should_spawn = {
            let mut initializations = self.chat_title_initializations.lock().await;
            let Some(initialization) = initializations.get_mut(&thread_id) else {
                return;
            };
            if initialization.initialization_id != initialization_id || initialization.in_flight {
                false
            } else {
                initialization.in_flight = true;
                true
            }
        };
        if !should_spawn {
            return;
        }
        let thread_metadata_runtime = Arc::clone(&self.thread_metadata_runtime);
        let outgoing = Arc::clone(&self.outgoing);
        let thread_list_state_permit = Arc::clone(&self.thread_list_state_permit);
        let thread_store = Arc::clone(&self.thread_store);
        let initializations = Arc::clone(&self.chat_title_initializations);
        tokio::spawn(async move {
            let mut retry_count = 0_u64;
            let mut retry_delay = std::time::Duration::from_millis(10);
            loop {
                match thread_store
                    .read_thread(StoreReadThreadParams {
                        thread_id,
                        include_archived: false,
                        include_history: false,
                    })
                    .await
                {
                    Ok(stored)
                        if stored.root_thread_mode
                            != Some(protocol::protocol::RootThreadMode::Chat) =>
                    {
                        break;
                    }
                    Ok(_) => {}
                    Err(err) if chat_title_store_error_is_non_retryable(&err) => {
                        tracing::warn!(
                            "stopped initial Chat title reconciliation for accepted turn \
                             {thread_id}: {err}"
                        );
                        break;
                    }
                    Err(err) => {
                        retry_count = retry_count.saturating_add(1);
                        if retry_count == 1 || retry_count % 100 == 0 {
                            tracing::warn!(
                                "failed to inspect initial Chat title for accepted turn \
                                 {thread_id}; retrying automatically (attempt {retry_count}): {err}"
                            );
                        }
                        tokio::time::sleep(retry_delay).await;
                        retry_delay = retry_delay
                            .saturating_mul(2)
                            .min(std::time::Duration::from_secs(1));
                        continue;
                    }
                }
                let permit = match Arc::clone(&thread_list_state_permit).acquire_owned().await {
                    Ok(permit) => permit,
                    Err(err) => {
                        tracing::warn!(
                            "stopped retrying initial Chat title for accepted turn {thread_id} \
                             because thread-list coordination closed: {err}"
                        );
                        break;
                    }
                };
                let result = thread_metadata_runtime
                    .set_thread_title_if_absent(
                        thread_id,
                        title.clone(),
                        /*include_archived*/ false,
                    )
                    .await;
                drop(permit);
                match result {
                    Ok(updated) => {
                        if updated.outcome == thread_store_api::ThreadTitleUpdateOutcome::Applied {
                            outgoing
                                .send_server_notification(ServerNotification::ThreadNameUpdated(
                                    ThreadNameUpdatedNotification {
                                        thread_id: thread_id.to_string(),
                                        thread_name: Some(title.clone()),
                                    },
                                ))
                                .await;
                        }
                        break;
                    }
                    Err(err) if chat_title_update_error_is_non_retryable(&err) => {
                        tracing::warn!(
                            "stopped initial Chat title reconciliation for accepted turn \
                             {thread_id}: {err}"
                        );
                        break;
                    }
                    Err(err) => {
                        retry_count = retry_count.saturating_add(1);
                        if retry_count == 1 || retry_count % 100 == 0 {
                            tracing::warn!(
                                "failed to persist initial Chat title for accepted turn \
                                 {thread_id}; retrying automatically (attempt {retry_count}): {err}"
                            );
                        }
                        tokio::time::sleep(retry_delay).await;
                        retry_delay = retry_delay
                            .saturating_mul(2)
                            .min(std::time::Duration::from_secs(1));
                    }
                }
            }
            {
                let mut initializations = initializations.lock().await;
                if initializations
                    .get(&thread_id)
                    .is_some_and(|initialization| {
                        initialization.initialization_id == initialization_id
                    })
                {
                    initializations.remove(&thread_id);
                }
            }
            thread_store
                .clear_thread_title_initialization(thread_id, title, initialization_id)
                .await;
        });
    }

    #[allow(clippy::too_many_arguments)]
    pub(crate) fn new(
        auth_manager: Arc<AuthManager>,
        thread_service: Arc<ThreadService>,
        model_service: SharedModelServiceApi,
        outgoing: Arc<OutgoingMessageSender>,
        analytics_events_client: AnalyticsEventsClient,
        arg0_paths: Arg0DispatchPaths,
        config: Arc<Config>,
        config_manager: ConfigManager,
        thread_store: Arc<dyn ThreadStore>,
        pending_thread_unloads: Arc<Mutex<HashSet<ThreadId>>>,
        thread_state_manager: ThreadStateManager,
        thread_watch_manager: ThreadWatchManager,
        thread_list_state_permit: Arc<Semaphore>,
        state_db: Option<StateDbHandle>,
        skills_watcher: Arc<SkillsWatcher>,
    ) -> Self {
        Self {
            auth_manager,
            detached_review_runtime: thread_service.clone(),
            native_thread_creation: thread_service.clone(),
            environment_runtime: thread_service.clone(),
            memory_startup_config_runtime: thread_service.clone(),
            live_thread_inspection: thread_service.clone(),
            live_thread_history: thread_service.clone(),
            thread_lifecycle_runtime: thread_service.clone(),
            live_thread_command: thread_service.clone(),
            live_thread_client_recovery: thread_service.clone(),
            live_thread_steer: thread_service.clone(),
            live_thread_turn: thread_service.clone(),
            live_thread_skill_watch: thread_service.clone(),
            live_thread_listener: thread_service.clone(),
            live_thread_usage: thread_service.clone(),
            live_thread_goal: thread_service.clone(),
            external_root_thread_runtime: thread_service.clone(),
            thread_metadata_runtime: thread_service.clone(),
            memory_startup_host: thread_service,
            model_service,
            outgoing,
            analytics_events_client,
            arg0_paths,
            config,
            config_manager,
            thread_store,
            pending_thread_unloads,
            chat_title_acceptance_locks: Arc::new(Mutex::new(std::collections::HashMap::new())),
            chat_title_initializations: Arc::new(Mutex::new(std::collections::HashMap::new())),
            next_chat_title_initialization_id: Arc::new(std::sync::atomic::AtomicU64::new(1)),
            thread_state_manager,
            thread_watch_manager,
            thread_list_state_permit,
            state_db,
            skills_watcher,
        }
    }

    pub(crate) async fn turn_start(
        &self,
        request_id: ConnectionRequestId,
        params: TurnStartParams,
        app_server_client_name: Option<String>,
        app_server_client_version: Option<String>,
    ) -> Result<Option<ClientResponsePayload>, JSONRPCErrorError> {
        self.turn_start_inner(
            request_id,
            params,
            app_server_client_name,
            app_server_client_version,
        )
        .await
        .map(|response| Some(response.into()))
    }

    pub(crate) async fn thread_client_recovery_record(
        &self,
        request_id: &ConnectionRequestId,
        params: ThreadClientRecoveryRecordParams,
    ) -> Result<Option<ClientResponsePayload>, JSONRPCErrorError> {
        self.thread_client_recovery_record_response_inner(request_id, params)
            .await
            .map(|response| Some(response.into()))
    }

    pub(crate) async fn turn_steer(
        &self,
        request_id: &ConnectionRequestId,
        params: TurnSteerParams,
    ) -> Result<Option<ClientResponsePayload>, JSONRPCErrorError> {
        self.turn_steer_inner(request_id, params)
            .await
            .map(|response| Some(response.into()))
    }

    pub(crate) async fn turn_interrupt(
        &self,
        request_id: &ConnectionRequestId,
        params: TurnInterruptParams,
    ) -> Result<Option<ClientResponsePayload>, JSONRPCErrorError> {
        self.turn_interrupt_inner(request_id, params)
            .await
            .map(|response| response.map(Into::into))
    }

    pub(crate) async fn thread_realtime_start(
        &self,
        request_id: &ConnectionRequestId,
        params: ThreadRealtimeStartParams,
    ) -> Result<Option<ClientResponsePayload>, JSONRPCErrorError> {
        self.thread_realtime_start_inner(request_id, params)
            .await
            .map(|response| response.map(Into::into))
    }

    pub(crate) async fn thread_realtime_append_audio(
        &self,
        request_id: &ConnectionRequestId,
        params: ThreadRealtimeAppendAudioParams,
    ) -> Result<Option<ClientResponsePayload>, JSONRPCErrorError> {
        self.thread_realtime_append_audio_inner(request_id, params)
            .await
            .map(|response| response.map(Into::into))
    }

    pub(crate) async fn thread_realtime_append_text(
        &self,
        request_id: &ConnectionRequestId,
        params: ThreadRealtimeAppendTextParams,
    ) -> Result<Option<ClientResponsePayload>, JSONRPCErrorError> {
        self.thread_realtime_append_text_inner(request_id, params)
            .await
            .map(|response| response.map(Into::into))
    }

    pub(crate) async fn thread_realtime_stop(
        &self,
        request_id: &ConnectionRequestId,
        params: ThreadRealtimeStopParams,
    ) -> Result<Option<ClientResponsePayload>, JSONRPCErrorError> {
        self.thread_realtime_stop_inner(request_id, params)
            .await
            .map(|response| response.map(Into::into))
    }

    pub(crate) async fn thread_realtime_list_voices(
        &self,
    ) -> Result<Option<ClientResponsePayload>, JSONRPCErrorError> {
        Ok(Some(
            ThreadRealtimeListVoicesResponse {
                voices: RealtimeVoicesList::builtin(),
            }
            .into(),
        ))
    }

    pub(crate) async fn review_start(
        &self,
        request_id: &ConnectionRequestId,
        params: ReviewStartParams,
    ) -> Result<Option<ClientResponsePayload>, JSONRPCErrorError> {
        self.review_start_inner(request_id, params)
            .await
            .map(|()| None)
    }

    fn track_error_response(
        &self,
        request_id: &ConnectionRequestId,
        error: &JSONRPCErrorError,
        error_type: Option<AnalyticsJsonRpcError>,
    ) {
        self.analytics_events_client.track_error_response(
            request_id.connection_id.0,
            request_id.request_id.clone(),
            error.clone(),
            error_type,
        );
    }

    fn normalize_turn_start_collaboration_mode(
        &self,
        mut collaboration_mode: CollaborationMode,
    ) -> CollaborationMode {
        if collaboration_mode.settings.developer_instructions.is_none()
            && let Some(instructions) = builtin_collaboration_mode_presets()
                .into_iter()
                .find(|preset| preset.mode == Some(collaboration_mode.mode))
                .and_then(|preset| preset.developer_instructions.flatten())
                .filter(|instructions| !instructions.is_empty())
        {
            collaboration_mode.settings.developer_instructions = Some(instructions);
        }

        collaboration_mode
    }

    fn review_request_from_target(
        target: ApiReviewTarget,
    ) -> Result<(ReviewRequest, String), JSONRPCErrorError> {
        let cleaned_target = match target {
            ApiReviewTarget::UncommittedChanges => ApiReviewTarget::UncommittedChanges,
            ApiReviewTarget::BaseBranch { branch } => {
                let branch = branch.trim().to_string();
                if branch.is_empty() {
                    return Err(invalid_request("branch must not be empty".to_string()));
                }
                ApiReviewTarget::BaseBranch { branch }
            }
            ApiReviewTarget::Commit { sha, title } => {
                let sha = sha.trim().to_string();
                if sha.is_empty() {
                    return Err(invalid_request("sha must not be empty".to_string()));
                }
                let title = title
                    .map(|t| t.trim().to_string())
                    .filter(|t| !t.is_empty());
                ApiReviewTarget::Commit { sha, title }
            }
            ApiReviewTarget::Custom { instructions } => {
                let trimmed = instructions.trim().to_string();
                if trimmed.is_empty() {
                    return Err(invalid_request(
                        "instructions must not be empty".to_string(),
                    ));
                }
                ApiReviewTarget::Custom {
                    instructions: trimmed,
                }
            }
        };

        let core_target = match cleaned_target {
            ApiReviewTarget::UncommittedChanges => CoreReviewTarget::UncommittedChanges,
            ApiReviewTarget::BaseBranch { branch } => CoreReviewTarget::BaseBranch { branch },
            ApiReviewTarget::Commit { sha, title } => CoreReviewTarget::Commit { sha, title },
            ApiReviewTarget::Custom { instructions } => CoreReviewTarget::Custom { instructions },
        };

        let hint = thread_service::review_prompts::user_facing_hint(&core_target);
        let review_request = ReviewRequest {
            target: core_target,
            user_facing_hint: Some(hint.clone()),
        };

        Ok((review_request, hint))
    }

    fn parse_environment_selections(
        &self,
        environments: Option<Vec<TurnEnvironmentParams>>,
    ) -> Result<Option<Vec<TurnEnvironmentSelection>>, JSONRPCErrorError> {
        let environment_selections = environments.map(|environments| {
            environments
                .into_iter()
                .map(|environment| TurnEnvironmentSelection {
                    environment_id: environment.environment_id,
                    cwd: environment.cwd,
                })
                .collect::<Vec<_>>()
        });
        if let Some(environment_selections) = environment_selections.as_ref() {
            self.environment_runtime
                .validate_environment_selections(environment_selections)
                .map_err(|err| invalid_request(environment_selection_error_message(err)))?;
        }
        Ok(environment_selections)
    }

    async fn request_trace_context(
        &self,
        request_id: &ConnectionRequestId,
    ) -> Option<protocol::protocol::W3cTraceContext> {
        self.outgoing.request_trace_context(request_id).await
    }

    fn input_too_large_error(actual_chars: usize) -> JSONRPCErrorError {
        let mut error = invalid_params(format!(
            "Input exceeds the maximum length of {MAX_USER_INPUT_TEXT_CHARS} characters."
        ));
        error.data = Some(serde_json::json!({
            "input_error_code": INPUT_TOO_LARGE_ERROR_CODE,
            "max_chars": MAX_USER_INPUT_TEXT_CHARS,
            "actual_chars": actual_chars,
        }));
        error
    }

    fn validate_v2_input_limit(items: &[V2UserInput]) -> Result<(), JSONRPCErrorError> {
        let actual_chars: usize = items.iter().map(V2UserInput::text_char_count).sum();
        if actual_chars > MAX_USER_INPUT_TEXT_CHARS {
            return Err(Self::input_too_large_error(actual_chars));
        }
        Ok(())
    }

    fn validate_external_root_turn_start_params(
        params: &TurnStartParams,
    ) -> Result<(), JSONRPCErrorError> {
        let mut unsupported_params = Vec::new();
        if params.responsesapi_client_metadata.is_some() {
            unsupported_params.push("responsesapiClientMetadata");
        }
        if params.environments.is_some() {
            unsupported_params.push("environments");
        }
        if params.cwd.is_some() {
            unsupported_params.push("cwd");
        }
        if params.runtime_workspace_roots.is_some() {
            unsupported_params.push("runtimeWorkspaceRoots");
        }
        if params.approval_policy.is_some() {
            unsupported_params.push("approvalPolicy");
        }
        if params.approvals_reviewer.is_some() {
            unsupported_params.push("approvalsReviewer");
        }
        if params.sandbox_policy.is_some() {
            unsupported_params.push("sandboxPolicy");
        }
        if params.permissions.is_some() {
            unsupported_params.push("permissions");
        }
        if params.service_tier.is_some() {
            unsupported_params.push("serviceTier");
        }
        if params.summary.is_some() {
            unsupported_params.push("summary");
        }
        if params.personality.is_some() {
            unsupported_params.push("personality");
        }
        if params.output_schema.is_some() {
            unsupported_params.push("outputSchema");
        }
        if params.collaboration_mode.is_some() {
            unsupported_params.push("collaborationMode");
        }

        if unsupported_params.is_empty() {
            Ok(())
        } else {
            Err(invalid_request(format!(
                "external root turn/start does not support {}",
                unsupported_params.join(", ")
            )))
        }
    }

    fn external_root_turn_start_message(
        input: Vec<V2UserInput>,
    ) -> Result<String, JSONRPCErrorError> {
        if input.is_empty() {
            return Err(invalid_request(
                "external root turn/start input must include text",
            ));
        }

        let mut actual_chars = 0usize;
        let mut has_non_empty_text = false;
        let mut text_part_count = 0usize;
        for item in &input {
            match item {
                V2UserInput::Text {
                    text,
                    text_elements,
                } => {
                    if !text_elements.is_empty() {
                        return Err(invalid_request(
                            "external root turn/start only supports plain text input; text elements are not supported",
                        ));
                    }
                    if text_part_count > 0 {
                        actual_chars += 1;
                    }
                    text_part_count += 1;
                    actual_chars += text.chars().count();
                    if actual_chars > MAX_USER_INPUT_TEXT_CHARS {
                        return Err(Self::input_too_large_error(actual_chars));
                    }
                    if !text.is_empty() {
                        has_non_empty_text = true;
                    }
                }
                V2UserInput::Image { .. } => {
                    return Err(invalid_request(
                        "external root turn/start only supports text input; image input is not supported",
                    ));
                }
                V2UserInput::LocalImage { .. } => {
                    return Err(invalid_request(
                        "external root turn/start only supports text input; local image input is not supported",
                    ));
                }
                V2UserInput::Skill { .. } => {
                    return Err(invalid_request(
                        "external root turn/start only supports text input; skill input is not supported",
                    ));
                }
                V2UserInput::Mention { .. } => {
                    return Err(invalid_request(
                        "external root turn/start only supports text input; mention input is not supported",
                    ));
                }
            }
        }

        if !has_non_empty_text {
            return Err(invalid_request(
                "external root turn/start input text must not be empty",
            ));
        }
        Ok(Self::plain_text_message(&input))
    }

    fn build_in_progress_turn(turn_id: String) -> Turn {
        Turn {
            id: turn_id,
            items: vec![],
            items_view: TurnItemsView::NotLoaded,
            error: None,
            status: TurnStatus::InProgress,
            started_at: None,
            completed_at: None,
            duration_ms: None,
        }
    }

    async fn external_root_turn_start_inner(
        &self,
        request_id: &ConnectionRequestId,
        thread_id: ThreadId,
        params: TurnStartParams,
    ) -> Result<TurnStartResponse, JSONRPCErrorError> {
        if let Err(error) = Self::validate_external_root_turn_start_params(&params) {
            self.track_error_response(request_id, &error, /*error_type*/ None);
            return Err(error);
        }
        let message = match Self::external_root_turn_start_message(params.input) {
            Ok(message) => message,
            Err(error) => {
                self.track_error_response(request_id, &error, /*error_type*/ None);
                return Err(error);
            }
        };
        let chat_title_acceptance_guard = self.lock_chat_title_acceptance(thread_id).await;
        let initial_chat_title = self
            .initial_chat_title_candidate(thread_id, normalize_chat_thread_title(&message))
            .await;
        let chat_title_reservation = self
            .reserve_initial_chat_title_before_accept(thread_id, initial_chat_title)
            .await;

        let turn_result = self
            .external_root_thread_runtime
            .submit_external_root_input(thread_id, message)
            .await;
        if turn_result.is_err() {
            self.release_rejected_chat_title_reservation(
                thread_id,
                chat_title_reservation.as_ref(),
            )
            .await;
        }
        let turn_id = turn_result.map_err(|err| {
            let error = match err {
                CodexErr::ThreadNotFound(thread_id) => {
                    invalid_request(format!("thread not found: {thread_id}"))
                }
                CodexErr::InvalidRequest(message) | CodexErr::UnsupportedOperation(message) => {
                    invalid_request(message)
                }
                err => internal_error(format!("failed to start external root turn: {err}")),
            };
            self.track_error_response(request_id, &error, /*error_type*/ None);
            error
        })?;
        self.persist_initial_chat_title_after_accept(thread_id, chat_title_reservation)
            .await;
        drop(chat_title_acceptance_guard);

        self.outgoing
            .record_request_turn_id(request_id, &turn_id)
            .await;
        Ok(TurnStartResponse {
            turn: Self::build_in_progress_turn(turn_id),
        })
    }

    async fn reject_external_root_native_only_op(
        &self,
        request_id: Option<&ConnectionRequestId>,
        thread_id: ThreadId,
        method: &'static str,
    ) -> Result<(), JSONRPCErrorError> {
        let route = self
            .external_root_thread_runtime
            .external_root_thread_input_route(thread_id)
            .await
            .map_err(|err| internal_error(format!("failed to inspect thread provider: {err}")))?;
        let provider = match route {
            ExternalRootThreadInputRoute::LiveExternalRoot { provider, .. } => {
                Some(provider.provider_id().to_string())
            }
            ExternalRootThreadInputRoute::UnsupportedPersistedExternalRoot {
                provider_id, ..
            } => Some(provider_id),
            ExternalRootThreadInputRoute::NativeRequired => None,
        };
        if let Some(provider) = provider {
            let error = unsupported_external_root_active_op(method, provider.as_str());
            if let Some(request_id) = request_id {
                self.track_error_response(request_id, &error, /*error_type*/ None);
            }
            return Err(error);
        }
        Ok(())
    }

    async fn turn_start_inner(
        &self,
        request_id: ConnectionRequestId,
        params: TurnStartParams,
        app_server_client_name: Option<String>,
        app_server_client_version: Option<String>,
    ) -> Result<TurnStartResponse, JSONRPCErrorError> {
        if let Err(error) = Self::validate_v2_input_limit(&params.input) {
            self.track_error_response(
                &request_id,
                &error,
                Some(AnalyticsJsonRpcError::Input(InputError::TooLarge)),
            );
            return Err(error);
        }
        let thread_id = ThreadId::from_string(&params.thread_id)
            .map_err(|err| invalid_request(format!("invalid thread id: {err}")))
            .inspect_err(|error| {
                self.track_error_response(&request_id, error, /*error_type*/ None);
            })?;
        match self
            .external_root_thread_runtime
            .external_root_thread_input_route(thread_id)
            .await
            .map_err(|err| internal_error(format!("failed to inspect thread provider: {err}")))
            .inspect_err(|error| {
                self.track_error_response(&request_id, error, /*error_type*/ None);
            })? {
            ExternalRootThreadInputRoute::LiveExternalRoot { .. } => {
                return self
                    .external_root_turn_start_inner(&request_id, thread_id, params)
                    .await;
            }
            ExternalRootThreadInputRoute::UnsupportedPersistedExternalRoot {
                provider_id, ..
            } => {
                let error = unsupported_external_root_active_op("turn/start", provider_id.as_str());
                self.track_error_response(&request_id, &error, /*error_type*/ None);
                return Err(error);
            }
            ExternalRootThreadInputRoute::NativeRequired => {}
        }

        self.ensure_persisted_native_thread_loaded(
            thread_id,
            self.request_trace_context(&request_id).await,
        )
        .await
        .inspect_err(|error| {
            self.track_error_response(&request_id, error, /*error_type*/ None);
        })?;
        let initial_chat_title = Self::chat_title_from_input(&params.input);

        self.set_app_server_client_info(
            thread_id,
            app_server_client_name,
            app_server_client_version,
        )
        .await
        .inspect_err(|error| {
            self.track_error_response(&request_id, error, /*error_type*/ None);
        })?;

        let collaboration_mode = params
            .collaboration_mode
            .map(|mode| self.normalize_turn_start_collaboration_mode(mode));
        let environment_selections = self.parse_environment_selections(params.environments)?;

        // Map protocol input items to core input items.
        let mapped_items: Vec<CoreInputItem> = params
            .input
            .into_iter()
            .map(V2UserInput::into_core)
            .collect();
        let turn_has_input = !mapped_items.is_empty();
        let runtime_workspace_roots_request = params.runtime_workspace_roots.clone();
        let snapshot = if params.permissions.is_some() || runtime_workspace_roots_request.is_some()
        {
            Some(
                self.live_thread_inspection
                    .live_thread_snapshot(thread_id)
                    .await
                    .map_err(|err| match err {
                        CodexErr::ThreadNotFound(thread_id) => {
                            invalid_request(format!("thread not found: {thread_id}"))
                        }
                        err => internal_error(format!("failed to load thread snapshot: {err}")),
                    })?
                    .config_snapshot,
            )
        } else {
            None
        };

        let has_any_overrides = params.cwd.is_some()
            || runtime_workspace_roots_request.is_some()
            || params.approval_policy.is_some()
            || params.approvals_reviewer.is_some()
            || params.sandbox_policy.is_some()
            || params.permissions.is_some()
            || params.model.is_some()
            || params.model_provider.is_some()
            || params.service_tier.is_some()
            || params.effort.is_some()
            || params.summary.is_some()
            || collaboration_mode.is_some()
            || params.personality.is_some();

        if params.sandbox_policy.is_some() && params.permissions.is_some() {
            return Err(invalid_request(
                "`permissions` cannot be combined with `sandboxPolicy`",
            ));
        }

        let cwd = params.cwd;
        let runtime_workspace_roots = if let Some(workspace_roots) =
            runtime_workspace_roots_request.clone()
        {
            let Some(snapshot) = snapshot.as_ref() else {
                return Err(internal_error(
                    "turn/start runtime workspace roots missing thread snapshot",
                ));
            };
            let base_cwd = cwd
                .as_ref()
                .map(|cwd| AbsolutePathBuf::resolve_path_against_base(cwd, snapshot.cwd.as_path()))
                .unwrap_or_else(|| snapshot.cwd.clone());
            Some(resolve_runtime_workspace_roots(workspace_roots, &base_cwd))
        } else {
            None
        };
        let approval_policy = params.approval_policy.map(AskForApproval::to_core);
        let approvals_reviewer = params
            .approvals_reviewer
            .map(app_server_protocol::ApprovalsReviewer::to_core);
        let sandbox_policy = params.sandbox_policy.map(|p| p.to_core());
        let (permission_profile, active_permission_profile, profile_workspace_roots) =
            if let Some(permissions) = params.permissions {
                let Some(snapshot) = snapshot.as_ref() else {
                    return Err(internal_error(
                        "turn/start permission selection missing thread snapshot",
                    ));
                };
                let mut overrides = ConfigOverrides {
                    cwd: cwd.clone(),
                    workspace_roots: Some(runtime_workspace_roots_request.clone().unwrap_or_else(
                        || {
                            snapshot
                                .workspace_roots
                                .iter()
                                .map(AbsolutePathBuf::to_path_buf)
                                .collect()
                        },
                    )),
                    codex_linux_sandbox_exe: self.arg0_paths.codex_linux_sandbox_exe.clone(),
                    main_execve_wrapper_exe: self.arg0_paths.main_execve_wrapper_exe.clone(),
                    ..Default::default()
                };
                apply_permission_profile_selection_to_config_overrides(
                    &mut overrides,
                    Some(permissions),
                );
                let config = self
                    .config_manager
                    .load_for_cwd(
                        /*request_overrides*/ None,
                        overrides,
                        Some(snapshot.cwd.to_path_buf()),
                    )
                    .await
                    .map_err(|err| config_load_error(&err))?;
                // Startup config is allowed to fall back when requirements
                // disallow a configured profile. An explicit turn request
                // is different: reject it before accepting user input.
                if let Some(warning) = config.startup_warnings.iter().find(|warning| {
                    warning.contains("Configured value for `permission_profile` is disallowed")
                }) {
                    return Err(invalid_request(format!(
                        "invalid turn context override: {warning}"
                    )));
                }
                (
                    Some(config.permissions.permission_profile().clone()),
                    config.permissions.active_permission_profile(),
                    Some(config.permissions.profile_workspace_roots().to_vec()),
                )
            } else {
                (None, None, None)
            };
        let model = params.model;
        let model_provider = params.model_provider;
        let effort = params.effort.map(Some);
        let summary = params.summary;
        let service_tier = params.service_tier;
        let personality = params.personality;

        // If any overrides are provided, validate them synchronously so the
        // request can fail before accepting user input. The actual update is
        // still queued together with the input below to preserve submission order.
        if has_any_overrides {
            self.live_thread_turn
                .validate_live_thread_turn_context_overrides(
                    thread_id,
                    CodexThreadTurnContextOverrides {
                        cwd: cwd.clone(),
                        workspace_roots: runtime_workspace_roots.clone(),
                        approval_policy,
                        approvals_reviewer,
                        sandbox_policy: sandbox_policy.clone(),
                        permission_profile: permission_profile.clone(),
                        active_permission_profile: active_permission_profile.clone(),
                        profile_workspace_roots: profile_workspace_roots.clone(),
                        windows_sandbox_level: None,
                        model_provider: model_provider.clone(),
                        model: model.clone(),
                        effort,
                        summary,
                        service_tier: service_tier.clone(),
                        collaboration_mode: collaboration_mode.clone(),
                        personality,
                    },
                )
                .await
                .map_err(|err| match err {
                    CodexErr::ThreadNotFound(thread_id) => {
                        invalid_request(format!("thread not found: {thread_id}"))
                    }
                    CodexErr::InvalidRequest(message) => invalid_request(message),
                    err => {
                        internal_error(format!("failed to validate turn context override: {err}"))
                    }
                })?;
        }

        // Start the turn by submitting the user input. Return its submission id as turn_id.
        let turn_op = if has_any_overrides {
            Op::UserInputWithTurnContext {
                items: mapped_items,
                environments: environment_selections,
                final_output_json_schema: params.output_schema,
                responsesapi_client_metadata: params.responsesapi_client_metadata,
                cwd,
                workspace_roots: runtime_workspace_roots,
                profile_workspace_roots,
                approval_policy,
                approvals_reviewer,
                sandbox_policy,
                permission_profile,
                active_permission_profile,
                windows_sandbox_level: None,
                model,
                model_provider,
                effort,
                summary,
                service_tier,
                collaboration_mode,
                personality,
            }
        } else {
            Op::UserInput {
                items: mapped_items,
                environments: environment_selections,
                final_output_json_schema: params.output_schema,
                responsesapi_client_metadata: params.responsesapi_client_metadata,
            }
        };
        let chat_title_acceptance_guard = self.lock_chat_title_acceptance(thread_id).await;
        let initial_chat_title = self
            .initial_chat_title_candidate(thread_id, initial_chat_title)
            .await;
        let chat_title_reservation = self
            .reserve_initial_chat_title_before_accept(thread_id, initial_chat_title)
            .await;
        let turn_result = self
            .live_thread_command
            .submit_live_thread_op_with_trace(
                thread_id,
                turn_op,
                self.request_trace_context(&request_id).await,
            )
            .await;
        if turn_result.is_err() {
            self.release_rejected_chat_title_reservation(
                thread_id,
                chat_title_reservation.as_ref(),
            )
            .await;
        }
        let turn_id = turn_result.map_err(|err| {
            let error = match err {
                CodexErr::ThreadNotFound(thread_id) => {
                    invalid_request(format!("thread not found: {thread_id}"))
                }
                err => internal_error(format!("failed to start turn: {err}")),
            };
            self.track_error_response(&request_id, &error, /*error_type*/ None);
            error
        })?;
        self.persist_initial_chat_title_after_accept(thread_id, chat_title_reservation)
            .await;
        drop(chat_title_acceptance_guard);
        self.thread_watch_manager
            .note_turn_started(&thread_id.to_string())
            .await;

        if turn_has_input {
            let config_snapshot = self
                .live_thread_inspection
                .live_thread_snapshot(thread_id)
                .await
                .map_err(|err| match err {
                    CodexErr::ThreadNotFound(thread_id) => {
                        invalid_request(format!("thread not found: {thread_id}"))
                    }
                    err => internal_error(format!("failed to load thread snapshot: {err}")),
                })?
                .config_snapshot;
            let thread_config = self
                .memory_startup_config_runtime
                .live_thread_memory_startup_config(thread_id)
                .await
                .map_err(|err| match err {
                    CodexErr::ThreadNotFound(thread_id) => {
                        invalid_request(format!("thread not found: {thread_id}"))
                    }
                    err => internal_error(format!("failed to load thread config: {err}")),
                })?;
            let runtime = Arc::new(
                crate::memory_service_wiring::AppServerMemoryStartupAdapter::new(
                    self.memory_startup_host.clone(),
                    self.model_service.clone(),
                    Arc::clone(&self.auth_manager),
                    thread_id,
                    config_snapshot.clone(),
                    Arc::clone(&thread_config),
                    self.state_db.clone(),
                ),
            );
            let settings = crate::memory_service_wiring::build_memory_startup_settings(
                thread_config.as_ref(),
                config_snapshot.session_source,
            );
            memory_service::start_memories_startup_task(
                runtime,
                Arc::clone(&self.auth_manager),
                thread_id,
                settings,
            );
        }

        self.outgoing
            .record_request_turn_id(&request_id, &turn_id)
            .await;
        Ok(TurnStartResponse {
            turn: Self::build_in_progress_turn(turn_id),
        })
    }

    async fn ensure_persisted_native_thread_loaded(
        &self,
        thread_id: ThreadId,
        parent_trace: Option<W3cTraceContext>,
    ) -> Result<(), JSONRPCErrorError> {
        if self
            .pending_thread_unloads
            .lock()
            .await
            .contains(&thread_id)
        {
            return Err(invalid_request(format!(
                "thread {thread_id} is closing; retry after the thread is closed"
            )));
        }
        let stored_thread = self
            .thread_store
            .read_thread(StoreReadThreadParams {
                thread_id,
                include_archived: true,
                include_history: true,
            })
            .await
            .map_err(thread_store_resume_read_error)?;
        if stored_thread.archived_at.is_some() {
            return Err(invalid_request(format!("thread {thread_id} is archived")));
        }
        let persisted_metadata = match self.state_db.as_ref() {
            Some(state_db) => state_db.get_thread(thread_id).await.ok().flatten(),
            None => None,
        };
        let repair_cwd = persisted_metadata
            .as_ref()
            .map(|metadata| metadata.cwd.as_path())
            .unwrap_or(stored_thread.cwd.as_path());
        let stored_cwd = AbsolutePathBuf::relative_to_current_dir(
            path_utils::normalize_for_native_workdir(repair_cwd),
        )
        .map_err(|err| {
            internal_error(format!(
                "failed to normalize persisted cwd for thread {thread_id}: {err}"
            ))
        })?;
        let thread_history = InitialHistory::Resumed(ResumedHistory {
            conversation_id: thread_id,
            history: stored_thread
                .history
                .as_ref()
                .map(|history| history.items.clone())
                .ok_or_else(|| {
                    internal_error(format!(
                        "thread {thread_id} did not include persisted history"
                    ))
                })?,
            rollout_path: stored_thread.rollout_path.clone(),
        });
        let session_source = stored_thread_session_source_with_agent_metadata(&stored_thread);
        let agent_metadata = stored_thread_root_agent_metadata_with_persisted(
            &stored_thread,
            persisted_metadata.as_ref(),
        )?;
        let resume_agent_role =
            native_agent_role_for_resume(Some(&session_source), agent_metadata.as_ref());
        let stored_agent_path = stored_thread.agent_path.clone();
        let stored_agent_role = stored_thread.agent_role.clone();
        let mut request_overrides = None;
        let mut typesafe_overrides = ConfigOverrides::default();
        if let Some(persisted_metadata) = persisted_metadata.as_ref() {
            merge_persisted_resume_metadata(
                &mut request_overrides,
                &mut typesafe_overrides,
                persisted_metadata,
            );
        }

        let config = load_resume_config_for_agent_role(
            &self.config_manager,
            request_overrides,
            typesafe_overrides,
            &thread_history,
            persisted_metadata.as_ref(),
            Some(stored_thread.cwd.clone()),
            resume_agent_role,
            /*prefer_persisted_cwd*/ true,
        )
        .await?;
        if self
            .live_thread_inspection
            .is_live_thread_loaded(thread_id)
            .await
        {
            self.live_thread_turn
                .apply_live_thread_persisted_resume_metadata(
                    thread_id,
                    Arc::new(config),
                    stored_cwd,
                    persisted_metadata
                        .as_ref()
                        .and_then(|metadata| metadata.agent_path.clone())
                        .or_else(|| stored_thread.agent_path.clone()),
                    persisted_metadata
                        .as_ref()
                        .and_then(|metadata| metadata.agent_role.clone())
                        .or_else(|| stored_thread.agent_role.clone()),
                )
                .await
                .map_err(|err| match err {
                    CodexErr::ThreadNotFound(thread_id) => {
                        invalid_request(format!("thread not found: {thread_id}"))
                    }
                    CodexErr::InvalidRequest(message) => invalid_request(message),
                    err => internal_error(format!(
                        "failed to repair live thread resume metadata: {err}"
                    )),
                })?;
            return Ok(());
        }
        let new_thread = self
            .native_thread_creation
            .resume_thread_with_history_and_source(
                config,
                thread_history,
                session_source,
                agent_metadata,
                persisted_metadata
                    .as_ref()
                    .and_then(|metadata| metadata.root_thread_mode)
                    .or(stored_thread.root_thread_mode),
                parent_trace,
            )
            .await
            .map_err(|err| thread_materialization_error("resuming", err))?;
        let new_thread = thread_processor_new_thread(new_thread);
        let thread_id = new_thread.thread_id;
        let session_configured = new_thread.session_configured;
        let config_snapshot = self
            .live_thread_inspection
            .live_thread_config_snapshot(thread_id)
            .await
            .map_err(|err| {
                internal_error(format!("failed to read live thread config snapshot: {err}"))
            })?;
        let mut loaded_thread = build_thread_from_snapshot(
            thread_id,
            session_configured.session_id.to_string(),
            &config_snapshot,
            session_configured.rollout_path,
        );
        if let Some(history) = stored_thread.history.as_ref() {
            restore_persisted_display_turns_from_rollout_items(
                &mut loaded_thread,
                history.items.as_slice(),
            );
        }
        apply_stored_agent_metadata_to_loaded_thread(
            &mut loaded_thread,
            stored_agent_path,
            stored_agent_role,
        );
        self.thread_watch_manager
            .upsert_thread_silently_with_lifecycle_status(
                loaded_thread,
                stored_thread.thread_status.clone(),
            )
            .await;
        Ok(())
    }

    async fn thread_client_recovery_record_response_inner(
        &self,
        request_id: &ConnectionRequestId,
        params: ThreadClientRecoveryRecordParams,
    ) -> Result<ThreadClientRecoveryRecordResponse, JSONRPCErrorError> {
        for (name, value) in [
            ("recoveryId", params.recovery_id.as_str()),
            ("activationId", params.activation_id.as_str()),
            ("releaseId", params.release_id.as_str()),
            ("reason", params.reason.as_str()),
            ("occurredAt", params.occurred_at.as_str()),
        ] {
            if value.trim().is_empty() {
                return Err(invalid_request(format!("{name} must not be empty")));
            }
        }
        chrono::DateTime::parse_from_rfc3339(&params.occurred_at)
            .map_err(|err| invalid_request(format!("occurredAt must be RFC 3339: {err}")))?;
        let thread_id = ThreadId::from_string(&params.thread_id)
            .map_err(|err| invalid_request(format!("invalid thread id: {err}")))?;
        if self.thread_state_manager.host_lifecycle_connection().await
            != Some(request_id.connection_id)
        {
            return Err(invalid_request(
                "thread/clientRecovery/record requires the registered host lifecycle connection",
            ));
        }
        let stored_thread = self
            .live_thread_history
            .read_live_thread(
                thread_id, /*include_archived*/ false, /*include_history*/ false,
            )
            .await
            .map_err(|err| internal_error(format!("failed to inspect recovery thread: {err}")))?;
        if stored_thread.name.as_deref() != Some("/self")
            || stored_thread.forked_from_id.is_some()
            || !matches!(
                stored_thread.source,
                protocol::protocol::SessionSource::VSCode
            )
        {
            return Err(invalid_request(
                "thread/clientRecovery/record target must be the system /self root thread",
            ));
        }
        if !self
            .thread_state_manager
            .bind_system_self_thread(request_id.connection_id, thread_id)
            .await
        {
            return Err(invalid_request(
                "thread/clientRecovery/record target does not match the registered system /self thread",
            ));
        }
        self.reject_external_root_native_only_op(None, thread_id, "thread/clientRecovery/record")
            .await?;

        let recorded = self
            .live_thread_client_recovery
            .record_live_thread_client_recovery(
                thread_id,
                protocol::protocol::ClientRecoveryEvent {
                    recovery_id: params.recovery_id,
                    activation_id: params.activation_id,
                    release_id: params.release_id,
                    reason: params.reason,
                    occurred_at: params.occurred_at,
                    fallback_release_id: params.fallback_release_id,
                },
            )
            .await
            .map_err(|err| match err {
                CodexErr::ThreadNotFound(thread_id) => {
                    invalid_request(format!("thread not found: {thread_id}"))
                }
                CodexErr::InvalidRequest(message) => invalid_request(message),
                err => internal_error(format!("failed to record client recovery: {err}")),
            })?;
        Ok(ThreadClientRecoveryRecordResponse { recorded })
    }

    async fn set_app_server_client_info(
        &self,
        thread_id: ThreadId,
        app_server_client_name: Option<String>,
        app_server_client_version: Option<String>,
    ) -> Result<(), JSONRPCErrorError> {
        let mcp_elicitations_auto_deny = xcode_26_4_mcp_elicitations_auto_deny(
            app_server_client_name.as_deref(),
            app_server_client_version.as_deref(),
        );
        self.live_thread_command
            .set_live_thread_app_server_client_info(
                thread_id,
                AppServerClientInfo {
                    app_server_client_name,
                    app_server_client_version,
                    mcp_elicitations_auto_deny,
                },
            )
            .await
            .map_err(|err| match err {
                CodexErr::ThreadNotFound(thread_id) => {
                    invalid_request(format!("thread not found: {thread_id}"))
                }
                err => internal_error(format!("failed to set app server client info: {err}")),
            })
    }

    async fn turn_steer_inner(
        &self,
        request_id: &ConnectionRequestId,
        params: TurnSteerParams,
    ) -> Result<TurnSteerResponse, JSONRPCErrorError> {
        let thread_id = ThreadId::from_string(&params.thread_id)
            .map_err(|err| invalid_request(format!("invalid thread id: {err}")))
            .inspect_err(|error| {
                self.track_error_response(request_id, error, /*error_type*/ None);
            })?;

        if params.expected_turn_id.is_empty() {
            return Err(invalid_request("expectedTurnId must not be empty"));
        }
        self.outgoing
            .record_request_turn_id(request_id, &params.expected_turn_id)
            .await;
        if let Err(error) = Self::validate_v2_input_limit(&params.input) {
            self.track_error_response(
                request_id,
                &error,
                Some(AnalyticsJsonRpcError::Input(InputError::TooLarge)),
            );
            return Err(error);
        }
        self.reject_external_root_native_only_op(Some(request_id), thread_id, "turn/steer")
            .await?;

        let mapped_items: Vec<CoreInputItem> = params
            .input
            .into_iter()
            .map(V2UserInput::into_core)
            .collect();

        let turn_id = self
            .live_thread_steer
            .steer_live_thread_input(
                thread_id,
                mapped_items,
                Some(params.expected_turn_id.clone()),
                params.responsesapi_client_metadata,
            )
            .await
            .map_err(|err| match err {
                CodexErr::ThreadNotFound(thread_id) => {
                    invalid_request(format!("thread not found: {thread_id}"))
                }
                err => internal_error(format!("failed to steer turn: {err}")),
            })?
            .map_err(|err| {
                let (message, data, error_type) = match err {
                    SteerInputError::NoActiveTurn(_) => (
                        "no active turn to steer".to_string(),
                        None,
                        Some(AnalyticsJsonRpcError::TurnSteer(
                            TurnSteerRequestError::NoActiveTurn,
                        )),
                    ),
                    SteerInputError::ExpectedTurnMismatch { expected, actual } => (
                        format!("expected active turn id `{expected}` but found `{actual}`"),
                        None,
                        Some(AnalyticsJsonRpcError::TurnSteer(
                            TurnSteerRequestError::ExpectedTurnMismatch,
                        )),
                    ),
                    SteerInputError::ActiveTurnNotSteerable { turn_kind } => {
                        let (message, turn_steer_error) = match turn_kind {
                            protocol::protocol::NonSteerableTurnKind::Review => (
                                "cannot steer a review turn".to_string(),
                                TurnSteerRequestError::NonSteerableReview,
                            ),
                            protocol::protocol::NonSteerableTurnKind::Compact => (
                                "cannot steer a compact turn".to_string(),
                                TurnSteerRequestError::NonSteerableCompact,
                            ),
                        };
                        let error = TurnError {
                            message: message.clone(),
                            codex_error_info: Some(CodexErrorInfo::ActiveTurnNotSteerable {
                                turn_kind: turn_kind.into(),
                            }),
                            additional_details: None,
                        };
                        let data = match serde_json::to_value(error) {
                            Ok(data) => Some(data),
                            Err(error) => {
                                tracing::error!(
                                    ?error,
                                    "failed to serialize active-turn-not-steerable turn error"
                                );
                                None
                            }
                        };
                        (
                            message,
                            data,
                            Some(AnalyticsJsonRpcError::TurnSteer(turn_steer_error)),
                        )
                    }
                    SteerInputError::EmptyInput => (
                        "input must not be empty".to_string(),
                        None,
                        Some(AnalyticsJsonRpcError::Input(InputError::Empty)),
                    ),
                };
                let mut error = invalid_request(message);
                error.data = data;
                self.track_error_response(request_id, &error, error_type);
                error
            })?;
        Ok(TurnSteerResponse { turn_id })
    }

    async fn prepare_realtime_conversation_thread(
        &self,
        request_id: &ConnectionRequestId,
        thread_id: &str,
    ) -> Result<Option<ThreadId>, JSONRPCErrorError> {
        let thread_id = ThreadId::from_string(thread_id)
            .map_err(|err| invalid_request(format!("invalid thread id: {err}")))?;

        match self
            .ensure_conversation_listener(thread_id, request_id.connection_id)
            .await
        {
            Ok(EnsureConversationListenerResult::Attached) => {}
            Ok(EnsureConversationListenerResult::ConnectionClosed) => {
                return Ok(None);
            }
            Err(error) => return Err(error),
        }

        let realtime_enabled = self
            .live_thread_inspection
            .live_thread_feature_enabled(thread_id, Feature::RealtimeConversation)
            .await
            .map_err(|err| match err {
                CodexErr::ThreadNotFound(thread_id) => {
                    invalid_request(format!("thread not found: {thread_id}"))
                }
                err => internal_error(format!("failed to read thread feature state: {err}")),
            })?;
        if !realtime_enabled {
            return Err(invalid_request(format!(
                "thread {thread_id} does not support realtime conversation"
            )));
        }

        Ok(Some(thread_id))
    }

    async fn thread_realtime_start_inner(
        &self,
        request_id: &ConnectionRequestId,
        params: ThreadRealtimeStartParams,
    ) -> Result<Option<ThreadRealtimeStartResponse>, JSONRPCErrorError> {
        let Some(thread_id) = self
            .prepare_realtime_conversation_thread(request_id, &params.thread_id)
            .await?
        else {
            return Ok(None);
        };
        self.live_thread_command
            .submit_live_thread_op_with_trace(
                thread_id,
                Op::RealtimeConversationStart(ConversationStartParams {
                    output_modality: params.output_modality,
                    prompt: params.prompt,
                    realtime_session_id: params.realtime_session_id,
                    transport: params.transport.map(|transport| match transport {
                        ThreadRealtimeStartTransport::Websocket => {
                            ConversationStartTransport::Websocket
                        }
                        ThreadRealtimeStartTransport::Webrtc { sdp } => {
                            ConversationStartTransport::Webrtc { sdp }
                        }
                    }),
                    voice: params.voice,
                }),
                self.request_trace_context(request_id).await,
            )
            .await
            .map_err(|err| {
                internal_error(format!("failed to start realtime conversation: {err}"))
            })?;
        Ok(Some(ThreadRealtimeStartResponse::default()))
    }

    async fn thread_realtime_append_audio_inner(
        &self,
        request_id: &ConnectionRequestId,
        params: ThreadRealtimeAppendAudioParams,
    ) -> Result<Option<ThreadRealtimeAppendAudioResponse>, JSONRPCErrorError> {
        let Some(thread_id) = self
            .prepare_realtime_conversation_thread(request_id, &params.thread_id)
            .await?
        else {
            return Ok(None);
        };
        self.live_thread_command
            .submit_live_thread_op_with_trace(
                thread_id,
                Op::RealtimeConversationAudio(ConversationAudioParams {
                    frame: params.audio.into(),
                }),
                self.request_trace_context(request_id).await,
            )
            .await
            .map_err(|err| {
                internal_error(format!(
                    "failed to append realtime conversation audio: {err}"
                ))
            })?;
        Ok(Some(ThreadRealtimeAppendAudioResponse::default()))
    }

    async fn thread_realtime_append_text_inner(
        &self,
        request_id: &ConnectionRequestId,
        params: ThreadRealtimeAppendTextParams,
    ) -> Result<Option<ThreadRealtimeAppendTextResponse>, JSONRPCErrorError> {
        let Some(thread_id) = self
            .prepare_realtime_conversation_thread(request_id, &params.thread_id)
            .await?
        else {
            return Ok(None);
        };
        self.live_thread_command
            .submit_live_thread_op_with_trace(
                thread_id,
                Op::RealtimeConversationText(ConversationTextParams { text: params.text }),
                self.request_trace_context(request_id).await,
            )
            .await
            .map_err(|err| {
                internal_error(format!(
                    "failed to append realtime conversation text: {err}"
                ))
            })?;
        Ok(Some(ThreadRealtimeAppendTextResponse::default()))
    }

    async fn thread_realtime_stop_inner(
        &self,
        request_id: &ConnectionRequestId,
        params: ThreadRealtimeStopParams,
    ) -> Result<Option<ThreadRealtimeStopResponse>, JSONRPCErrorError> {
        let Some(thread_id) = self
            .prepare_realtime_conversation_thread(request_id, &params.thread_id)
            .await?
        else {
            return Ok(None);
        };
        self.live_thread_command
            .submit_live_thread_op_with_trace(
                thread_id,
                Op::RealtimeConversationClose,
                self.request_trace_context(request_id).await,
            )
            .await
            .map_err(|err| {
                internal_error(format!("failed to stop realtime conversation: {err}"))
            })?;
        Ok(Some(ThreadRealtimeStopResponse::default()))
    }

    fn build_review_turn(turn_id: String, display_text: &str) -> Turn {
        let items = if display_text.is_empty() {
            Vec::new()
        } else {
            vec![ThreadItem::UserMessage {
                id: turn_id.clone(),
                content: vec![V2UserInput::Text {
                    text: display_text.to_string(),
                    // Review prompt display text is synthesized; no UI element ranges to preserve.
                    text_elements: Vec::new(),
                }],
            }]
        };

        Turn {
            id: turn_id,
            items,
            items_view: TurnItemsView::NotLoaded,
            error: None,
            status: TurnStatus::InProgress,
            started_at: None,
            completed_at: None,
            duration_ms: None,
        }
    }

    async fn emit_review_started(
        &self,
        request_id: &ConnectionRequestId,
        turn: Turn,
        review_thread_id: String,
    ) {
        let response = ReviewStartResponse {
            turn,
            review_thread_id,
        };
        self.outgoing
            .send_response(request_id.clone(), response)
            .await;
    }

    async fn start_inline_review(
        &self,
        request_id: &ConnectionRequestId,
        parent_thread_id: ThreadId,
        review_request: ReviewRequest,
        display_text: &str,
    ) -> std::result::Result<(), JSONRPCErrorError> {
        self.reject_external_root_native_only_op(
            Some(request_id),
            parent_thread_id,
            "review/start",
        )
        .await?;
        let turn_id = self
            .live_thread_command
            .submit_live_thread_op_with_trace(
                parent_thread_id,
                Op::Review { review_request },
                self.request_trace_context(request_id).await,
            )
            .await
            .map_err(|err| match err {
                CodexErr::ThreadNotFound(thread_id) => {
                    invalid_request(format!("thread not found: {thread_id}"))
                }
                err => internal_error(format!("failed to start review: {err}")),
            })?;
        let turn = Self::build_review_turn(turn_id, display_text);
        self.emit_review_started(request_id, turn, parent_thread_id.to_string())
            .await;
        Ok(())
    }

    async fn start_detached_review(
        &self,
        request_id: &ConnectionRequestId,
        parent_thread_id: ThreadId,
        review_request: ReviewRequest,
        display_text: &str,
    ) -> std::result::Result<(), JSONRPCErrorError> {
        self.reject_external_root_native_only_op(
            Some(request_id),
            parent_thread_id,
            "review/start",
        )
        .await?;
        let mut config = self.config.as_ref().clone();
        if let Some(review_model) = &config.review_model {
            config.model = Some(review_model.clone());
        }

        let thread_id = self
            .detached_review_runtime
            .fork_detached_review_thread(
                parent_thread_id,
                config,
                self.request_trace_context(request_id).await,
            )
            .await
            .map_err(|err| match err {
                CodexErr::ThreadNotFound(thread_id) => {
                    invalid_request(format!("thread not found: {thread_id}"))
                }
                err => internal_error(format!("error creating detached review thread: {err}")),
            })?;

        log_listener_attach_result(
            self.ensure_conversation_listener(thread_id, request_id.connection_id)
                .await,
            thread_id,
            request_id.connection_id,
            "review thread",
        );

        let fallback_provider = self.config.model_provider_id.as_str();
        match self
            .detached_review_runtime
            .read_detached_review_thread(thread_id)
            .await
        {
            Ok(stored_thread) => {
                let (mut thread, _) =
                    thread_from_stored_thread(stored_thread, fallback_provider, &self.config.cwd);
                thread.session_id = self
                    .live_thread_inspection
                    .live_thread_info(thread_id)
                    .await
                    .map_err(|err| {
                        invalid_request(format!("failed to read review thread live info: {err}"))
                    })?
                    .session_id
                    .to_string();
                self.thread_watch_manager
                    .upsert_thread_silently(thread.clone())
                    .await;
                thread.lifecycle_status = resolve_thread_status(
                    self.thread_watch_manager
                        .loaded_status_for_thread(&thread.id)
                        .await,
                    /*has_in_progress_turn*/ false,
                );
                let notif = thread_started_notification(thread);
                self.outgoing
                    .send_server_notification(ServerNotification::ThreadStarted(notif))
                    .await;
            }
            Err(err) => {
                tracing::warn!("failed to load summary for review thread {thread_id}: {err}");
            }
        }

        let turn_id = self
            .live_thread_command
            .submit_live_thread_op_with_trace(
                thread_id,
                Op::Review { review_request },
                self.request_trace_context(request_id).await,
            )
            .await
            .map_err(|err| {
                internal_error(format!("failed to start detached review turn: {err}"))
            })?;

        let turn = Self::build_review_turn(turn_id, display_text);
        let review_thread_id = thread_id.to_string();
        self.emit_review_started(request_id, turn, review_thread_id)
            .await;

        Ok(())
    }

    async fn review_start_inner(
        &self,
        request_id: &ConnectionRequestId,
        params: ReviewStartParams,
    ) -> Result<(), JSONRPCErrorError> {
        let ReviewStartParams {
            thread_id,
            target,
            delivery,
        } = params;

        let parent_thread_id = ThreadId::from_string(&thread_id)
            .map_err(|err| invalid_request(format!("invalid thread id: {err}")))?;
        let (review_request, display_text) = Self::review_request_from_target(target)?;
        match delivery.unwrap_or(ApiReviewDelivery::Inline).to_core() {
            CoreReviewDelivery::Inline => {
                self.start_inline_review(
                    request_id,
                    parent_thread_id,
                    review_request,
                    &display_text,
                )
                .await?;
            }
            CoreReviewDelivery::Detached => {
                self.start_detached_review(
                    request_id,
                    parent_thread_id,
                    review_request,
                    &display_text,
                )
                .await?;
            }
        }
        Ok(())
    }

    async fn turn_interrupt_inner(
        &self,
        request_id: &ConnectionRequestId,
        params: TurnInterruptParams,
    ) -> Result<Option<TurnInterruptResponse>, JSONRPCErrorError> {
        let TurnInterruptParams { thread_id, turn_id } = params;
        let is_startup_interrupt = turn_id.is_empty();

        let thread_uuid = ThreadId::from_string(&thread_id)
            .map_err(|err| invalid_request(format!("invalid thread id: {err}")))?;
        self.reject_external_root_native_only_op(Some(request_id), thread_uuid, "turn/interrupt")
            .await?;

        // Record turn interrupts so we can reply when TurnAborted arrives. Startup
        // interrupts do not have a turn and are acknowledged after submission.
        if !is_startup_interrupt {
            let thread_state = self.thread_state_manager.thread_state(thread_uuid).await;
            let is_running = matches!(
                self.thread_lifecycle_runtime
                    .live_thread_agent_status(thread_uuid)
                    .await
                    .map_err(|err| match err {
                        CodexErr::ThreadNotFound(thread_id) => {
                            invalid_request(format!("thread not found: {thread_id}"))
                        }
                        err => internal_error(format!("failed to read thread status: {err}")),
                    })?,
                AgentStatus::Running
            );
            {
                let mut thread_state = thread_state.lock().await;
                if let Some(active_turn) = thread_state.active_turn_snapshot() {
                    if active_turn.id != turn_id {
                        return Err(invalid_request(format!(
                            "expected active turn id {turn_id} but found {}",
                            active_turn.id
                        )));
                    }
                } else if thread_state.last_terminal_turn_id.as_deref() == Some(turn_id.as_str())
                    || !is_running
                {
                    return Err(invalid_request("no active turn to interrupt"));
                }
                thread_state.pending_interrupts.push(request_id.clone());
            }

            self.outgoing
                .record_request_turn_id(request_id, &turn_id)
                .await;
        }

        // Submit the interrupt. Turn interrupts respond upon TurnAborted; startup
        // interrupts respond here because startup cancellation has no turn event.
        match self
            .live_thread_command
            .submit_live_thread_op_with_trace(
                thread_uuid,
                Op::Interrupt,
                self.request_trace_context(request_id).await,
            )
            .await
        {
            Ok(_) if is_startup_interrupt => Ok(Some(TurnInterruptResponse {})),
            Ok(_) => Ok(None),
            Err(CodexErr::ThreadNotFound(thread_id)) => {
                if !is_startup_interrupt {
                    let thread_state = self.thread_state_manager.thread_state(thread_uuid).await;
                    let mut thread_state = thread_state.lock().await;
                    thread_state
                        .pending_interrupts
                        .retain(|pending_request_id| pending_request_id != request_id);
                }
                Err(invalid_request(format!("thread not found: {thread_id}")))
            }
            Err(err) => {
                if !is_startup_interrupt {
                    let thread_state = self.thread_state_manager.thread_state(thread_uuid).await;
                    let mut thread_state = thread_state.lock().await;
                    thread_state
                        .pending_interrupts
                        .retain(|pending_request_id| pending_request_id != request_id);
                }
                let interrupt_target = if is_startup_interrupt {
                    "startup"
                } else {
                    "turn"
                };
                Err(internal_error(format!(
                    "failed to interrupt {interrupt_target}: {err}"
                )))
            }
        }
    }

    fn listener_task_context(&self) -> ListenerTaskContext {
        ListenerTaskContext {
            live_thread_listener: self.live_thread_listener.clone(),
            live_thread_inspection: self.live_thread_inspection.clone(),
            live_thread_history: self.live_thread_history.clone(),
            thread_lifecycle_runtime: self.thread_lifecycle_runtime.clone(),
            live_thread_command: self.live_thread_command.clone(),
            live_thread_usage: self.live_thread_usage.clone(),
            live_thread_goal: self.live_thread_goal.clone(),
            live_thread_skill_watch: self.live_thread_skill_watch.clone(),
            thread_state_manager: self.thread_state_manager.clone(),
            outgoing: Arc::clone(&self.outgoing),
            pending_thread_unloads: Arc::clone(&self.pending_thread_unloads),
            thread_watch_manager: self.thread_watch_manager.clone(),
            thread_list_state_permit: self.thread_list_state_permit.clone(),
            fallback_model_provider: self.config.model_provider_id.clone(),
            codex_home: self.config.codex_home.to_path_buf(),
            skills_watcher: Arc::clone(&self.skills_watcher),
        }
    }

    async fn ensure_conversation_listener(
        &self,
        conversation_id: ThreadId,
        connection_id: ConnectionId,
    ) -> Result<EnsureConversationListenerResult, JSONRPCErrorError> {
        super::thread_lifecycle::ensure_conversation_listener(
            self.listener_task_context(),
            conversation_id,
            connection_id,
        )
        .await
    }
}

fn chat_title_store_error_is_non_retryable(err: &thread_store_api::ThreadStoreError) -> bool {
    matches!(
        err,
        thread_store_api::ThreadStoreError::ThreadNotFound { .. }
            | thread_store_api::ThreadStoreError::InvalidRequest { .. }
            | thread_store_api::ThreadStoreError::Unsupported { .. }
    )
}

fn chat_title_update_error_is_non_retryable(err: &CodexErr) -> bool {
    matches!(
        err,
        CodexErr::ThreadNotFound(_)
            | CodexErr::InvalidRequest(_)
            | CodexErr::UnsupportedOperation(_)
    )
}

#[cfg(test)]
mod chat_title_retry_tests {
    use super::*;

    #[test]
    fn native_and_external_chat_titles_preserve_multi_text_boundaries() {
        let input = vec![
            V2UserInput::Text {
                text: "foo".to_string(),
                text_elements: Vec::new(),
            },
            V2UserInput::Text {
                text: "bar".to_string(),
                text_elements: Vec::new(),
            },
        ];

        let native_title = TurnRequestProcessor::chat_title_from_input(&input);
        let external_message =
            TurnRequestProcessor::external_root_turn_start_message(input).expect("valid input");
        let external_title = normalize_chat_thread_title(&external_message);

        assert_eq!(native_title.as_deref(), Some("foo bar"));
        assert_eq!(native_title, external_title);
    }

    #[test]
    fn title_reconciliation_stops_only_for_terminal_store_errors() {
        assert!(chat_title_store_error_is_non_retryable(
            &thread_store_api::ThreadStoreError::ThreadNotFound {
                thread_id: ThreadId::default(),
            }
        ));
        assert!(chat_title_store_error_is_non_retryable(
            &thread_store_api::ThreadStoreError::InvalidRequest {
                message: "archived".to_string(),
            }
        ));
        assert!(chat_title_store_error_is_non_retryable(
            &thread_store_api::ThreadStoreError::Unsupported {
                operation: "set title",
            }
        ));
        assert!(!chat_title_store_error_is_non_retryable(
            &thread_store_api::ThreadStoreError::Internal {
                message: "temporary read failure".to_string(),
            }
        ));
    }

    #[test]
    fn title_reconciliation_stops_only_for_terminal_update_errors() {
        assert!(chat_title_update_error_is_non_retryable(
            &CodexErr::ThreadNotFound(ThreadId::default())
        ));
        assert!(chat_title_update_error_is_non_retryable(
            &CodexErr::InvalidRequest("archived".to_string())
        ));
        assert!(chat_title_update_error_is_non_retryable(
            &CodexErr::UnsupportedOperation("set title".to_string())
        ));
        assert!(!chat_title_update_error_is_non_retryable(&CodexErr::Fatal(
            "temporary storage failure".to_string()
        )));
    }
}

fn xcode_26_4_mcp_elicitations_auto_deny(
    client_name: Option<&str>,
    client_version: Option<&str>,
) -> bool {
    // Xcode 26.4 shipped before app-server MCP elicitation requests were
    // client-visible. Keep elicitations auto-denied for that client line.
    // TODO: Remove this compatibility hack once Xcode 26.4 ages out.
    client_name == Some("Xcode")
        && client_version.is_some_and(|version| version.starts_with("26.4"))
}
