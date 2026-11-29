//! Coalesce concurrent work that shares a key.
//!
//! The first caller for a key runs the work and broadcasts its result; callers
//! that arrive while it is in flight wait for that result instead of running the
//! work again. Different keys never block each other, and no lock is ever held
//! across an `.await`.

use std::collections::HashMap;
use std::future::Future;
use std::hash::Hash;
use std::sync::Arc;
use std::sync::Mutex;

use tokio::sync::watch;

/// Broadcast slot for one in-flight key: `None` until the leader publishes.
type Slot<T, E> = watch::Receiver<Option<Result<Arc<T>, E>>>;

pub struct SingleFlight<K, T, E> {
    in_flight: Mutex<HashMap<K, Slot<T, E>>>,
}

impl<K, T, E> Default for SingleFlight<K, T, E> {
    fn default() -> Self {
        Self {
            in_flight: Mutex::new(HashMap::new()),
        }
    }
}

impl<K, T, E> SingleFlight<K, T, E>
where
    K: Eq + Hash + Clone + Send,
    T: Send + Sync,
    E: Clone + Send + Sync,
{
    /// Run `load` once per in-flight `key`, sharing the result with waiters.
    ///
    /// The first caller becomes the leader and runs `load`; later callers wait
    /// on a broadcast receiver. Waiters receive a clone of the leader's
    /// `Result`, so both success and error are shared. If the leader is dropped
    /// before publishing (panic or cancellation), its slot is removed and a
    /// waiter retries as the new leader, so no caller hangs and no key stays
    /// poisoned by a failed attempt.
    pub async fn run<F, Fut>(&self, key: K, load: F) -> Result<Arc<T>, E>
    where
        F: FnOnce() -> Fut,
        Fut: Future<Output = Result<T, E>>,
    {
        loop {
            // Register as the leader, or clone the in-flight receiver to wait
            // on. The map lock is released before any `.await`.
            let (lead_tx, mut rx) = {
                let mut map = self.lock();
                match map.get(&key) {
                    Some(existing) => (None, existing.clone()),
                    None => {
                        let (tx, rx) = watch::channel(None);
                        map.insert(key.clone(), rx.clone());
                        (Some(tx), rx)
                    }
                }
            };

            let Some(tx) = lead_tx else {
                // Waiter. A `None` here means the leader went away without
                // publishing; drop the stale slot and retry as the new leader.
                match wait_for_result(&mut rx).await {
                    Some(result) => return result,
                    None => {
                        self.remove_if_same(&key, &rx);
                        continue;
                    }
                }
            };

            // Leader. The guard removes the slot on drop, so a panic or a
            // cancelled future cannot leave the key stuck in flight.
            let guard = LeaderGuard {
                in_flight: &self.in_flight,
                key: key.clone(),
                rx: rx.clone(),
            };
            let result = load().await.map(Arc::new);
            tx.send_replace(Some(result.clone()));
            drop(guard);
            return result;
        }
    }

    fn lock(&self) -> std::sync::MutexGuard<'_, HashMap<K, Slot<T, E>>> {
        self.in_flight
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
    }

    fn remove_if_same(&self, key: &K, rx: &Slot<T, E>) {
        let mut map = self.lock();
        if map.get(key).is_some_and(|slot| slot.same_channel(rx)) {
            map.remove(key);
        }
    }
}

async fn wait_for_result<T, E>(rx: &mut Slot<T, E>) -> Option<Result<Arc<T>, E>>
where
    T: Send + Sync,
    E: Clone + Send + Sync,
{
    loop {
        // Clone the published value out so the watch read guard is never held
        // across `.await`.
        let published = (*rx.borrow()).clone();
        if let Some(result) = published {
            return Some(result);
        }
        // `changed()` returns `Err` only when the leader's sender was dropped
        // without publishing (panic or cancellation).
        if rx.changed().await.is_err() {
            return None;
        }
    }
}

struct LeaderGuard<'a, K, T, E>
where
    K: Eq + Hash,
{
    in_flight: &'a Mutex<HashMap<K, Slot<T, E>>>,
    key: K,
    rx: Slot<T, E>,
}

