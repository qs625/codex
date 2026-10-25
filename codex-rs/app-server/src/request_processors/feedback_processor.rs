use super::*;
use codex_feedback::FeedbackAttachment;
use futures::StreamExt;
use protocol::protocol::SessionSource;
use std::collections::BTreeMap;
use std::future::Future;
use thread_service_api::LiveThreadFeedbackRuntime;

const FEEDBACK_ROLLOUT_LOOKUP_CONCURRENCY: usize = 8;

#[derive(Clone)]
pub(crate) struct FeedbackRequestProcessor {
    auth_manager: Arc<AuthManager>,
    thread_runtime: Arc<dyn LiveThreadFeedbackRuntime>,
    session_source: SessionSource,
    config: Arc<Config>,
    feedback: CodexFeedback,
    log_db: Option<LogDbLayer>,
    state_db: Option<StateDbHandle>,
}

impl FeedbackRequestProcessor {
    pub(crate) fn new<R>(
        auth_manager: Arc<AuthManager>,
        thread_runtime: Arc<R>,
        session_source: SessionSource,
        config: Arc<Config>,
        feedback: CodexFeedback,
        log_db: Option<LogDbLayer>,
        state_db: Option<StateDbHandle>,
    ) -> Self
    where
        R: LiveThreadFeedbackRuntime + 'static,
    {
        let thread_runtime: Arc<dyn LiveThreadFeedbackRuntime> = thread_runtime;
        Self {
            auth_manager,
            thread_runtime,
            session_source,
            config,
            feedback,
            log_db,
            state_db,
        }
    }

    pub(crate) async fn feedback_upload(
        &self,
        params: FeedbackUploadParams,
    ) -> Result<Option<ClientResponsePayload>, JSONRPCErrorError> {
        self.upload_feedback_response(params)
            .await
            .map(|response| Some(response.into()))
    }

    async fn upload_feedback_response(
        &self,
        params: FeedbackUploadParams,
    ) -> Result<FeedbackUploadResponse, JSONRPCErrorError> {
        if !self.config.feedback_enabled {
            return Err(invalid_request(
                "sending feedback is disabled by configuration",
            ));
        }

        let FeedbackUploadParams {
            classification,
            reason,
            thread_id,
            include_logs,
            extra_log_files,
            tags,
        } = params;
        let mut upload_tags = tags.unwrap_or_default();

        let conversation_id = match thread_id.as_deref() {
            Some(thread_id) => match ThreadId::from_string(thread_id) {
                Ok(conversation_id) => Some(conversation_id),
                Err(err) => return Err(invalid_request(format!("invalid thread id: {err}"))),
            },
            None => None,
        };

        if let Some(chatgpt_user_id) = self
            .auth_manager
            .auth_cached()
            .and_then(|auth| auth.get_chatgpt_user_id())
        {
            tracing::info!(target: "feedback_tags", chatgpt_user_id);
        }
        if let Some(account_id) = self
            .auth_manager
            .auth_cached()
            .and_then(|auth| auth.get_account_id())
        {
            tracing::info!(target: "feedback_tags", account_id);
        }
        let snapshot = self.feedback.snapshot(conversation_id);
        let thread_id = snapshot.thread_id.clone();
        let log_plan = self
            .feedback_log_upload_plan(conversation_id, include_logs)
            .await;
        let attachment_paths = self
            .feedback_attachment_paths(
                conversation_id,
                include_logs,
                &log_plan,
                extra_log_files.unwrap_or_default(),
            )
            .await;
        let extra_attachments = self
            .feedback_extra_attachments(include_logs, &mut upload_tags)
            .await;

        let session_source = self.session_source.clone();

        let upload_result = tokio::task::spawn_blocking(move || {
            let tags = (!upload_tags.is_empty()).then_some(&upload_tags);
            snapshot.upload_feedback(FeedbackUploadOptions {
                classification: &classification,
                reason: reason.as_deref(),
                tags,
                include_logs,
                extra_attachments: &extra_attachments,
                extra_attachment_paths: &attachment_paths,
                session_source: Some(session_source),
                logs_override: log_plan.sqlite_feedback_logs,
            })
        })
        .await;

        let upload_result = match upload_result {
            Ok(result) => result,
            Err(join_err) => {
                return Err(internal_error(format!(
                    "failed to upload feedback: {join_err}"
                )));
            }
        };

        upload_result.map_err(|err| internal_error(format!("failed to upload feedback: {err}")))?;
        Ok(FeedbackUploadResponse { thread_id })
    }

