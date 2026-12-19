//! Records the latest authoritative remote `/models` catalog per provider.
//!
//! Only a successful, non-empty remote refresh updates the record. Offline
//! reads, cache hits, stale fallbacks, failures, and empty responses leave the
//! previous record untouched, so consumers can rely on the presence of a
//! record as proof that the provider actually advertised this slug set.

use std::collections::HashMap;
use std::path::Path;
use std::sync::Mutex;
use std::sync::OnceLock;
use std::time::SystemTime;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RemoteModelCatalogSnapshot {
    /// Slugs the provider advertised in its last successful `/models` response.
    pub slugs: Vec<String>,
    /// When the successful refresh was recorded.
    pub fetched_at: SystemTime,
}

fn snapshots() -> &'static Mutex<HashMap<String, RemoteModelCatalogSnapshot>> {
    static SNAPSHOTS: OnceLock<Mutex<HashMap<String, RemoteModelCatalogSnapshot>>> =
        OnceLock::new();
    SNAPSHOTS.get_or_init(|| Mutex::new(HashMap::new()))
}

/// Record one successful, non-empty remote catalog refresh for `provider_id`.
///
/// Empty slug sets are ignored: an empty remote response is not proof that
/// every configured model disappeared.
fn snapshot_key(codex_home: &Path, provider_id: &str) -> String {
    format!("{}::{}", codex_home.display(), provider_id)
}

/// Record one successful, non-empty remote catalog refresh for `provider_id`
/// under `codex_home`.
///
/// Empty slug sets are ignored: an empty remote response is not proof that
/// every configured model disappeared.
pub fn record_remote_model_catalog(codex_home: &Path, provider_id: &str, slugs: Vec<String>) {
    if provider_id.is_empty() || slugs.is_empty() {
        return;
    }
    let mut guard = snapshots()
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    guard.insert(
        snapshot_key(codex_home, provider_id),
        RemoteModelCatalogSnapshot {
            slugs,
            fetched_at: SystemTime::now(),
        },
    );
}

/// Latest authoritative remote catalog recorded for `provider_id` under
/// `codex_home`, if any.
pub fn latest_remote_model_catalog(
    codex_home: &Path,
    provider_id: &str,
) -> Option<RemoteModelCatalogSnapshot> {
    snapshots()
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
        .get(&snapshot_key(codex_home, provider_id))
        .cloned()
}

/// Consume the latest authoritative remote catalog for `provider_id`.
///
/// Each successful remote refresh triggers one stale `model_options` prune;
/// consuming the record prevents a later unrelated read from pruning against
/// an old snapshot.
pub fn take_remote_model_catalog(
    codex_home: &Path,
    provider_id: &str,
) -> Option<RemoteModelCatalogSnapshot> {
    snapshots()
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
        .remove(&snapshot_key(codex_home, provider_id))
}

#[cfg(test)]
pub(crate) fn clear_remote_model_catalogs() {
    snapshots()
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
        .clear();
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;

    #[test]
    fn records_non_empty_catalog_and_ignores_empty_or_missing_provider() {
        let home = PathBuf::from("/tmp/remote-catalog-test-home");
        record_remote_model_catalog(&home, "p1", Vec::new());
        assert!(latest_remote_model_catalog(&home, "p1").is_none());
        record_remote_model_catalog(&home, "", vec!["m".to_string()]);
        assert!(latest_remote_model_catalog(&home, "").is_none());

        record_remote_model_catalog(&home, "p1", vec!["a".to_string(), "b".to_string()]);
        let snapshot = latest_remote_model_catalog(&home, "p1").expect("recorded");
        assert_eq!(snapshot.slugs, vec!["a", "b"]);
        assert!(latest_remote_model_catalog(&home, "p2").is_none());

        record_remote_model_catalog(&home, "p1", Vec::new());
        let snapshot = latest_remote_model_catalog(&home, "p1").expect("previous kept");
        assert_eq!(snapshot.slugs, vec!["a", "b"]);
    }
}
