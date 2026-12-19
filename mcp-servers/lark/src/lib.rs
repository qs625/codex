//! Feishu/Lark MCP server backing `morpheus-lark-mcp`.
//!
//! Wraps the locally installed `lark-cli` to expose a small, semantic set of
//! IM tools to the agent, and (when the client advertises an `mcp-input`
//! capability extension) pushes inbound Feishu messages into the agent context.

pub mod auth;
pub mod cli;
pub mod create;
pub mod events;
pub mod router;
pub mod server;
pub mod store;
pub mod subscription;

mod schema;

pub use cli::Identity;
pub use server::LarkMcpServer;
pub use store::Store;