    async fn feedback_log_upload_plan(
        &self,
        conversation_id: Option<ThreadId>,
        include_logs: bool,
    ) -> FeedbackLogUploadPlan {
        if !include_logs {
            return FeedbackLogUploadPlan::default();
        }
        if let Some(log_db) = self.log_db.as_ref() {
            log_db.flush().await;
        }
        let state_db_ctx = self.state_db.clone();
        let feedback_thread_ids = self.feedback_thread_ids(conversation_id).await;
        let sqlite_feedback_logs =
            query_sqlite_feedback_logs(state_db_ctx.as_ref(), &feedback_thread_ids).await;
        FeedbackLogUploadPlan {
            feedback_thread_ids,
            sqlite_feedback_logs,
            state_db_ctx,
        }
    }

    async fn feedback_thread_ids(&self, conversation_id: Option<ThreadId>) -> Vec<ThreadId> {
        let Some(conversation_id) = conversation_id else {
            return Vec::new();
        };
        match self
            .thread_runtime
            .list_agent_subtree_thread_ids(conversation_id)
            .await
        {
            Ok(thread_ids) => thread_ids,
            Err(err) => {
                warn!("failed to list feedback subtree for thread_id={conversation_id}: {err}");
                vec![conversation_id]
            }
        }
    }

    async fn feedback_attachment_paths(
        &self,
        conversation_id: Option<ThreadId>,
        include_logs: bool,
        log_plan: &FeedbackLogUploadPlan,
        extra_log_files: Vec<PathBuf>,
    ) -> Vec<FeedbackAttachmentPath> {
        let mut builder = FeedbackAttachmentPathBuilder::default();
        if include_logs {
            let rollout_paths = resolve_feedback_rollout_paths(
                &log_plan.feedback_thread_ids,
                |feedback_thread_id| {
                    self.resolve_rollout_path(feedback_thread_id, log_plan.state_db_ctx.as_ref())
                },
            )
            .await;
            for rollout_path in rollout_paths.into_iter().flatten() {
                builder.push_rollout(rollout_path);
            }
            if let Some(conversation_id) = conversation_id
                && let Some(guardian_rollout_path) = self
                    .thread_runtime
                    .thread_guardian_trunk_rollout_path(conversation_id)
                    .await
                    .ok()
                    .flatten()
            {
                builder.push_guardian_rollout(conversation_id, guardian_rollout_path);
            }
        }
        builder.extend_extra_logs(extra_log_files);
        builder.into_paths()
    }

    async fn feedback_extra_attachments(
        &self,
        include_logs: bool,
        upload_tags: &mut BTreeMap<String, String>,
    ) -> Vec<FeedbackAttachment> {
        if !include_logs {
            return Vec::new();
        }
        let Some(doctor_report) =
            super::feedback_doctor_report::doctor_feedback_report(&self.config).await
        else {
            return Vec::new();
        };
        for (key, value) in doctor_report.tags {
            upload_tags.entry(key).or_insert(value);
        }
        vec![doctor_report.attachment]
    }

    async fn resolve_rollout_path(
        &self,
        conversation_id: ThreadId,
        state_db_ctx: Option<&StateDbHandle>,
    ) -> Option<PathBuf> {
        resolve_feedback_rollout_path(
            conversation_id,
            |thread_id| self.thread_runtime.live_thread_rollout_path(thread_id),
            |thread_id| {
                state_db_ctx.map(|state_db_ctx| {
                    state_db_ctx.find_rollout_path_by_id(thread_id, /*archived_only*/ None)
                })
            },
        )
        .await
    }
}

async fn resolve_feedback_rollout_path<
    Live,
    LiveFuture,
    LiveError,
    State,
    StateFuture,
    StateError,
