//! Process-wide cache for `thread/read`'s durable runtime-restart history.
//!
//! `thread/read` on a live thread still reads the rollout file to reconstruct
//! `runtime_restart_history`, which is a protocol-level *durable* fact ("ordered
//! durable restart recovery facts reconstructed from this thread's rollout").
//! That read scans the whole current segment, costing ~157ms on a large thread,
//! even when nothing changed since the previous read.
//!
//! The cache stores the projected events, never the raw items, and is keyed by
//! a cheap stat of the segment the read would use. A cache hit skips the read
//! entirely. When the same segment grows, the cached committed prefix is reused
//! and only bytes after its consumed offset are scanned; segment switches,
//! truncations, rewrites, and unverifiable boundary changes fall back to a full
//! rescan. Incremental reuse also requires the same live writer open-segment
//! generation, so a reopen or segment switch always forces a full rescan.
//! This assumes the live rollout segment is append-only: an external in-place
//! truncate or rewrite is not detected by the generation token. Failures are
//! never cached.
//!
//! Note: `read_restart_history_items` deliberately reads only the *current*
//! segment. That is existing behavior, not a bug, and this cache must not widen
//! it: the key includes the resolved segment path, so a segment switch misses
//! rather than serving another segment's events.

use std::collections::HashMap;
use std::path::Path;
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::Mutex;
use std::sync::OnceLock;
use std::sync::Weak;
use std::time::SystemTime;

use app_server_protocol::RuntimeRestartHistoryEvent;
use protocol::ThreadId;

/// Threads whose restart history is retained.
///
/// Sized to the real working set, not a handful: a user can accumulate hundreds
/// of threads (414 on the current install), and every projected `thread/read`
/// re-scans the whole current segment (~70ms p50, 642ms max) on a miss. With
/// only 16 slots, switching between threads evicted each other constantly, so
/// the "cache" missed on nearly every read. 256 covers the threads a user
/// actually rotates through while still being a hard, finite bound.
///
/// Memory is negligible: an entry is just the projected events, never the raw
/// rollout items, and each event carries only `event_type` + `turn_id` +
/// `message` (no assistant/tool payloads). Measured over all 685 local rollout
/// segments, the largest single segment projected to 143 events / 9.4KB, the
/// median was 0 and the mean 3.4. Even if every one of the 256 retained threads
/// held the observed maximum, 256 * 143 events * ~500B (event + `String` + `Vec`
/// overhead) is under ~18MB; at the observed mean of 3.4 events/thread it is
/// 256 * 3.4 * ~500B ≈ 0.44MB.
const RETAINED_THREADS: usize = 256;
/// Per-thread restart-history locks are only rendezvous points, so the map
/// holds `Weak` references and sweeps dead slots once it grows past this size.
const RETAINED_THREAD_LOCKS: usize = 256;
/// Number of bytes immediately before the committed offset retained in the
/// cache to prove the prefix boundary still belongs to the same file content.
pub(crate) const PREFIX_BOUNDARY_BYTES: usize = 64;

/// Identity of the durable content a read would observe.
///
/// `file_len` is the primary signal: every persisted line goes through
/// `JsonlWriter::write_line`, which flushes immediately, so an append always
/// grows the file. `modified` is a secondary guard for rewrites that keep the
/// length identical. Filesystems with coarse mtime granularity could in theory
/// hide an equal-length rewrite within the same tick; that is accepted here
/// because the rollout writer only ever appends, and the segment path covers
/// the one case that replaces the file wholesale (segment switch).
///
/// `writer_generation` is the authoritative append-only proof for a live local
/// writer. It changes on recorder creation, writer reopen, and segment switch,
/// while staying fixed for every append within one open segment. Incremental
/// reuse requires an equal, non-`None` generation; a file without a live writer
/// generation can still be cached by full rescan, but never extended. This token
/// does not detect an external in-place truncate or rewrite of a live segment.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct RestartHistoryKey {
    segment_path: PathBuf,
    file_len: u64,
    modified: Option<SystemTime>,
    /// File identity where the platform exposes one. Combined with the retained
    /// boundary bytes, this rejects truncate-and-regrow on the same path without
    /// rereading the committed prefix.
    file_identity: Option<(u64, u64)>,
    /// Live writer open-segment generation, when the local store owns a healthy
    /// recorder for this thread.
    writer_generation: Option<u64>,
}

