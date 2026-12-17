//! MCP 工具适配器与 stdio 传输。

use super::*;

pub(super) struct McpTool {
    pub(super) client: Arc<McpClient>,
    pub(super) spec: ToolSpec,
    pub(super) remote_name: String,
}

#[async_trait]
impl Tool for McpTool {
    fn spec(&self) -> ToolSpec {
        self.spec.clone()
    }

    async fn call(&self, arguments: Value, _context: &ToolContext) -> Result<Value, ToolError> {
        self.client.call_tool(&self.remote_name, arguments).await
    }
}

pub(super) type BoxedReader = Box<dyn AsyncRead + Send + Unpin>;
pub(super) type BoxedWriter = Box<dyn AsyncWrite + Send + Unpin>;

pub(super) fn spawn_stderr_log(stderr: BoxedReader) {
    tokio::spawn(async move {
        let mut lines = BufReader::new(stderr).lines();
        while let Ok(Some(line)) = lines.next_line().await {
            tracing::warn!(target: "dimworld_agent::mcp", "MCP stderr: {line}");
        }
    });
}

pub(super) struct StdioTransport {
    pub(super) stdin: BoxedWriter,
    pub(super) stdout: BufReader<BoxedReader>,
}

#[async_trait]
impl McpTransport for StdioTransport {
    async fn send_line(&mut self, line: &str) -> Result<(), McpError> {
        self.stdin.write_all(line.as_bytes()).await?;
        self.stdin.write_all(b"\n").await?;
        self.stdin.flush().await?;
        Ok(())
    }

    async fn recv_line(&mut self) -> Result<Option<String>, McpError> {
        let mut line = String::new();
        let read = self.stdout.read_line(&mut line).await?;
        Ok((read > 0).then_some(line))
    }
}
