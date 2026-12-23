//! Supervised creation of a brand-new Feishu/Lark app.
//!
//! `lark_auth_login` on an unbound thread runs `lark-cli config init --new`,
//! which blocks until the user finishes setup in the browser. That child is:
//!
//! - **Appended to the real config** — it runs against the user's normal
//!   `~/.lark-cli` with a unique `--name <profile>`, so multiple bots coexist as
//!   separate profiles (never overwriting each other). Later `lark-cli` calls
//!   for that app target it with `--profile <name>`.
//! - **Supervised** — it runs in its own process group (the `lark-cli` npm shim
//!   `execFileSync`s the real binary, so killing the shim pid alone leaves the
//!   real process alive). The group is killed on timeout, on shutdown, and on
//!   the next startup for any pending row whose group is gone. Its pgid is
//!   persisted so a crash is reaped on restart.
//! - **Serialized** — the process creates at most one child at a time.
//!
//! Success is only declared when the child exits 0 *and* `profile list` shows the
//! new profile; the binding then records both the app id and the profile name.

use std::path::Path;
use std::process::Stdio;
use std::sync::Arc;
use std::time::Duration;

use anyhow::Context;
use anyhow::Result;
use serde_json::Value;
use tokio::sync::Mutex;

use crate::cli::config_init_new_argv;
use crate::cli::run_json;
use crate::cli::strip_agent_context;
use crate::store::PendingAuth;
use crate::store::PendingMode;
use crate::store::Store;
use crate::store::now_unix_seconds;

/// How long a creation may stay pending before it is killed and reported as a
/// timeout. Matches the device-flow window.
pub const CREATE_TIMEOUT: Duration = Duration::from_secs(600);

/// How long to wait for the child to print the verification URL before giving
/// up (the child blocks on the browser, but prints the URL immediately).
const URL_WAIT: Duration = Duration::from_secs(15);

/// The brand requested for created apps.
const CREATE_BRAND: &str = "feishu";

/// Result of [`AppCreator::start`].
#[derive(Debug, Clone)]
pub enum StartOutcome {
    /// A creation child is running (or resumed); present this URL to the user.
    Pending {
        verification_url: String,
        expires_at: i64,
    },
    /// Another thread already has a creation in flight; only one is allowed.
    Busy,
}

/// Result of [`AppCreator::poll`].
#[derive(Debug, Clone)]
pub enum PollOutcome {
    /// Still waiting for the user to finish in the browser.
    Pending,
    /// The child exited 0 and the new app is present.
    Created {
        app_id: String,
        profile_name: String,
    },
    /// The child failed, was killed, or expired.
    Failed(String),
}

struct RunningCreate {
    thread_id: String,
    child: tokio::process::Child,
    /// Process-group id (== child pid because we spawn with `process_group(0)`).
    pgid: i32,
    log_path: std::path::PathBuf,
    verification_url: String,
    expires_at: i64,
    /// Monotonic id distinguishing this creation from a later one on the same
    /// thread (so a stale watchdog cannot kill a newer creation).
    generation: u64,
}

/// The single creation slot. `Spawning` is a claim taken before the (slow)
/// child spawn so concurrent callers get `Busy` immediately instead of blocking
/// on the lock for up to `URL_WAIT`.
enum Slot {
    Idle,
    Spawning {
        thread_id: String,
    },
    Running(Box<RunningCreate>),
    /// A creation child adopted from a previous process after a restart: we only
    /// have its pgid (no `Child` handle), so it is supervised by pid.
    External {
        thread_id: String,
        pgid: i32,
        verification_url: String,
        expires_at: i64,
        generation: u64,
    },
}

impl Slot {
    fn thread_id(&self) -> Option<&str> {
        match self {
            Slot::Idle => None,
            Slot::Spawning { thread_id } => Some(thread_id),
            Slot::Running(run) => Some(&run.thread_id),
            Slot::External { thread_id, .. } => Some(thread_id),
        }
    }

    fn pgid(&self) -> Option<i32> {
        match self {
            Slot::Running(run) => Some(run.pgid),
            Slot::External { pgid, .. } => Some(*pgid),
            _ => None,
        }
    }

    fn generation(&self) -> Option<u64> {
        match self {
            Slot::Running(run) => Some(run.generation),
            Slot::External { generation, .. } => Some(*generation),
            _ => None,
        }
    }

