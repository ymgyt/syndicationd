use clap::Args;

use crate::config::ConfigResolver;

/// Serve MCP tools over standard input and output
#[derive(Args, Debug)]
pub struct McpCommand;

impl McpCommand {
    pub async fn run(self, config: &ConfigResolver) -> anyhow::Result<()> {
        mcp::serve_stdio(config.daemon_client()?).await
    }
}
