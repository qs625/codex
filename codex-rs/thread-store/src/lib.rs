//! Storage-neutral thread persistence interfaces.
//!
//! Application code should treat [`protocol::ThreadId`] as the only durable thread handle.
//! Implementations are responsible for resolving that id to local rollout files, RPC requests, or
//! any other backing store.

mod in_memory;
mod live_thread;
mod local;
mod phase_trace;
mod thread_metadata_sync;

pub use in_memory::InMemoryThreadStore;
#[cfg(any(test, feature = "test-support"))]
pub use in_memory::InMemoryThreadStoreCalls;
pub use live_thread::DefaultLiveThreadFactory;
pub use live_thread::LiveThread;
pub use local::LocalThreadStore;
pub use local::LocalThreadStoreConfig;
pub use thread_store_api::*;

pub use phase_trace::install_phase_trace_hook;
