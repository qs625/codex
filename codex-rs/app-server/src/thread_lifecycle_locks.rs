//! Per-thread lifecycle locks.
//!
//! These replace the former process-wide single-permit `thread_list_state_permit`
//! (`Semaphore::new(1)`). That global permit serialized every thread's live-state
//! establishment and teardown against every other thread's, so a slow
//! `thread/resume` on one thread blocked `thread/resume` on unrelated threads,
//! which in turn stretched the per-thread serialization queue and surfaced as
//! large `queue_wait_ms` on `thread/read` of those unrelated threads.
//!
//! A lifecycle lock guards "establish or tear down a thread's live state"
//! (session/listener/watch registration). Callers that (re)create one thread's
//! live state hold only that thread's lock, so unrelated threads proceed
//! concurrently. Callers that tear down a whole agent subtree (archive, agent
//! delete) hold the lock for every subtree thread id, acquired in ascending
//! `ThreadId` order so overlapping subtrees cannot deadlock.
//!
//! Protection-scope equivalence: the converted call sites are exactly the seven
//! that used to acquire the global permit — resume, archive, agent delete,
//! metadata update, unarchive, set-name, and the bespoke rollback path.
//! `thread/read` and `turn/start` never acquired the global permit and still do
//! not take a lifecycle lock here, so their behavior is unchanged (no protection
//! is removed from them). Archive / agent delete additionally lock every subtree
//! child, so a concurrent establish of a child that *does* take the lock (e.g.
//! `thread/resume`) is serialized against the teardown.
//!
//! Lock ordering (must hold): request serialization queue (per thread id) ->
//! thread lifecycle lock (per thread id) -> component internal locks
//! (`ThreadStateManagerInner`, `ThreadWatchManager`, thread store). The
//! lifecycle lock and `startup_resume_lock` are never nested in either
//! direction: resume holds a lifecycle lock but never takes
//! `startup_resume_lock`, and the `startup_resume_lock` holders (`turn/start`,
//! `thread/read`, startup restore) never take a lifecycle lock. So the order is
//! acyclic.

use std::collections::HashMap;
use std::sync::Arc;
use std::sync::Weak;
use std::time::Duration;

use app_server_protocol::JSONRPCErrorError;
use protocol::ThreadId;
use tokio::sync::Mutex;
use tokio::sync::OwnedMutexGuard;
use tracing::warn;

use crate::error_code::internal_error;

/// T69-88: a lifecycle lock holder must not be able to block every other
/// lifecycle operation on the same thread forever. The longest legitimate
/// holder is an archive/agent-delete teardown (10s shutdown + store I/O), so
/// this budget is deliberately above that while still bounded.
pub(crate) const THREAD_LIFECYCLE_LOCK_TIMEOUT: Duration = Duration::from_secs(30);
/// Any lifecycle-lock wait at or above this is logged as a WARN so contention
/// is visible before it turns into a timeout.
pub(crate) const THREAD_LIFECYCLE_LOCK_SLOW_WARN: Duration = Duration::from_secs(2);

#[derive(Clone, Default)]
pub(crate) struct ThreadLifecycleLocks {
    locks: Arc<Mutex<HashMap<ThreadId, Weak<Mutex<()>>>>>,
}

impl ThreadLifecycleLocks {
    pub(crate) fn new() -> Self {
        Self::default()
    }

    /// Acquire the lifecycle lock for a single thread and return an owned guard.
    ///
    /// The lock map holds only `Weak` references: an entry is a rendezvous point
    /// and never keeps a lock alive after its last holder drops it. A `Weak`
    /// upgrade failure simply allocates a fresh lock, which is safe because a
    /// dropped lock has no waiters. The 1024-entry sweep reclaims dead slots so
    /// the steady-state cost stays off the hot path.
    pub(crate) async fn acquire(
        &self,
        thread_id: ThreadId,
        phase: &str,
    ) -> Result<OwnedMutexGuard<()>, JSONRPCErrorError> {
        self.acquire_with_timeout(
            thread_id,
            phase,
            THREAD_LIFECYCLE_LOCK_TIMEOUT,
            THREAD_LIFECYCLE_LOCK_SLOW_WARN,
        )
        .await
    }

    pub(crate) async fn acquire_with_timeout(
        &self,
        thread_id: ThreadId,
        phase: &str,
        timeout: Duration,
        slow_warn: Duration,
    ) -> Result<OwnedMutexGuard<()>, JSONRPCErrorError> {
        let deadline = std::time::Instant::now() + timeout;
        self.acquire_before(thread_id, phase, deadline, timeout, slow_warn)
            .await
    }

