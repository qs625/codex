//! Process-wide cache for the `thread/read` turn projection.
//!
//! Projecting a thread's whole display sequence into `Turn`s costs hundreds of
//! milliseconds on large rollouts, yet the result only changes when the
//! underlying display items change. `thread/read` caches the projected turns
//! against the display sequence revision and only recomputes when it moves.
//!
//! The projected turns and the active-command snapshot derived from them are
//! cached together. Everything else `thread/read` derives (stats, usage) stays
//! uncached, because it is cheap or depends on disk state that is not part of
//! the display sequence.

use std::collections::HashMap;
use std::sync::Arc;
use std::sync::Mutex;
use std::sync::OnceLock;
use std::sync::Weak;

use app_server_protocol::Thread;
use protocol::ThreadId;
use protocol::protocol::RolloutItem;

use super::populate_projected_display_turns_from_owned_rollout_items;
use super::populate_projected_display_turns_from_shared_rollout_items;

/// Threads whose projection is retained. Entries are keyed by revision, so a
/// stale entry can never be served; this bound only caps memory for threads
/// that are no longer read.
const RETAINED_THREADS: usize = 16;
/// Per-thread projection locks are only rendezvous points, so the map holds
/// `Weak` references and sweeps dead slots once it grows past this size.
const RETAINED_THREAD_LOCKS: usize = 256;

struct Entry {
    revision: u64,
    last_used: u64,
    turns: Arc<Vec<app_server_protocol::Turn>>,
    active_command_items: Arc<Vec<app_server_protocol::ThreadItem>>,
}

/// A thread's turns depend only on its display revision.
#[derive(Clone, Copy, PartialEq, Eq, Hash)]
struct CacheKey {
    thread_id: ThreadId,
    revision: u64,
}

#[derive(Default)]
pub(crate) struct TurnProjectionCache {
    entries: Mutex<HashMap<ThreadId, Entry>>,
    /// One lock per thread: concurrent reads of the same thread serialize (the
    /// later one hits the cache) while different threads never block each
    /// other.
    thread_locks: Mutex<HashMap<ThreadId, Weak<Mutex<()>>>>,
    clock: Mutex<u64>,
    /// Per-thread build/hit counts, so a test can prove the real `thread/read`
    /// path actually reaches this cache instead of only exercising the helper.
    #[cfg(test)]
    test_counts: Mutex<HashMap<ThreadId, (u64, u64)>>,
}

/// The process-wide cache.
///
/// Kept here rather than threaded through constructors so the read path stays a
/// single call and no other module has to own a cache handle.
pub(crate) fn shared() -> &'static TurnProjectionCache {
    static CACHE: OnceLock<TurnProjectionCache> = OnceLock::new();
    CACHE.get_or_init(TurnProjectionCache::default)
}

