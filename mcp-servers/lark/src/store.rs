//! SQLite-backed state owned entirely by the lark MCP server.
//!
//! Two things live here and nowhere else:
//! - `thread_bindings`: which Feishu/Lark app (bot) a thread is bound to.
//! - `pending_auth`: an in-flight device-flow authorization keyed by thread,
//!   persisted so a service restart keeps the 10-minute window alive.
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
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PendingAuth {
    pub thread_id: String,
    pub app_id: String,
    pub device_code: String,
    pub verification_url: String,
    pub expires_at: i64,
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
        // SQLite creates the file with the process umask; tighten it to 0600.
        set_file_permissions_private(&path)?;
        let store = Self { pool };
        store.cleanup_expired_pending(now_unix_seconds()).await?;
        Ok(store)
    }

    /// In-memory store for tests. Shares the same schema/migrations.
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
        let row = sqlx::query_as::<_, (String, String, Option<String>, String, String)>(
            "SELECT thread_id, app_id, bot_open_id, bound_at, updated_at \
             FROM thread_bindings WHERE thread_id = ?",
        )
        .bind(thread_id)
        .fetch_optional(&self.pool)
        .await?;
        Ok(row.map(
            |(thread_id, app_id, bot_open_id, bound_at, updated_at)| ThreadBinding {
                thread_id,
                app_id,
                bot_open_id,
                bound_at,
                updated_at,
            },
        ))
    }

    /// Upsert a thread binding inside its own transaction.
    pub async fn upsert_binding(
        &self,
        thread_id: &str,
        app_id: &str,
        bot_open_id: Option<&str>,
        now: &str,
    ) -> Result<()> {
        let mut tx = self.pool.begin().await?;
        sqlx::query(
            "INSERT INTO thread_bindings (thread_id, app_id, bot_open_id, bound_at, updated_at) \
             VALUES (?, ?, ?, ?, ?) \
             ON CONFLICT(thread_id) DO UPDATE SET \
               app_id = excluded.app_id, \
               bot_open_id = excluded.bot_open_id, \
               updated_at = excluded.updated_at",
        )
        .bind(thread_id)
        .bind(app_id)
        .bind(bot_open_id)
        .bind(now)
        .bind(now)
        .execute(&mut *tx)
        .await?;
        tx.commit().await?;
        Ok(())
    }

    pub async fn get_pending(&self, thread_id: &str) -> Result<Option<PendingAuth>> {
        let row = sqlx::query_as::<_, (String, String, String, String, i64)>(
            "SELECT thread_id, app_id, device_code, verification_url, expires_at \
             FROM pending_auth WHERE thread_id = ?",
        )
        .bind(thread_id)
        .fetch_optional(&self.pool)
        .await?;
        Ok(row.map(
            |(thread_id, app_id, device_code, verification_url, expires_at)| PendingAuth {
                thread_id,
                app_id,
                device_code,
                verification_url,
                expires_at,
            },
        ))
    }

    pub async fn upsert_pending(&self, pending: &PendingAuth) -> Result<()> {
        let mut tx = self.pool.begin().await?;
        sqlx::query(
            "INSERT INTO pending_auth \
               (thread_id, app_id, device_code, verification_url, expires_at) \
             VALUES (?, ?, ?, ?, ?) \
             ON CONFLICT(thread_id) DO UPDATE SET \
               app_id = excluded.app_id, \
               device_code = excluded.device_code, \
               verification_url = excluded.verification_url, \
               expires_at = excluded.expires_at",
        )
        .bind(&pending.thread_id)
        .bind(&pending.app_id)
        .bind(&pending.device_code)
        .bind(&pending.verification_url)
        .bind(pending.expires_at)
        .execute(&mut *tx)
        .await?;
        tx.commit().await?;
        Ok(())
    }

    pub async fn delete_pending(&self, thread_id: &str) -> Result<()> {
        sqlx::query("DELETE FROM pending_auth WHERE thread_id = ?")
            .bind(thread_id)
            .execute(&self.pool)
            .await?;
        Ok(())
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

    /// Complete a successful authorization: write the binding and drop the
    /// pending row atomically so a poll never leaves half-applied state.
    pub async fn complete_auth(
        &self,
        thread_id: &str,
        app_id: &str,
        bot_open_id: Option<&str>,
        now: &str,
    ) -> Result<()> {
        let mut tx = self.pool.begin().await?;
        sqlx::query(
            "INSERT INTO thread_bindings (thread_id, app_id, bot_open_id, bound_at, updated_at) \
             VALUES (?, ?, ?, ?, ?) \
             ON CONFLICT(thread_id) DO UPDATE SET \
               app_id = excluded.app_id, \
               bot_open_id = excluded.bot_open_id, \
               updated_at = excluded.updated_at",
        )
        .bind(thread_id)
        .bind(app_id)
        .bind(bot_open_id)
        .bind(now)
        .bind(now)
        .execute(&mut *tx)
        .await?;
        sqlx::query("DELETE FROM pending_auth WHERE thread_id = ?")
            .bind(thread_id)
            .execute(&mut *tx)
            .await?;
        tx.commit().await?;
        Ok(())
    }

    /// Remove pending rows whose window has passed. Called on open and before
    /// reads of a pending row so a stale device_code is never polled.
    pub async fn cleanup_expired_pending(&self, now: i64) -> Result<u64> {
        let result = sqlx::query("DELETE FROM pending_auth WHERE expires_at <= ?")
            .bind(now)
            .execute(&self.pool)
            .await?;
        Ok(result.rows_affected())
    }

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
                .upsert_pending(&PendingAuth {
                    thread_id: "t1".into(),
                    app_id: "cli_a".into(),
                    device_code: "dc".into(),
                    verification_url: "https://x".into(),
                    expires_at: now_unix_seconds() + 600,
                })
                .await
                .unwrap();
            store.close().await;
        }
        {
            let store = Store::open(&dir).await.unwrap();
            assert!(store.get_pending("t1").await.unwrap().is_some());
            store
                .upsert_pending(&PendingAuth {
                    thread_id: "t2".into(),
                    app_id: "cli_a".into(),
                    device_code: "dc2".into(),
                    verification_url: "https://y".into(),
                    expires_at: now_unix_seconds() - 1,
                })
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
            .upsert_pending(&PendingAuth {
                thread_id: "t1".into(),
                app_id: "cli_a".into(),
                device_code: "dc".into(),
                verification_url: "https://x".into(),
                expires_at: now_unix_seconds() + 600,
            })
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
}
