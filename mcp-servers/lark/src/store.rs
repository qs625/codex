//! SQLite-backed state owned entirely by the lark MCP server.
//!
//! Two things live here and nowhere else:
//! - `thread_bindings`: which Feishu/Lark app (bot) a thread is bound to.
//! - `pending_auth`: an in-flight app creation (or legacy device-flow login)
//!   keyed by thread, persisted so a service restart keeps the 10-minute window
//!   alive and can reap an orphaned creation child.
//!
//! The client never reads or writes this state; it only sends `meta.threadId`
//! on `initialize`, and the server derives everything else from it.

use std::path::Path;
use std::path::PathBuf;
use std::time::Duration;

use anyhow::Context;
use anyhow::Result;
use sqlx::SqlitePool;
use sqlx::migrate::Migrator;
use sqlx::sqlite::SqliteConnectOptions;
use sqlx::sqlite::SqliteJournalMode;
use sqlx::sqlite::SqlitePoolOptions;
use sqlx::sqlite::SqliteSynchronous;

static MIGRATOR: Migrator = sqlx::migrate!("./migrations");

fn home_dir() -> PathBuf {
    std::env::var_os("HOME")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from("."))
}

/// Resolve the server's state home. This is a standalone product, so it owns
/// its directory and never writes under any host product's config/state tree.
///
/// Precedence: `LARK_MCP_HOME` → `XDG_STATE_HOME/lark-mcp` → `~/.lark-mcp`.
pub fn state_home_from_env() -> PathBuf {
    if let Some(home) = std::env::var_os("LARK_MCP_HOME")
        && !home.is_empty()
    {
        return PathBuf::from(home);
    }
    if let Some(xdg) = std::env::var_os("XDG_STATE_HOME")
        && !xdg.is_empty()
    {
        return PathBuf::from(xdg).join("lark-mcp");
    }
    home_dir().join(".lark-mcp")
}

/// The database path within a state home.
pub fn db_path(home: &Path) -> PathBuf {
    home.join("state.db")
}

/// How long an undelivered or delivered `pending_inputs` row is kept before a
/// startup sweep deletes it. Rows for archived/deleted threads otherwise stay
/// forever and keep showing up in `pending_input_threads`.
pub const PENDING_INPUT_TTL_DAYS: i64 = 30;

