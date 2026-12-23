//! Process-wide inbound routing.
//!
//! `lark-cli` permits exactly one `event consume` subscriber per app: multiple
//! consumers split event delivery instead of broadcasting, so a per-session
//! consumer loses messages. This module owns the single consumer per app and
//! routes each decoded message to the one MCP session (thread) that should
//! receive it.
//!
//! Routing facts:
//! - A Feishu chat is pinned to exactly one Morpheus thread in `chat_routes`,
//!   persisted in SQLite so routing survives a restart.
//! - When a chat has no pin yet, the message goes to the single thread currently
//!   registered for that app and the pin is created. If more than one thread is
//!   registered for the app, the message is logged and dropped rather than
//!   broadcast (broadcast would re-introduce duplicate delivery).
//! - A consumer is a **service-level** inbound channel for an app, not a
//!   session-scoped resource: it is driven by the persisted `thread_bindings`
//!   (the authoritative fact source), so it keeps running while a thread's MCP
//!   session is offline and stops only when the app is no longer bound at all.
//!   MCP sessions only decide the current delivery target.
//! - When a routed thread has no live peer, the message is buffered in
//!   `pending_inputs` and delivered on the thread's next registration, so
//!   session churn never loses inbound messages.

use std::collections::HashMap;
use std::collections::HashSet;
use std::future::Future;
use std::pin::Pin;
use std::sync::Arc;
use std::sync::Mutex;

use rmcp::model::CustomNotification;
use rmcp::model::ServerNotification;
use rmcp::service::Peer;
use rmcp::service::RoleServer;

use crate::events::InboundMessage;
use crate::events::notification_params;
use crate::store::Store;
use crate::subscription::MCP_INPUT_METHOD;
use crate::subscription::Subscriber;

/// Delay before a consumer that exited on its own is reconciled (and respawned
/// if its app still has registered threads). Bounds restart churn while still
/// recovering without waiting for a new session to register.
#[cfg(not(test))]
const CONSUMER_RESPAWN_DELAY: std::time::Duration = std::time::Duration::from_secs(30);
#[cfg(test)]
const CONSUMER_RESPAWN_DELAY: std::time::Duration = std::time::Duration::from_millis(1);

/// Where a routed message is delivered. The real implementation wraps an MCP
/// `Peer`; tests use a recording sink so routing can be verified without a live
/// session.
pub trait Delivery: Send + Sync + 'static {
    fn deliver<'a>(
        &'a self,
        thread_id: &'a str,
        message: &'a InboundMessage,
    ) -> Pin<Box<dyn Future<Output = bool> + Send + 'a>>;
}

impl Delivery for Peer<RoleServer> {
    fn deliver<'a>(
        &'a self,
        thread_id: &'a str,
        message: &'a InboundMessage,
    ) -> Pin<Box<dyn Future<Output = bool> + Send + 'a>> {
        Box::pin(async move {
            // The target thread rides on `params.threadId` so a shared push
            // channel routes to the right thread; a per-thread session ignores
            // it and delivers to its owning thread. (rmcp 0.15 drops
            // `params._meta` when deserializing custom server notifications, so
            // we use a plain param field that survives the real path.)
            let params = notification_params(message, thread_id);
            let notification = CustomNotification::new(MCP_INPUT_METHOD, Some(params));
            self.send_notification(ServerNotification::CustomNotification(notification))
                .await
                .is_ok()
        })
    }
}

/// Opaque identity handle for one session's delivery sink. `Drop` presents it
/// to [`InboundRouter::unregister_thread`], which removes the peer only if the
/// handle still matches, so an old session never deletes a newer one.
pub struct SessionHandle {
    delivery: Arc<dyn Delivery>,
}

/// Spawns the single per-app `event consume` consumer. Injectable so tests can
/// count spawns without launching a real `lark-cli` child.
trait ConsumerSpawner: Send + Sync + 'static {
    fn spawn(
        &self,
        router: Arc<InboundRouter>,
        app_id: Option<String>,
        profile: Option<String>,
    ) -> Subscriber;
}

/// Default spawner: launches the real consumer loop.
struct RealConsumerSpawner;

impl ConsumerSpawner for RealConsumerSpawner {
    fn spawn(
        &self,
        router: Arc<InboundRouter>,
        app_id: Option<String>,
        profile: Option<String>,
    ) -> Subscriber {
        Subscriber::spawn(router, app_id, profile)
    }
}

struct RegisteredPeer {
    app_id: Option<String>,
    /// `lark-cli` profile name for this app (a created app's unique name, or
    /// the app id). Consumers target it with `--profile`.
    profile: Option<String>,
    delivery: Arc<dyn Delivery>,
}

/// Key a consumer is spawned under: the app plus the `lark-cli` profile name it
/// runs as. Two threads on the same app id but different profiles (a created
/// app's unique name vs the app id) must not share a consumer.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
struct ConsumerKey {
    app_id: String,
    profile: Option<String>,
}

impl ConsumerKey {
    /// Canonicalize a `(app_id, profile)` pair. An unset profile means "use the
    /// app id as the profile", so both sources (the DB cache and live peers)
    /// produce the same key for the same app and never spawn two consumers.
    fn new(app_id: String, profile: Option<String>) -> Self {
        let profile = Some(profile.unwrap_or_else(|| app_id.clone()));
        Self { app_id, profile }
    }
}

pub struct InboundRouter {
    store: Arc<Store>,
    peers: Mutex<HashMap<String, RegisteredPeer>>,
    /// The single global push channel, if one is currently connected.
    ///
    /// A dedicated "push" MCP session (one per app-server process, independent
    /// of any thread's lifetime) registers here. When present it is the sole
    /// delivery target for inbound messages: pushes carry `_meta.threadId` and
    /// the app-server routes them, so per-thread peers never receive a push
    /// (which would double-deliver). When absent, delivery falls back to a
    /// thread's own peer, then to `pending_inputs`.
    push_peer: Mutex<Option<Arc<dyn Delivery>>>,
    /// Single consumer per `(app_id, profile)` key. `None` (the CLI default profile) is
    /// deliberately never a key: unbound threads do not register a consumer, so
    /// the default profile and an explicit `--profile <that app>` can never both
    /// subscribe to the same app and split delivery.
    consumers: Mutex<HashMap<ConsumerKey, Subscriber>>,
    /// Cache of the apps bound in `state.db` (`thread_bindings`), the
    /// authoritative fact source. Refreshed from the DB at startup and after a
    /// successful bind; used only so the hot register/unregister path can
    /// reconcile synchronously without an async DB read under a lock. It is
    /// never an independent source of truth: every entry originates from the DB.
    bound_apps: Mutex<HashSet<ConsumerKey>>,
    /// Threads with a pending-flush task currently running, so two rapid
    /// registrations cannot both read and re-deliver the same buffered rows.
    flushing: Mutex<HashSet<String>>,
    spawner: Arc<dyn ConsumerSpawner>,
}

