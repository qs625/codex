//! Feishu/Lark MCP server backing `morpheus-lark-mcp`.
//!
//! Wraps the locally installed `lark-cli` to expose a small, semantic set of
//! IM tools to the agent, and (when the client advertises an `mcp-input`
//! capability extension) pushes inbound Feishu messages into the agent context.

pub mod cli;
pub mod events;
pub mod server;
pub mod subscription;

mod schema;

pub use cli::Identity;
pub use server::GET_CHAT_TOOL;
pub use server::LIST_MESSAGES_TOOL;
pub use server::LarkMcpServer;
pub use server::REPLY_MESSAGE_TOOL;
pub use server::SEARCH_MESSAGES_TOOL;
pub use server::SEND_MESSAGE_TOOL;