/// The log directory within a state home.
pub fn logs_dir(home: &Path) -> PathBuf {
    home.join("logs")
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ThreadBinding {
    pub thread_id: String,
    pub app_id: String,
    pub bot_open_id: Option<String>,
    pub bound_at: String,
    pub updated_at: String,
    /// The `lark-cli` profile name for this app (a created app's unique name, or
    /// the app id for an app bound from an existing profile). All later
    /// `lark-cli` calls target it with `--profile <name>`.
    pub profile_name: Option<String>,
}

impl ThreadBinding {
    /// The `lark-cli` profile to target for this binding: the recorded profile
    /// name when present, otherwise the app id itself.
    pub fn profile_name_or_app_id(&self) -> &str {
        self.profile_name.as_deref().unwrap_or(&self.app_id)
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PendingAuth {
    pub thread_id: String,
    pub app_id: String,
    pub device_code: String,
    pub verification_url: String,
    pub expires_at: i64,
    /// Whether this pending row is a device-flow login (`Device`) or a
    /// brand-new app creation via `lark-cli config init --new` (`Create`).
    pub mode: PendingMode,
    /// For `Create`: the **process-group id** of the supervised `lark-cli config
    /// init` child (spawned with `process_group(0)`, so pgid == child pid), used
    /// to kill the whole shim→Go tree across restarts and on expiry.
    pub pid: Option<i32>,
    /// For `Create`: the unique profile name passed to `--name`, looked up in
    /// `profile list` once the child exits successfully.
    pub profile_name: Option<String>,
}

/// Which lifecycle a `pending_auth` row describes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PendingMode {
    /// Authorize an already-existing app via device flow.
    Device,
    /// Create a brand-new app via `lark-cli config init --new`.
    Create,
}

impl PendingMode {
    fn as_str(self) -> &'static str {
        match self {
            PendingMode::Device => "device",
            PendingMode::Create => "create",
        }
    }

    fn from_str(raw: &str) -> Self {
        match raw {
            "create" => PendingMode::Create,
            _ => PendingMode::Device,
        }
    }
}

#[cfg(test)]
impl PendingAuth {
    /// A device-flow pending row with the create-only columns left null.
    pub fn device(
        thread_id: &str,
        app_id: &str,
        device_code: &str,
        verification_url: &str,
        expires_at: i64,
    ) -> Self {
        Self {
            thread_id: thread_id.to_string(),
            app_id: app_id.to_string(),
            device_code: device_code.to_string(),
            verification_url: verification_url.to_string(),
            expires_at,
            mode: PendingMode::Device,
            pid: None,
            profile_name: None,
        }
    }
}

/// Raw column tuple for a `pending_auth` row, decoded into [`PendingAuth`].
type PendingRow = (
    String,
    String,
    String,
    String,
    i64,
    String,
    Option<i32>,
    Option<String>,
);

fn pending_from_row(row: PendingRow) -> PendingAuth {
    let (thread_id, app_id, device_code, verification_url, expires_at, mode, pid, profile_name) =
        row;
    PendingAuth {
        thread_id,
        app_id,
        device_code,
        verification_url,
        expires_at,
        mode: PendingMode::from_str(&mode),
        pid,
        profile_name,
    }
}

type BindingRow = (
    String,
    String,
    Option<String>,
    String,
    String,
    Option<String>,
);

fn binding_from_row(row: BindingRow) -> ThreadBinding {
    let (thread_id, app_id, bot_open_id, bound_at, updated_at, profile_name) = row;
    ThreadBinding {
        thread_id,
        app_id,
        bot_open_id,
        bound_at,
        updated_at,
        profile_name,
    }
}

async fn write_binding(
    conn: &mut sqlx::SqliteConnection,
    thread_id: &str,
    app_id: &str,
    bot_open_id: Option<&str>,
    now: &str,
    profile_name: Option<&str>,
) -> Result<()> {
    sqlx::query(
        "INSERT INTO thread_bindings \
           (thread_id, app_id, bot_open_id, bound_at, updated_at, profile_name) \
         VALUES (?, ?, ?, ?, ?, ?) \
         ON CONFLICT(thread_id) DO UPDATE SET \
           app_id = excluded.app_id, \
           bot_open_id = excluded.bot_open_id, \
           updated_at = excluded.updated_at, \
           profile_name = excluded.profile_name",
    )
    .bind(thread_id)
    .bind(app_id)
    .bind(bot_open_id)
    .bind(now)
    .bind(now)
    .bind(profile_name)
    .execute(conn)
    .await?;
    Ok(())
}

/// A Feishu chat pinned to one Morpheus thread for inbound routing.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ChatRoute {
    pub chat_id: String,
    pub thread_id: String,
    pub app_id: Option<String>,
}

/// Thread-scoped state store. Cheap to clone (the pool is an `Arc` internally).
#[derive(Clone)]
pub struct Store {
    pool: SqlitePool,
}

impl Store {
    /// Open (creating if needed) the store at `dir/state.db`, applying
    /// migrations. The directory is created `0700` and the database `0600`.
    pub async fn open(dir: &Path) -> Result<Self> {
        std::fs::create_dir_all(dir)
            .with_context(|| format!("create lark state dir {}", dir.display()))?;
        set_dir_permissions_private(dir)?;
        let path = db_path(dir);
        let options = SqliteConnectOptions::new()
            .filename(&path)
            .create_if_missing(true)
            .journal_mode(SqliteJournalMode::Wal)
            .synchronous(SqliteSynchronous::Normal)
            .busy_timeout(Duration::from_secs(5))
            .pragma("foreign_keys", "ON");
        let pool = SqlitePoolOptions::new()
            .max_connections(4)
            .connect_with(options)
            .await
            .with_context(|| format!("open lark state db {}", path.display()))?;
        MIGRATOR
            .run(&pool)
            .await
            .context("apply lark state migrations")?;
        let store = Self { pool };
        store.cleanup_expired_pending(now_unix_seconds()).await?;
        store.cleanup_stale_pending_inputs().await?;
        // SQLite creates the DB and its WAL/SHM sidecars with the process umask;
        // tighten all of them to 0600 once migrations and the startup sweeps
        // have run (WAL/SHM carry message payloads and bindings too).
        tighten_db_file_permissions(&path)?;
        Ok(store)
    }