impl InboundRouter {
    pub fn new(store: Arc<Store>) -> Self {
        Self::with_spawner(store, Arc::new(RealConsumerSpawner))
    }

    fn with_spawner(store: Arc<Store>, spawner: Arc<dyn ConsumerSpawner>) -> Self {
        Self {
            store,
            peers: Mutex::new(HashMap::new()),
            push_peer: Mutex::new(None),
            consumers: Mutex::new(HashMap::new()),
            bound_apps: Mutex::new(HashSet::new()),
            flushing: Mutex::new(HashSet::new()),
            spawner,
        }
    }

    /// Register (or re-target) a thread's peer and make sure a consumer exists
    /// for its app. Re-targeting an existing thread replaces its app/peer and
    /// returns a handle the caller must present on unregister.
    ///
    /// Unbound threads (`app_id == None`) are not registered: the default CLI
    /// profile is not a distinct app, so subscribing to it would double-subscribe
    /// a real app and split delivery. They also have nothing to consume yet.
    pub fn register_thread(
        self: &Arc<Self>,
        thread_id: &str,
        app_id: Option<String>,
        profile: Option<String>,
        peer: Peer<RoleServer>,
    ) -> Option<SessionHandle> {
        self.register_thread_delivery(thread_id, app_id, profile, Arc::new(peer))
    }

    fn register_thread_delivery(
        self: &Arc<Self>,
        thread_id: &str,
        app_id: Option<String>,
        profile: Option<String>,
        delivery: Arc<dyn Delivery>,
    ) -> Option<SessionHandle> {
        // Unbound: no app to consume, and the default profile is not a separate
        // app. Registering it would re-introduce split delivery.
        app_id.as_ref()?;
        let handle = SessionHandle { delivery };
        {
            let Ok(mut peers) = self.peers.lock() else {
                tracing::error!("inbound router peer lock poisoned");
                return None;
            };
            peers.insert(
                thread_id.to_string(),
                RegisteredPeer {
                    app_id,
                    profile,
                    delivery: Arc::clone(&handle.delivery),
                },
            );
        }
        self.reconcile_consumers();
        // Deliver anything buffered while this thread was offline.
        self.spawn_flush_pending(thread_id, Arc::clone(&handle.delivery));
        Some(handle)
    }

    /// Test-only seam: register a thread with a recording delivery sink.
    #[cfg(test)]
    fn register_test_thread(
        self: &Arc<Self>,
        thread_id: &str,
        app_id: Option<String>,
        delivery: Arc<dyn Delivery>,
    ) -> Option<SessionHandle> {
        self.register_thread_delivery(thread_id, app_id, None, delivery)
    }

    /// Register the single global push channel.
    ///
    /// Called when a dedicated "push" MCP session connects. Replaces any
    /// previous channel (a reconnect supersedes the old one) and then flushes
    /// every offline-buffered message through it, grouped by the thread each
    /// message is pinned to. Flushing here does not need the target thread to be
    /// loaded: the push carries `_meta.threadId` and the app-server loads the
    /// thread if needed.
    pub fn register_push_peer(self: &Arc<Self>, delivery: Arc<dyn Delivery>) {
        if let Ok(mut guard) = self.push_peer.lock() {
            *guard = Some(Arc::clone(&delivery));
        }
        self.spawn_flush_all_pending(delivery);
    }

    /// Clear the global push channel if it is still `delivery` (so a stale
    /// sender never removes a newer reconnected channel).
    pub fn clear_push_peer_if(&self, delivery: &Arc<dyn Delivery>) {
        if let Ok(mut guard) = self.push_peer.lock()
            && guard
                .as_ref()
                .is_some_and(|current| Arc::ptr_eq(current, delivery))
        {
            *guard = None;
        }
    }

    /// Flush all offline-buffered messages through the global push channel,
    /// grouped by the thread each is pinned to.
    fn spawn_flush_all_pending(self: &Arc<Self>, delivery: Arc<dyn Delivery>) {
        let router = Arc::clone(self);
        tokio::spawn(async move {
            let threads = match router.store.pending_input_threads().await {
                Ok(threads) => threads,
                Err(err) => {
                    tracing::warn!(error = %err, "failed to list threads with buffered inbound messages");
                    return;
                }
            };
            let mut delivered_total = 0usize;
            for thread_id in &threads {
                // Serialize against a concurrent per-thread flush for the same
                // thread so rows are never read and delivered twice.
                {
                    let Ok(mut flushing) = router.flushing.lock() else {
                        continue;
                    };
                    if !flushing.insert(thread_id.clone()) {
                        continue;
                    }
                }
                delivered_total += router.flush_pending(thread_id, Arc::clone(&delivery)).await;
                if let Ok(mut flushing) = router.flushing.lock() {
                    flushing.remove(thread_id);
                }
            }
            tracing::info!(
                threads = threads.len(),
                delivered = delivered_total,
                "flushed buffered inbound messages through global push channel"
            );
        });
    }

    /// Test-only seam: register a thread under an explicit `(app_id, profile)`.
    #[cfg(test)]
    fn register_test_thread_profile(
        self: &Arc<Self>,
        thread_id: &str,
        app_id: Option<String>,
        profile: Option<String>,
        delivery: Arc<dyn Delivery>,
    ) -> Option<SessionHandle> {
        self.register_thread_delivery(thread_id, app_id, profile, delivery)
    }