impl<K, T, E> Drop for LeaderGuard<'_, K, T, E>
where
    K: Eq + Hash,
{
    fn drop(&mut self) {
        let mut map = self
            .in_flight
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        if map
            .get(&self.key)
            .is_some_and(|slot| slot.same_channel(&self.rx))
        {
            map.remove(&self.key);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::AtomicUsize;
    use std::sync::atomic::Ordering;
    use tokio::sync::Barrier;

    #[tokio::test]
    async fn concurrent_same_key_runs_load_once_and_shares_result() {
        let single = Arc::new(SingleFlight::<String, usize, String>::default());
        let calls = Arc::new(AtomicUsize::new(0));
        let barrier = Arc::new(Barrier::new(8));

        let handles: Vec<_> = (0..8)
            .map(|_| {
                let single = Arc::clone(&single);
                let calls = Arc::clone(&calls);
                let barrier = Arc::clone(&barrier);
                tokio::spawn(async move {
                    // All eight arrive together, so the first registers before
                    // the rest read the map.
                    barrier.wait().await;
                    let result = single
                        .run("k".to_string(), || async {
                            calls.fetch_add(1, Ordering::SeqCst);
                            tokio::task::yield_now().await;
                            Ok::<_, String>(7usize)
                        })
                        .await
                        .expect("load should succeed");
                    *result
                })
            })
            .collect();

        let mut results = Vec::new();
        for handle in handles {
            results.push(handle.await.expect("task should join"));
        }
        assert_eq!(calls.load(Ordering::SeqCst), 1, "load must run exactly once");
        assert!(results.iter().all(|value| *value == 7));
    }

    #[tokio::test]
    async fn different_keys_load_independently() {
        let single = Arc::new(SingleFlight::<String, usize, String>::default());
        let calls = Arc::new(AtomicUsize::new(0));

        let a = {
            let single = Arc::clone(&single);
            let calls = Arc::clone(&calls);
            tokio::spawn(async move {
                *single
                    .run("a".to_string(), || async {
                        calls.fetch_add(1, Ordering::SeqCst);
                        Ok::<_, String>(1usize)
                    })
                    .await
                    .expect("a loads")
            })
        };
        let b = {
            let single = Arc::clone(&single);
            let calls = Arc::clone(&calls);
            tokio::spawn(async move {
                *single
                    .run("b".to_string(), || async {
                        calls.fetch_add(1, Ordering::SeqCst);
                        Ok::<_, String>(2usize)
                    })
                    .await
                    .expect("b loads")
            })
        };
        assert_eq!(a.await.expect("a joins"), 1);
        assert_eq!(b.await.expect("b joins"), 2);
        assert_eq!(calls.load(Ordering::SeqCst), 2, "each key loads once");
    }

    #[tokio::test]
    async fn failure_is_shared_and_retried_by_the_next_caller() {
        let single = SingleFlight::<String, usize, String>::default();
        let first = single
            .run("k".to_string(), || async { Err::<usize, _>("boom".to_string()) })
            .await;
        assert_eq!(first.expect_err("first fails"), "boom");
        // The failed slot was removed, so a retry runs the load again and can
        // succeed instead of being poisoned by the earlier failure.
        let second = single
            .run("k".to_string(), || async { Ok::<_, String>(5usize) })
            .await;
        assert_eq!(*second.expect("retry succeeds"), 5);
    }

    #[tokio::test]
    async fn cancelled_leader_cleans_up_and_next_caller_succeeds() {
        let single = Arc::new(SingleFlight::<String, usize, String>::default());
        let started = Arc::new(tokio::sync::Notify::new());

        // Spawn a leader that registers, signals, then blocks forever. Aborting
        // it drops the future mid-load, exercising the guard's cleanup path.
        let leader = {
            let single = Arc::clone(&single);
            let started = Arc::clone(&started);
            tokio::spawn(async move {
                single
                    .run("k".to_string(), || async move {
                        started.notify_one();
                        std::future::pending::<()>().await;
                        Ok::<_, String>(0usize)
                    })
                    .await
            })
        };
        started.notified().await;
        // Let the load future actually start before we abort.
        tokio::task::yield_now().await;
        leader.abort();
        let _ = leader.await;

        // The abandoned slot was removed, so a fresh call runs its own load and
        // is not stuck waiting on a dead leader.
        let value = tokio::time::timeout(
            std::time::Duration::from_secs(5),
            single.run("k".to_string(), || async { Ok::<_, String>(9usize) }),
        )
        .await
        .expect("next caller must not hang")
        .expect("next caller succeeds");
        assert_eq!(*value, 9);
    }
}
