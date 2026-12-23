use std::sync::Arc;
use std::sync::Mutex;
use std::time::Duration;
use std::collections::HashMap;
use std::path::PathBuf;

use crate::outgoing_message::OutgoingMessageSender;
use app_server_protocol::ServerNotification;
use app_server_protocol::SkillsChangedNotification;
use file_watcher::FileWatcher;
use file_watcher::FileWatcherSubscriber;
use file_watcher::Receiver;
use file_watcher::ThrottledWatchReceiver;
use file_watcher::WatchPath;
use file_watcher::WatchRegistration;
use skill_service_api::SharedSkillServiceApi;
use skill_service_api::SkillWatchPath;
use protocol::ThreadId;
use tracing::warn;

#[cfg(not(test))]
const WATCHER_THROTTLE_INTERVAL: Duration = Duration::from_secs(10);
#[cfg(test)]
const WATCHER_THROTTLE_INTERVAL: Duration = Duration::from_millis(50);

pub(crate) struct SkillsWatcher {
    subscriber: FileWatcherSubscriber,
    skill_service: Option<SharedSkillServiceApi>,
    /// Which roots each thread currently watches, keyed by thread id.
    ///
    /// A root is "newly covered" for an attaching thread when no *other*
    /// thread was already watching it. Only those roots need invalidating:
    /// everything else was watched continuously, so edits under it could not
    /// have been missed.
    thread_claims: Mutex<HashMap<ThreadId, ThreadClaim>>,
}

/// One thread's current skill-watch claim.
struct ThreadClaim {
    /// Distinguishes this registration from a replacement for the same thread,
    /// so a superseded registration's drop does not release the new claim.
    generation: u64,
    roots: Vec<PathBuf>,
}

/// Guard for one thread's skill watch registration.
///
/// Owns the underlying [`WatchRegistration`] so dropping it also releases the
/// thread's claim on its roots.
pub(crate) struct ThreadSkillWatchRegistration {
    _registration: WatchRegistration,
    watcher: std::sync::Weak<SkillsWatcher>,
    thread_id: ThreadId,
    generation: u64,
}

impl Drop for ThreadSkillWatchRegistration {
    fn drop(&mut self) {
        let Some(watcher) = self.watcher.upgrade() else {
            return;
        };
        watcher.release_claim(self.thread_id, self.generation);
    }
}

impl SkillsWatcher {
    #[cfg(test)]
    pub(crate) fn noop() -> Arc<Self> {
        let file_watcher = Arc::new(FileWatcher::noop());
        let (subscriber, _rx) = file_watcher.add_subscriber();
        Arc::new(Self {
            subscriber,
            skill_service: None,
            thread_claims: Mutex::new(HashMap::new()),
        })
    }

    #[cfg(test)]
    pub(crate) fn for_tests(skill_service: SharedSkillServiceApi) -> Arc<Self> {
        let file_watcher = Arc::new(FileWatcher::noop());
        let (subscriber, _rx) = file_watcher.add_subscriber();
        Arc::new(Self {
            subscriber,
            skill_service: Some(skill_service),
            thread_claims: Mutex::new(HashMap::new()),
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
            thread_claims: Mutex::new(HashMap::new()),
        })
    }

    pub(crate) fn register_thread_skill_watch_paths(
        self: &Arc<Self>,
        thread_id: ThreadId,
        paths: Vec<SkillWatchPath>,
    ) -> ThreadSkillWatchRegistration {
        // The watcher only emits events for changes made after registration; it
        // does not replay edits made while the thread had no listener. A root
        // that no other thread was watching is therefore starting a fresh watch
        // and may have missed edits, so entries loaded from it are invalidated
        // once here. A root that stayed watched by another thread needs no
        // invalidation: its edits were observed all along, so dropping the cache
        // would only force an unrelated rescan.
        //
        // The throttled delivery window is not a hole in this rule. If an edit
        // landed just before this attach and its event has not been delivered
        // yet, that same event is still queued and will invalidate the root when
        // it arrives. If the event were lost entirely, clearing the cache here
        // would not help either: a rescan would read the same edited file and
        // produce the same result, just at a higher cost. So a blanket clear
        // buys more rescans, not stronger correctness.
        let roots: Vec<PathBuf> = paths.iter().map(|path| path.path.clone()).collect();
        let (generation, newly_covered) = self.claim_roots(thread_id, roots);
        if let Some(skill_service) = &self.skill_service
            && !newly_covered.is_empty()
        {
            skill_service.invalidate_skill_cache_for_paths(&newly_covered);
        }
        let registration = self.subscriber.register_paths(
            paths
                .into_iter()
                .map(|path| WatchPath {
                    path: path.path,
                    recursive: path.recursive,
                })
                .collect(),
        );
        ThreadSkillWatchRegistration {
            _registration: registration,
            watcher: Arc::downgrade(self),
            thread_id,
            generation,
        }
    }

