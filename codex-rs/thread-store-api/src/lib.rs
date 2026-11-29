//! Storage-neutral thread persistence API.
//!
//! This crate owns the thread-store trait, error type, and DTOs. Concrete
//! implementations such as local JSONL/state-db storage live in
//! `thread-store`.

mod error;
mod live;
mod store;
mod types;

pub use error::ThreadStoreError;
pub use error::ThreadStoreResult;
pub use live::LiveThreadFactory;
pub use live::LiveThreadHandle;
pub use live::SharedLiveThread;
pub use live::ThreadStoreFuture;
pub use store::ThreadStore;
pub use store::RestartRecoveryProbe;
pub use types::AppendThreadItemsParams;
pub use types::ArchiveThreadParams;
pub use types::CHAT_THREAD_TITLE_MAX_CHARS;
pub use types::ClearableField;
pub use types::CreateThreadParams;
pub use types::ExternalLiveRestoreEligibility;
pub use types::GitInfoPatch;
pub use types::ItemPage;
pub use types::ListItemsParams;
pub use types::ListThreadsParams;
pub use types::ListTurnsParams;
pub use types::LoadThreadHistoryParams;
pub use types::ReadThreadByRolloutPathParams;
pub use types::ReadThreadParams;
pub use types::ReadThreadProviderFactsParams;
pub use types::ResumeThreadParams;
pub use types::RunConfigPatchMode;
pub use types::SortDirection;
pub use types::StoredThread;
pub use types::StoredThreadHistory;
pub use types::StoredTurn;
pub use types::StoredTurnError;
pub use types::StoredTurnItemsView;
pub use types::StoredTurnStatus;
pub use types::ThreadArchiveStatus;
pub use types::ThreadEventPersistenceMode;
pub use types::ThreadMetadataPatch;
pub use types::ThreadPage;
pub use types::ThreadPersistenceMetadata;
pub use types::ThreadSortKey;
pub use types::ThreadTitleUpdate;
pub use types::ThreadTitleUpdateOutcome;
pub use types::TurnPage;
pub use types::UpdateThreadMetadataParams;
pub use types::external_live_restore_eligibility;
pub use types::is_persisted_external_thread;
pub use types::is_external_thread_facts;
pub use types::PersistedExternalThreadFacts;
pub use types::parse_session_source;
pub use types::latest_external_reconnect_descriptor;
pub use types::normalize_chat_thread_title;
pub use types::persisted_external_root_provider_id;
pub use types::persisted_external_provider_id;