    /// Drop a thread's peer so no further messages are pushed to it. The
    /// consumer is only stopped when no thread needs its app anymore. Only
    /// removes the peer if it is still the one `handle` refers to, so a stale
    /// session (one that reconnected under the same thread id) never deletes a
    /// newer peer.
    pub fn unregister_thread(self: &Arc<Self>, thread_id: &str, handle: &SessionHandle) {
        {
            let Ok(mut peers) = self.peers.lock() else {
                return;
            };
            let Some(entry) = peers.get(thread_id) else {
                return;
            };
            if !Arc::ptr_eq(&entry.delivery, &handle.delivery) {
                return;
            }
            peers.remove(thread_id);
        }
        self.reconcile_consumers();
    }

    /// Ensure exactly one consumer per app that is bound in `state.db` or has a
    /// registered thread, and stop consumers for apps that are no longer bound.
    ///
    /// The wanted set is `bound_apps ∪ peers`, so a session going away never
    /// tears down an app's inbound channel; only the app ceasing to be bound
    /// (removed from `bound_apps`, which mirrors `thread_bindings`) drops it.
    fn reconcile_consumers(self: &Arc<Self>) {
        let Ok(mut consumers) = self.consumers.lock() else {
            return;
        };
        let mut wanted: HashSet<ConsumerKey> = HashSet::new();
        if let Ok(bound) = self.bound_apps.lock() {
            wanted.extend(bound.iter().cloned());
        }
        // Also keep consumers for apps that have a live peer but are not (yet)
        // persisted, so registration before the binding write still spawns.
        {
            let Ok(peers) = self.peers.lock() else {
                return;
            };
            for entry in peers.values() {
                if let Some(app_id) = entry.app_id.clone() {
                    wanted.insert(ConsumerKey::new(app_id, entry.profile.clone()));
                }
            }
        }
        // Drop finished consumers so a new registration respawns instead of
        // being blocked forever by a stale (dead) handle.
        consumers.retain(|key, subscriber| wanted.contains(key) && !subscriber.is_finished());
        for key in wanted {
            if consumers.contains_key(&key) {
                continue;
            }
            let subscriber = self.spawner.spawn(
                Arc::clone(self),
                Some(key.app_id.clone()),
                key.profile.clone(),
            );
            tracing::info!(
                app = %key.app_id,
                "started inbound Lark consumer"
            );
            consumers.insert(key, subscriber);
        }
    }

    /// Refresh the bound-app cache from `state.db` and reconcile consumers.
    /// Called once at startup (so inbound push works before the first session
    /// registers) and after a successful bind. This is the only writer of the
    /// cache, so `state.db` stays the single authoritative source.
    pub async fn refresh_bound_apps(self: &Arc<Self>) {
        let apps = match self.store.list_bound_apps().await {
            Ok(apps) => apps,
            Err(err) => {
                tracing::warn!(error = %err, "failed to read bound apps; keeping current consumers");
                return;
            }
        };
        let refreshed: HashSet<ConsumerKey> = apps
            .into_iter()
            .map(|(app_id, profile)| ConsumerKey::new(app_id, profile))
            .collect();
        if let Ok(mut bound) = self.bound_apps.lock() {
            *bound = refreshed;
        }
        self.reconcile_consumers();
    }

    /// Called by a consumer supervisor when it has stopped (restart budget
    /// spent). Schedules a delayed reconcile so the app is rebuilt even if no
    /// new session registers; if a newer consumer already exists, reconcile
    /// leaves it alone.
    ///
    /// The delayed task is best-effort: if the runtime is shutting down the
    /// `tokio::spawn` may never run, and if the app's last thread left in the
    /// meantime reconcile is a no-op (nothing to rebuild). Both are harmless.
    pub fn on_consumer_stopped(self: &Arc<Self>, app_id: Option<String>, profile: Option<String>) {
        let router = Arc::clone(self);
        tokio::spawn(async move {
            tokio::time::sleep(CONSUMER_RESPAWN_DELAY).await;
            if let Some(app_id) = app_id {
                let key = ConsumerKey::new(app_id, profile);
                // Only drop the handle if it is the one that actually finished;
                // a concurrently spawned replacement must survive.
                if let Ok(mut consumers) = router.consumers.lock()
                    && consumers.get(&key).is_some_and(Subscriber::is_finished)
                {
                    consumers.remove(&key);
                }
            }
            router.reconcile_consumers();
        });
    }

    /// Route one inbound message to its thread's peer. Returns `true` when the
    /// notification was delivered to a live peer or durably queued for later
    /// delivery (thread offline or peer dead); `false` only when it cannot be
    /// routed at all (no chat id / no pin resolvable).
    pub async fn dispatch(
        self: &Arc<Self>,
        app_id: Option<&str>,
        message: &InboundMessage,
    ) -> bool {
        let Some(chat_id) = message.chat_id.as_deref() else {
            tracing::warn!(
                input_id = %message.input_id,
                "inbound Lark message has no chat_id; cannot route, dropping"
            );
            return false;
        };

        let thread_id = match self.resolve_thread(chat_id, app_id).await {
            Some(thread_id) => thread_id,
            None => return false,
        };

        // Prefer the single global push channel. When it is present it is the
        // only delivery target: pushes carry `_meta.threadId` and the app-server
        // routes them, so we must NOT also push to the per-thread peer (that
        // would deliver the same message twice).
        let push_peer = self
            .push_peer
            .lock()
            .ok()
            .and_then(|guard| guard.as_ref().cloned());
        if let Some(push_peer) = push_peer {
            if push_peer.deliver(&thread_id, message).await {
                tracing::debug!(
                    chat_id = %chat_id,
                    thread_id = %thread_id,
                    input_id = %message.input_id,
                    "delivered inbound Lark message via global push channel"
                );
                return true;
            }
            // The global channel went away mid-send. Drop it so later messages
            // skip it, then fall back to the thread peer / offline queue.
            tracing::warn!(
                chat_id = %chat_id,
                thread_id = %thread_id,
                "global push channel delivery failed; clearing and falling back"
            );
            self.clear_push_peer_if(&push_peer);
        }

        let target = {
            let Ok(peers) = self.peers.lock() else {
                return false;
            };
            peers.get(&thread_id).map(|entry| SessionHandle {
                delivery: Arc::clone(&entry.delivery),
            })
        };
        let Some(handle) = target else {
            // The pin exists but that thread is not connected right now. Keep
            // the pin and buffer the message so it is delivered when the thread
            // reconnects (session unload / restart / idle release).
            self.queue_offline(chat_id, app_id, message).await;
            tracing::info!(
                chat_id = %chat_id,
                thread_id = %thread_id,
                input_id = %message.input_id,
                "inbound Lark message routed to an offline thread; queued for delivery"
            );
            return true;
        };

        if handle.delivery.deliver(&thread_id, message).await {
            tracing::debug!(
                chat_id = %chat_id,
                thread_id = %thread_id,
                input_id = %message.input_id,
                "delivered inbound Lark message"
            );
            true
        } else {
            tracing::warn!(
                chat_id = %chat_id,
                thread_id = %thread_id,
                "failed to deliver inbound Lark message; dropping peer and queuing"
            );
            // Buffer the message BEFORE dropping the peer: dropping the last
            // thread for an app can reclaim the consumer, which aborts this very
            // task via `Subscriber::Drop`; if that happened first the await below
            // could be cancelled and the message lost.
            self.queue_offline(chat_id, app_id, message).await;
            // The peer is dead; drop it so later messages skip it and the
            // consumer is reclaimed if this was the last thread. Only remove if
            // the same session is still registered (a reconnect may have
            // replaced it).
            self.unregister_thread(&thread_id, &handle);
            true
        }
    }