impl RestartHistoryKey {
    pub(crate) fn segment_path(&self) -> &Path {
        &self.segment_path
    }

    pub(crate) fn file_len(&self) -> u64 {
        self.file_len
    }

    pub(crate) fn writer_generation(&self) -> Option<u64> {
        self.writer_generation
    }
}

struct Entry {
    key: RestartHistoryKey,
    last_used: u64,
    events: Arc<Vec<RuntimeRestartHistoryEvent>>,
    /// Number of `events` that came from newline-terminated lines. Events
    /// projected from a final line without a trailing newline live after this
    /// boundary and are reparsed on the next read.
    committed_event_count: usize,
    /// Absolute byte offset through the last newline-terminated line already
    /// folded into `events`. Bytes after this offset are left pending until a
    /// later read re-observes them together with whatever was appended.
    consumed_offset: u64,
    /// Whether `committed_event_count` and `consumed_offset` were produced by
    /// the chunk scanner. Fallback reads cannot distinguish a pending tail
    /// from committed lines, so they must never seed an incremental scan.
    incremental_safe: bool,
    /// Last bytes up to `consumed_offset`. Re-read before an incremental scan
    /// to prove the committed prefix still ends at the same content.
    prefix_boundary: Vec<u8>,
}

#[derive(Default)]
pub(crate) struct RestartHistoryCache {
    entries: Mutex<HashMap<ThreadId, Entry>>,
    /// One lock per thread: concurrent reads of the same thread serialize (the
    /// later one hits the cache) while different threads never block each other.
    thread_locks: Mutex<HashMap<ThreadId, Weak<tokio::sync::Mutex<()>>>>,
    clock: Mutex<u64>,
    /// Test-only evidence that a read was actually served from the cache.
    #[cfg(test)]
    hits: std::sync::atomic::AtomicUsize,
}

/// The process-wide cache.
pub(crate) fn shared() -> &'static RestartHistoryCache {
    static CACHE: OnceLock<RestartHistoryCache> = OnceLock::new();
    CACHE.get_or_init(RestartHistoryCache::default)
}

/// Stat the segment a restart-history read would use.
///
/// Resolves the rollout path to its current segment, then stats it. Resolution
/// is cheap (a manifest read at most); only the content scan is expensive, and
/// that is what the cache skips.
///
/// A resolution failure is reported as an error rather than falling back to
/// `rollout_path`. The base path is the *old* segment after a switch, so keying
/// on it would silently tie cache identity to the reader's own fallback. Callers
/// treat `Err` as "do not use the cache", so this can only cost a cache miss.
#[cfg(test)]
pub(crate) async fn key_for_rollout_path(
    rollout_path: &Path,
) -> std::io::Result<RestartHistoryKey> {
    key_for_rollout_path_with_generation(rollout_path, None).await
}

pub(crate) async fn key_for_rollout_path_with_generation(
    rollout_path: &Path,
    writer_generation: Option<u64>,
) -> std::io::Result<RestartHistoryKey> {
    let segment_path = rollout::resolve_current_segment_path(rollout_path).await?;
    let metadata = tokio::fs::metadata(&segment_path).await?;
    Ok(RestartHistoryKey {
        segment_path,
        file_len: metadata.len(),
        modified: metadata.modified().ok(),
        file_identity: file_identity(&metadata),
        writer_generation,
    })
}

fn file_identity(metadata: &std::fs::Metadata) -> Option<(u64, u64)> {
    #[cfg(unix)]
    {
        use std::os::unix::fs::MetadataExt;
        Some((metadata.dev(), metadata.ino()))
    }
    #[cfg(not(unix))]
    {
        let _ = metadata;
        None
    }
}

/// Snapshot of the previous cache entry handed to a builder while the
/// per-thread lock is held.
#[derive(Clone)]
pub(crate) struct EntrySnapshot {
    segment_path: PathBuf,
    file_len: u64,
    file_identity: Option<(u64, u64)>,
    writer_generation: Option<u64>,
    consumed_offset: u64,
    committed_event_count: usize,
    events: Arc<Vec<RuntimeRestartHistoryEvent>>,
    incremental_safe: bool,
    prefix_boundary: Vec<u8>,
}