    /// In-memory store for tests. Shares the same schema/migrations.
    #[cfg(any(test, feature = "test-support"))]
    pub async fn open_in_memory() -> Result<Self> {
        // A unique named shared-cache DB so every pooled connection sees the
        // same schema (plain `:memory:` is private per connection) while
        // concurrent tests do not collide on one global name.
        use std::sync::atomic::AtomicU64;
        use std::sync::atomic::Ordering;
        static COUNTER: AtomicU64 = AtomicU64::new(0);
        let unique = COUNTER.fetch_add(1, Ordering::Relaxed);
        let name = format!("lark-mcp-test-{}-{unique}", std::process::id());
        let options = SqliteConnectOptions::new()
            .filename(format!("file:{name}?mode=memory&cache=shared"))
            .create_if_missing(true)
            .shared_cache(true)
            .busy_timeout(Duration::from_secs(5));
        let pool = SqlitePoolOptions::new()
            .max_connections(1)
            .min_connections(1)
            .idle_timeout(None)
            .max_lifetime(None)
            .connect_with(options)
            .await?;
        MIGRATOR.run(&pool).await?;
        Ok(Self { pool })
    }

    pub async fn get_binding(&self, thread_id: &str) -> Result<Option<ThreadBinding>> {
        let row = sqlx::query_as::<_, BindingRow>(
            "SELECT thread_id, app_id, bot_open_id, bound_at, updated_at, profile_name \
             FROM thread_bindings WHERE thread_id = ?",
        )
        .bind(thread_id)
        .fetch_optional(&self.pool)
        .await?;
        Ok(row.map(binding_from_row))
    }

    /// Upsert a binding that uses the process default `lark-cli` env (an app
    /// bound from an existing profile).
    #[cfg(any(test, feature = "test-support"))]
    pub async fn upsert_binding(
        &self,
        thread_id: &str,
        app_id: &str,
        bot_open_id: Option<&str>,
        now: &str,
    ) -> Result<()> {
        self.upsert_binding_with_profile(thread_id, app_id, bot_open_id, now, None)
            .await
    }

    /// Upsert a binding that records the `lark-cli` profile name for an app the
    /// MCP created itself (so later calls target `--profile <name>`). Passing
    /// `None` means "use the app id as the profile".
    #[cfg(any(test, feature = "test-support"))]
    pub async fn upsert_binding_with_profile(
        &self,
        thread_id: &str,
        app_id: &str,
        bot_open_id: Option<&str>,
        now: &str,
        profile_name: Option<&str>,
    ) -> Result<()> {
        let mut tx = self.pool.begin().await?;
        write_binding(&mut tx, thread_id, app_id, bot_open_id, now, profile_name).await?;
        tx.commit().await?;
        Ok(())
    }

    pub async fn get_pending(&self, thread_id: &str) -> Result<Option<PendingAuth>> {
        let row = sqlx::query_as::<_, PendingRow>(
            "SELECT thread_id, app_id, device_code, verification_url, expires_at, \
                    mode, pid, profile_name \
             FROM pending_auth WHERE thread_id = ?",
        )
        .bind(thread_id)
        .fetch_optional(&self.pool)
        .await?;
        Ok(row.map(pending_from_row))
    }

