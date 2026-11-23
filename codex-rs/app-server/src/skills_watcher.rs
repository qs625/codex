use std::sync::Arc;
use std::time::Duration;

use crate::outgoing_message::OutgoingMessageSender;
use app_server_protocol::ServerNotification;
use app_server_protocol::SkillsChangedNotification;
use codex_file_watcher::FileWatcher;
use codex_file_watcher::FileWatcherSubscriber;
use codex_file_watcher::Receiver;
use codex_file_watcher::ThrottledWatchReceiver;
use codex_file_watcher::WatchPath;
use codex_file_watcher::WatchRegistration;
use skill_service_api::SharedSkillServiceApi;
use skill_service_api::SkillWatchPath;
use tracing::warn;

#[cfg(not(test))]
const WATCHER_THROTTLE_INTERVAL: Duration = Duration::from_secs(10);
#[cfg(test)]
const WATCHER_THROTTLE_INTERVAL: Duration = Duration::from_millis(50);

pub(crate) struct SkillsWatcher {
    subscriber: FileWatcherSubscriber,
    skill_service: Option<SharedSkillServiceApi>,
}

impl SkillsWatcher {
    #[cfg(test)]
    pub(crate) fn noop() -> Arc<Self> {
        let file_watcher = Arc::new(FileWatcher::noop());
        let (subscriber, _rx) = file_watcher.add_subscriber();
        Arc::new(Self {
            subscriber,
            skill_service: None,
        })
    }

    #[cfg(test)]
    pub(crate) fn for_tests(skill_service: SharedSkillServiceApi) -> Arc<Self> {
        let file_watcher = Arc::new(FileWatcher::noop());
        let (subscriber, _rx) = file_watcher.add_subscriber();
        Arc::new(Self {
            subscriber,
            skill_service: Some(skill_service),
        })
    }

    pub(crate) fn new(
        skill_service: SharedSkillServiceApi,
        outgoing: Arc<OutgoingMessageSender>,
    ) -> Arc<Self> {
        let file_watcher = match FileWatcher::new() {
            Ok(file_watcher) => Arc::new(file_watcher),
            Err(err) => {
                warn!("failed to initialize skills file watcher: {err}");
                Arc::new(FileWatcher::noop())
            }
        };
        let (subscriber, rx) = file_watcher.add_subscriber();
        Self::spawn_event_loop(rx, Arc::clone(&skill_service), outgoing);
        Arc::new(Self {
            subscriber,
            skill_service: Some(skill_service),
        })
    }

    pub(crate) fn register_thread_skill_watch_paths(
        &self,
        paths: Vec<SkillWatchPath>,
    ) -> WatchRegistration {
        // The watcher only emits events for changes made after registration; it
        // does not replay edits made while the thread had no listener. Clear
        // once on attach to cover that offline window; edits after attach are
        // picked up by the event loop's `clear_cache`.
        //
        // Clear before registering so an edit racing between the two is still
        // caught by the freshly registered watch.
        if let Some(skill_service) = &self.skill_service {
            skill_service.clear_cache();
        }
        self.subscriber.register_paths(
            paths
                .into_iter()
                .map(|path| WatchPath {
                    path: path.path,
                    recursive: path.recursive,
                })
                .collect(),
        )
    }

    fn spawn_event_loop(
        rx: Receiver,
        skill_service: SharedSkillServiceApi,
        outgoing: Arc<OutgoingMessageSender>,
    ) {
        let mut rx = ThrottledWatchReceiver::new(rx, WATCHER_THROTTLE_INTERVAL);
        let Ok(handle) = tokio::runtime::Handle::try_current() else {
            warn!("skills watcher listener skipped: no Tokio runtime available");
            return;
        };
        handle.spawn(async move {
            while rx.recv().await.is_some() {
                skill_service.clear_cache();
                outgoing
                    .send_server_notification(ServerNotification::SkillsChanged(
                        SkillsChangedNotification {},
                    ))
                    .await;
            }
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use codex_utils_absolute_path::AbsolutePathBuf;
    use plugin_service_api::PluginSkillRoot;
    use skill_service_api::SkillConfigLayerStack;
    use skill_service_api::SkillsLoadInput;

    fn write_skill(codex_home: &std::path::Path, description: &str) {
        let skill_dir = codex_home.join("skills").join("attach-fixture");
        std::fs::create_dir_all(&skill_dir).expect("create skill dir");
        std::fs::write(
            skill_dir.join("SKILL.md"),
            format!("---\nname: attach-fixture\ndescription: {description}\n---\n\n# Body\n"),
        )
        .expect("write skill");
    }

    async fn load_description(
        skill_service: &SharedSkillServiceApi,
        codex_home: &std::path::Path,
    ) -> String {
        let input = SkillsLoadInput::new(
            AbsolutePathBuf::try_from(codex_home.to_path_buf()).expect("absolute codex home"),
            vec![PluginSkillRoot {
                path: AbsolutePathBuf::try_from(codex_home.join("skills"))
                    .expect("absolute skills root"),
                plugin_id: "attach-fixture@test".to_string(),
            }],
            SkillConfigLayerStack::new(Vec::new()),
            /*bundled_skills_enabled*/ true,
        );
        let outcome = skill_service.skills_for_config(&input, None).await;
        outcome
            .skills
            .iter()
            .find(|skill| skill.name == "attach-fixture")
            .map(|skill| skill.description.clone())
            .expect("attach-fixture must be discovered")
    }

    /// Re-attaching the watcher must invalidate the skill cache once, because
    /// the watcher cannot replay edits made while the thread had no listener.
    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn attach_clears_skill_cache_before_registering_watch_paths() {
        let codex_home = tempfile::tempdir().expect("codex home");
        let skill_service: SharedSkillServiceApi =
            Arc::new(skill_service::SkillService::new(
                AbsolutePathBuf::try_from(codex_home.path().to_path_buf())
                    .expect("absolute codex home"),
                /*bundled_skills_enabled*/ true,
            ));
        let watcher = SkillsWatcher::for_tests(Arc::clone(&skill_service));

        write_skill(codex_home.path(), "first");
        assert_eq!(
            load_description(&skill_service, codex_home.path()).await,
            "first"
        );

        // Edit while "offline": the cached outcome keeps the old description
        // until an invalidation happens.
        write_skill(codex_home.path(), "second");
        assert_eq!(
            load_description(&skill_service, codex_home.path()).await,
            "first"
        );

        let _registration = watcher.register_thread_skill_watch_paths(Vec::new());
        assert_eq!(
            load_description(&skill_service, codex_home.path()).await,
            "second",
            "attach must invalidate so edits from the offline window are visible"
        );
    }
}