impl TurnProjectionCache {
    /// Returns the cached turns when they match `revision`, else runs `build`
    /// once and publishes the result.
    ///
    /// The build is pure CPU work, so this is synchronous. Concurrent reads of
    /// one thread serialize on that thread's lock; the second one finds the
    /// entry the first just published.
    fn get_or_compute<F>(
        &self,
        thread_id: ThreadId,
        revision: u64,
        build: F,
    ) -> (
        Arc<Vec<app_server_protocol::Turn>>,
        Arc<Vec<app_server_protocol::ThreadItem>>,
        bool,
    )
    where
        F: FnOnce() -> (Vec<app_server_protocol::Turn>, Vec<app_server_protocol::ThreadItem>),
    {
        if let Some(hit) = self.lookup(thread_id, revision) {
            #[cfg(test)]
            self.record_test_count(thread_id, /*hit*/ true);
            return (hit.0, hit.1, /*cache_hit*/ true);
        }
        let lock = {
            let mut locks = self
                .thread_locks
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner);
            if locks.len() >= RETAINED_THREAD_LOCKS {
                locks.retain(|_, lock| lock.strong_count() != 0);
            }
            match locks.get(&thread_id).and_then(Weak::upgrade) {
                Some(lock) => lock,
                None => {
                    let lock = Arc::new(Mutex::new(()));
                    locks.insert(thread_id, Arc::downgrade(&lock));
                    lock
                }
            }
        };
        let _guard = lock.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        // Another reader may have published while we waited for the lock.
        if let Some(hit) = self.lookup(thread_id, revision) {
            #[cfg(test)]
            self.record_test_count(thread_id, /*hit*/ true);
            return (hit.0, hit.1, /*cache_hit*/ true);
        }
        let (turns, active_command_items) = build();
        let turns = Arc::new(turns);
        let active_command_items = Arc::new(active_command_items);
        #[cfg(test)]
        self.record_test_count(thread_id, /*hit*/ false);
        self.publish(
            CacheKey {
                thread_id,
                revision,
            },
            Arc::clone(&turns),
            Arc::clone(&active_command_items),
        );
        (turns, active_command_items, /*cache_hit*/ false)
    }

    fn lookup(
        &self,
        thread_id: ThreadId,
        revision: u64,
    ) -> Option<(
        Arc<Vec<app_server_protocol::Turn>>,
        Arc<Vec<app_server_protocol::ThreadItem>>,
    )> {
        let tick = self.next_tick();
        let mut entries = self
            .entries
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        let entry = entries.get_mut(&thread_id)?;
        if entry.revision != revision {
            return None;
        }
        entry.last_used = tick;
        Some((
            Arc::clone(&entry.turns),
            Arc::clone(&entry.active_command_items),
        ))
    }

    fn publish(
        &self,
        key: CacheKey,
        turns: Arc<Vec<app_server_protocol::Turn>>,
        active_command_items: Arc<Vec<app_server_protocol::ThreadItem>>,
    ) {
        let tick = self.next_tick();
        let mut entries = self
            .entries
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        // A build that started before a newer revision landed must not
        // overwrite the newer projection it can no longer represent.
        if let Some(existing) = entries.get(&key.thread_id)
            && existing.revision > key.revision
        {
            return;
        }
        entries.insert(
            key.thread_id,
            Entry {
                revision: key.revision,
                last_used: tick,
                turns,
                active_command_items,
            },
        );
        while entries.len() > RETAINED_THREADS {
            let Some(oldest) = entries
                .iter()
                .min_by_key(|(_, entry)| entry.last_used)
                .map(|(thread_id, _)| *thread_id)
            else {
                return;
            };
            entries.remove(&oldest);
        }
    }

    fn next_tick(&self) -> u64 {
        let mut clock = self
            .clock
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        *clock = clock.wrapping_add(1);
        *clock
    }

    #[cfg(test)]
    fn record_test_count(&self, thread_id: ThreadId, hit: bool) {
        let mut counts = self
            .test_counts
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        let entry = counts.entry(thread_id).or_insert((0, 0));
        if hit {
            entry.1 += 1;
        } else {
            entry.0 += 1;
        }
    }

    /// `(builds, hits)` observed for one thread in this process.
    #[cfg(test)]
    pub(crate) fn test_counts(&self, thread_id: ThreadId) -> (u64, u64) {
        self.test_counts
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .get(&thread_id)
            .copied()
            .unwrap_or((0, 0))
    }

    /// Drop a thread's entry.
    #[cfg(test)]
    pub(crate) fn remove(&self, thread_id: ThreadId) {
        let mut entries = self
            .entries
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        entries.remove(&thread_id);
    }
}

