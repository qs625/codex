#[cfg(test)]
mod apply;
#[cfg(test)]
mod branch;
mod errors;
mod info;
mod object_id;
#[cfg(test)]
mod operations;

#[cfg(any(test, feature = "collect-counter"))]
pub mod counter;

pub use errors::GitToolingError;
pub use info::CommitLogEntry;
pub use info::GitDiffToRemote;
pub use info::GitInfo;
pub use info::canonicalize_git_remote_url;
pub use info::collect_git_info;
pub use info::get_git_remote_urls_assume_git_repo;
pub use info::get_git_repo_root;
pub use info::get_has_changes;
pub use info::get_head_commit_hash;
pub use info::git_diff_to_remote;
pub use info::recent_commits;
pub use info::resolve_root_git_project_for_trust;
pub use object_id::git_blob_oid;
pub use protocol::protocol::GitSha;

#[cfg(test)]
#[path = "integration_tests.rs"]
mod integration_tests;