    pub async fn upsert_pending(&self, pending: &PendingAuth) -> Result<()> {
        sqlx::query(
            "INSERT INTO pending_auth \
               (thread_id, app_id, device_code, verification_url, expires_at, \
                mode, pid, profile_name) \
             VALUES (?, ?, ?, ?, ?, ?, ?, ?) \
             ON CONFLICT(thread_id) DO UPDATE SET \
               app_id = excluded.app_id, \
               device_code = excluded.device_code, \
               verification_url = excluded.verification_url, \
               expires_at = excluded.expires_at, \
               mode = excluded.mode, \
               pid = excluded.pid, \
               profile_name = excluded.profile_name",
        )
        .bind(&pending.thread_id)
        .bind(&pending.app_id)
        .bind(&pending.device_code)
        .bind(&pending.verification_url)
        .bind(pending.expires_at)
        .bind(pending.mode.as_str())
        .bind(pending.pid)
        .bind(pending.profile_name.as_deref())
        .execute(&self.pool)
        .await?;
        Ok(())
    }

    pub async fn delete_pending(&self, thread_id: &str) -> Result<()> {
        sqlx::query("DELETE FROM pending_auth WHERE thread_id = ?")
            .bind(thread_id)
            .execute(&self.pool)
            .await?;
        Ok(())
    }

    /// Every pending row, used at startup to reap orphaned `config init`
    /// children (a `mode = 'create'` row whose child pid is already gone).
    pub async fn list_pending(&self) -> Result<Vec<PendingAuth>> {
        let rows = sqlx::query_as::<_, PendingRow>(
            "SELECT thread_id, app_id, device_code, verification_url, expires_at, \
                    mode, pid, profile_name \
             FROM pending_auth",
        )
        .fetch_all(&self.pool)
        .await?;
        Ok(rows.into_iter().map(pending_from_row).collect())
    }

    /// The thread a Feishu chat is pinned to, if any.
    pub async fn get_chat_route(&self, chat_id: &str) -> Result<Option<ChatRoute>> {
        let row = sqlx::query_as::<_, (String, String, Option<String>)>(
            "SELECT chat_id, thread_id, app_id FROM chat_routes WHERE chat_id = ?",
        )
        .bind(chat_id)
        .fetch_optional(&self.pool)
        .await?;
        Ok(row.map(|(chat_id, thread_id, app_id)| ChatRoute {
            chat_id,
            thread_id,
            app_id,
        }))
    }

    /// Pin a chat to a thread. Idempotent: an existing pin is left in place so a
    /// chat never migrates to a different thread mid-conversation. Returns
    /// `true` when this call created the pin, `false` when one already existed.
    pub async fn upsert_chat_route(
        &self,
        chat_id: &str,
        thread_id: &str,
        app_id: Option<&str>,
    ) -> Result<bool> {
        let now = now_iso();
        let result = sqlx::query(
            "INSERT INTO chat_routes (chat_id, thread_id, app_id, created_at, updated_at) \
             VALUES (?, ?, ?, ?, ?) \
             ON CONFLICT(chat_id) DO NOTHING",
        )
        .bind(chat_id)
        .bind(thread_id)
        .bind(app_id)
        .bind(&now)
        .bind(&now)
        .execute(&self.pool)
        .await?;
        Ok(result.rows_affected() > 0)
    }

    /// Every distinct `(app_id, profile_name)` a thread is bound to. This is the
    /// authoritative set of apps whose inbound consumer must stay alive,
    /// independent of which MCP sessions happen to be connected.
    pub async fn list_bound_apps(&self) -> Result<Vec<(String, Option<String>)>> {
        let rows = sqlx::query_as::<_, (String, Option<String>)>(
            "SELECT DISTINCT app_id, profile_name FROM thread_bindings",
        )
        .fetch_all(&self.pool)
        .await?;
        Ok(rows)
    }

    /// Buffer an inbound message for a thread that has no live peer. Idempotent
    /// on `input_id`, so a re-delivered event never duplicates the row.
    pub async fn insert_pending_input(
        &self,
        input_id: &str,
        chat_id: &str,
        app_id: Option<&str>,
        payload: &str,
    ) -> Result<()> {
        sqlx::query(
            "INSERT OR IGNORE INTO pending_inputs \
               (input_id, chat_id, app_id, payload, created_at) \
             VALUES (?, ?, ?, ?, ?)",
        )
        .bind(input_id)
        .bind(chat_id)
        .bind(app_id)
        .bind(payload)
        .bind(now_iso())
        .execute(&self.pool)
        .await?;
        Ok(())
    }