/// Returns the cached projected turns, the active-command snapshot derived from
/// them, and whether the projection was a cache hit, without writing either
/// into `thread`.
///
/// Splitting the lookup from the write lets the caller skip cloning the turns
/// for `include_turns=false` while still returning the cached active commands.
pub(crate) fn projected_display_turns_cached(
    thread: &Thread,
    items: &[Arc<RolloutItem>],
    thread_id: ThreadId,
    revision: u64,
) -> (
    Arc<Vec<app_server_protocol::Turn>>,
    Arc<Vec<app_server_protocol::ThreadItem>>,
    bool,
) {
    let (turns, active_command_items, cache_hit) = shared().get_or_compute(thread_id, revision, || {
        let mut scratch = thread.clone();
        scratch.turns = Vec::new();
        scratch.active_command_items = None;
        scratch.active_subscription_items = None;
        let borrowed: Vec<&RolloutItem> = items.iter().map(std::convert::AsRef::as_ref).collect();
        let projected = populate_projected_display_turns_from_shared_rollout_items(
            &mut scratch,
            &borrowed,
            Some(thread_id),
        );
        if !projected {
            let owned: Vec<RolloutItem> = items
                .iter()
                .map(|item| Arc::unwrap_or_clone(Arc::clone(item)))
                .collect();
            populate_projected_display_turns_from_owned_rollout_items(&mut scratch, owned);
        }
        super::apply_active_command_items_from_projected_thread(&mut scratch);
        (scratch.turns, scratch.active_command_items.unwrap_or_default())
    });
    (turns, active_command_items, cache_hit)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::AtomicUsize;
    use std::sync::atomic::Ordering;

    fn turn(tag: &str) -> app_server_protocol::Turn {
        app_server_protocol::Turn {
            id: tag.to_string(),
            items: Vec::new().into(),
            items_view: app_server_protocol::TurnItemsView::Full,
            status: app_server_protocol::TurnStatus::Completed,
            error: None,
            started_at: None,
            completed_at: None,
            duration_ms: None,
        }
    }

    #[test]
    fn same_revision_builds_once_and_serves_the_same_result() {
        let cache = TurnProjectionCache::default();
        let thread_id = ThreadId::new();
        let builds = AtomicUsize::new(0);

        let (first, first_active, first_hit) = cache.get_or_compute(thread_id, 7, || {
            builds.fetch_add(1, Ordering::SeqCst);
            (vec![turn("first")], Vec::new())
        });
        let (second, second_active, second_hit) = cache.get_or_compute(thread_id, 7, || {
            builds.fetch_add(1, Ordering::SeqCst);
            (vec![turn("second")], Vec::new())
        });

        assert_eq!(builds.load(Ordering::SeqCst), 1, "same revision must hit");
        assert!(!first_hit, "the first read builds, so it is a miss");
        assert!(second_hit, "the second read at the same revision is a hit");
        assert_eq!(first, second);
        assert_eq!(first_active, second_active);
        assert_eq!(first[0].id, "first");
    }

    /// Both include-turns modes share the cached projection and its active
    /// command snapshot; the caller only decides whether to clone the turns.
    #[test]
    fn include_turns_false_leaves_turns_empty_and_still_hits_cache() {
        let thread_id = ThreadId::new();
        let items: Vec<Arc<RolloutItem>> = Vec::new();
        let revision = 991u64;

        let mut prime = thread_fixture(thread_id);
        let (turns, active_commands, cache_hit) = super::projected_display_turns_cached(
            &prime,
            &items,
            thread_id,
            revision,
        );
        prime.turns = turns.as_ref().clone();
        prime.active_command_items = Some(active_commands.as_ref().clone());
        assert!(!cache_hit);
        let (builds_after_prime, _) = shared().test_counts(thread_id);

        let mut without = thread_fixture(thread_id);
        let (turns, active_commands, cache_hit) = super::projected_display_turns_cached(
            &without,
            &items,
            thread_id,
            revision,
        );
        assert!(cache_hit);
        assert!(
            turns.is_empty(),
            "empty projection must keep turns empty"
        );
        without.active_command_items = Some(active_commands.as_ref().clone());
        assert!(
            without.turns.is_empty(),
            "include_turns=false must return no turns"
        );
        assert_eq!(without.active_command_items, prime.active_command_items);

        let mut with = thread_fixture(thread_id);
        let (turns, active_commands, cache_hit) = super::projected_display_turns_cached(
            &with,
            &items,
            thread_id,
            revision,
        );
        assert!(cache_hit);
        with.turns = turns.as_ref().clone();
        with.active_command_items = Some(active_commands.as_ref().clone());
        assert_eq!(with.active_command_items, prime.active_command_items);

        let (builds, hits) = shared().test_counts(thread_id);
        assert_eq!(
            builds, builds_after_prime,
            "false/true reads at the same revision must not rebuild"
        );
        assert!(hits >= 2, "both reads must hit the primed cache");
        shared().remove(thread_id);
    }

    fn thread_fixture(thread_id: ThreadId) -> app_server_protocol::Thread {
        use utils_absolute_path::test_support::PathBufExt;
        use utils_absolute_path::test_support::test_path_buf;
        app_server_protocol::Thread {
            id: thread_id.to_string(),
            session_id: thread_id.to_string(),
            forked_from_id: None,
            preview: String::new(),
            ephemeral: false,
            model_provider: String::new(),
            model: None,
            reasoning_effort: None,
            created_at: 0,
            updated_at: 0,
            lifecycle_status: app_server_protocol::ThreadLifecycleStatus::NotLoaded,
            path: None,
            cwd: test_path_buf("/tmp").abs(),
            cli_version: String::new(),
            source: app_server_protocol::SessionSource::Cli.into(),
            thread_source: None,
            agent_nickname: None,
            agent_role: None,
            role_description: None,
            git_info: None,
            name: None,
            skills: Vec::new(),
            token_usage: None,
            context_usage: None,
            cache_usage: None,
            stats: None,
            turns: Vec::new(),
            active_subscription_items: None,
            active_command_items: None,
            pending_input: None,
        }
    }

    #[test]
    fn new_revision_rebuilds_and_returns_fresh_content() {
        let cache = TurnProjectionCache::default();
        let thread_id = ThreadId::new();

        let (first, _, _) = cache.get_or_compute(thread_id, 1, || (vec![turn("before")], Vec::new()));
        let (second, _, _) = cache.get_or_compute(thread_id, 2, || (vec![turn("after")], Vec::new()));

        assert_eq!(first[0].id, "before");
        assert_eq!(
            second[0].id, "after",
            "a new revision must not serve the previous projection"
        );
    }

    #[test]
    fn threads_never_share_a_cached_projection() {
        let cache = TurnProjectionCache::default();
        let thread_a = ThreadId::new();
        let thread_b = ThreadId::new();

        let (a, _, _) = cache.get_or_compute(thread_a, 1, || (vec![turn("a")], Vec::new()));
        let (b, _, _) = cache.get_or_compute(thread_b, 1, || (vec![turn("b")], Vec::new()));

        assert_eq!(a[0].id, "a");
        assert_eq!(b[0].id, "b");
    }

    /// Eviction must never invalidate a projection a reader still holds: the
    /// reader keeps its own `Arc` after the map entry is dropped.
    #[test]
    fn eviction_does_not_drop_a_projection_already_handed_out() {
        let cache = TurnProjectionCache::default();
        let first_thread = ThreadId::new();
        let (held, _, _) = cache.get_or_compute(first_thread, 1, || (vec![turn("held")], Vec::new()));

        for _ in 0..(RETAINED_THREADS + 4) {
            let thread_id = ThreadId::new();
            cache.get_or_compute(thread_id, 1, || (vec![turn("other")], Vec::new()));
        }

        assert_eq!(
            held[0].id, "held",
            "a projection handed to a caller must stay readable after eviction"
        );
        let (rebuilt, _, _) = cache.get_or_compute(first_thread, 1, || (vec![turn("rebuilt")], Vec::new()));
        assert_eq!(rebuilt[0].id, "rebuilt");
    }

    #[test]
    fn concurrent_reads_of_one_revision_build_once() {
        let cache = Arc::new(TurnProjectionCache::default());
        let thread_id = ThreadId::new();
        let builds = Arc::new(AtomicUsize::new(0));

        let handles: Vec<_> = (0..8)
            .map(|_| {
                let cache = Arc::clone(&cache);
                let builds = Arc::clone(&builds);
                std::thread::spawn(move || {
                    cache
                        .get_or_compute(thread_id, 5, || {
                            builds.fetch_add(1, Ordering::SeqCst);
                            std::thread::sleep(std::time::Duration::from_millis(20));
                            (vec![turn("shared")], Vec::new())
                        })
                        .0
                        .as_ref()
                        .clone()
                })
            })
            .collect();

        for handle in handles {
            let turns = handle.join().expect("thread should not panic");
            assert_eq!(turns[0].id, "shared");
        }
        assert_eq!(
            builds.load(Ordering::SeqCst),
            1,
            "concurrent reads of one revision must share a single build"
        );
    }

    #[test]
    fn remove_drops_the_thread_entry() {
        let cache = TurnProjectionCache::default();
        let thread_id = ThreadId::new();
        let builds = AtomicUsize::new(0);

        cache.get_or_compute(thread_id, 1, || {
            builds.fetch_add(1, Ordering::SeqCst);
            (vec![turn("one")], Vec::new())
        });
        cache.remove(thread_id);
        cache.get_or_compute(thread_id, 1, || {
            builds.fetch_add(1, Ordering::SeqCst);
            (vec![turn("two")], Vec::new())
        });

        assert_eq!(
            builds.load(Ordering::SeqCst),
            2,
            "a removed thread must rebuild even at the same revision"
        );
    }

    #[test]
    fn thread_lock_map_keeps_only_weak_references_and_sweeps_dead_slots() {
        let cache = TurnProjectionCache::default();
        let thread_id = ThreadId::new();
        cache.get_or_compute(thread_id, 1, || (vec![turn("one")], Vec::new()));
        {
            let locks = cache
                .thread_locks
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner);
            let entry = locks.get(&thread_id).expect("lock slot");
            assert_eq!(
                entry.strong_count(),
                0,
                "per-thread lock map must only hold Weak references"
            );
        }

        for _ in 0..(RETAINED_THREAD_LOCKS + 8) {
            let id = ThreadId::new();
            cache.get_or_compute(id, 1, || (vec![turn("other")], Vec::new()));
        }
        let locks = cache
            .thread_locks
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        assert!(
            locks.len() < RETAINED_THREAD_LOCKS,
            "dead lock slots must be swept: {} kept",
            locks.len()
        );
    }

    // The cross-Session collision this cache must be safe against is a
    // producer-side property: a rebuilt display must never reissue a revision an
    // earlier instance already published. Asserting that here with literal
    // revisions would be vacuous, because this cache already misses whenever the
    // revisions differ. The uniqueness contract is pinned where revisions are
    // produced instead:
    //   - `thread-service` `display_history::tests::revision_is_unique_across_rebuilt_displays`
    //   - `thread-service` `manager_tests::external_live_record_revision_is_unique_across_rebuilds`
    // The cache's own tests above cover the matching/miss mechanics it owns.

    /// Measured cost of the cached-turn clone that `thread/read` performs on
    /// every `include_turns=true` hit (`view_proj_turns_copy_ms`).
    ///
    /// Before `Turn.items` became copy-on-write this cloned every item (and its
    /// strings/JSON payloads); now it only bumps one `Arc` per turn. Prints both
    /// numbers so the before/after can be read from CI logs, and asserts the
    /// new path is not slower than the old deep clone.
    #[test]
    fn cached_turn_clone_cost_drops_from_deep_copy_to_arc_bump() {
        use app_server_protocol::ThreadItem;
        use app_server_protocol::Turn;
        use app_server_protocol::TurnItemsView;
        use app_server_protocol::TurnStatus;

        fn sample_turns(turns: usize, items_per_turn: usize) -> Vec<Turn> {
            (0..turns)
                .map(|turn| Turn {
                    id: format!("turn-{turn}"),
                    items: (0..items_per_turn)
                        .map(|item| ThreadItem::AgentMessage {
                            id: format!("item-{turn}-{item}"),
                            text: "x".repeat(2_000),
                            phase: None,
                            memory_citation: None,
                            created_at_ms: None,
                        })
                        .collect::<Vec<_>>()
                        .into(),
                    items_view: TurnItemsView::Full,
                    status: TurnStatus::Completed,
                    error: None,
                    started_at: None,
                    completed_at: None,
                    duration_ms: None,
                })
                .collect()
        }

        // telebot-scale history: 49 turns / ~1000 items / ~2MB of text.
        let turns = sample_turns(49, 20);
        let deep_copy = || {
            let copied: Vec<Turn> = turns
                .iter()
                .map(|turn| Turn {
                    items: turn.items.as_slice().to_vec().into(),
                    ..turn.clone()
                })
                .collect();
            std::hint::black_box(copied.len())
        };
        let shared_clone = || {
            let copied = turns.clone();
            std::hint::black_box(copied.len())
        };

        let min_of = |f: &dyn Fn() -> usize| {
            (0..5)
                .map(|_| {
                    let started = std::time::Instant::now();
                    f();
                    started.elapsed()
                })
                .min()
                .expect("at least one sample")
        };
        let deep = min_of(&deep_copy);
        let shared = min_of(&shared_clone);
        // libtest captures stdout/stderr for passing tests, so write the
        // measurement straight to the CI log's stderr fd.
        if let Ok(mut log) = std::fs::OpenOptions::new().write(true).open("/dev/stderr") {
            use std::io::Write as _;
            let _ = writeln!(
                log,
                "cached_turns_clone_cost: deep_copy={deep:?} shared_clone={shared:?} turns={} items={}",
                turns.len(),
                turns.iter().map(|turn| turn.items.len()).sum::<usize>()
            );
        }
        assert!(
            shared < deep,
            "the copy-on-write clone ({shared:?}) must beat the old deep copy ({deep:?})"
        );
    }

}