>(
    thread_id: ThreadId,
    live_lookup: Live,
    state_lookup: State,
) -> Option<PathBuf>
where
    Live: FnOnce(ThreadId) -> LiveFuture,
    LiveFuture: Future<Output = Result<Option<PathBuf>, LiveError>>,
    State: FnOnce(ThreadId) -> Option<StateFuture>,
    StateFuture: Future<Output = Result<Option<PathBuf>, StateError>>,
    StateError: std::fmt::Display,
{
    if let Ok(Some(rollout_path)) = live_lookup(thread_id).await {
        return Some(rollout_path);
    }

    let state_lookup = state_lookup(thread_id)?;
    state_lookup.await.unwrap_or_else(|err| {
        warn!("failed to resolve rollout path for thread_id={thread_id}: {err}");
        None
    })
}

async fn resolve_feedback_rollout_paths<F, Fut>(
    feedback_thread_ids: &[ThreadId],
    resolve: F,
) -> Vec<Option<PathBuf>>
where
    F: Fn(ThreadId) -> Fut,
    Fut: Future<Output = Option<PathBuf>>,
{
    futures::stream::iter(feedback_thread_ids.iter().copied())
        .map(resolve)
        .buffered(FEEDBACK_ROLLOUT_LOOKUP_CONCURRENCY)
        .collect()
        .await
}

fn auto_review_rollout_filename(thread_id: ThreadId) -> String {
    format!("auto-review-rollout-{thread_id}.jsonl")
}

#[derive(Default)]
struct FeedbackLogUploadPlan {
    feedback_thread_ids: Vec<ThreadId>,
    sqlite_feedback_logs: Option<Vec<u8>>,
    state_db_ctx: Option<StateDbHandle>,
}

async fn query_sqlite_feedback_logs(
    state_db_ctx: Option<&StateDbHandle>,
    feedback_thread_ids: &[ThreadId],
) -> Option<Vec<u8>> {
    let state_db_ctx = state_db_ctx?;
    if feedback_thread_ids.is_empty() {
        return None;
    }
    let thread_id_texts = feedback_thread_ids
        .iter()
        .map(ToString::to_string)
        .collect::<Vec<_>>();
    let thread_id_refs = thread_id_texts
        .iter()
        .map(String::as_str)
        .collect::<Vec<_>>();
    match state_db_ctx
        .query_feedback_logs_for_threads(&thread_id_refs)
        .await
    {
        Ok(logs) if logs.is_empty() => None,
        Ok(logs) => Some(logs),
        Err(err) => {
            let thread_ids = thread_id_texts.join(", ");
            warn!("failed to query feedback logs from sqlite for thread_ids=[{thread_ids}]: {err}");
            None
        }
    }
}

#[derive(Default)]
struct FeedbackAttachmentPathBuilder {
    paths: Vec<FeedbackAttachmentPath>,
    seen_paths: HashSet<PathBuf>,
}

impl FeedbackAttachmentPathBuilder {
    fn push_rollout(&mut self, path: PathBuf) {
        self.push(path, None);
    }

    fn push_guardian_rollout(&mut self, thread_id: ThreadId, path: PathBuf) {
        self.push(path, Some(auto_review_rollout_filename(thread_id)));
    }

    fn extend_extra_logs(&mut self, paths: Vec<PathBuf>) {
        for path in paths {
            self.push(path, None);
        }
    }

    fn push(&mut self, path: PathBuf, attachment_filename_override: Option<String>) {
        if self.seen_paths.insert(path.clone()) {
            self.paths.push(FeedbackAttachmentPath {
                path,
                attachment_filename_override,
            });
        }
    }