    /// Undelivered buffered messages whose chat is pinned to `thread_id`, in
    /// arrival order, paired with their `input_id` so delivery can be recorded.
    pub async fn take_pending_inputs_for_thread(
        &self,
        thread_id: &str,
    ) -> Result<Vec<(String, String)>> {
        let rows = sqlx::query_as::<_, (String, String)>(
            "SELECT p.input_id, p.payload FROM pending_inputs p \
             JOIN chat_routes c ON c.chat_id = p.chat_id \
             WHERE c.thread_id = ? AND p.delivered_at IS NULL \
             ORDER BY p.created_at ASC",
        )
        .bind(thread_id)
        .fetch_all(&self.pool)
        .await?;
        Ok(rows)
    }

    /// Distinct threads that still have undelivered buffered messages.
    ///
    /// Used when the global push channel (re)connects to flush everything that
    /// piled up while no channel was reachable. `take_pending_inputs_for_thread`
    /// is take-semantics (`delivered_at IS NULL`) and rows are marked delivered
    /// after a successful send, so a reconnect never re-sends an already
    /// delivered row.
    ///
    /// NOTE: rows for a thread that is later archived/deleted are not pruned on
    /// archive; they age out via [`cleanup_stale_pending_inputs`] (30-day TTL),
    /// which runs on startup.
    pub async fn pending_input_threads(&self) -> Result<Vec<String>> {
        let rows = sqlx::query_as::<_, (String,)>(
            "SELECT DISTINCT c.thread_id FROM pending_inputs p \
             JOIN chat_routes c ON c.chat_id = p.chat_id \
             WHERE p.delivered_at IS NULL",
        )
        .fetch_all(&self.pool)
        .await?;
        Ok(rows.into_iter().map(|(thread_id,)| thread_id).collect())
    }

    /// Mark buffered messages as delivered so they are never replayed again.
    pub async fn mark_inputs_delivered(&self, input_ids: &[String]) -> Result<()> {
        if input_ids.is_empty() {
            return Ok(());
        }
        let now = now_iso();
        let mut tx = self.pool.begin().await?;
        for input_id in input_ids {
            sqlx::query("UPDATE pending_inputs SET delivered_at = ? WHERE input_id = ?")
                .bind(&now)
                .bind(input_id)
                .execute(&mut *tx)
                .await?;
        }
        tx.commit().await?;
        Ok(())
    }

    /// Delete `pending_inputs` rows that are already delivered or older than
    /// [`PENDING_INPUT_TTL_DAYS`]. Called on open; returns the number of rows
    /// removed.
    pub async fn cleanup_stale_pending_inputs(&self) -> Result<u64> {
        let cutoff =
            (chrono::Utc::now() - chrono::Duration::days(PENDING_INPUT_TTL_DAYS)).to_rfc3339();
        self.cleanup_pending_inputs_older_than(&cutoff).await
    }

    /// Testable sweep: delete delivered rows and undelivered rows created
    /// before `cutoff_iso` (RFC3339 UTC, comparable as text).
    pub async fn cleanup_pending_inputs_older_than(&self, cutoff_iso: &str) -> Result<u64> {
        let result = sqlx::query(
            "DELETE FROM pending_inputs WHERE delivered_at IS NOT NULL OR created_at < ?",
        )
        .bind(cutoff_iso)
        .execute(&self.pool)
        .await?;
        Ok(result.rows_affected())
    }

    /// Complete a binding with the default `lark-cli` env (existing-profile app):
    /// write the binding and drop the pending row atomically.
    #[cfg(any(test, feature = "test-support"))]
    pub async fn complete_auth(
        &self,
        thread_id: &str,
        app_id: &str,
        bot_open_id: Option<&str>,
        now: &str,
    ) -> Result<()> {
        self.complete_auth_with_profile(thread_id, app_id, bot_open_id, now, None)
            .await
    }

