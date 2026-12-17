//! 通用 Agent 工具注册与联网搜索/抓取工具。

use super::file_tools::*;
use super::html::*;
use super::net::*;
use super::shell_tool::*;
use super::util::*;
use super::workspace::*;
use super::*;

pub fn general_tools(root: &Path) -> Result<Vec<Arc<dyn Tool>>, String> {
    let workspace = Workspace::new(root.to_path_buf())?;
    // 作业记录和日志放系统临时目录：不污染用户项目，也不跨机器同步。
    let jobs_root = std::env::temp_dir().join("dimworld-agent-jobs");
    let tools: Vec<Arc<dyn Tool>> = vec![
        Arc::new(WebSearchTool {}),
        Arc::new(WebFetchTool {}),
        Arc::new(FileListTool {
            workspace: workspace.clone(),
        }),
        Arc::new(FileReadTool {
            workspace: workspace.clone(),
        }),
        Arc::new(FileWriteTool {
            workspace: workspace.clone(),
        }),
        Arc::new(FileEditTool {
            workspace: workspace.clone(),
        }),
        Arc::new(FileGlobTool {
            workspace: workspace.clone(),
        }),
        Arc::new(FileGrepTool {
            workspace: workspace.clone(),
        }),
        Arc::new(FileDeleteTool {
            workspace: workspace.clone(),
        }),
        Arc::new(FileMoveTool {
            workspace: workspace.clone(),
        }),
        Arc::new(ShellRunTool {
            workspace: workspace.clone(),
        }),
        Arc::new(crate::agent::jobs::JobStartTool {
            root: jobs_root.clone(),
            workspace: workspace.clone(),
        }),
        Arc::new(crate::agent::jobs::JobStatusTool {
            root: jobs_root.clone(),
            workspace: workspace.clone(),
        }),
        Arc::new(crate::agent::jobs::JobLogsTool {
            root: jobs_root.clone(),
            workspace: workspace.clone(),
        }),
        Arc::new(crate::agent::jobs::JobStopTool {
            root: jobs_root,
            workspace: workspace.clone(),
        }),
    ];
    Ok(tools)
}

struct WebSearchTool {}

#[async_trait]
impl Tool for WebSearchTool {
    fn spec(&self) -> ToolSpec {
        ToolSpec::new(
            "web.search",
            "联网搜索公开网页，返回标题、链接和摘要。用于查新闻、资料、事实核对；需要 network 能力。",
            json!({
                "type": "object",
                "properties": {
                    "query": {"type": "string", "description": "搜索关键词"},
                    "limit": {"type": "integer", "minimum": 1, "maximum": 10, "description": "返回条数，默认 5"}
                },
                "required": ["query"]
            }),
            ToolPermission::Read,
        )
        .with_capabilities(vec![ToolCapability::Network])
    }

    async fn call(&self, arguments: Value, _context: &ToolContext) -> Result<Value, ToolError> {
        let query = required_text(&arguments, "query")?;
        if query.chars().count() > 300 {
            return Err(ToolError::InvalidArguments("query 最多 300 字".into()));
        }
        let limit = optional_usize(&arguments, "limit", 5, 10);
        let (source, mut results) = if is_cjk_query(&query) {
            ("sogou", self.search_sogou(&query).await?)
        } else {
            ("bing-rss", self.search_bing(&query).await?)
        };
        if results.is_empty() {
            return Err(ToolError::Failed(
                "搜索没有返回结果；可以换关键词，或直接用 web.fetch 打开已知网址".into(),
            ));
        }
        results.truncate(limit);
        Ok(json!({
            "query": query,
            "count": results.len(),
            "source": source,
            "results": results,
        }))
    }
}

impl WebSearchTool {
    async fn search_bing(&self, query: &str) -> Result<Vec<Value>, ToolError> {
        let mut url = Url::parse(BING_ENDPOINT)
            .map_err(|err| ToolError::Failed(format!("搜索地址无效: {err}")))?;
        url.query_pairs_mut()
            .append_pair("q", query)
            .append_pair("format", "rss");
        let response = self
            .send_search(
                url,
                &[("accept", "application/rss+xml, application/xml, text/xml")],
            )
            .await?;
        let bytes = read_limited_response(response, MAX_WEB_BYTES).await?;
        let body = String::from_utf8_lossy(&bytes);
        Ok(parse_rss_results(&body))
    }

    async fn search_sogou(&self, query: &str) -> Result<Vec<Value>, ToolError> {
        let mut url = Url::parse(SOGOU_ENDPOINT)
            .map_err(|err| ToolError::Failed(format!("搜索地址无效: {err}")))?;
        url.query_pairs_mut()
            .append_pair("query", query)
            .append_pair("ie", "utf8");
        let response = self
            .send_search(
                url,
                &[
                    (
                        "user-agent",
                        "Mozilla/5.0 (iPhone; CPU iPhone OS 17_0 like Mac OS X) AppleWebKit/605.1.15 Mobile/15E148 Safari/604.1",
                    ),
                    ("accept-language", "zh-CN,zh;q=0.9"),
                ],
            )
            .await?;
        let bytes = read_limited_response(response, MAX_WEB_BYTES).await?;
        let body = String::from_utf8_lossy(&bytes);
        if body.contains("访问异常") || body.contains("anti-box") || body.contains("验证码")
        {
            return Err(ToolError::Failed(
                "搜索服务要求人机验证，请稍后重试或改用 web.fetch".into(),
            ));
        }
        Ok(parse_sogou_results(&body))
    }

