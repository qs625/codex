//! Test-only observable counter of `collect_git_info` invocations, keyed by cwd.
//!
//! Enabled via the `collect-counter` feature so cross-crate tests (thread-store,
//! rollout, thread-service) can assert how many times git info is collected on a
//! code path without changing the collection logic itself.
//!
//! The counter is keyed by the exact cwd argument, not global, so a test that
//! points at its own unique temp directory can assert deterministically even
//! while other tests collect git for the repository cwd in parallel.

use std::collections::HashMap;
use std::path::Path;
use std::path::PathBuf;
use std::sync::Mutex;
use std::sync::OnceLock;

fn calls_by_cwd() -> &'static Mutex<HashMap<PathBuf, usize>> {
    static CALLS: OnceLock<Mutex<HashMap<PathBuf, usize>>> = OnceLock::new();
    CALLS.get_or_init(|| Mutex::new(HashMap::new()))
}

pub(crate) fn record_collect_git_info_call(cwd: &Path) {
    let mut guard = calls_by_cwd()
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    *guard.entry(cwd.to_path_buf()).or_insert(0) += 1;
}

/// Number of `collect_git_info` calls observed for exactly this cwd.
pub fn collect_git_info_call_count(cwd: &Path) -> usize {
    let guard = calls_by_cwd()
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    guard.get(cwd).copied().unwrap_or(0)
}

/// Reset the counter for exactly this cwd to zero.
pub fn reset_collect_git_info_call_count(cwd: &Path) {
    let mut guard = calls_by_cwd()
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    guard.remove(cwd);
}

fn spawns_by_cwd() -> &'static Mutex<HashMap<PathBuf, usize>> {
    static SPAWNS: OnceLock<Mutex<HashMap<PathBuf, usize>>> = OnceLock::new();
    SPAWNS.get_or_init(|| Mutex::new(HashMap::new()))
}

/// Record one `git` subprocess spawn for this cwd.
///
/// Keyed by the exact cwd argument so a test pointing at its own temp directory
/// can assert deterministically even while other tests spawn git in parallel.
pub(crate) fn record_git_spawn(cwd: &Path) {
    let mut guard = spawns_by_cwd()
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    *guard.entry(cwd.to_path_buf()).or_insert(0) += 1;
}

/// Number of `git` subprocess spawns observed for exactly this cwd.
pub fn git_spawn_count(cwd: &Path) -> usize {
    let guard = spawns_by_cwd()
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    guard.get(cwd).copied().unwrap_or(0)
}

/// Reset the git-spawn counter for exactly this cwd to zero.
pub fn reset_git_spawn_count(cwd: &Path) {
    let mut guard = spawns_by_cwd()
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    guard.remove(cwd);
}