    fn into_paths(self) -> Vec<FeedbackAttachmentPath> {
        self.paths
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::AtomicUsize;
    use std::sync::atomic::Ordering;
    use tokio::sync::Semaphore;
    use tokio::time::Duration;

    #[tokio::test]
    async fn feedback_rollout_paths_are_bounded_and_wait_for_every_wave() {
        let thread_ids = (0..17).map(test_thread_id_at).collect::<Vec<_>>();
        let active = Arc::new(AtomicUsize::new(0));
        let completed = Arc::new(AtomicUsize::new(0));
        let max_active = Arc::new(AtomicUsize::new(0));
        let started = Arc::new(AtomicUsize::new(0));
        let release = Arc::new(Semaphore::new(0));

        let task = {
            let active = Arc::clone(&active);
            let completed = Arc::clone(&completed);
            let max_active = Arc::clone(&max_active);
            let release = Arc::clone(&release);
            let started = Arc::clone(&started);
            tokio::spawn(async move {
                resolve_feedback_rollout_paths(&thread_ids, move |thread_id| {
                    let active = Arc::clone(&active);
                    let completed = Arc::clone(&completed);
                    let max_active = Arc::clone(&max_active);
                    let release = Arc::clone(&release);
                    let started = Arc::clone(&started);
                    async move {
                        started.fetch_add(1, Ordering::SeqCst);
                        let current = active.fetch_add(1, Ordering::SeqCst) + 1;
                        max_active.fetch_max(current, Ordering::SeqCst);
                        let permit = release.acquire().await.expect("semaphore open");
                        permit.forget();
                        active.fetch_sub(1, Ordering::SeqCst);
                        completed.fetch_add(1, Ordering::SeqCst);
                        Some(PathBuf::from(thread_id.to_string()))
                    }
                })
                .await
            })
        };

        wait_for_count(&started, 8).await;
        assert_eq!(started.load(Ordering::SeqCst), 8);
        assert_eq!(completed.load(Ordering::SeqCst), 0);
        assert_eq!(max_active.load(Ordering::SeqCst), 8);

        release.add_permits(8);
        wait_for_count(&started, 16).await;
        wait_for_count(&completed, 8).await;
        assert_eq!(started.load(Ordering::SeqCst), 16);
        assert_eq!(completed.load(Ordering::SeqCst), 8);

        release.add_permits(8);
        wait_for_count(&started, 17).await;
        wait_for_count(&completed, 16).await;
        assert_eq!(completed.load(Ordering::SeqCst), 16);
        assert!(!task.is_finished());

        release.add_permits(1);
        let paths = task.await.expect("rollout path task");
        assert_eq!(completed.load(Ordering::SeqCst), 17);
        assert_eq!(paths.len(), 17);
        assert!(max_active.load(Ordering::SeqCst) > 1);
        assert!(max_active.load(Ordering::SeqCst) <= FEEDBACK_ROLLOUT_LOOKUP_CONCURRENCY);
    }

    #[tokio::test]
    async fn feedback_rollout_paths_preserve_input_order_after_out_of_order_completion() {
        let thread_ids = (0..3).map(test_thread_id_at).collect::<Vec<_>>();
        let thread_indexes = Arc::new(
            thread_ids
                .iter()
                .copied()
                .enumerate()
                .map(|(index, thread_id)| (thread_id, index))
                .collect::<HashMap<_, _>>(),
        );
        let releases = Arc::new(
            (0..thread_ids.len())
                .map(|_| Semaphore::new(0))
                .collect::<Vec<_>>(),
        );
        let (completed_tx, mut completed_rx) = tokio::sync::mpsc::unbounded_channel();

        let task_releases = Arc::clone(&releases);
        let task = tokio::spawn(async move {
            let thread_indexes = Arc::clone(&thread_indexes);
            let releases = task_releases;
            resolve_feedback_rollout_paths(&thread_ids, move |thread_id| {
                let completed_tx = completed_tx.clone();
                let thread_indexes = Arc::clone(&thread_indexes);
                let releases = Arc::clone(&releases);
                async move {
                    let index = *thread_indexes.get(&thread_id).expect("known thread id");
                    let permit = releases[index].acquire().await.expect("semaphore open");
                    permit.forget();
                    completed_tx.send(index).expect("completion receiver open");
                    Some(PathBuf::from(format!("{index}.jsonl")))
                }
            })
            .await
        });

        releases[2].add_permits(1);
        assert_eq!(completed_rx.recv().await, Some(2));
        releases[1].add_permits(1);
        assert_eq!(completed_rx.recv().await, Some(1));
        releases[0].add_permits(1);
        assert_eq!(completed_rx.recv().await, Some(0));

        let paths = task.await.expect("rollout path task");
        assert_eq!(
            paths,
            vec![
                Some(PathBuf::from("0.jsonl")),
                Some(PathBuf::from("1.jsonl")),
                Some(PathBuf::from("2.jsonl")),
            ]
        );
    }

    #[tokio::test]
    async fn feedback_rollout_path_uses_live_first_and_falls_back_once_per_miss_or_error() {
        let thread_id = test_thread_id();
        let state_calls = Arc::new(AtomicUsize::new(0));

        let live_path = resolve_feedback_rollout_path(
            thread_id,
            |_| async { Ok::<_, &'static str>(Some(PathBuf::from("live.jsonl"))) },
            {
                let state_calls = Arc::clone(&state_calls);
                move |_| {
                    state_calls.fetch_add(1, Ordering::SeqCst);
                    Some(async { Ok::<_, &'static str>(Some(PathBuf::from("state.jsonl"))) })
                }
            },
        )
        .await;
        assert_eq!(live_path, Some(PathBuf::from("live.jsonl")));
        assert_eq!(state_calls.load(Ordering::SeqCst), 0);

        let none_fallback =
            resolve_feedback_rollout_path(thread_id, |_| async { Ok::<_, &'static str>(None) }, {
                let state_calls = Arc::clone(&state_calls);
                move |_| {
                    state_calls.fetch_add(1, Ordering::SeqCst);
                    Some(async { Ok::<_, &'static str>(Some(PathBuf::from("none.jsonl"))) })
                }
            })
            .await;
        assert_eq!(none_fallback, Some(PathBuf::from("none.jsonl")));
        assert_eq!(state_calls.load(Ordering::SeqCst), 1);

        let error_fallback = resolve_feedback_rollout_path(
            thread_id,
            |_| async { Err::<Option<PathBuf>, _>("live failed") },
            {
                let state_calls = Arc::clone(&state_calls);
                move |_| {
                    state_calls.fetch_add(1, Ordering::SeqCst);
                    Some(async { Ok::<_, &'static str>(Some(PathBuf::from("error.jsonl"))) })
                }
            },
        )
        .await;
        assert_eq!(error_fallback, Some(PathBuf::from("error.jsonl")));
        assert_eq!(state_calls.load(Ordering::SeqCst), 2);

        let state_error =
            resolve_feedback_rollout_path(thread_id, |_| async { Ok::<_, &'static str>(None) }, {
                let state_calls = Arc::clone(&state_calls);
                move |_| {
                    state_calls.fetch_add(1, Ordering::SeqCst);
                    Some(async { Err::<Option<PathBuf>, _>("state failed") })
                }
            })
            .await;
        assert_eq!(state_error, None);
        assert_eq!(state_calls.load(Ordering::SeqCst), 3);
    }

    #[test]
    fn feedback_rollout_resolution_keeps_live_first_cold_fallback_policy() {
        let source = include_str!("feedback_processor.rs");
        let production_source = source
            .split("#[cfg(test)]")
            .next()
            .expect("production source");
        let resolver = production_source
            .split("async fn resolve_feedback_rollout_path<")
            .nth(1)
            .expect("resolve_feedback_rollout_path source");
        let live_lookup = resolver
            .find("live_lookup(thread_id).await")
            .expect("live rollout lookup");
        let cold_fallback = resolver
            .find("let state_lookup = state_lookup(thread_id)?;")
            .expect("cold state DB fallback");
        let cold_lookup = resolver
            .find("state_lookup.await")
            .expect("cold rollout lookup");

        assert!(live_lookup < cold_fallback);
        assert!(cold_fallback < cold_lookup);
        assert_eq!(
            production_source
                .matches(".find_rollout_path_by_id(")
                .count(),
            1
        );
        assert!(!production_source.contains("LiveThreadInspectionRuntime"));
        assert!(!production_source.contains("live_thread_info("));
    }

    #[test]
    fn feedback_attachment_paths_only_resolve_rollouts_when_logs_are_included() {
        let source = include_str!("feedback_processor.rs");
        let attachment_paths = source
            .split("    async fn feedback_attachment_paths(")
            .nth(1)
            .expect("feedback_attachment_paths source");
        let include_logs_guard = attachment_paths
            .find("if include_logs {")
            .expect("include logs guard");
        let resolver_call = attachment_paths
            .find(".resolve_rollout_path(")
            .expect("rollout resolver call");
        let extra_logs = attachment_paths
            .find("builder.extend_extra_logs(extra_log_files);")
            .expect("extra log preservation");

        assert!(include_logs_guard < resolver_call);
        assert!(resolver_call < extra_logs);
    }

    #[test]
    fn feedback_attachment_paths_keep_ordered_bounded_resolution_before_guardian_and_extra_logs() {
        let source = include_str!("feedback_processor.rs");
        let production_source = source
            .split("#[cfg(test)]")
            .next()
            .expect("production source");
        let attachment_paths = production_source
            .split("    async fn feedback_attachment_paths(")
            .nth(1)
            .expect("feedback_attachment_paths source");
        let ordered_resolution = attachment_paths
            .find("resolve_feedback_rollout_paths(")
            .expect("ordered bounded rollout resolution");
        let collect_before_builder = attachment_paths
            .find("for rollout_path in rollout_paths.into_iter().flatten()")
            .expect("resolved paths collected before builder");
        let guardian_lookup = attachment_paths
            .find(".thread_guardian_trunk_rollout_path(conversation_id)")
            .expect("guardian lookup");
        let extra_logs = attachment_paths
            .find("builder.extend_extra_logs(extra_log_files);")
            .expect("extra log preservation");

        assert!(ordered_resolution < collect_before_builder);
        assert!(collect_before_builder < guardian_lookup);
        assert!(guardian_lookup < extra_logs);
        assert!(production_source.contains(".buffered(FEEDBACK_ROLLOUT_LOOKUP_CONCURRENCY)"));
        assert!(!production_source.contains(".buffer_unordered("));
    }

    #[test]
    fn feedback_upload_waits_for_attachment_aggregation_before_upload() {
        let source = include_str!("feedback_processor.rs");
        let upload = source
            .split("    async fn upload_feedback_response(")
            .nth(1)
            .expect("upload_feedback_response source");
        let attachment_aggregation = upload
            .find(".feedback_attachment_paths(")
            .expect("attachment aggregation");
        let network_upload = upload
            .find("snapshot.upload_feedback(")
            .expect("network upload");

        assert!(attachment_aggregation < network_upload);
    }

    #[test]
    fn feedback_attachment_path_builder_preserves_first_seen_path_order() {
        let thread_id = test_thread_id();
        let rollout_path = PathBuf::from("/tmp/thread.jsonl");
        let guardian_path = PathBuf::from("/tmp/guardian.jsonl");
        let extra_path = PathBuf::from("/tmp/extra.log");
        let mut builder = FeedbackAttachmentPathBuilder::default();

        builder.push_rollout(rollout_path.clone());
        builder.push_guardian_rollout(thread_id, guardian_path.clone());
        builder.extend_extra_logs(vec![
            rollout_path.clone(),
            extra_path.clone(),
            guardian_path.clone(),
        ]);

        let paths = builder.into_paths();

        assert_eq!(paths.len(), 3);
        assert_eq!(paths[0].path, rollout_path);
        assert_eq!(paths[0].attachment_filename_override, None);
        assert_eq!(paths[1].path, guardian_path);
        assert_eq!(
            paths[1].attachment_filename_override,
            Some(format!("auto-review-rollout-{thread_id}.jsonl"))
        );
        assert_eq!(paths[2].path, extra_path);
        assert_eq!(paths[2].attachment_filename_override, None);
    }

    #[test]
    fn feedback_attachment_path_builder_keeps_rollout_when_guardian_duplicates_path() {
        let thread_id = test_thread_id();
        let shared_path = PathBuf::from("/tmp/shared.jsonl");
        let mut builder = FeedbackAttachmentPathBuilder::default();

        builder.push_rollout(shared_path.clone());
        builder.push_guardian_rollout(thread_id, shared_path.clone());

        let paths = builder.into_paths();

        assert_eq!(paths.len(), 1);
        assert_eq!(paths[0].path, shared_path);
        assert_eq!(paths[0].attachment_filename_override, None);
    }

    fn test_thread_id() -> ThreadId {
        ThreadId::from_string("00000000-0000-4000-8000-000000000128").expect("valid thread id")
    }

    fn test_thread_id_at(index: usize) -> ThreadId {
        ThreadId::from_string(&format!("00000000-0000-4000-8000-{index:012}"))
            .expect("valid thread id")
    }

    async fn wait_for_count(counter: &AtomicUsize, expected: usize) {
        tokio::time::timeout(Duration::from_secs(1), async {
            while counter.load(Ordering::SeqCst) < expected {
                tokio::task::yield_now().await;
            }
        })
        .await
        .expect("counter should reach expected value");
    }
}