    /// Verification URL + expiry if this slot describes a pending creation.
    fn pending(&self) -> Option<(String, i64)> {
        match self {
            Slot::Running(run) => Some((run.verification_url.clone(), run.expires_at)),
            Slot::External {
                verification_url,
                expires_at,
                ..
            } => Some((verification_url.clone(), *expires_at)),
            _ => None,
        }
    }
}

/// What `start` decided to do with the slot on this call.
enum Claim {
    /// The slot was idle; claim it as `Spawning`.
    Claim,
    /// The slot held a stale/expired creation of `thread_id`; replace it.
    Replace {
        thread_id: String,
        pgid: Option<i32>,
    },
}

/// Process-wide app creator. Cheap to clone via `Arc`.
pub struct AppCreator {
    store: Arc<Store>,
    /// Scratch dir for creation logs (under the MCP state home).
    root: std::path::PathBuf,
    /// The single creation slot.
    slot: Mutex<Slot>,
    /// Monotonic generation source for watchdog identity checks.
    next_generation: std::sync::atomic::AtomicU64,
    /// Set on shutdown so a child spawned mid-shutdown is killed, not kept.
    shutting_down: std::sync::atomic::AtomicBool,
}

impl AppCreator {
    pub fn new(store: Arc<Store>, state_home: &Path) -> Self {
        Self {
            store,
            root: state_home.join("created-apps"),
            slot: Mutex::new(Slot::Idle),
            next_generation: std::sync::atomic::AtomicU64::new(1),
            shutting_down: std::sync::atomic::AtomicBool::new(false),
        }
    }

    fn bump_generation(&self) -> u64 {
        self.next_generation
            .fetch_add(1, std::sync::atomic::Ordering::Relaxed)
    }

    /// Start (or resume) a creation for `thread_id`.
    pub async fn start(self: &Arc<Self>, thread_id: &str) -> Result<StartOutcome> {
        let now = now_unix_seconds();

        // Claim the single slot (or answer fast) without holding the lock across
        // the slow spawn.
        let action = {
            let mut guard = self.slot.lock().await;
            let action = match &*guard {
                slot if slot.thread_id() == Some(thread_id) => {
                    return Ok(match slot.pending() {
                        // An expired-but-not-yet-reaped run: report Busy so the
                        // caller does not get a stale URL (watchdog clears it).
                        Some((verification_url, expires_at)) if expires_at > now => {
                            StartOutcome::Pending {
                                verification_url,
                                expires_at,
                            }
                        }
                        _ => StartOutcome::Busy,
                    });
                }
                Slot::Running(run) if run.expires_at <= now => Claim::Replace {
                    thread_id: run.thread_id.clone(),
                    pgid: Some(run.pgid),
                },
                Slot::External {
                    thread_id,
                    expires_at,
                    pgid,
                    ..
                } if *expires_at <= now => Claim::Replace {
                    thread_id: thread_id.clone(),
                    pgid: Some(*pgid),
                },
                Slot::Idle => Claim::Claim,
                _ => return Ok(StartOutcome::Busy),
            };
            // Claim the slot *before* any await, so a concurrent caller sees it
            // occupied (Busy) and cannot spawn a second child.
            *guard = Slot::Spawning {
                thread_id: thread_id.to_string(),
            };
            action
        };
        if let Claim::Replace {
            thread_id: old,
            pgid,
        } = action
        {
            if let Some(pgid) = pgid {
                kill_group_if_alive(pgid).await;
            }
            self.discard_pending(&old).await;
        }

        // Any early return after the claim must release the slot, or every
        // later `start` call is stuck on `Busy` for the process lifetime.
        let result = self.start_after_claim(thread_id, now).await;
        if result.is_err() {
            self.release_claim(thread_id).await;
        }
        result
    }

