/// JSON-RPC request, response, and error types.
pub mod protocol;
/// MCP server and standard input/output transport.
pub mod server;
/// MCP tool definitions and desktop command dispatch.
pub mod tools;

pub use server::{run_stdio_server, McpServerContext};
pub use tools::list_mcp_tools;