    /// Buffer an inbound message for a thread that is currently offline. Best
    /// effort: a persistence failure is logged, and the message is still
    /// reported as accepted (the consumer must not treat it as fatal).
    async fn queue_offline(&self, chat_id: &str, app_id: Option<&str>, message: &InboundMessage) {
        let payload = match serde_json::to_string(message) {
            Ok(payload) => payload,
            Err(err) => {
                tracing::warn!(
                    input_id = %message.input_id,
                    error = %err,
                    "failed to serialize inbound message for offline queue"
                );
                return;
            }
        };
        if let Err(err) = self
            .store
            .insert_pending_input(&message.input_id, chat_id, app_id, &payload)
            .await
        {
            tracing::warn!(
                input_id = %message.input_id,
                error = %err,
                "failed to persist inbound message for offline thread"
            );
        }
    }

    /// Deliver messages buffered for `thread_id` while it was offline, in order.
    /// Runs as a spawned task so registration stays synchronous. Each delivered
    /// message is marked so it is never replayed; a delivery failure stops the
    /// flush and leaves the rest buffered for the next registration.
    fn spawn_flush_pending(self: &Arc<Self>, thread_id: &str, delivery: Arc<dyn Delivery>) {
        // One flush per thread at a time; a second registration while a flush is
        // already running is a no-op (the running flush delivers to whichever
        // peer is current). This prevents two flushes from reading and
        // re-delivering the same undelivered rows.
        match self.flushing.lock() {
            Ok(mut flushing) => {
                if !flushing.insert(thread_id.to_string()) {
                    return;
                }
            }
            Err(_) => return,
        }
        let router = Arc::clone(self);
        let thread_id = thread_id.to_string();
        tokio::spawn(async move {
            let _ = router.flush_pending(&thread_id, delivery).await;
            if let Ok(mut flushing) = router.flushing.lock() {
                flushing.remove(&thread_id);
            }
        });
    }

    /// Deliver buffered messages for one thread; returns how many were marked
    /// delivered. A delivery failure stops the flush and leaves the rest
    /// buffered for the next registration.
    async fn flush_pending(&self, thread_id: &str, delivery: Arc<dyn Delivery>) -> usize {
        let pending = match self.store.take_pending_inputs_for_thread(thread_id).await {
            Ok(pending) => pending,
            Err(err) => {
                tracing::warn!(thread_id = %thread_id, error = %err, "failed to read buffered inbound messages");
                return 0;
            }
        };
        let mut delivered = Vec::new();
        for (input_id, payload) in pending {
            let Ok(message) = serde_json::from_str::<InboundMessage>(&payload) else {
                // A corrupt row can never be delivered; mark it so it does not
                // block the queue forever.
                tracing::warn!(input_id = %input_id, "dropping unparseable buffered inbound message");
                delivered.push(input_id);
                continue;
            };
            if delivery.deliver(thread_id, &message).await {
                delivered.push(input_id);
            } else {
                // Peer went away mid-flush; leave the rest buffered.
                break;
            }
        }
        let count = delivered.len();
        if let Err(err) = self.store.mark_inputs_delivered(&delivered).await {
            tracing::warn!(thread_id = %thread_id, error = %err, "failed to mark buffered messages delivered");
        }
        count
    }

    /// Resolve the Morpheus thread for a chat, pinning it on first sight.
    async fn resolve_thread(
        self: &Arc<Self>,
        chat_id: &str,
        app_id: Option<&str>,
    ) -> Option<String> {
        match self.store.get_chat_route(chat_id).await {
            Ok(Some(route)) => {
                // A chat can be visible to several bots (different apps bound
                // to different threads). The pin is keyed by chat_id, so make
                // sure the event's app actually owns that pin before routing;
                // otherwise a second bot's message would land in the first
                // bot's thread. Rows written before app_id was recorded keep
                // working (app_id is NULL).
                if let (Some(route_app), Some(event_app)) = (route.app_id.as_deref(), app_id)
                    && route_app != event_app
                {
                    tracing::warn!(
                        chat_id = %chat_id,
                        route_app = %route_app,
                        event_app = %event_app,
                        thread_id = %route.thread_id,
                        "chat pin belongs to a different app; refusing to route"
                    );
                    return None;
                }
                return Some(route.thread_id);
            }
            Ok(None) => {}
            Err(err) => {
                tracing::warn!(chat_id = %chat_id, error = %err, "failed to read chat route");
                // Do not fail-open: if we cannot read the pin, refuse rather
                // than risk re-pinning an existing chat to a different thread.
                return None;
            }
        }

        let thread_id = self.unique_thread_for_app(app_id)?;
        match self
            .store
            .upsert_chat_route(chat_id, &thread_id, app_id)
            .await
        {
            Ok(true) => tracing::info!(
                chat_id = %chat_id,
                thread_id = %thread_id,
                "pinned Feishu chat to thread"
            ),
            Ok(false) => tracing::info!(
                chat_id = %chat_id,
                thread_id = %thread_id,
                "chat already pinned to a thread"
            ),
            Err(err) => {
                tracing::warn!(chat_id = %chat_id, error = %err, "failed to persist chat route")
            }
        }
        Some(thread_id)
    }