    async fn start_after_claim(
        self: &Arc<Self>,
        thread_id: &str,
        now: i64,
    ) -> Result<StartOutcome> {
        // A pending row that survived a restart: resume if still live.
        if let Some(pending) = self.store.get_pending(thread_id).await?
            && pending.mode == PendingMode::Create
        {
            let expired = pending.expires_at <= now;
            let alive = pending.pid.map(pid_alive).unwrap_or(false);
            if !expired && alive {
                self.adopt_external(thread_id, &pending).await;
                return Ok(StartOutcome::Pending {
                    verification_url: pending.verification_url,
                    expires_at: pending.expires_at,
                });
            }
            // The child already finished successfully but was never polled:
            // resolve it so we do not throw away a created app (even if the
            // original window lapsed, the app still exists in the real config).
            if self.resolve_if_created(&pending).await? {
                let refreshed = refresh_created_pending(&pending, alive, now);
                self.store.upsert_pending(&refreshed).await?;
                self.release_claim(thread_id).await;
                return Ok(StartOutcome::Pending {
                    verification_url: refreshed.verification_url,
                    expires_at: refreshed.expires_at,
                });
            }
            // Not created: if a child is still running on the lapsed window, kill
            // it before discarding the row (otherwise it becomes an orphan).
            if let Some(pid) = pending.pid {
                kill_group_if_alive(pid).await;
            }
            self.discard_pending(thread_id).await;
        }

        let generation = self.bump_generation();
        let (run, pending) = self.spawn_child(thread_id, now, generation).await?;
        if self.shutting_down.load(std::sync::atomic::Ordering::SeqCst) {
            kill_group_if_alive(run.pgid).await;
            anyhow::bail!("lark MCP is shutting down");
        }
        if let Err(err) = self.store.upsert_pending(&pending).await {
            kill_group_if_alive(run.pgid).await;
            return Err(err);
        }

        let verification_url = run.verification_url.clone();
        let expires_at = run.expires_at;
        *self.slot.lock().await = Slot::Running(Box::new(run));
        self.spawn_watchdog(thread_id.to_string(), expires_at, generation);
        Ok(StartOutcome::Pending {
            verification_url,
            expires_at,
        })
    }

    /// Adopt a still-running child (from a restart) into the slot so it occupies
    /// the single-creation slot, then arm a watchdog for it.
    async fn adopt_external(self: &Arc<Self>, thread_id: &str, pending: &PendingAuth) {
        let generation = self.bump_generation();
        *self.slot.lock().await = Slot::External {
            thread_id: thread_id.to_string(),
            pgid: pending.pid.unwrap_or_default(),
            verification_url: pending.verification_url.clone(),
            expires_at: pending.expires_at,
            generation,
        };
        self.spawn_watchdog(thread_id.to_string(), pending.expires_at, generation);
    }

    /// Enforce the expiry even if the caller never polls. Identity-checked by
    /// generation so a stale watchdog cannot kill a newer creation on the same
    /// thread.
    fn spawn_watchdog(self: &Arc<Self>, thread_id: String, expires_at: i64, generation: u64) {
        let creator = Arc::clone(self);
        tokio::spawn(async move {
            let now = now_unix_seconds();
            let wait = (expires_at - now).max(0) as u64 + 1;
            tokio::time::sleep(Duration::from_secs(wait)).await;
            let pgid = {
                let mut guard = creator.slot.lock().await;
                if guard.thread_id() != Some(thread_id.as_str())
                    || guard.generation() != Some(generation)
                {
                    return;
                }
                let pgid = guard.pgid();
                *guard = Slot::Idle;
                pgid
            };
            if let Some(pgid) = pgid {
                kill_group_if_alive(pgid).await;
            }
            // Clean persisted state, but only if the row still belongs to this
            // generation (same expiry).
            if let Ok(Some(pending)) = creator.store.get_pending(&thread_id).await
                && pending.expires_at == expires_at
            {
                let _ = creator.store.delete_pending(&thread_id).await;
            }
        });
    }