    /// Complete a successful creation: write the binding (recording the profile
    /// name) and drop the pending row in one transaction.
    pub async fn complete_auth_with_profile(
        &self,
        thread_id: &str,
        app_id: &str,
        bot_open_id: Option<&str>,
        now: &str,
        profile_name: Option<&str>,
    ) -> Result<()> {
        let mut tx = self.pool.begin().await?;
        write_binding(&mut tx, thread_id, app_id, bot_open_id, now, profile_name).await?;
        sqlx::query("DELETE FROM pending_auth WHERE thread_id = ?")
            .bind(thread_id)
            .execute(&mut *tx)
            .await?;
        tx.commit().await?;
        Ok(())
    }

    /// Remove expired **device-flow** pending rows. Called on open and before
    /// reads so a stale device_code is never polled.
    ///
    /// Create-mode rows are deliberately excluded: their expiry must be handled
    /// by the app creator (which kills the child process group first). Deleting
    /// them here would orphan the child.
    pub async fn cleanup_expired_pending(&self, now: i64) -> Result<u64> {
        let result =
            sqlx::query("DELETE FROM pending_auth WHERE expires_at <= ? AND mode = 'device'")
                .bind(now)
                .execute(&self.pool)
                .await?;
        Ok(result.rows_affected())
    }

    #[cfg(any(test, feature = "test-support"))]
    pub async fn close(&self) {
        self.pool.close().await;
    }
}

pub fn now_unix_seconds() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0)
}

pub fn now_iso() -> String {
    chrono::Utc::now().to_rfc3339()
}

#[cfg(unix)]
fn set_dir_permissions_private(dir: &Path) -> Result<()> {
    use std::os::unix::fs::PermissionsExt;
    std::fs::set_permissions(dir, std::fs::Permissions::from_mode(0o700))
        .with_context(|| format!("chmod 0700 {}", dir.display()))?;
    Ok(())
}

/// Public wrapper so the binary can tighten a log directory to 0700.
pub fn ensure_private_dir(dir: &Path) -> Result<()> {
    set_dir_permissions_private(dir)
}

#[cfg(not(unix))]
fn set_dir_permissions_private(_dir: &Path) -> Result<()> {
    Ok(())
}

#[cfg(unix)]
fn set_file_permissions_private(path: &Path) -> Result<()> {
    use std::os::unix::fs::PermissionsExt;
    std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o600))
        .with_context(|| format!("chmod 0600 {}", path.display()))?;
    Ok(())
}

#[cfg(not(unix))]
fn set_file_permissions_private(_path: &Path) -> Result<()> {
    Ok(())
}