    /// The single thread registered for `app_id`, if exactly one exists. Returns
    /// `None` when zero or multiple threads match, so ambiguous chats are never
    /// guessed or broadcast. Unbound (`None`) app ids never match, since such
    /// threads are not registered.
    fn unique_thread_for_app(&self, app_id: Option<&str>) -> Option<String> {
        let app_id = app_id?;
        let Ok(peers) = self.peers.lock() else {
            return None;
        };
        let mut matches = peers
            .iter()
            .filter(|(_, entry)| entry.app_id.as_deref() == Some(app_id))
            .map(|(thread_id, _)| thread_id.clone());
        let first = matches.next()?;
        if matches.next().is_some() {
            tracing::warn!(
                app = %app_id,
                "inbound Lark message has no chat route and multiple threads are registered; \
                 not broadcasting"
            );
            return None;
        }
        Some(first)
    }

    #[cfg(test)]
    fn consumer_count(&self) -> usize {
        self.consumers.lock().map(|guard| guard.len()).unwrap_or(0)
    }

    #[cfg(test)]
    fn has_peer(&self, thread_id: &str) -> bool {
        self.peers
            .lock()
            .map(|peers| peers.contains_key(thread_id))
            .unwrap_or(false)
    }

    /// Whether a global push peer is currently registered.
    ///
    /// Gated behind `test-support` so integration tests can observe
    /// registration over a real transport without exposing the peer itself.
    #[cfg(any(test, feature = "test-support"))]
    pub fn has_push_peer(&self) -> bool {
        self.push_peer
            .lock()
            .map(|guard| guard.is_some())
            .unwrap_or(false)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::AtomicBool;
    use std::sync::atomic::AtomicUsize;
    use std::sync::atomic::Ordering;

    /// Records delivered messages per thread so tests can assert exactly one
    /// thread received a message.
    #[derive(Default)]
    struct RecordingDelivery {
        delivered: Mutex<Vec<String>>,
        delivered_threads: Mutex<Vec<(String, String)>>,
        healthy: AtomicBool,
    }

    impl RecordingDelivery {
        fn healthy() -> Arc<Self> {
            let sink = Arc::new(Self::default());
            sink.healthy.store(true, Ordering::SeqCst);
            sink
        }

        fn broken() -> Arc<Self> {
            Arc::new(Self::default())
        }

        fn delivered(&self) -> Vec<String> {
            self.delivered.lock().unwrap().clone()
        }

        fn delivered_thread_pairs(&self) -> Vec<(String, String)> {
            self.delivered_threads.lock().unwrap().clone()
        }
    }

    impl Delivery for RecordingDelivery {
        fn deliver<'a>(
            &'a self,
            thread_id: &'a str,
            message: &'a InboundMessage,
        ) -> Pin<Box<dyn Future<Output = bool> + Send + 'a>> {
            Box::pin(async move {
                if !self.healthy.load(Ordering::SeqCst) {
                    return false;
                }
                self.delivered_threads
                    .lock()
                    .unwrap()
                    .push((thread_id.to_string(), message.input_id.clone()));
                self.delivered
                    .lock()
                    .unwrap()
                    .push(message.input_id.clone());
                true
            })
        }
    }

    /// Counts consumer spawns; returns a no-op Subscriber-backed handle by
    /// spawning a task that stays alive (models a running consumer).
    struct CountingSpawner {
        spawns: Arc<AtomicUsize>,
        /// When true, spawned handles are already finished (models a consumer
        /// that exhausted its restart budget).
        finished: bool,
    }

    impl ConsumerSpawner for CountingSpawner {
        fn spawn(
            &self,
            _router: Arc<InboundRouter>,
            _app_id: Option<String>,
            _profile: Option<String>,
        ) -> Subscriber {
            self.spawns.fetch_add(1, Ordering::SeqCst);
            if self.finished {
                Subscriber::idle()
            } else {
                Subscriber::live()
            }
        }
    }

    fn spawner() -> (Arc<CountingSpawner>, Arc<AtomicUsize>) {
        let spawns = Arc::new(AtomicUsize::new(0));
        (
            Arc::new(CountingSpawner {
                spawns: Arc::clone(&spawns),
                finished: false,
            }),
            spawns,
        )
    }

    fn inbound(input_id: &str, chat_id: Option<&str>) -> InboundMessage {
        InboundMessage {
            input_id: input_id.to_string(),
            chat_id: chat_id.map(str::to_string),
            text: format!("{{\"text\":\"{input_id}\"}}"),
            content: serde_json::json!({}),
            reply_to: None,
            root_id: None,
        }
    }

    async fn router_with(spawner: Arc<CountingSpawner>) -> (Arc<InboundRouter>, Arc<Store>) {
        let store = Arc::new(Store::open_in_memory().await.unwrap());
        let router = Arc::new(InboundRouter::with_spawner(Arc::clone(&store), spawner));
        (router, store)
    }

    #[tokio::test]
    async fn many_sessions_share_one_consumer_per_app() {
        let (spawner, spawns) = spawner();
        let (router, _store) = router_with(spawner).await;

        let g1 = router
            .register_test_thread("t1", Some("cli_a".into()), RecordingDelivery::healthy())
            .unwrap();
        let g2 = router
            .register_test_thread("t2", Some("cli_a".into()), RecordingDelivery::healthy())
            .unwrap();
        let g3 = router
            .register_test_thread("t3", Some("cli_a".into()), RecordingDelivery::healthy())
            .unwrap();
        // Same app across three sessions => exactly one consumer.
        assert_eq!(spawns.load(Ordering::SeqCst), 1);

        // A different app gets its own single consumer.
        router
            .register_test_thread("t4", Some("cli_b".into()), RecordingDelivery::healthy())
            .unwrap();
        assert_eq!(spawns.load(Ordering::SeqCst), 2);

        // Removing one thread keeps the app's consumer alive.
        router.unregister_thread("t1", &g1);
        assert_eq!(spawns.load(Ordering::SeqCst), 2);
        // Removing the last thread for an app stops (and could restart) it.
        router.unregister_thread("t2", &g2);
        router.unregister_thread("t3", &g3);
        assert_eq!(router.consumer_count(), 1); // only cli_b remains
    }

    #[tokio::test]
    async fn same_app_different_profile_gets_separate_consumers() {
        let (spawner, spawns) = spawner();
        let (router, _store) = router_with(spawner).await;
        // Same app id, but two different profiles (created apps) must each get
        // their own consumer so lark-cli does not split events across them.
        router
            .register_test_thread_profile(
                "t1",
                Some("cli_a".into()),
                Some("morpheus-bot-1".into()),
                RecordingDelivery::healthy(),
            )
            .unwrap();
        router
            .register_test_thread_profile(
                "t2",
                Some("cli_a".into()),
                Some("morpheus-bot-2".into()),
                RecordingDelivery::healthy(),
            )
            .unwrap();
        assert_eq!(spawns.load(Ordering::SeqCst), 2);
        assert_eq!(router.consumer_count(), 2);
    }

    #[tokio::test]
    async fn unbound_threads_never_spawn_a_consumer() {
        let (spawner, spawns) = spawner();
        let (router, _store) = router_with(spawner).await;
        // No app => no consumer (the default CLI profile is not a distinct app).
        assert!(
            router
                .register_test_thread("t1", None, RecordingDelivery::healthy())
                .is_none()
        );
        assert_eq!(spawns.load(Ordering::SeqCst), 0);
        assert_eq!(router.consumer_count(), 0);
    }

    #[tokio::test]
    async fn stale_session_drop_does_not_delete_a_newer_peer() {
        let (spawner, _spawns) = spawner();
        let (router, _store) = router_with(spawner).await;
        // Session A registers, then reconnects as session B under the same
        // thread id.
        let old_gen = router
            .register_test_thread(
                "thread-a",
                Some("cli_a".into()),
                RecordingDelivery::healthy(),
            )
            .unwrap();
        let sink_new = RecordingDelivery::healthy();
        let _new_handle = router
            .register_test_thread("thread-a", Some("cli_a".into()), sink_new.clone())
            .unwrap();
        // Old session's Drop fires late; it must not remove the new peer.
        router.unregister_thread("thread-a", &old_gen);
        assert!(router.has_peer("thread-a"));
        // A message still reaches the new peer.
        router
            .store
            .upsert_chat_route("oc_1", "thread-a", Some("cli_a"))
            .await
            .unwrap();
        assert!(
            router
                .dispatch(Some("cli_a"), &inbound("om_1", Some("oc_1")))
                .await
        );
        assert_eq!(sink_new.delivered(), vec!["om_1".to_string()]);
    }

    #[tokio::test]
    async fn latest_registration_can_still_be_unregistered_after_retargets() {
        let (spawner, _spawns) = spawner();
        let (router, _store) = router_with(spawner).await;
        // Session retargets A -> B; the session must hold B's handle, so a
        // later unregister removes B's peer (no leaked dead peer).
        let _a = router
            .register_test_thread(
                "thread-a",
                Some("cli_a".into()),
                RecordingDelivery::healthy(),
            )
            .unwrap();
        let b = router
            .register_test_thread(
                "thread-a",
                Some("cli_b".into()),
                RecordingDelivery::healthy(),
            )
            .unwrap();
        router.unregister_thread("thread-a", &b);
        assert!(!router.has_peer("thread-a"));
        assert_eq!(router.consumer_count(), 0);
    }

    #[tokio::test]
    async fn dead_consumer_is_respawned_on_next_register() {
        let spawns = Arc::new(AtomicUsize::new(0));
        // A spawner whose Subscriber is already finished models a consumer that
        // exhausted its restart budget and exited.
        let spawner = Arc::new(CountingSpawner {
            spawns: Arc::clone(&spawns),
            finished: true,
        });
        let (router, _store) = router_with(spawner).await;
        router
            .register_test_thread("t1", Some("cli_a".into()), RecordingDelivery::healthy())
            .unwrap();
        assert_eq!(spawns.load(Ordering::SeqCst), 1);
        // CountingSpawner returns an already-finished handle, so the next
        // reconcile must treat it as dead and respawn.
        tokio::task::yield_now().await;
        router
            .register_test_thread("t2", Some("cli_a".into()), RecordingDelivery::healthy())
            .unwrap();
        assert_eq!(spawns.load(Ordering::SeqCst), 2);
    }

    #[tokio::test]
    async fn stopped_consumer_is_rebuilt_without_a_new_registration() {
        let spawns = Arc::new(AtomicUsize::new(0));
        let spawner = Arc::new(CountingSpawner {
            spawns: Arc::clone(&spawns),
            finished: true,
        });
        let (router, _store) = router_with(spawner).await;
        router
            .register_test_thread("t1", Some("cli_a".into()), RecordingDelivery::healthy())
            .unwrap();
        assert_eq!(spawns.load(Ordering::SeqCst), 1);
        // Consumer exits; the supervisor notifies the router. No new session
        // registers, yet the delayed reconcile rebuilds it.
        tokio::task::yield_now().await; // let the idle handle finish
        router.on_consumer_stopped(Some("cli_a".into()), None);
        // The test delay is 1ms; poll briefly for the respawn.
        for _ in 0..100 {
            if spawns.load(Ordering::SeqCst) >= 2 {
                break;
            }
            tokio::time::sleep(std::time::Duration::from_millis(5)).await;
        }
        assert_eq!(spawns.load(Ordering::SeqCst), 2);
    }

    #[tokio::test]
    async fn dead_last_peer_reclaims_the_consumer() {
        let (spawner, _spawns) = spawner();
        let (router, store) = router_with(spawner).await;
        router
            .register_test_thread(
                "thread-a",
                Some("cli_a".into()),
                RecordingDelivery::broken(),
            )
            .unwrap();
        store
            .upsert_chat_route("oc_1", "thread-a", Some("cli_a"))
            .await
            .unwrap();
        assert_eq!(router.consumer_count(), 1);
        // Delivery fails; the message is buffered (accepted), the dead peer is
        // removed, and it was the last thread for the app => the consumer is
        // reclaimed.
        assert!(
            router
                .dispatch(Some("cli_a"), &inbound("om_1", Some("oc_1")))
                .await
        );
        let queued = store
            .take_pending_inputs_for_thread("thread-a")
            .await
            .unwrap();
        assert_eq!(queued.len(), 1);
        assert_eq!(queued[0].0, "om_1");
        assert_eq!(router.consumer_count(), 0);
    }

    #[tokio::test]
    async fn routes_only_to_the_pinned_thread_and_never_broadcasts() {
        let (spawner, _spawns) = spawner();
        let (router, _store) = router_with(spawner).await;

        let sink_a = RecordingDelivery::healthy();
        let sink_b = RecordingDelivery::healthy();
        router.register_test_thread("thread-a", Some("cli_a".into()), sink_a.clone());
        router.register_test_thread("thread-b", Some("cli_a".into()), sink_b.clone());

        // First message for a chat is ambiguous (two threads for the app): drop.
        assert!(
            !router
                .dispatch(Some("cli_a"), &inbound("om_amb", Some("oc_1")))
                .await
        );
        assert!(sink_a.delivered().is_empty());
        assert!(sink_b.delivered().is_empty());

        // Pin the chat explicitly to thread-a, then it routes there only.
        router
            .store
            .upsert_chat_route("oc_1", "thread-a", Some("cli_a"))
            .await
            .unwrap();
        assert!(
            router
                .dispatch(Some("cli_a"), &inbound("om_1", Some("oc_1")))
                .await
        );
        assert_eq!(sink_a.delivered(), vec!["om_1".to_string()]);
        assert!(sink_b.delivered().is_empty());
    }

    #[tokio::test]
    async fn pins_a_new_chat_to_the_single_thread_for_its_app() {
        let (spawner, _spawns) = spawner();
        let (router, store) = router_with(spawner).await;
        let sink = RecordingDelivery::healthy();
        router.register_test_thread("only", Some("cli_a".into()), sink.clone());

        assert!(
            router
                .dispatch(Some("cli_a"), &inbound("om_1", Some("oc_new")))
                .await
        );
        assert_eq!(sink.delivered(), vec!["om_1".to_string()]);
        let route = store.get_chat_route("oc_new").await.unwrap().unwrap();
        assert_eq!(route.thread_id, "only");
    }

    #[tokio::test]
    async fn chat_pin_for_a_different_app_is_not_delivered() {
        let (spawner, _spawns) = spawner();
        let (router, store) = router_with(spawner).await;
        let sink_a = RecordingDelivery::healthy();
        let sink_b = RecordingDelivery::healthy();
        router.register_test_thread("thread-a", Some("cli_a".into()), sink_a.clone());
        router.register_test_thread("thread-b", Some("cli_b".into()), sink_b.clone());
        store
            .upsert_chat_route("oc_shared", "thread-a", Some("cli_a"))
            .await
            .unwrap();

        // Same chat is also visible to bot B; its message must not land in
        // bot A's thread (nor be silently re-pinned or broadcast).
        assert!(
            !router
                .dispatch(Some("cli_b"), &inbound("om_b", Some("oc_shared")))
                .await
        );
        assert!(sink_a.delivered().is_empty());
        assert!(sink_b.delivered().is_empty());
        // The pin is untouched, so bot A's own events still route.
        assert!(
            router
                .dispatch(Some("cli_a"), &inbound("om_a", Some("oc_shared")))
                .await
        );
        assert_eq!(sink_a.delivered(), vec!["om_a".to_string()]);
        let route = store.get_chat_route("oc_shared").await.unwrap().unwrap();
        assert_eq!(route.thread_id, "thread-a");
        assert_eq!(route.app_id.as_deref(), Some("cli_a"));
    }

    #[tokio::test]
    async fn offline_pinned_thread_is_not_broadcast_to_others() {
        let (spawner, _spawns) = spawner();
        let (router, store) = router_with(spawner).await;
        // Chat pinned to a thread that is not currently registered.
        store
            .upsert_chat_route("oc_1", "gone", Some("cli_a"))
            .await
            .unwrap();
        let sink = RecordingDelivery::healthy();
        router.register_test_thread("other", Some("cli_a".into()), sink.clone());

        // Accepted (buffered) but never broadcast to the unrelated thread.
        assert!(
            router
                .dispatch(Some("cli_a"), &inbound("om_1", Some("oc_1")))
                .await
        );
        assert!(
            sink.delivered().is_empty(),
            "must not fall back to an unrelated thread"
        );
        // Buffered for the offline pinned thread, not delivered elsewhere.
        let queued = store.take_pending_inputs_for_thread("gone").await.unwrap();
        assert_eq!(queued.len(), 1);
        assert_eq!(queued[0].0, "om_1");
    }

    #[tokio::test]
    async fn dead_peer_is_dropped_and_not_pushed_again() {
        let (spawner, _spawns) = spawner();
        let (router, store) = router_with(spawner).await;
        let sink = RecordingDelivery::broken();
        router.register_test_thread("thread-a", Some("cli_a".into()), sink.clone());
        store
            .upsert_chat_route("oc_1", "thread-a", Some("cli_a"))
            .await
            .unwrap();

        // The first delivery attempt fails; the message is buffered (not lost)
        // and the dead peer is dropped.
        assert!(
            router
                .dispatch(Some("cli_a"), &inbound("om_1", Some("oc_1")))
                .await
        );
        // The dead peer was removed, so a second message is buffered offline.
        assert!(
            router
                .dispatch(Some("cli_a"), &inbound("om_2", Some("oc_1")))
                .await
        );
        assert!(sink.delivered().is_empty());
        let queued = store
            .take_pending_inputs_for_thread("thread-a")
            .await
            .unwrap();
        assert_eq!(queued.len(), 2);
        assert_eq!(queued[0].0, "om_1");
        assert_eq!(queued[1].0, "om_2");
    }

    #[tokio::test]
    async fn message_without_chat_id_is_dropped() {
        let (spawner, _spawns) = spawner();
        let (router, _store) = router_with(spawner).await;
        let sink = RecordingDelivery::healthy();
        router.register_test_thread("only", Some("cli_a".into()), sink.clone());
        assert!(!router.dispatch(Some("cli_a"), &inbound("om_1", None)).await);
        assert!(sink.delivered().is_empty());
    }

    #[tokio::test]
    async fn unregister_keeps_consumer_alive_for_a_bound_app() {
        let (spawner, spawns) = spawner();
        let (router, store) = router_with(spawner).await;
        // The app is bound in the DB: its inbound channel must survive the
        // session going away.
        store
            .upsert_binding("thread-a", "cli_a", None, &crate::store::now_iso())
            .await
            .unwrap();
        router.refresh_bound_apps().await;
        assert_eq!(spawns.load(Ordering::SeqCst), 1);

        let handle = router
            .register_test_thread(
                "thread-a",
                Some("cli_a".into()),
                RecordingDelivery::healthy(),
            )
            .unwrap();
        assert_eq!(spawns.load(Ordering::SeqCst), 1);

        router.unregister_thread("thread-a", &handle);
        // No session left, but the app is still bound => consumer stays.
        assert!(!router.has_peer("thread-a"));
        assert_eq!(router.consumer_count(), 1);
    }

    #[tokio::test]
    async fn startup_spawns_consumers_for_bound_apps_only() {
        let (spawner, spawns) = spawner();
        let (router, store) = router_with(spawner).await;
        // No bindings => no consumers.
        router.refresh_bound_apps().await;
        assert_eq!(spawns.load(Ordering::SeqCst), 0);

        store
            .upsert_binding("t1", "cli_a", None, &crate::store::now_iso())
            .await
            .unwrap();
        store
            .upsert_binding_with_profile(
                "t2",
                "cli_b",
                None,
                &crate::store::now_iso(),
                Some("prof-b"),
            )
            .await
            .unwrap();
        router.refresh_bound_apps().await;
        assert_eq!(spawns.load(Ordering::SeqCst), 2);
        assert_eq!(router.consumer_count(), 2);
    }

    #[tokio::test]
    async fn offline_dispatch_buffers_then_flushes_on_register() {
        let (spawner, _spawns) = spawner();
        let (router, store) = router_with(spawner).await;
        // Chat pinned to a thread that is offline.
        store
            .upsert_chat_route("oc_1", "thread-a", Some("cli_a"))
            .await
            .unwrap();

        assert!(
            router
                .dispatch(Some("cli_a"), &inbound("om_1", Some("oc_1")))
                .await
        );
        assert!(
            router
                .dispatch(Some("cli_a"), &inbound("om_2", Some("oc_1")))
                .await
        );
        // Idempotent: a duplicate event does not add a second row.
        assert!(
            router
                .dispatch(Some("cli_a"), &inbound("om_1", Some("oc_1")))
                .await
        );

        // Register the thread: buffered messages are delivered in order.
        let sink = RecordingDelivery::healthy();
        let _handle = router
            .register_test_thread("thread-a", Some("cli_a".into()), sink.clone())
            .unwrap();
        for _ in 0..100 {
            if sink.delivered().len() >= 2 {
                break;
            }
            tokio::time::sleep(std::time::Duration::from_millis(5)).await;
        }
        assert_eq!(
            sink.delivered(),
            vec!["om_1".to_string(), "om_2".to_string()]
        );

        // Delivered rows are marked and not replayed on a second registration.
        let sink2 = RecordingDelivery::healthy();
        let _handle2 = router
            .register_test_thread("thread-a", Some("cli_a".into()), sink2.clone())
            .unwrap();
        tokio::time::sleep(std::time::Duration::from_millis(20)).await;
        assert!(sink2.delivered().is_empty());
    }

    /// A registered push peer is the sole delivery target: with both a push
    /// peer and a per-thread peer present, one dispatch delivers exactly once,
    /// on the push peer.
    #[tokio::test]
    async fn push_peer_supersedes_per_thread_peer_without_double_delivery() {
        let (spawner, _spawns) = spawner();
        let (router, _store) = router_with(spawner).await;
        let thread_sink = RecordingDelivery::healthy();
        router
            .register_test_thread("thread-a", Some("cli_a".into()), thread_sink.clone())
            .unwrap();
        let push_sink = RecordingDelivery::healthy();
        router.register_push_peer(push_sink.clone());

        assert!(
            router
                .dispatch(Some("cli_a"), &inbound("om_1", Some("oc_1")))
                .await
        );

        // Delivered exactly once, and only on the push peer.
        assert_eq!(push_sink.delivered(), vec!["om_1".to_string()]);
        assert_eq!(
            push_sink.delivered_thread_pairs(),
            vec![("thread-a".to_string(), "om_1".to_string())]
        );
        assert!(
            thread_sink.delivered().is_empty(),
            "per-thread peer must not receive a push while the push channel is up"
        );
    }

    /// While no push peer is connected, a message for an offline thread is
    /// buffered; when the push peer registers, the buffered message is flushed
    /// through it (not lost).
    #[tokio::test]
    async fn offline_message_flushes_through_push_peer_on_register() {
        let (spawner, _spawns) = spawner();
        let (router, store) = router_with(spawner).await;
        // Pin the chat to a thread that has no live peer.
        store
            .upsert_chat_route("oc_1", "thread-a", Some("cli_a"))
            .await
            .unwrap();

        // No push peer, no thread peer: buffered.
        assert!(
            router
                .dispatch(Some("cli_a"), &inbound("om_1", Some("oc_1")))
                .await
        );

        let push_sink = RecordingDelivery::healthy();
        router.register_push_peer(push_sink.clone());
        for _ in 0..100 {
            if !push_sink.delivered().is_empty() {
                break;
            }
            tokio::time::sleep(std::time::Duration::from_millis(5)).await;
        }
        assert_eq!(push_sink.delivered(), vec!["om_1".to_string()]);
    }
}