    /// Poll a creation for `thread_id`. On success the caller is responsible for
    /// writing the binding (so it can retarget the consumer in one place).
    pub async fn poll(&self, thread_id: &str) -> Result<PollOutcome> {
        let now = now_unix_seconds();
        let Some(pending) = self.store.get_pending(thread_id).await? else {
            return Ok(PollOutcome::Failed(
                "No pending app creation for this thread.".to_string(),
            ));
        };
        if pending.mode != PendingMode::Create {
            return Ok(PollOutcome::Failed(
                "Pending authorization is stale; call lark_auth_login again.".to_string(),
            ));
        }

        // A creation that finished but was polled after its window: bind it
        // rather than report a misleading timeout and drop a real app.
        if pending.expires_at <= now {
            if self.resolve_if_created(&pending).await? {
                self.reap(thread_id).await;
                return self.resolve_created(thread_id, &pending).await;
            }
            // Timeout wins over everything else: kill the group and clean up.
            if let Some(pid) = pending.pid {
                kill_group_if_alive(pid).await;
            }
            self.reap(thread_id).await;
            self.delete_pending(thread_id).await?;
            return Ok(PollOutcome::Failed(
                "App creation timed out; start lark_auth_login again.".to_string(),
            ));
        }

        let mut exited = None;
        let mut tail = String::new();
        let mut owned_here = false;
        let mut external_here = false;
        {
            let mut guard = self.slot.lock().await;
            match &mut *guard {
                Slot::Running(run) if run.thread_id == thread_id => {
                    owned_here = true;
                    exited = run.child.try_wait().context("poll app creation child")?;
                    tail = read_tail(&run.log_path);
                }
                Slot::External { thread_id: t, .. } if t == thread_id => {
                    external_here = true;
                }
                _ => {}
            }
        }

        match exited {
            Some(status) if status.success() => {
                self.drop_handle(thread_id).await;
                self.resolve_created(thread_id, &pending).await
            }
            Some(status) => {
                self.drop_handle(thread_id).await;
                self.delete_pending(thread_id).await?;
                Ok(PollOutcome::Failed(format!(
                    "lark-cli config init exited with {status}: {tail}"
                )))
            }
            None => {
                if (!owned_here || external_here)
                    && let Some(pid) = pending.pid
                    && !pid_alive(pid)
                {
                    self.resolve_created(thread_id, &pending).await
                } else {
                    Ok(PollOutcome::Pending)
                }
            }
        }
    }

    /// Kill any in-flight child group (called on graceful shutdown).
    pub async fn shutdown(&self) {
        self.shutting_down
            .store(true, std::sync::atomic::Ordering::SeqCst);
        let pgid = {
            let mut guard = self.slot.lock().await;
            let pgid = guard.pgid();
            *guard = Slot::Idle;
            pgid
        };
        if let Some(pgid) = pgid {
            kill_group_if_alive(pgid).await;
        }
        // Also reap any creation child that survived a restart and was never
        // taken over by a live slot (pgid is persisted in the row).
        if let Ok(pendings) = self.store.list_pending().await {
            for pending in pendings {
                if pending.mode == PendingMode::Create
                    && let Some(pid) = pending.pid
                {
                    kill_group_if_alive(pid).await;
                }
            }
        }
    }

    /// Startup reconciliation for `mode = 'create'` rows:
    /// - child still running and not expired: adopt it into the slot so the
    ///   single-child invariant holds across the restart;
    /// - profile already exists: keep the row for poll to bind; if expired,
    ///   refresh the window (keeping the pgid only while the child is alive);
    /// - no profile and expired: kill the group, drop the row.
    pub async fn reconcile_on_start(self: &Arc<Self>) -> Result<()> {
        let now = now_unix_seconds();
        for pending in self.store.list_pending().await? {
            if pending.mode != PendingMode::Create {
                continue;
            }
            let expired = pending.expires_at <= now;
            let alive = pending.pid.map(pid_alive).unwrap_or(false);
            if !expired && alive {
                self.adopt_external(&pending.thread_id, &pending).await;
                continue;
            }
            if self.resolve_if_created(&pending).await? {
                // Created but never polled; refresh the window so poll can bind
                // it instead of silently dropping a real app.
                if expired {
                    let refreshed = refresh_created_pending(&pending, alive, now);
                    self.store.upsert_pending(&refreshed).await?;
                }
                continue;
            }
            if let Some(pid) = pending.pid {
                kill_group_if_alive(pid).await;
            }
            self.delete_pending(&pending.thread_id).await?;
        }
        Ok(())
    }

    /// Whether `profile list` already shows the created profile (used after a
    /// restart to avoid deleting a created app).
    async fn resolve_if_created(&self, pending: &PendingAuth) -> Result<bool> {
        let Some(profile_name) = pending.profile_name.as_deref() else {
            return Ok(false);
        };
        match find_profile(profile_name).await {
            Ok(found) => Ok(found.is_some()),
            // A transient read failure is not proof of absence.
            Err(_) => Ok(true),
        }
    }