    async fn send_search(
        &self,
        mut url: Url,
        headers: &[(&str, &str)],
    ) -> Result<reqwest::Response, ToolError> {
        for _ in 0..=4 {
            let client = pinned_client(&url).await?;
            let mut request = client.get(url.clone());
            for (name, value) in headers {
                request = request.header(*name, *value);
            }
            let response = request
                .send()
                .await
                .map_err(|err| ToolError::Failed(format!("搜索请求失败: {err}")))?;
            if response.status().is_redirection() {
                let location = response
                    .headers()
                    .get(reqwest::header::LOCATION)
                    .and_then(|value| value.to_str().ok())
                    .ok_or_else(|| ToolError::Failed("搜索重定向缺少 Location".into()))?;
                url = url
                    .join(location)
                    .map_err(|err| ToolError::Failed(format!("搜索重定向无效: {err}")))?;
                continue;
            }
            let status = response.status();
            if !status.is_success() {
                return Err(ToolError::Failed(format!("搜索返回 HTTP {status}")));
            }
            return Ok(response);
        }
        Err(ToolError::Failed("搜索重定向次数过多".into()))
    }
}

struct WebFetchTool {}

#[async_trait]
impl Tool for WebFetchTool {
    fn spec(&self) -> ToolSpec {
        ToolSpec::new(
            "web.fetch",
            "读取一个公开 http/https 网页或接口，返回可读文本；拒绝本机、内网和文件协议。需要 network 能力。",
            json!({
                "type": "object",
                "properties": {
                    "url": {"type": "string", "description": "要读取的 http/https 地址"},
                    "max_chars": {"type": "integer", "minimum": 1, "maximum": 100000, "description": "最多返回多少字符，默认 20000"}
                },
                "required": ["url"]
            }),
            ToolPermission::Read,
        )
        .with_capabilities(vec![ToolCapability::Network])
    }

    async fn call(&self, arguments: Value, _context: &ToolContext) -> Result<Value, ToolError> {
        let raw = required_text(&arguments, "url")?;
        let max_chars = optional_usize(&arguments, "max_chars", 20_000, 100_000);
        let mut current = Url::parse(&raw)
            .map_err(|err| ToolError::InvalidArguments(format!("URL 无效: {err}")))?;
        for _ in 0..=4 {
            let response = pinned_client(&current)
                .await?
                .get(current.clone())
                .header(
                    reqwest::header::ACCEPT,
                    "text/html, application/xhtml+xml, text/plain, application/json, application/xml;q=0.9, */*;q=0.1",
                )
                .send()
                .await
                .map_err(|err| ToolError::Failed(format!("读取网页失败: {err}")))?;
            if response.status().is_redirection() {
                let location = response
                    .headers()
                    .get(reqwest::header::LOCATION)
                    .and_then(|value| value.to_str().ok())
                    .ok_or_else(|| ToolError::Failed("重定向缺少 Location".into()))?;
                current = current
                    .join(location)
                    .map_err(|err| ToolError::Failed(format!("重定向地址无效: {err}")))?;
                continue;
            }
            let status = response.status();
            let content_type = response
                .headers()
                .get(reqwest::header::CONTENT_TYPE)
                .and_then(|value| value.to_str().ok())
                .unwrap_or("")
                .to_ascii_lowercase();
            let textual = content_type.is_empty()
                || content_type.starts_with("text/")
                || content_type.contains("json")
                || content_type.contains("xml")
                || content_type.contains("javascript");
            if !textual {
                return Err(ToolError::Failed(format!(
                    "只支持文本内容，当前 Content-Type 是 {content_type}"
                )));
            }
            let bytes = read_limited_response(response, MAX_WEB_BYTES).await?;
            let raw_text = String::from_utf8_lossy(&bytes);
            let is_html = content_type.contains("html")
                || raw_text
                    .trim_start()
                    .to_ascii_lowercase()
                    .starts_with("<!doctype html")
                || raw_text
                    .trim_start()
                    .to_ascii_lowercase()
                    .starts_with("<html");
            let text = if is_html {
                html_to_text(&raw_text)
            } else {
                raw_text.trim().to_string()
            };
            let truncated = text.chars().count() > max_chars;
            let text = text.chars().take(max_chars).collect::<String>();
            return Ok(json!({
                "url": current.to_string(),
                "status": status.as_u16(),
                "content_type": content_type,
                "truncated": truncated,
                "text": text,
            }));
        }
        Err(ToolError::Failed("重定向次数过多".into()))
    }
}