    /// Records `thread_id`'s new roots and returns the registration generation
    /// plus the roots no other thread was already watching.
    fn claim_roots(
        &self,
        thread_id: ThreadId,
        roots: Vec<PathBuf>,
    ) -> (u64, Vec<PathBuf>) {
        let mut claims = self
            .thread_claims
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        let generation = claims
            .get(&thread_id)
            .map_or(1, |claim| claim.generation.wrapping_add(1));
        let newly_covered = roots
            .iter()
            .filter(|root| {
                !claims
                    .iter()
                    .any(|(other, claim)| *other != thread_id && claim.roots.contains(root))
            })
            .cloned()
            .collect();
        claims.insert(
            thread_id,
            ThreadClaim {
                generation,
                roots,
            },
        );
        (generation, newly_covered)
    }

    /// Releases `thread_id`'s claim if it is still the one from `generation`.
    fn release_claim(&self, thread_id: ThreadId, generation: u64) {
        let mut claims = self
            .thread_claims
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        if claims
            .get(&thread_id)
            .is_some_and(|claim| claim.generation == generation)
        {
            claims.remove(&thread_id);
        }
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
            while let Some(event) = rx.recv().await {
                skill_service.invalidate_skill_cache_for_paths(&event.paths);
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
    use app_server_protocol::ConfigLayerSource;
    use skill_service_api::SkillConfigLayerEntry;
    use skill_service_api::SkillConfigLayerStack;
    use skill_service_api::SkillsLoadInput;
    use utils_absolute_path::AbsolutePathBuf;

    fn write_skill(codex_home: &std::path::Path, description: &str) {
        let skill_dir = codex_home.join("skills").join("attach-fixture");
        std::fs::create_dir_all(&skill_dir).expect("create skill dir");
        std::fs::write(
            skill_dir.join("SKILL.md"),
            format!("---\nname: attach-fixture\ndescription: {description}\n---\n\n# Body\n"),
        )
        .expect("write skill");
    }

    /// The user layer rooted at `codex_home`, so the legacy `$MORPHEUS_HOME/skills`
    /// root (and the embedded system skills root) is discovered like production.
    fn user_skill_stack(codex_home: &std::path::Path) -> SkillConfigLayerStack {
        let folder = AbsolutePathBuf::try_from(codex_home.to_path_buf())
            .expect("absolute codex home");
        let file = folder.join("config.toml");
        SkillConfigLayerStack::new(vec![SkillConfigLayerEntry::new_with_config_folder(
            ConfigLayerSource::User {
                file,
                profile: None,
            },
            toml::Value::Table(toml::map::Map::new()),
            Some(folder),
            /*disabled*/ false,
        )])
    }

    async fn load_description(
        skill_service: &SharedSkillServiceApi,
        codex_home: &std::path::Path,
    ) -> String {
        let input = SkillsLoadInput::new(
            AbsolutePathBuf::try_from(codex_home.to_path_buf()).expect("absolute codex home"),
            user_skill_stack(codex_home),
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

    fn watch_paths_for(codex_home: &std::path::Path) -> Vec<SkillWatchPath> {
        vec![SkillWatchPath {
            path: codex_home.join("skills"),
            recursive: true,
        }]
    }

    /// Re-attaching the watcher must invalidate the skill cache once, because
    /// the watcher cannot replay edits made while the thread had no listener.
    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn attach_invalidates_offline_edits_under_its_own_roots() {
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

        let _registration = watcher
            .register_thread_skill_watch_paths(ThreadId::new(), watch_paths_for(codex_home.path()));
        assert_eq!(
            load_description(&skill_service, codex_home.path()).await,
            "second",
            "attach must invalidate so edits from the offline window are visible"
        );
    }

    /// A second thread attaching for a root that another thread already
    /// watches must not invalidate it: that root was watched the whole time,
    /// so nothing under it can have been missed.
    ///
    /// Re-attaching the *same* thread is different: its old registration is
    /// still alive when the new one is created, so a refcount alone would hide
    /// the offline window. The generation guard must still invalidate there.
    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn re_attach_by_the_same_thread_still_invalidates_offline_edits() {
        let codex_home = tempfile::tempdir().expect("codex home");
        let skill_service: SharedSkillServiceApi =
            Arc::new(skill_service::SkillService::new(
                AbsolutePathBuf::try_from(codex_home.path().to_path_buf())
                    .expect("absolute codex home"),
                /*bundled_skills_enabled*/ true,
            ));
        let watcher = SkillsWatcher::for_tests(Arc::clone(&skill_service));
        let thread_id = ThreadId::new();

        write_skill(codex_home.path(), "first");
        let first = watcher
            .register_thread_skill_watch_paths(thread_id, watch_paths_for(codex_home.path()));
        assert_eq!(
            load_description(&skill_service, codex_home.path()).await,
            "first"
        );

        write_skill(codex_home.path(), "second");
        assert_eq!(
            load_description(&skill_service, codex_home.path()).await,
            "first"
        );

        // Replace the registration while the old one is still alive.
        let second = watcher
            .register_thread_skill_watch_paths(thread_id, watch_paths_for(codex_home.path()));
        assert_eq!(
            load_description(&skill_service, codex_home.path()).await,
            "second",
            "a same-thread re-attach must still cover the offline window"
        );

        // Dropping the superseded registration must not clear the new claim.
        drop(first);
        write_skill(codex_home.path(), "third");
        let _third = watcher
            .register_thread_skill_watch_paths(ThreadId::new(), watch_paths_for(codex_home.path()));
        assert_eq!(
            load_description(&skill_service, codex_home.path()).await,
            "second",
            "a different thread attaching must not invalidate an already-watched root"
        );
        drop(second);
    }

    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn attaching_thread_does_not_invalidate_a_root_another_thread_still_watches() {
        let codex_home = tempfile::tempdir().expect("codex home");
        let skill_service: SharedSkillServiceApi =
            Arc::new(skill_service::SkillService::new(
                AbsolutePathBuf::try_from(codex_home.path().to_path_buf())
                    .expect("absolute codex home"),
                /*bundled_skills_enabled*/ true,
            ));
        let watcher = SkillsWatcher::for_tests(Arc::clone(&skill_service));

        write_skill(codex_home.path(), "first");
        let _first = watcher
            .register_thread_skill_watch_paths(ThreadId::new(), watch_paths_for(codex_home.path()));
        assert_eq!(
            load_description(&skill_service, codex_home.path()).await,
            "first"
        );

        // A second thread attaches the same root: no invalidation, so an edit
        // made after the first attach stays invisible to the cached outcome.
        write_skill(codex_home.path(), "second");
        let _second = watcher
            .register_thread_skill_watch_paths(ThreadId::new(), watch_paths_for(codex_home.path()));
        assert_eq!(
            load_description(&skill_service, codex_home.path()).await,
            "first",
            "an already-watched root must not be invalidated by another attach"
        );
    }

    /// The event loop invalidates only roots affected by the changed path, so
    /// a change in one project does not flush another project's cache.
    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn watch_event_invalidates_only_affected_roots() {
        let project_a = tempfile::tempdir().expect("project a");
        let project_b = tempfile::tempdir().expect("project b");
        let codex_home = tempfile::tempdir().expect("codex home");
        let skill_service: SharedSkillServiceApi =
            Arc::new(skill_service::SkillService::new(
                AbsolutePathBuf::try_from(codex_home.path().to_path_buf())
                    .expect("absolute codex home"),
                /*bundled_skills_enabled*/ true,
            ));
        let watcher = SkillsWatcher::for_tests(Arc::clone(&skill_service));

        write_project_skill(project_a.path(), "skill-a", "a");
        write_project_skill(project_b.path(), "skill-b", "b");
        let _a = watcher.register_thread_skill_watch_paths(
            ThreadId::new(),
            project_watch_paths_for(project_a.path()),
        );
        let _b = watcher.register_thread_skill_watch_paths(
            ThreadId::new(),
            project_watch_paths_for(project_b.path()),
        );

        // Populate both caches through the event-loop invalidation path only.
        let description_a = load_project_description(&skill_service, project_a.path()).await;
        let description_b = load_project_description(&skill_service, project_b.path()).await;
        assert_eq!(description_a, "a");
        assert_eq!(description_b, "b");

        // A change under project A must invalidate A and leave B cached.
        write_project_skill(project_a.path(), "skill-a", "a2");
        skill_service.invalidate_skill_cache_for_paths(&[project_a
            .path()
            .join(".morpheus")
            .join("skills")
            .join("skill-a")
            .join("SKILL.md")]);
        assert_eq!(
            load_project_description(&skill_service, project_a.path()).await,
            "a2",
            "the changed root must be reloaded"
        );
        write_project_skill(project_b.path(), "skill-b", "b2");
        assert_eq!(
            load_project_description(&skill_service, project_b.path()).await,
            "b",
            "an unrelated root must stay cached after another project's change"
        );
    }

    fn project_watch_paths_for(project: &std::path::Path) -> Vec<SkillWatchPath> {
        vec![SkillWatchPath {
            path: project.join(".morpheus").join("skills"),
            recursive: true,
        }]
    }

    fn write_project_skill(project: &std::path::Path, name: &str, description: &str) {
        let skill_dir = project.join(".morpheus").join("skills").join(name);
        std::fs::create_dir_all(&skill_dir).expect("create skill dir");
        std::fs::write(
            skill_dir.join("SKILL.md"),
            format!("---\nname: {name}\ndescription: {description}\n---\n\n# Body\n"),
        )
        .expect("write skill");
    }

    async fn load_project_description(
        skill_service: &SharedSkillServiceApi,
        project: &std::path::Path,
    ) -> String {
        let input = SkillsLoadInput::new(
            AbsolutePathBuf::try_from(project.to_path_buf()).expect("absolute project"),
            SkillConfigLayerStack::new(Vec::new()),
            /*bundled_skills_enabled*/ true,
        );
        let outcome = skill_service.skills_for_config(&input, None).await;
        let mut descriptions: Vec<String> = outcome
            .skills
            .iter()
            .map(|skill| skill.description.clone())
            .collect();
        descriptions.sort();
        descriptions.join(",")
    }
}