    async fn resolve_created(&self, thread_id: &str, pending: &PendingAuth) -> Result<PollOutcome> {
        let Some(profile_name) = pending.profile_name.as_deref() else {
            self.delete_pending(thread_id).await?;
            return Ok(PollOutcome::Failed(
                "App creation finished without a profile name.".to_string(),
            ));
        };
        match find_profile(profile_name).await {
            Ok(Some(app_id)) => Ok(PollOutcome::Created {
                app_id,
                profile_name: profile_name.to_string(),
            }),
            Ok(None) => {
                self.delete_pending(thread_id).await?;
                Ok(PollOutcome::Failed(
                    "App creation finished but no new app was found.".to_string(),
                ))
            }
            // A transient `profile list` failure must not destroy a created
            // app's credentials; keep pending and let the caller retry.
            Err(_) => Ok(PollOutcome::Pending),
        }
    }

    async fn spawn_child(
        &self,
        thread_id: &str,
        now: i64,
        generation: u64,
    ) -> Result<(RunningCreate, PendingAuth)> {
        std::fs::create_dir_all(&self.root)
            .with_context(|| format!("create log dir {}", self.root.display()))?;
        let log_path = self
            .root
            .join(format!("config-init-{}.log", unique_suffix()));

        let profile_name = unique_profile_name();
        let argv = config_init_new_argv(&profile_name, CREATE_BRAND);
        let (program, args) = argv
            .split_first()
            .context("lark-cli argv must not be empty")?;
        let log = std::fs::File::create(&log_path)
            .with_context(|| format!("create {}", log_path.display()))?;
        let log_err = log.try_clone().context("clone creation log handle")?;

        let mut command = tokio::process::Command::new(program);
        command.args(args);
        // Run against the user's real config (appended as a named profile), but
        // strip Agent-context vars so `config init` does not refuse or redirect.
        strip_agent_context(&mut command);
        command
            .stdin(Stdio::null())
            .stdout(Stdio::from(log))
            .stderr(Stdio::from(log_err))
            // Run in its own process group so the whole tree (npm shim + the Go
            // binary it `execFileSync`s) can be killed together.
            .process_group(0)
            // Never leave a blocking `config init` behind if this handle is
            // dropped without an explicit reap.
            .kill_on_drop(true);
        let child = command
            .spawn()
            .context("spawn lark-cli config init --new")?;
        let pgid = child.id().map(|id| id as i32).unwrap_or(0);

        let verification_url = match wait_for_url(&log_path).await {
            Ok(url) => url,
            Err(err) => {
                kill_group_if_alive(pgid).await;
                return Err(err);
            }
        };
        let expires_at = now + CREATE_TIMEOUT.as_secs() as i64;

        let pending = PendingAuth {
            thread_id: thread_id.to_string(),
            app_id: String::new(),
            device_code: String::new(),
            verification_url: verification_url.clone(),
            expires_at,
            mode: PendingMode::Create,
            pid: Some(pgid),
            profile_name: Some(profile_name.clone()),
        };
        let run = RunningCreate {
            thread_id: thread_id.to_string(),
            child,
            pgid,
            log_path,
            verification_url,
            expires_at,
            generation,
        };
        Ok((run, pending))
    }

    async fn delete_pending(&self, thread_id: &str) -> Result<()> {
        self.store.delete_pending(thread_id).await
    }

    /// Drop a replaced thread's pending row (best-effort).
    async fn discard_pending(&self, thread_id: &str) {
        let _ = self.store.delete_pending(thread_id).await;
    }

    /// Release a `Spawning` claim held by `thread_id` (no-op otherwise).
    async fn release_claim(&self, thread_id: &str) {
        let mut guard = self.slot.lock().await;
        if matches!(guard.thread_id(), Some(t) if t == thread_id)
            && matches!(&*guard, Slot::Spawning { .. })
        {
            *guard = Slot::Idle;
        }
    }

    #[cfg(test)]
    async fn slot_is_idle(&self) -> bool {
        matches!(&*self.slot.lock().await, Slot::Idle)
    }

    /// Drop and kill the in-memory child group for `thread_id`, if it is ours.
    async fn reap(&self, thread_id: &str) {
        let pgid = {
            let mut guard = self.slot.lock().await;
            if guard.thread_id() != Some(thread_id) {
                return;
            }
            let pgid = guard.pgid();
            *guard = Slot::Idle;
            pgid
        };
        if let Some(pgid) = pgid {
            kill_group_if_alive(pgid).await;
        }
    }

    /// Drop the in-memory handle without signalling (the child already exited
    /// and was reaped by `try_wait`, so its pid may be reused).
    async fn drop_handle(&self, thread_id: &str) {
        let mut guard = self.slot.lock().await;
        if matches!(guard.thread_id(), Some(t) if t == thread_id) {
            *guard = Slot::Idle;
        }
    }
}