impl EntrySnapshot {
    pub(crate) fn can_extend_to(&self, key: &RestartHistoryKey) -> bool {
        self.incremental_safe
            && self.segment_path == key.segment_path
            && key.file_len > self.file_len
            && self.consumed_offset <= key.file_len
            && (key.file_identity.is_none() || key.file_identity == self.file_identity)
            && self.writer_generation.is_some()
            && self.writer_generation == key.writer_generation
    }

    pub(crate) fn consumed_offset(&self) -> u64 {
        self.consumed_offset
    }

    pub(crate) fn committed_events(&self) -> &[RuntimeRestartHistoryEvent] {
        &self.events[..self.committed_event_count.min(self.events.len())]
    }

    pub(crate) fn committed_prefix_matches(&self, boundary: &[u8]) -> bool {
        self.consumed_offset == 0 || boundary == self.prefix_boundary
    }
}

pub(crate) struct RestartHistoryComputed {
    pub(crate) events: Vec<RuntimeRestartHistoryEvent>,
    pub(crate) committed_event_count: usize,
    pub(crate) consumed_offset: u64,
    pub(crate) incremental_safe: bool,
    pub(crate) prefix_boundary: Vec<u8>,
}

impl RestartHistoryCache {
    /// Returns the cached events when `key` matches, else runs `build` once and
    /// publishes the result.
    ///
    /// Returns `None` when `build` fails. Failures are never cached: a transient
    /// I/O error must stay retryable instead of being frozen into an empty
    /// history.
    #[expect(
        clippy::await_holding_invalid_type,
        reason = "per-thread cache guard must stay held across build().await so concurrent reads of the same thread serialize and only one builder runs (double-checked after acquiring)"
    )]
    #[cfg(test)]
    pub(crate) async fn get_or_compute<F, Fut>(
        &self,
        thread_id: ThreadId,
        key: RestartHistoryKey,
        build: F,
    ) -> Option<Arc<Vec<RuntimeRestartHistoryEvent>>>
    where
        F: FnOnce() -> Fut,
        Fut: std::future::Future<Output = std::io::Result<Vec<RuntimeRestartHistoryEvent>>>,
    {
        if let Some(hit) = self.lookup(thread_id, &key) {
            return Some(hit);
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
                    let lock = Arc::new(tokio::sync::Mutex::new(()));
                    locks.insert(thread_id, Arc::downgrade(&lock));
                    lock
                }
            }
        };
        let _guard = lock.lock().await;
        // Another reader may have published while we waited for the lock.
        if let Some(hit) = self.lookup(thread_id, &key) {
            return Some(hit);
        }
        let events = build().await.ok()?;
        let events = Arc::new(events);
        let consumed_offset = key.file_len;
        self.publish(
            thread_id,
            key,
            events.len(),
            consumed_offset,
            false,
            Vec::new(),
            Arc::clone(&events),
        );
        Some(events)
    }

    /// Cache-aware builder that can reuse a previous entry when the segment
    /// only grew, while keeping failures uncached and per-thread serialization.
    #[expect(
        clippy::await_holding_invalid_type,
        reason = "per-thread cache guard must stay held across build().await so concurrent reads of the same thread serialize and only one builder runs (double-checked after acquiring)"
    )]
    pub(crate) async fn get_or_compute_with_previous<F, Fut>(
        &self,
        thread_id: ThreadId,
        key: RestartHistoryKey,
        build: F,
    ) -> Option<Arc<Vec<RuntimeRestartHistoryEvent>>>
    where
        F: FnOnce(Option<EntrySnapshot>) -> Fut,
        Fut: std::future::Future<Output = std::io::Result<RestartHistoryComputed>>,
    {
        if let Some(hit) = self.lookup(thread_id, &key) {
            return Some(hit);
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
                    let lock = Arc::new(tokio::sync::Mutex::new(()));
                    locks.insert(thread_id, Arc::downgrade(&lock));
                    lock
                }
            }
        };
        let _guard = lock.lock().await;
        if let Some(hit) = self.lookup(thread_id, &key) {
            return Some(hit);
        }
        let previous = self.snapshot(thread_id);
        let computed = build(previous).await.ok()?;
        let events = Arc::new(computed.events);
        self.publish(
            thread_id,
            key,
            computed.committed_event_count,
            computed.consumed_offset,
            computed.incremental_safe,
            computed.prefix_boundary,
            Arc::clone(&events),
        );
        Some(events)
    }

    fn snapshot(&self, thread_id: ThreadId) -> Option<EntrySnapshot> {
        let entries = self
            .entries
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        let entry = entries.get(&thread_id)?;
        Some(EntrySnapshot {
            segment_path: entry.key.segment_path.clone(),
            file_len: entry.key.file_len,
            file_identity: entry.key.file_identity,
            writer_generation: entry.key.writer_generation,
            consumed_offset: entry.consumed_offset,
            committed_event_count: entry.committed_event_count,
            events: Arc::clone(&entry.events),
            incremental_safe: entry.incremental_safe,
            prefix_boundary: entry.prefix_boundary.clone(),
        })
    }

    fn lookup(
        &self,
        thread_id: ThreadId,
        key: &RestartHistoryKey,
    ) -> Option<Arc<Vec<RuntimeRestartHistoryEvent>>> {
        let tick = self.next_tick();
        let mut entries = self
            .entries
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        let entry = entries.get_mut(&thread_id)?;
        if &entry.key != key {
            return None;
        }
        entry.last_used = tick;
        #[cfg(test)]
        self.hits
            .fetch_add(1, std::sync::atomic::Ordering::SeqCst);
        Some(Arc::clone(&entry.events))
    }

    /// Number of reads served from the cache. Test-only.
    #[cfg(test)]
    pub(crate) fn hit_count(&self) -> usize {
        self.hits.load(std::sync::atomic::Ordering::SeqCst)
    }

    fn publish(
        &self,
        thread_id: ThreadId,
        key: RestartHistoryKey,
        committed_event_count: usize,
        consumed_offset: u64,
        incremental_safe: bool,
        prefix_boundary: Vec<u8>,
        events: Arc<Vec<RuntimeRestartHistoryEvent>>,
    ) {
        let tick = self.next_tick();
        let mut entries = self
            .entries
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        entries.insert(
            thread_id,
            Entry {
                key,
                last_used: tick,
                events,
                committed_event_count,
                consumed_offset,
                incremental_safe,
                prefix_boundary,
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

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::AtomicUsize;
    use std::sync::atomic::Ordering;

    fn event(turn_id: &str) -> RuntimeRestartHistoryEvent {
        app_server_protocol::RuntimeRestartHistoryEvent {
            event_type: app_server_protocol::RuntimeRestartHistoryEventType::TurnStarted,
            turn_id: Some(turn_id.to_string()),
            message: None,
        }
    }

    fn key(len: u64) -> RestartHistoryKey {
        RestartHistoryKey {
            segment_path: PathBuf::from("/tmp/rollout.jsonl"),
            file_len: len,
            modified: None,
            file_identity: None,
            writer_generation: None,
        }
    }

    fn key_with_generation(len: u64, generation: u64) -> RestartHistoryKey {
        let mut key = key(len);
        key.writer_generation = Some(generation);
        key
    }

    #[tokio::test]
    async fn same_key_builds_once_and_returns_the_same_events() {
        let cache = RestartHistoryCache::default();
        let thread_id = ThreadId::new();
        let builds = AtomicUsize::new(0);

        let first = cache
            .get_or_compute(thread_id, key(10), || {
                builds.fetch_add(1, Ordering::SeqCst);
                async { Ok(vec![event("a")]) }
            })
            .await
            .expect("build succeeds");
        let second = cache
            .get_or_compute(thread_id, key(10), || {
                builds.fetch_add(1, Ordering::SeqCst);
                async { Ok(vec![event("b")]) }
            })
            .await
            .expect("build succeeds");

        assert_eq!(builds.load(Ordering::SeqCst), 1, "same key must hit");
        assert_eq!(first, second);
        assert_eq!(first[0].turn_id.as_deref(), Some("a"));
    }

    #[tokio::test]
    async fn thread_lock_map_keeps_only_weak_references_and_sweeps_dead_slots() {
        let cache = RestartHistoryCache::default();
        let thread_id = ThreadId::new();
        let _ = cache
            .get_or_compute(thread_id, key(10), || async { Ok(vec![event("a")]) })
            .await
            .expect("build succeeds");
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
            let _ = cache
                .get_or_compute(id, key(10), || async { Ok(vec![event("other")]) })
                .await
                .expect("build succeeds");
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

    #[tokio::test]
    async fn a_grown_file_rebuilds_and_returns_new_events() {
        let cache = RestartHistoryCache::default();
        let thread_id = ThreadId::new();

        let first = cache
            .get_or_compute(thread_id, key(10), || async { Ok(vec![event("before")]) })
            .await
            .expect("build succeeds");
        let second = cache
            .get_or_compute(thread_id, key(20), || async {
                Ok(vec![event("before"), event("after")])
            })
            .await
            .expect("build succeeds");

        assert_eq!(first.len(), 1);
        assert_eq!(
            second.len(),
            2,
            "a new event on disk must not serve the old history"
        );
    }

    #[tokio::test]
    async fn incremental_snapshot_requires_matching_prefix_boundary() {
        let cache = RestartHistoryCache::default();
        let thread_id = ThreadId::new();

        let _ = cache
            .get_or_compute_with_previous(thread_id, key_with_generation(10, 1), |_| async {
                Ok(RestartHistoryComputed {
                    events: vec![event("before")],
                    committed_event_count: 1,
                    consumed_offset: 10,
                    incremental_safe: true,
                    prefix_boundary: b"prefix-10\n".to_vec(),
                })
            })
            .await
            .expect("initial build succeeds");

        let snapshot = cache.snapshot(thread_id).expect("snapshot exists");
        let mut grown = key_with_generation(20, 1);
        grown.segment_path = snapshot.segment_path.clone();
        assert!(snapshot.can_extend_to(&grown));
        assert!(snapshot.committed_prefix_matches(b"prefix-10\n"));
        assert!(
            !snapshot.committed_prefix_matches(b"rewritten\n"),
            "changed boundary bytes must reject incremental reuse"
        );
    }

    #[tokio::test]
    async fn incremental_snapshot_requires_matching_writer_generation() {
        let cache = RestartHistoryCache::default();
        let thread_id = ThreadId::new();

        let _ = cache
            .get_or_compute_with_previous(thread_id, key_with_generation(10, 1), |_| async {
                Ok(RestartHistoryComputed {
                    events: vec![event("before")],
                    committed_event_count: 1,
                    consumed_offset: 10,
                    incremental_safe: true,
                    prefix_boundary: b"prefix-10\n".to_vec(),
                })
            })
            .await
            .expect("initial build succeeds");

        let snapshot = cache.snapshot(thread_id).expect("snapshot exists");
        let mut same_generation = key_with_generation(20, 1);
        same_generation.segment_path = snapshot.segment_path.clone();
        assert!(snapshot.can_extend_to(&same_generation));

        let mut reopened = key_with_generation(20, 2);
        reopened.segment_path = snapshot.segment_path.clone();
        assert!(
            !snapshot.can_extend_to(&reopened),
            "a writer reopen must reject incremental reuse"
        );

        let mut no_generation = key(20);
        no_generation.segment_path = snapshot.segment_path.clone();
        assert!(
            !snapshot.can_extend_to(&no_generation),
            "a missing live writer generation must reject incremental reuse"
        );
    }

    #[tokio::test]
    async fn a_segment_switch_rebuilds_even_at_the_same_length() {
        let cache = RestartHistoryCache::default();
        let thread_id = ThreadId::new();

        let _ = cache
            .get_or_compute(thread_id, key(10), || async { Ok(vec![event("old-segment")]) })
            .await
            .expect("build succeeds");
        let mut next = key(10);
        next.segment_path = PathBuf::from("/tmp/rollout-segment-2.jsonl");
        let switched = cache
            .get_or_compute(thread_id, next, || async { Ok(vec![event("new-segment")]) })
            .await
            .expect("build succeeds");

        assert_eq!(switched[0].turn_id.as_deref(), Some("new-segment"));
    }

    #[tokio::test]
    async fn a_failed_read_is_not_cached() {
        let cache = RestartHistoryCache::default();
        let thread_id = ThreadId::new();
        let builds = AtomicUsize::new(0);

        let failed = cache
            .get_or_compute(thread_id, key(10), || {
                builds.fetch_add(1, Ordering::SeqCst);
                async { Err(std::io::Error::other("transient")) }
            })
            .await;
        assert!(failed.is_none(), "a failed read must report failure");

        // The next read must retry rather than serve a cached empty history.
        let recovered = cache
            .get_or_compute(thread_id, key(10), || {
                builds.fetch_add(1, Ordering::SeqCst);
                async { Ok(vec![event("recovered")]) }
            })
            .await
            .expect("retry succeeds");
        assert_eq!(builds.load(Ordering::SeqCst), 2, "failure must not be cached");
        assert_eq!(recovered[0].turn_id.as_deref(), Some("recovered"));
    }

    #[tokio::test]
    async fn threads_never_share_a_cached_history() {
        let cache = RestartHistoryCache::default();
        let a = ThreadId::new();
        let b = ThreadId::new();

        let first = cache
            .get_or_compute(a, key(10), || async { Ok(vec![event("a")]) })
            .await
            .expect("build succeeds");
        let second = cache
            .get_or_compute(b, key(10), || async { Ok(vec![event("b")]) })
            .await
            .expect("build succeeds");

        assert_eq!(first[0].turn_id.as_deref(), Some("a"));
        assert_eq!(second[0].turn_id.as_deref(), Some("b"));
    }

    /// Eviction must not invalidate a history a reader still holds.
    #[tokio::test]
    async fn eviction_does_not_drop_history_already_handed_out() {
        let cache = RestartHistoryCache::default();
        let first_thread = ThreadId::new();
        let held = cache
            .get_or_compute(first_thread, key(10), || async { Ok(vec![event("held")]) })
            .await
            .expect("build succeeds");

        for _ in 0..(RETAINED_THREADS + 4) {
            let thread_id = ThreadId::new();
            cache
                .get_or_compute(thread_id, key(10), || async { Ok(vec![event("other")]) })
                .await
                .expect("build succeeds");
        }

        assert_eq!(
            held[0].turn_id.as_deref(),
            Some("held"),
            "history handed to a caller must stay readable after eviction"
        );
    }

    /// When the cache is full, the *least recently used* thread is the one
    /// evicted, not an arbitrary or most-recent one. `lookup` bumps
    /// `last_used`, so re-touching the oldest thread must protect it.
    #[tokio::test]
    async fn full_cache_evicts_the_least_recently_used_thread() {
        let cache = RestartHistoryCache::default();
        let builds = AtomicUsize::new(0);

        // Fill to capacity with distinct threads, oldest first.
        let mut threads = Vec::with_capacity(RETAINED_THREADS);
        for index in 0..RETAINED_THREADS {
            let thread_id = ThreadId::new();
            cache
                .get_or_compute(thread_id, key(10), || {
                    builds.fetch_add(1, Ordering::SeqCst);
                    async move { Ok(vec![event(&format!("t{index}"))]) }
                })
                .await
                .expect("build succeeds");
            threads.push(thread_id);
        }
        let oldest = threads[0];
        let second_oldest = threads[1];
        let newest = threads[RETAINED_THREADS - 1];

        // Touch the oldest so it is no longer the LRU victim.
        cache
            .get_or_compute(oldest, key(10), || async { panic!("must hit") })
            .await
            .expect("oldest should still be cached");

        // Insert one more, forcing a single eviction.
        cache
            .get_or_compute(ThreadId::new(), key(10), || {
                builds.fetch_add(1, Ordering::SeqCst);
                async { Ok(vec![event("overflow")]) }
            })
            .await
            .expect("build succeeds");

        let builds_before = builds.load(Ordering::SeqCst);
        // The re-touched oldest and the newest must survive (cache hits).
        cache
            .get_or_compute(oldest, key(10), || async { panic!("must hit") })
            .await
            .expect("recently used thread must survive eviction");
        cache
            .get_or_compute(newest, key(10), || async { panic!("must hit") })
            .await
            .expect("newest thread must survive eviction");
        assert_eq!(
            builds.load(Ordering::SeqCst),
            builds_before,
            "surviving threads must be served from the cache"
        );

        // The true LRU victim is gone, so it rebuilds.
        cache
            .get_or_compute(second_oldest, key(10), || {
                builds.fetch_add(1, Ordering::SeqCst);
                async { Ok(vec![event("rebuilt")]) }
            })
            .await
            .expect("build succeeds");
        assert_eq!(
            builds.load(Ordering::SeqCst),
            builds_before + 1,
            "the least recently used thread must have been evicted"
        );
    }

    /// The reason for the larger capacity: rotating through more threads than
    /// the old 16-slot cache would keep them all warm, so re-reading any of them
    /// is a hit rather than a full segment re-scan.
    #[tokio::test]
    async fn rotating_more_than_twenty_threads_keeps_them_all_cached() {
        const WORKING_SET: usize = 24;
        let cache = RestartHistoryCache::default();
        let builds = AtomicUsize::new(0);
        let threads = (0..WORKING_SET)
            .map(|_| ThreadId::new())
            .collect::<Vec<_>>();

        for (index, &thread_id) in threads.iter().enumerate() {
            cache
                .get_or_compute(thread_id, key(10), || {
                    builds.fetch_add(1, Ordering::SeqCst);
                    async move { Ok(vec![event(&format!("t{index}"))]) }
                })
                .await
                .expect("build succeeds");
        }
        assert_eq!(builds.load(Ordering::SeqCst), WORKING_SET);

        // Rotate back through the whole working set twice; every read must hit.
        for _ in 0..2 {
            for &thread_id in &threads {
                cache
                    .get_or_compute(thread_id, key(10), || async {
                        panic!("a working-set thread must not be evicted")
                    })
                    .await
                    .expect("cached thread must hit");
            }
        }
        assert_eq!(
            builds.load(Ordering::SeqCst),
            WORKING_SET,
            "rotating through the working set must not trigger rebuilds"
        );
    }

    #[tokio::test]
    async fn concurrent_reads_of_one_key_build_once() {
        let cache = Arc::new(RestartHistoryCache::default());
        let thread_id = ThreadId::new();
        let builds = Arc::new(AtomicUsize::new(0));

        let handles: Vec<_> = (0..8)
            .map(|_| {
                let cache = Arc::clone(&cache);
                let builds = Arc::clone(&builds);
                tokio::spawn(async move {
                    cache
                        .get_or_compute(thread_id, key(10), || {
                            builds.fetch_add(1, Ordering::SeqCst);
                            async {
                                tokio::time::sleep(std::time::Duration::from_millis(20)).await;
                                Ok(vec![event("shared")])
                            }
                        })
                        .await
                        .expect("build succeeds")
                })
            })
            .collect();

        for handle in handles {
            let events = handle.await.expect("task should not panic");
            assert_eq!(events[0].turn_id.as_deref(), Some("shared"));
        }
        assert_eq!(
            builds.load(Ordering::SeqCst),
            1,
            "concurrent reads of one key must share a single build"
        );
    }

    #[tokio::test]
    async fn remove_drops_the_thread_entry() {
        let cache = RestartHistoryCache::default();
        let thread_id = ThreadId::new();
        let builds = AtomicUsize::new(0);

        cache
            .get_or_compute(thread_id, key(10), || {
                builds.fetch_add(1, Ordering::SeqCst);
                async { Ok(vec![event("one")]) }
            })
            .await;
        cache.remove(thread_id);
        cache
            .get_or_compute(thread_id, key(10), || {
                builds.fetch_add(1, Ordering::SeqCst);
                async { Ok(vec![event("two")]) }
            })
            .await;

        assert_eq!(
            builds.load(Ordering::SeqCst),
            2,
            "a removed thread must rebuild even at the same key"
        );
    }

    /// The stat key must actually change when a real rollout file grows, since
    /// that is the whole basis for invalidating on a new persisted event.
    #[tokio::test]
    async fn key_changes_when_the_rollout_file_grows() {
        let dir = tempfile::tempdir().expect("tempdir");
        let path = dir.path().join("rollout.jsonl");
        tokio::fs::write(&path, "{\"a\":1}\n").await.expect("write");
        let before = key_for_rollout_path(&path).await.expect("stat before");

        use tokio::io::AsyncWriteExt;
        let mut file = tokio::fs::OpenOptions::new()
            .append(true)
            .open(&path)
            .await
            .expect("open for append");
        file.write_all(b"{\"b\":2}\n").await.expect("append");
        file.flush().await.expect("flush");
        drop(file);

        let after = key_for_rollout_path(&path).await.expect("stat after");
        assert_ne!(
            before, after,
            "appending a persisted line must invalidate the cached history"
        );
        assert!(after.file_len > before.file_len);
    }

    /// An unchanged file must keep the same key, so a repeated read hits.
    #[tokio::test]
    async fn key_is_stable_for_an_unchanged_rollout_file() {
        let dir = tempfile::tempdir().expect("tempdir");
        let path = dir.path().join("rollout.jsonl");
        tokio::fs::write(&path, "{\"a\":1}\n").await.expect("write");

        let first = key_for_rollout_path(&path).await.expect("stat");
        let second = key_for_rollout_path(&path).await.expect("stat");
        assert_eq!(first, second, "an unchanged file must produce the same key");
    }

    #[tokio::test]
    async fn key_distinguishes_writer_generations_for_the_same_file() {
        let dir = tempfile::tempdir().expect("tempdir");
        let path = dir.path().join("rollout.jsonl");
        tokio::fs::write(&path, "{\"a\":1}\n").await.expect("write");

        let first = key_for_rollout_path_with_generation(&path, Some(1))
            .await
            .expect("stat generation 1");
        let second = key_for_rollout_path_with_generation(&path, Some(2))
            .await
            .expect("stat generation 2");
        let unknown = key_for_rollout_path(&path).await.expect("stat no generation");

        assert_ne!(first, second, "a writer reopen must change the cache key");
        assert_ne!(
            first, unknown,
            "a file without a live writer must not reuse a live-writer entry"
        );
    }

    /// A manifest that parses but declares an unsupported version must surface
    /// as an error instead of silently keying on the base (pre-switch) segment.
    #[tokio::test]
    async fn an_unsupported_manifest_version_does_not_fall_back_to_the_base_path() {
        let dir = tempfile::tempdir().expect("tempdir");
        let container = dir.path().join("rollout-container");
        tokio::fs::create_dir_all(&container).await.expect("dir");
        let base = container.join("rollout.jsonl");
        tokio::fs::write(&base, "{\"a\":1}\n").await.expect("write");
        // A structurally valid manifest whose version is rejected. All five
        // fields are required, so omitting any of them would fail during
        // deserialization instead of reaching the version check.
        tokio::fs::write(
            container.join("segments.json"),
            serde_json::json!({
                "version": 99,
                "thread_id": ThreadId::new().to_string(),
                "head": "rollout.jsonl",
                "segments": ["rollout.jsonl"],
                "updated_at": "2025-01-03T12:00:00Z",
            })
            .to_string(),
        )
        .await
        .expect("write manifest");

        assert!(
            key_for_rollout_path(&base).await.is_err(),
            "a rejected manifest version must not key on the base path"
        );
    }

    /// The realistic "stale base path" hazard: a *valid* manifest whose head
    /// file is gone. `resolve_current_segment_path` then returns the base path
    /// (the pre-switch segment) instead of erroring.
    ///
    /// This case does *not* distinguish the strict `?` from the old
    /// `unwrap_or_else(|_| path)` fallback — both resolve to the base path here,
    /// because resolution itself succeeds. Its job is to pin that contract:
    /// whatever the reader resolves is exactly what the key describes, so the
    /// cache and the uncached read can never disagree about which segment they
    /// are talking about.
    #[tokio::test]
    async fn a_missing_head_resolves_to_the_path_the_reader_would_use() {
        let dir = tempfile::tempdir().expect("tempdir");
        let container = dir.path().join("rollout-container");
        tokio::fs::create_dir_all(&container).await.expect("dir");
        let base = container.join("rollout.jsonl");
        tokio::fs::write(&base, "{\"a\":1}\n").await.expect("write");
        // Valid manifest pointing at a head that does not exist on disk.
        tokio::fs::write(
            container.join("segments.json"),
            serde_json::json!({
                "version": 1,
                "thread_id": ThreadId::new().to_string(),
                "head": "compact-000002.jsonl",
                "segments": ["rollout.jsonl", "compact-000002.jsonl"],
                "updated_at": "2025-01-03T12:00:00Z",
            })
            .to_string(),
        )
        .await
        .expect("write manifest");

        let resolved = rollout::resolve_current_segment_path(&base)
            .await
            .expect("resolution falls back rather than erroring");
        let key = key_for_rollout_path(&base).await.expect("stat");
        assert_eq!(
            key.segment_path, resolved,
            "the key must describe the segment the reader actually resolves"
        );
        assert_eq!(key.segment_path, base, "with no head, that is the base file");
    }
}