/// Tighten the DB file and any SQLite WAL/SHM sidecars that exist to 0600.
fn tighten_db_file_permissions(db_path: &Path) -> Result<()> {
    let mut candidates = vec![db_path.to_path_buf()];
    for suffix in ["-wal", "-shm"] {
        let mut sidecar = db_path.as_os_str().to_os_string();
        sidecar.push(suffix);
        candidates.push(PathBuf::from(sidecar));
    }
    for path in candidates {
        if path.exists() {
            set_file_permissions_private(&path)?;
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn binds_two_threads_to_different_apps_independently() {
        let store = Store::open_in_memory().await.unwrap();
        let now = now_iso();
        store
            .upsert_binding("thread-a", "cli_a", Some("ou_a"), &now)
            .await
            .unwrap();
        store
            .upsert_binding("thread-b", "cli_b", Some("ou_b"), &now)
            .await
            .unwrap();
        assert_eq!(
            store.get_binding("thread-a").await.unwrap().unwrap().app_id,
            "cli_a"
        );
        assert_eq!(
            store.get_binding("thread-b").await.unwrap().unwrap().app_id,
            "cli_b"
        );
    }

    #[tokio::test]
    async fn pending_survives_reopen_and_is_cleaned_when_expired() {
        let dir = std::env::temp_dir().join(format!("lark-store-{}", uuid_like()));
        {
            let store = Store::open(&dir).await.unwrap();
            store
                .upsert_pending(&PendingAuth::device(
                    "t1",
                    "cli_a",
                    "dc",
                    "https://x",
                    now_unix_seconds() + 600,
                ))
                .await
                .unwrap();
            store.close().await;
        }
        {
            let store = Store::open(&dir).await.unwrap();
            assert!(store.get_pending("t1").await.unwrap().is_some());
            store
                .upsert_pending(&PendingAuth::device(
                    "t2",
                    "cli_a",
                    "dc2",
                    "https://y",
                    now_unix_seconds() - 1,
                ))
                .await
                .unwrap();
            store
                .cleanup_expired_pending(now_unix_seconds())
                .await
                .unwrap();
            assert!(store.get_pending("t2").await.unwrap().is_none());
            store.close().await;
        }
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[tokio::test]
    async fn complete_auth_writes_binding_and_drops_pending() {
        let store = Store::open_in_memory().await.unwrap();
        store
            .upsert_pending(&PendingAuth::device(
                "t1",
                "cli_a",
                "dc",
                "https://x",
                now_unix_seconds() + 600,
            ))
            .await
            .unwrap();
        store
            .complete_auth("t1", "cli_a", Some("ou_a"), &now_iso())
            .await
            .unwrap();
        assert_eq!(
            store.get_binding("t1").await.unwrap().unwrap().app_id,
            "cli_a"
        );
        assert!(store.get_pending("t1").await.unwrap().is_none());
    }

    #[tokio::test]
    async fn complete_auth_with_profile_round_trips_profile_name() {
        let store = Store::open_in_memory().await.unwrap();
        store
            .complete_auth_with_profile("t1", "cli_a", None, &now_iso(), Some("morpheus-bot-xyz"))
            .await
            .unwrap();
        let binding = store.get_binding("t1").await.unwrap().unwrap();
        assert_eq!(binding.app_id, "cli_a");
        assert_eq!(binding.profile_name.as_deref(), Some("morpheus-bot-xyz"));
    }

    #[tokio::test]
    async fn cleanup_expired_pending_leaves_create_rows_alone() {
        let store = Store::open_in_memory().await.unwrap();
        let now = now_unix_seconds();
        store
            .upsert_pending(&PendingAuth::device("dev", "cli_a", "dc", "u", now - 1))
            .await
            .unwrap();
        store
            .upsert_pending(&PendingAuth {
                thread_id: "create".into(),
                app_id: String::new(),
                device_code: String::new(),
                verification_url: "u".into(),
                expires_at: now - 1,
                mode: PendingMode::Create,
                pid: Some(1),
                profile_name: Some("morpheus-bot-x".into()),
            })
            .await
            .unwrap();
        store.cleanup_expired_pending(now).await.unwrap();
        assert!(store.get_pending("dev").await.unwrap().is_none());
        assert!(store.get_pending("create").await.unwrap().is_some());
    }

    #[tokio::test]
    async fn chat_route_persists_across_reopen_and_never_repoints() {
        let dir = std::env::temp_dir().join(format!("lark-route-{}", uuid_like()));
        {
            let store = Store::open(&dir).await.unwrap();
            assert!(store.get_chat_route("oc_1").await.unwrap().is_none());
            store
                .upsert_chat_route("oc_1", "thread-a", Some("cli_a"))
                .await
                .unwrap();
            store.close().await;
        }
        {
            let store = Store::open(&dir).await.unwrap();
            let route = store.get_chat_route("oc_1").await.unwrap().unwrap();
            assert_eq!(route.thread_id, "thread-a");
            assert_eq!(route.app_id.as_deref(), Some("cli_a"));
            // Re-pinning an existing chat is a no-op: it stays on its thread.
            store
                .upsert_chat_route("oc_1", "thread-b", Some("cli_a"))
                .await
                .unwrap();
            assert_eq!(
                store
                    .get_chat_route("oc_1")
                    .await
                    .unwrap()
                    .unwrap()
                    .thread_id,
                "thread-a"
            );
            store.close().await;
        }
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[tokio::test]
    async fn concurrent_thread_bindings_do_not_lose_updates() {
        let store = Store::open_in_memory().await.unwrap();
        let mut handles = Vec::new();
        for index in 0..16 {
            let store = store.clone();
            handles.push(tokio::spawn(async move {
                let now = now_iso();
                store
                    .complete_auth(
                        &format!("thread-{index}"),
                        &format!("cli_{index}"),
                        None,
                        &now,
                    )
                    .await
                    .unwrap();
            }));
        }
        for handle in handles {
            handle.await.unwrap();
        }
        for index in 0..16 {
            let binding = store
                .get_binding(&format!("thread-{index}"))
                .await
                .unwrap()
                .unwrap();
            assert_eq!(binding.app_id, format!("cli_{index}"));
        }
    }

    fn uuid_like() -> String {
        let nanos = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_nanos())
            .unwrap_or(0);
        format!("{nanos}-{}", std::process::id())
    }

    #[tokio::test]
    async fn cleanup_pending_inputs_drops_delivered_and_expired_rows() {
        let store = Store::open_in_memory().await.unwrap();
        let now = chrono::Utc::now();
        let old = (now - chrono::Duration::days(PENDING_INPUT_TTL_DAYS + 1)).to_rfc3339();
        let fresh = now.to_rfc3339();
        let cutoff = (now - chrono::Duration::days(PENDING_INPUT_TTL_DAYS)).to_rfc3339();

        // Old undelivered row: expired by TTL.
        sqlx::query(
            "INSERT INTO pending_inputs (input_id, chat_id, app_id, payload, created_at) \
             VALUES ('old', 'oc_1', 'cli_a', '{}', ?)",
        )
        .bind(&old)
        .execute(&store.pool)
        .await
        .unwrap();
        // Fresh undelivered row: must survive.
        sqlx::query(
            "INSERT INTO pending_inputs (input_id, chat_id, app_id, payload, created_at) \
             VALUES ('fresh', 'oc_1', 'cli_a', '{}', ?)",
        )
        .bind(&fresh)
        .execute(&store.pool)
        .await
        .unwrap();
        // Delivered row (even if fresh): dropped.
        sqlx::query(
            "INSERT INTO pending_inputs \
               (input_id, chat_id, app_id, payload, created_at, delivered_at) \
             VALUES ('done', 'oc_1', 'cli_a', '{}', ?, ?)",
        )
        .bind(&fresh)
        .bind(&fresh)
        .execute(&store.pool)
        .await
        .unwrap();

        let removed = store
            .cleanup_pending_inputs_older_than(&cutoff)
            .await
            .unwrap();
        assert_eq!(removed, 2);
        let remaining: Vec<(String,)> = sqlx::query_as("SELECT input_id FROM pending_inputs")
            .fetch_all(&store.pool)
            .await
            .unwrap();
        assert_eq!(remaining, vec![("fresh".to_string(),)]);
    }

    #[cfg(unix)]
    #[tokio::test]
    async fn open_tightens_db_and_wal_sidecar_permissions() {
        use std::os::unix::fs::PermissionsExt;

        let dir = std::env::temp_dir().join(format!("lark-perms-{}", uuid_like()));
        let store = Store::open(&dir).await.unwrap();
        // A write guarantees the WAL/SHM sidecars exist while the pool is open.
        store
            .upsert_binding("thread-a", "cli_a", None, &now_iso())
            .await
            .unwrap();
        for suffix in ["", "-wal", "-shm"] {
            let path = dir.join(format!("state.db{suffix}"));
            if !path.exists() {
                continue;
            }
            let mode = std::fs::metadata(&path).unwrap().permissions().mode() & 0o777;
            assert_eq!(
                mode,
                0o600,
                "{} should be 0600, got {mode:o}",
                path.display()
            );
        }
        store.close().await;
        let _ = std::fs::remove_dir_all(&dir);
    }
}