impl Drop for AppCreator {
    fn drop(&mut self) {
        // Best-effort: never leave a blocking `config init` group behind. The
        // pgid is also persisted, so a crash is reaped on the next startup.
        if let Ok(guard) = self.slot.try_lock()
            && let Some(pgid) = guard.pgid()
            && pid_alive(pgid)
        {
            let _ = std::process::Command::new("kill")
                .arg("-TERM")
                .arg(format!("-{pgid}"))
                .stdout(Stdio::null())
                .stderr(Stdio::null())
                .status();
        }
    }
}

/// Read `profile list` and return the app id for `profile_name`.
async fn find_profile(profile_name: &str) -> Result<Option<String>> {
    let argv = crate::cli::profile_list_argv();
    let value = run_json(&argv).await?;
    Ok(find_profile_in_list(&value, profile_name))
}

fn find_profile_in_list(value: &Value, profile_name: &str) -> Option<String> {
    value.as_array()?.iter().find_map(|item| {
        let name = item.get("name").and_then(Value::as_str)?;
        if name == profile_name {
            item.get("appId")
                .and_then(Value::as_str)
                .map(str::to_string)
        } else {
            None
        }
    })
}

/// Extend the window of a creation whose profile already exists (the child
/// finished or its result is already visible). The pgid is kept only while
/// the child is still alive so `shutdown`/`poll` can reap it; a dead pid
/// may have been reused, so it must not be signalled.
fn refresh_created_pending(pending: &PendingAuth, alive: bool, now: i64) -> PendingAuth {
    let mut refreshed = pending.clone();
    refreshed.expires_at = now + CREATE_TIMEOUT.as_secs() as i64;
    refreshed.pid = if alive { pending.pid } else { None };
    refreshed
}

async fn wait_for_url(log_path: &Path) -> Result<String> {
    let deadline = tokio::time::Instant::now() + URL_WAIT;
    loop {
        if let Some(url) = read_verification_url(log_path) {
            return Ok(url);
        }
        if tokio::time::Instant::now() >= deadline {
            anyhow::bail!("lark-cli config init did not print a verification URL");
        }
        tokio::time::sleep(Duration::from_millis(100)).await;
    }
}

fn read_verification_url(log_path: &Path) -> Option<String> {
    let content = std::fs::read_to_string(log_path).ok()?;
    let url = content
        .split_whitespace()
        .find(|token| token.contains("user_code=") && token.starts_with("https://"))
        .map(str::to_string)?;
    // `config init --new` only prints the `user_code` link; append the bot's
    // creation-time scopes/events as the `addons` parameter so the landing page
    // prefills and applies them when the user confirms.
    Some(crate::cli::verification_url_with_bot_addons(&url))
}

fn read_tail(log_path: &Path) -> String {
    let content = std::fs::read_to_string(log_path).unwrap_or_default();
    let trimmed = content.trim();
    let tail: String = trimmed
        .chars()
        .rev()
        .take(400)
        .collect::<String>()
        .chars()
        .rev()
        .collect();
    tail.trim().to_string()
}

/// A unique profile name so multiple created bots never collide.
fn unique_profile_name() -> String {
    format!("morpheus-bot-{}", unique_suffix())
}

fn unique_suffix() -> String {
    use std::sync::atomic::AtomicU64;
    use std::sync::atomic::Ordering;
    static COUNTER: AtomicU64 = AtomicU64::new(0);
    let millis = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_millis())
        .unwrap_or(0);
    format!(
        "{millis}-{}-{}",
        std::process::id(),
        COUNTER.fetch_add(1, Ordering::Relaxed)
    )
}

#[cfg(unix)]
fn pid_alive(pid: i32) -> bool {
    if pid <= 0 {
        return false;
    }
    std::process::Command::new("kill")
        .arg("-0")
        .arg(format!("-{pid}"))
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()
        .map(|status| status.success())
        .unwrap_or(false)
}

#[cfg(not(unix))]
fn pid_alive(_pid: i32) -> bool {
    false
}