    async fn acquire_before(
        &self,
        thread_id: ThreadId,
        phase: &str,
        deadline: std::time::Instant,
        timeout: Duration,
        slow_warn: Duration,
    ) -> Result<OwnedMutexGuard<()>, JSONRPCErrorError> {
        let started = std::time::Instant::now();
        let lock = {
            let remaining = deadline
                .checked_duration_since(std::time::Instant::now())
                .unwrap_or_default();
            if remaining.is_zero() {
                return Err(log_lifecycle_lock_timeout(thread_id, phase, timeout));
            }
            let mut locks = match tokio::time::timeout(remaining, self.locks.lock()).await {
                Ok(locks) => locks,
                Err(_) => {
                    return Err(log_lifecycle_lock_timeout(thread_id, phase, timeout));
                }
            };
            if locks.len() >= 1024 {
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
        let remaining = deadline
            .checked_duration_since(std::time::Instant::now())
            .unwrap_or_default();
        if remaining.is_zero() {
            return Err(log_lifecycle_lock_timeout(thread_id, phase, timeout));
        }
        match tokio::time::timeout(remaining, lock.lock_owned()).await {
            Ok(guard) => {
                let waited = started.elapsed();
                if waited >= slow_warn {
                    warn!(
                        target: "app_server.performance",
                        event = "thread_lifecycle_lock_slow",
                        thread_id = %thread_id,
                        phase,
                        wait_ms = waited.as_secs_f64() * 1000.0,
                        "waited for thread lifecycle lock"
                    );
                }
                Ok(guard)
            }
            Err(_) => Err(log_lifecycle_lock_timeout(thread_id, phase, timeout)),
        }
    }

    /// Acquire lifecycle locks for every id in `thread_ids`, in ascending
    /// `ThreadId` order, and return the held guards.
    ///
    /// Used by subtree teardown (archive / agent delete) so it serializes
    /// against any concurrent establish of a child thread while remaining
    /// deadlock-free across overlapping subtrees. Duplicate ids are collapsed so
    /// a thread is locked exactly once.
    pub(crate) async fn acquire_all(
        &self,
        thread_ids: impl IntoIterator<Item = ThreadId>,
        phase: &str,
    ) -> Result<Vec<OwnedMutexGuard<()>>, JSONRPCErrorError> {
        self.acquire_all_with_timeout(
            thread_ids,
            phase,
            THREAD_LIFECYCLE_LOCK_TIMEOUT,
            THREAD_LIFECYCLE_LOCK_SLOW_WARN,
        )
        .await
    }

    pub(crate) async fn acquire_all_with_timeout(
        &self,
        thread_ids: impl IntoIterator<Item = ThreadId>,
        phase: &str,
        timeout: Duration,
        slow_warn: Duration,
    ) -> Result<Vec<OwnedMutexGuard<()>>, JSONRPCErrorError> {
        let mut sorted: Vec<ThreadId> = thread_ids.into_iter().collect();
        sorted.sort_unstable_by_key(ToString::to_string);
        sorted.dedup();
        let deadline = std::time::Instant::now() + timeout;
        let mut guards = Vec::with_capacity(sorted.len());
        for thread_id in sorted {
            guards.push(
                self.acquire_before(thread_id, phase, deadline, timeout, slow_warn)
                    .await?,
            );
        }
        Ok(guards)
    }
}

fn log_lifecycle_lock_timeout(
    thread_id: ThreadId,
    phase: &str,
    timeout: Duration,
) -> JSONRPCErrorError {
    warn!(
        target: "app_server.performance",
        event = "thread_lifecycle_lock_timeout",
        thread_id = %thread_id,
        phase,
        timeout_ms = timeout.as_secs_f64() * 1000.0,
        "timed out waiting for thread lifecycle lock"
    );
    thread_lifecycle_lock_timeout_error(&thread_id.to_string(), phase, timeout)
}

pub(crate) fn thread_lifecycle_lock_timeout_error(
    thread_id: &str,
    phase: &str,
    timeout: Duration,
) -> JSONRPCErrorError {
    internal_error(format!(
        "timed out after {timeout:?} waiting for thread lifecycle lock ({phase}) for thread {thread_id}"
    ))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Duration;

    #[tokio::test]
    async fn same_thread_lock_is_exclusive_and_serializes_holders() {
        let locks = ThreadLifecycleLocks::new();
        let thread_id = ThreadId::new();
        let first = locks.acquire(thread_id, "test").await.expect("lock");
        let second_locks = locks.clone();
        let task = tokio::spawn(async move {
            let _second = second_locks.acquire(thread_id, "test").await;
        });
        // The second acquire must not complete while the first guard is held.
        assert!(
            tokio::time::timeout(Duration::from_millis(50), task)
                .await
                .is_err(),
            "same-thread lifecycle lock must serialize holders"
        );
        drop(first);
    }

    #[tokio::test]
    async fn different_thread_locks_run_concurrently() {
        let locks = ThreadLifecycleLocks::new();
        let thread_a = ThreadId::new();
        let thread_b = ThreadId::new();
        let _guard_a = locks.acquire(thread_a, "test").await.expect("lock");
        // A different thread's lock is independent and must be acquired promptly.
        tokio::time::timeout(Duration::from_millis(50), locks.acquire(thread_b, "test"))
            .await
            .expect("different thread lifecycle lock must not be blocked")
            .expect("lock");
    }

    #[tokio::test]
    async fn acquire_all_is_order_independent_and_holds_every_id() {
        let locks = ThreadLifecycleLocks::new();
        let a = ThreadId::new();
        let b = ThreadId::new();
        let c = ThreadId::new();
        let guards = locks.acquire_all([a, c, b, a], "test").await.expect("lock");
        assert_eq!(guards.len(), 3, "duplicate ids collapse to one guard each");
        // While held, acquiring any member from another task blocks.
        for id in [a, b, c] {
            let other = locks.clone();
            let task = tokio::spawn(async move {
                let _guard = other.acquire(id, "test").await;
            });
            assert!(
                tokio::time::timeout(Duration::from_millis(30), task)
                    .await
                    .is_err(),
                "held lifecycle lock must block a competing acquire"
            );
        }
    }

    #[tokio::test]
    async fn overlapping_subtree_locks_do_not_deadlock() {
        let locks = ThreadLifecycleLocks::new();
        let a = ThreadId::new();
        let b = ThreadId::new();
        let c = ThreadId::new();
        let left = locks.clone();
        let right = locks.clone();
        let left_task = tokio::spawn(async move {
            let _g = left.acquire_all([a, b, c], "test").await;
            tokio::time::sleep(Duration::from_millis(20)).await;
        });
        let right_task = tokio::spawn(async move {
            let _g = right.acquire_all([c, b], "test").await;
        });
        tokio::time::timeout(Duration::from_millis(500), async {
            left_task.await.expect("left subtree task");
            right_task.await.expect("right subtree task");
        })
        .await
        .expect("overlapping subtree locks must not deadlock");
    }

    // Regression (a): archive(parent) holds the lifecycle lock for every subtree
    // child, so a concurrent establish of a child thread is serialized behind
    // the archive and cannot resurrect the child while teardown is in progress.
    #[tokio::test]
    async fn subtree_teardown_serializes_against_child_establish() {
        let locks = ThreadLifecycleLocks::new();
        let parent = ThreadId::new();
        let child = ThreadId::new();

        // Archive acquires the whole subtree (parent + child).
        let archive_guards = locks
            .acquire_all([parent, child], "test")
            .await
            .expect("lock");

        // A concurrent child establish (resume/read) must block until archive
        // releases the child lock.
        let establish_locks = locks.clone();
        let establish = tokio::spawn(async move {
            let _guard = establish_locks.acquire(child, "test").await;
        });
        assert!(
            tokio::time::timeout(Duration::from_millis(50), establish)
                .await
                .is_err(),
            "child establish must wait for the subtree archive teardown"
        );
        drop(archive_guards);
    }

    // Regression (b): a resume/read on thread A must not queue behind a
    // resume/read on unrelated thread B (the whole point of replacing the global
    // single-permit semaphore).
    #[tokio::test]
    async fn unrelated_thread_establish_does_not_queue_behind_another() {
        let locks = ThreadLifecycleLocks::new();
        let thread_a = ThreadId::new();
        let thread_b = ThreadId::new();

        // Hold A's lifecycle lock (as a long resume would).
        let _guard_a = locks.acquire(thread_a, "test").await.expect("lock");

        // Establishing B must proceed immediately, not wait on A.
        tokio::time::timeout(Duration::from_millis(50), locks.acquire(thread_b, "test"))
            .await
            .expect("unrelated thread establish must not queue behind another thread")
            .expect("lock");
    }

    #[tokio::test]
    async fn held_lock_times_out_with_a_typed_error() {
        let locks = ThreadLifecycleLocks::new();
        let thread_id = ThreadId::new();
        let _held = locks.acquire(thread_id, "test").await.expect("lock");
        let error = locks
            .acquire_with_timeout(
                thread_id,
                "thread/archive",
                Duration::from_millis(10),
                Duration::from_secs(60),
            )
            .await
            .expect_err("held lifecycle lock must time out");
        assert!(
            error.message.contains("timed out after 10ms waiting for thread lifecycle lock (thread/archive)"),
            "unexpected error message: {}",
            error.message
        );
    }

    #[tokio::test]
    async fn acquire_all_times_out_when_a_later_member_is_held() {
        let locks = ThreadLifecycleLocks::new();
        let first = ThreadId::new();
        let second = ThreadId::new();
        let _held = locks.acquire(second, "test").await.expect("lock");
        let error = locks
            .acquire_all_with_timeout(
                [first, second],
                "agent/delete",
                Duration::from_millis(10),
                Duration::from_secs(60),
            )
            .await
            .expect_err("a held subtree member must time out");
        assert!(
            error.message.contains("thread lifecycle lock (agent/delete)"),
            "unexpected error message: {}",
            error.message
        );
    }
}