/// Kill a whole process group, but only if it still exists (never signal a
/// reused pgid). Sends SIGTERM first, then SIGKILL after a short async pause.
#[cfg(unix)]
async fn kill_group_if_alive(pgid: i32) {
    if pgid <= 0 || !pid_alive(pgid) {
        return;
    }
    let term = std::process::Command::new("kill")
        .arg("-TERM")
        .arg(format!("-{pgid}"))
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status();
    if term.map(|status| status.success()).unwrap_or(false) {
        tokio::time::sleep(Duration::from_millis(200)).await;
        if pid_alive(pgid) {
            let _ = std::process::Command::new("kill")
                .arg("-KILL")
                .arg(format!("-{pgid}"))
                .stdout(Stdio::null())
                .stderr(Stdio::null())
                .status();
        }
    }
}

#[cfg(not(unix))]
async fn kill_group_if_alive(_pgid: i32) {}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn finds_named_profile_app_id() {
        let value = json!([
            {"name": "other", "appId": "cli_other"},
            {"name": "morpheus-bot-123", "appId": "cli_new"}
        ]);
        assert_eq!(
            find_profile_in_list(&value, "morpheus-bot-123").as_deref(),
            Some("cli_new")
        );
        assert_eq!(find_profile_in_list(&value, "missing"), None);
    }

    #[tokio::test]
    async fn start_releases_the_spawning_slot_when_the_store_read_fails() {
        let store = Arc::new(Store::open_in_memory().await.unwrap());
        let creator = Arc::new(AppCreator::new(Arc::clone(&store), &std::env::temp_dir()));
        // Closing the pool makes the first DB read inside `start` fail after the
        // slot was claimed as Spawning.
        store.close().await;

        let err = creator
            .start("thread-a")
            .await
            .expect_err("closed store must fail start");
        assert!(!err.to_string().is_empty());
        assert!(
            creator.slot_is_idle().await,
            "a failed start must release the Spawning claim"
        );

        // The next caller is not stuck on Busy from the leaked claim.
        let next = creator.start("thread-b").await;
        assert!(next.is_err(), "the store is still closed");
        assert!(creator.slot_is_idle().await);
    }

    #[test]
    fn unique_profile_names_do_not_collide() {
        let a = unique_profile_name();
        let b = unique_profile_name();
        assert_ne!(a, b);
        assert!(a.starts_with("morpheus-bot-"));
        assert!(a.len() <= 64);
        assert!(
            a.chars()
                .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-')
        );
    }

    #[test]
    fn refresh_keeps_pid_only_while_child_is_alive() {
        let now = 1_000;
        let pending = PendingAuth {
            thread_id: "t1".into(),
            app_id: String::new(),
            device_code: String::new(),
            verification_url: "https://x".into(),
            expires_at: now - 10,
            mode: PendingMode::Create,
            pid: Some(4242),
            profile_name: Some("morpheus-bot-x".into()),
        };

        let live = refresh_created_pending(&pending, true, now);
        assert_eq!(live.pid, Some(4242));
        assert_eq!(live.expires_at, now + CREATE_TIMEOUT.as_secs() as i64);

        let dead = refresh_created_pending(&pending, false, now);
        assert_eq!(dead.pid, None);
        assert_eq!(dead.expires_at, now + CREATE_TIMEOUT.as_secs() as i64);
    }

    #[test]
    fn reads_verification_url_from_log() {
        let dir = std::env::temp_dir().join(format!("lark-url-{}", unique_suffix()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("log");
        std::fs::write(
            &path,
            "打开以下链接配置应用:\n\n  https://open.feishu.cn/page/cli?user_code=ABCD-1234&lpv=1\n\n等待配置应用...\n",
        )
        .unwrap();
        let url = read_verification_url(&path).expect("verification url");
        let parsed = url::Url::parse(&url).expect("url");
        let params: std::collections::HashMap<String, String> =
            parsed.query_pairs().into_owned().collect();
        assert_eq!(
            params.get("user_code").map(String::as_str),
            Some("ABCD-1234")
        );
        assert_eq!(params.get("lpv").map(String::as_str), Some("1"));
        let addons = crate::cli::decode_addons(params.get("addons").expect("addons"))
            .expect("addons decode");
        let tenant: Vec<&str> = addons["scopes"]["tenant"]
            .as_array()
            .expect("tenant scopes")
            .iter()
            .filter_map(Value::as_str)
            .collect();
        assert_eq!(tenant.len(), 7);
        assert!(tenant.contains(&"search:message"));
        assert!(tenant.contains(&"im:message.reactions:read"));
        assert_eq!(
            addons["events"]["items"]["tenant"],
            json!(["im.message.receive_v1"])
        );
        let _ = std::fs::remove_dir_all(&dir);
    }
}
