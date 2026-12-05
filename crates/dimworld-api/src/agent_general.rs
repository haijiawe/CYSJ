//! 通用 Agent 的联网、文件和命令工具。
//!
//! 这些工具只在运行请求显式打开 `network` / `filesystem` / `process` 能力时
//! 才能被运行层调用；写文件和执行命令还必须打开 `allow_write` 并逐次审批。
//! 文件路径被限制在数据目录下的 `agent-workspace`，不是整块磁盘。

use std::net::{IpAddr, Ipv4Addr, Ipv6Addr};
use std::path::{Component, Path, PathBuf};
use std::process::Stdio;
use std::sync::{Arc, OnceLock};
use std::time::Duration;

use async_trait::async_trait;
use futures_util::StreamExt;
use regex::Regex;
use serde_json::{Value, json};
use tokio::io::{AsyncRead, AsyncReadExt};
use tokio::process::Command;
use url::Url;

use dimworld_agent::{Tool, ToolCapability, ToolContext, ToolError, ToolPermission, ToolSpec};

const WORKSPACE_DIR: &str = "agent-workspace";
const SOGOU_ENDPOINT: &str = "https://www.sogou.com/web";
const BING_ENDPOINT: &str = "https://www.bing.com/search";
const MAX_FILE_BYTES: u64 = 1_048_576;
const MAX_WEB_BYTES: usize = 2_000_000;
const MAX_COMMAND_OUTPUT: usize = 20_000;

#[derive(Clone)]
struct Workspace {
    root: PathBuf,
}

impl Workspace {
    fn new(root: PathBuf) -> Result<Self, String> {
        std::fs::create_dir_all(&root)
            .map_err(|err| format!("创建 Agent 工作区失败 {}: {err}", root.display()))?;
        let root = std::fs::canonicalize(&root)
            .map_err(|err| format!("解析 Agent 工作区失败 {}: {err}", root.display()))?;
        Ok(Self { root })
    }

    fn resolve(&self, raw: &str, allow_missing: bool) -> Result<PathBuf, ToolError> {
        let relative = normalize_relative(raw)?;
        let candidate = self.root.join(relative);
        if candidate.exists() {
            let canonical = std::fs::canonicalize(&candidate)
                .map_err(|err| ToolError::Failed(format!("解析路径失败: {err}")))?;
            if !canonical.starts_with(&self.root) {
                return Err(ToolError::Denied("路径超出 Agent 工作区".into()));
            }
            return Ok(canonical);
        }
        if !allow_missing {
            return Err(ToolError::Failed(format!("路径不存在: {}", raw.trim())));
        }
        let mut ancestor = candidate
            .parent()
            .ok_or_else(|| ToolError::InvalidArguments("路径没有父目录".into()))?;
        while !ancestor.exists() {
            ancestor = ancestor
                .parent()
                .ok_or_else(|| ToolError::Denied("路径超出 Agent 工作区".into()))?;
        }
        let canonical = std::fs::canonicalize(ancestor)
            .map_err(|err| ToolError::Failed(format!("解析父目录失败: {err}")))?;
        if !canonical.starts_with(&self.root) {
            return Err(ToolError::Denied("路径超出 Agent 工作区".into()));
        }
        let tail = candidate
            .strip_prefix(ancestor)
            .map_err(|_| ToolError::Failed("无法计算工作区相对路径".into()))?;
        Ok(canonical.join(tail))
    }

    fn display(&self, path: &Path) -> String {
        path.strip_prefix(&self.root)
            .unwrap_or(path)
            .components()
            .filter_map(|component| match component {
                Component::Normal(value) => Some(value.to_string_lossy().to_string()),
                Component::CurDir => None,
                _ => None,
            })
            .collect::<Vec<_>>()
            .join("/")
    }
}

fn normalize_relative(raw: &str) -> Result<PathBuf, ToolError> {
    let raw = raw.trim();
    let raw = if raw.is_empty() { "." } else { raw };
    // 工具协议跨平台：Windows 风格盘符/UNC 路径在 Unix 上也不会被当成普通文件名，
    // 反斜杠分隔的 `..` 同样按越界处理。
    let bytes = raw.as_bytes();
    if raw.starts_with('/')
        || raw.starts_with('\\')
        || (bytes.len() >= 2 && bytes[0].is_ascii_alphabetic() && bytes[1] == b':')
        || raw.split(['/', '\\']).any(|part| part == "..")
    {
        return Err(ToolError::Denied("只允许 Agent 工作区内的相对路径".into()));
    }
    let mut output = PathBuf::new();
    for component in Path::new(raw).components() {
        match component {
            Component::Normal(value) => output.push(value),
            Component::CurDir => {}
            Component::ParentDir => {
                return Err(ToolError::Denied("不允许使用 .. 跳出 Agent 工作区".into()));
            }
            Component::RootDir | Component::Prefix(_) => {
                return Err(ToolError::Denied("只允许 Agent 工作区内的相对路径".into()));
            }
        }
    }
    Ok(output)
}

fn required_text(arguments: &Value, key: &str) -> Result<String, ToolError> {
    arguments
        .get(key)
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .map(str::to_string)
        .ok_or_else(|| ToolError::InvalidArguments(format!("缺少 {key}")))
}

fn optional_usize(arguments: &Value, key: &str, default: usize, max: usize) -> usize {
    arguments
        .get(key)
        .and_then(Value::as_u64)
        .map(|value| value as usize)
        .unwrap_or(default)
        .clamp(1, max)
}

pub fn general_tools(root: &Path) -> Result<Vec<Arc<dyn Tool>>, String> {
    let workspace = Workspace::new(root.join(WORKSPACE_DIR))?;
    let client = reqwest::Client::builder()
        .connect_timeout(Duration::from_secs(10))
        .timeout(Duration::from_secs(30))
        .redirect(reqwest::redirect::Policy::none())
        .user_agent("DimWorld-Agent/0.1 (+https://github.com/haijiawe/CYSJ)")
        .build()
        .map_err(|err| format!("创建 HTTP 客户端失败: {err}"))?;
    Ok(vec![
        Arc::new(WebSearchTool {
            client: client.clone(),
        }),
        Arc::new(WebFetchTool { client }),
        Arc::new(FileListTool {
            workspace: workspace.clone(),
        }),
        Arc::new(FileReadTool {
            workspace: workspace.clone(),
        }),
        Arc::new(FileWriteTool {
            workspace: workspace.clone(),
        }),
        Arc::new(ShellRunTool { workspace }),
    ])
}

struct WebSearchTool {
    client: reqwest::Client,
}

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
            ensure_public_url(&url).await?;
            let mut request = self.client.get(url.clone());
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

struct WebFetchTool {
    client: reqwest::Client,
}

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
            ensure_public_url(&current).await?;
            let response = self
                .client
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

struct FileListTool {
    workspace: Workspace,
}

#[async_trait]
impl Tool for FileListTool {
    fn spec(&self) -> ToolSpec {
        ToolSpec::new(
            "file.list",
            "列出 Agent 工作区内的文件和目录，不跟随符号链接。需要 filesystem 能力。",
            json!({
                "type": "object",
                "properties": {
                    "path": {"type": "string", "description": "工作区相对目录，默认 ."},
                    "limit": {"type": "integer", "minimum": 1, "maximum": 200, "description": "最多返回条数，默认 100"}
                }
            }),
            ToolPermission::Read,
        )
        .with_capabilities(vec![ToolCapability::Filesystem])
    }

    async fn call(&self, arguments: Value, _context: &ToolContext) -> Result<Value, ToolError> {
        let raw = arguments.get("path").and_then(Value::as_str).unwrap_or(".");
        let limit = optional_usize(&arguments, "limit", 100, 200);
        let dir = self.workspace.resolve(raw, false)?;
        let metadata = tokio::fs::metadata(&dir)
            .await
            .map_err(|err| ToolError::Failed(format!("读取目录信息失败: {err}")))?;
        if !metadata.is_dir() {
            return Err(ToolError::InvalidArguments("path 不是目录".into()));
        }
        let mut reader = tokio::fs::read_dir(&dir)
            .await
            .map_err(|err| ToolError::Failed(format!("打开目录失败: {err}")))?;
        let mut entries = Vec::new();
        let mut truncated = false;
        while let Some(entry) = reader
            .next_entry()
            .await
            .map_err(|err| ToolError::Failed(format!("读取目录项失败: {err}")))?
        {
            if entries.len() >= limit {
                truncated = true;
                break;
            }
            let file_type = entry
                .file_type()
                .await
                .map_err(|err| ToolError::Failed(format!("读取文件类型失败: {err}")))?;
            let is_symlink = file_type.is_symlink();
            let metadata = entry.metadata().await.ok();
            entries.push(json!({
                "name": entry.file_name().to_string_lossy(),
                "path": self.workspace.display(&entry.path()),
                "is_dir": file_type.is_dir(),
                "is_symlink": is_symlink,
                "bytes": metadata.as_ref().filter(|_| file_type.is_file()).map(|value| value.len()),
            }));
        }
        entries.sort_by(|left, right| {
            right["is_dir"]
                .as_bool()
                .cmp(&left["is_dir"].as_bool())
                .then_with(|| left["name"].as_str().cmp(&right["name"].as_str()))
        });
        Ok(json!({
            "path": self.workspace.display(&dir),
            "count": entries.len(),
            "truncated": truncated,
            "entries": entries,
        }))
    }
}

struct FileReadTool {
    workspace: Workspace,
}

#[async_trait]
impl Tool for FileReadTool {
    fn spec(&self) -> ToolSpec {
        ToolSpec::new(
            "file.read",
            "读取 Agent 工作区内的 UTF-8 文本文件。需要 filesystem 能力。",
            json!({
                "type": "object",
                "properties": {
                    "path": {"type": "string", "description": "工作区相对路径"},
                    "max_chars": {"type": "integer", "minimum": 1, "maximum": 100000, "description": "最多返回多少字符，默认 20000"}
                },
                "required": ["path"]
            }),
            ToolPermission::Read,
        )
        .with_capabilities(vec![ToolCapability::Filesystem])
    }

    async fn call(&self, arguments: Value, _context: &ToolContext) -> Result<Value, ToolError> {
        let raw = required_text(&arguments, "path")?;
        let max_chars = optional_usize(&arguments, "max_chars", 20_000, 100_000);
        let path = self.workspace.resolve(&raw, false)?;
        let metadata = tokio::fs::metadata(&path)
            .await
            .map_err(|err| ToolError::Failed(format!("读取文件信息失败: {err}")))?;
        if !metadata.is_file() {
            return Err(ToolError::InvalidArguments("path 不是普通文件".into()));
        }
        if metadata.len() > MAX_FILE_BYTES {
            return Err(ToolError::Failed(format!(
                "文件过大（{} 字节），最多读取 {} 字节",
                metadata.len(),
                MAX_FILE_BYTES
            )));
        }
        let bytes = tokio::fs::read(&path)
            .await
            .map_err(|err| ToolError::Failed(format!("读取文件失败: {err}")))?;
        if bytes.contains(&0) {
            return Err(ToolError::Failed("看起来是二进制文件，不按文本读取".into()));
        }
        let text = String::from_utf8(bytes)
            .map_err(|_| ToolError::Failed("文件不是 UTF-8 文本；当前只支持 UTF-8".into()))?;
        let truncated = text.chars().count() > max_chars;
        let text = text.chars().take(max_chars).collect::<String>();
        Ok(json!({
            "path": self.workspace.display(&path),
            "bytes": metadata.len(),
            "truncated": truncated,
            "content": text,
        }))
    }
}

struct FileWriteTool {
    workspace: Workspace,
}

#[async_trait]
impl Tool for FileWriteTool {
    fn spec(&self) -> ToolSpec {
        ToolSpec::new(
            "file.write",
            "在 Agent 工作区写入 UTF-8 文本文件；写操作需要 allow_write 并逐次审批。需要 filesystem 能力。",
            json!({
                "type": "object",
                "properties": {
                    "path": {"type": "string", "description": "工作区相对路径"},
                    "content": {"type": "string", "description": "要写入的文本，最多 1MB"},
                    "append": {"type": "boolean", "description": "是否追加，默认覆盖"}
                },
                "required": ["path", "content"]
            }),
            ToolPermission::Write,
        )
        .with_capabilities(vec![ToolCapability::Filesystem])
    }

    async fn call(&self, arguments: Value, _context: &ToolContext) -> Result<Value, ToolError> {
        let raw = required_text(&arguments, "path")?;
        let content = arguments
            .get("content")
            .and_then(Value::as_str)
            .ok_or_else(|| ToolError::InvalidArguments("缺少 content".into()))?;
        if content.len() > MAX_FILE_BYTES as usize {
            return Err(ToolError::InvalidArguments("content 最多 1MB".into()));
        }
        let append = arguments
            .get("append")
            .and_then(Value::as_bool)
            .unwrap_or(false);
        let path = self.workspace.resolve(&raw, true)?;
        if let Some(parent) = path.parent() {
            tokio::fs::create_dir_all(parent)
                .await
                .map_err(|err| ToolError::Failed(format!("创建目录失败: {err}")))?;
        }
        if append {
            use tokio::io::AsyncWriteExt;
            let mut file = tokio::fs::OpenOptions::new()
                .create(true)
                .append(true)
                .open(&path)
                .await
                .map_err(|err| ToolError::Failed(format!("打开文件失败: {err}")))?;
            file.write_all(content.as_bytes())
                .await
                .map_err(|err| ToolError::Failed(format!("追加文件失败: {err}")))?;
        } else {
            tokio::fs::write(&path, content.as_bytes())
                .await
                .map_err(|err| ToolError::Failed(format!("写入文件失败: {err}")))?;
        }
        Ok(json!({
            "path": self.workspace.display(&path),
            "bytes": content.len(),
            "append": append,
        }))
    }
}

struct ShellRunTool {
    workspace: Workspace,
}

#[async_trait]
impl Tool for ShellRunTool {
    fn spec(&self) -> ToolSpec {
        ToolSpec::new(
            "shell.run",
            "在 Agent 工作区执行一条 shell 命令，返回退出码和截断后的 stdout/stderr。命令执行需要 allow_write、process 和 filesystem 能力，并逐次审批。",
            json!({
                "type": "object",
                "properties": {
                    "command": {"type": "string", "description": "要执行的命令，最多 4000 字"},
                    "cwd": {"type": "string", "description": "工作区相对目录，默认 ."},
                    "timeout_ms": {"type": "integer", "minimum": 1000, "maximum": 60000, "description": "超时毫秒，默认 20000"}
                },
                "required": ["command"]
            }),
            ToolPermission::Write,
        )
        .with_capabilities(vec![
            ToolCapability::Process,
            ToolCapability::Filesystem,
        ])
    }

    async fn call(&self, arguments: Value, _context: &ToolContext) -> Result<Value, ToolError> {
        let command = required_text(&arguments, "command")?;
        if command.chars().count() > 4_000 {
            return Err(ToolError::InvalidArguments("command 最多 4000 字".into()));
        }
        let cwd = arguments.get("cwd").and_then(Value::as_str).unwrap_or(".");
        let timeout_ms = arguments
            .get("timeout_ms")
            .and_then(Value::as_u64)
            .unwrap_or(20_000)
            .clamp(1_000, 60_000);
        let dir = self.workspace.resolve(cwd, false)?;
        let metadata = tokio::fs::metadata(&dir)
            .await
            .map_err(|err| ToolError::Failed(format!("读取工作目录失败: {err}")))?;
        if !metadata.is_dir() {
            return Err(ToolError::InvalidArguments("cwd 不是目录".into()));
        }

        #[cfg(windows)]
        let mut process = {
            let shell = std::env::var("COMSPEC").unwrap_or_else(|_| "cmd.exe".into());
            let mut process = Command::new(shell);
            process
                .arg("/D")
                .arg("/S")
                .arg("/C")
                .arg(format!("chcp 65001>nul & {command}"));
            process
        };
        #[cfg(not(windows))]
        let mut process = {
            let mut process = Command::new("/bin/sh");
            process.arg("-c").arg(&command);
            process
        };

        process
            .current_dir(&dir)
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .kill_on_drop(true)
            .env_clear();
        for key in [
            "PATH",
            "HOME",
            "USERPROFILE",
            "TMP",
            "TEMP",
            "TMPDIR",
            "SYSTEMROOT",
            "WINDIR",
            "COMSPEC",
            "PATHEXT",
            "LANG",
            "LC_ALL",
        ] {
            if let Ok(value) = std::env::var(key) {
                process.env(key, value);
            }
        }
        let mut child = process
            .spawn()
            .map_err(|err| ToolError::Failed(format!("启动命令失败: {err}")))?;
        let stdout = child
            .stdout
            .take()
            .ok_or_else(|| ToolError::Failed("无法捕获 stdout".into()))?;
        let stderr = child
            .stderr
            .take()
            .ok_or_else(|| ToolError::Failed("无法捕获 stderr".into()))?;
        let stdout_task = tokio::spawn(read_limited(stdout, MAX_COMMAND_OUTPUT));
        let stderr_task = tokio::spawn(read_limited(stderr, MAX_COMMAND_OUTPUT));
        let status =
            match tokio::time::timeout(Duration::from_millis(timeout_ms), child.wait()).await {
                Ok(result) => {
                    result.map_err(|err| ToolError::Failed(format!("等待命令结束失败: {err}")))?
                }
                Err(_) => {
                    let _ = child.kill().await;
                    stdout_task.abort();
                    stderr_task.abort();
                    return Err(ToolError::Failed(format!("命令执行超时（{timeout_ms}ms）")));
                }
            };
        let (stdout, stdout_truncated) = stdout_task
            .await
            .map_err(|err| ToolError::Failed(format!("读取 stdout 失败: {err}")))??;
        let (stderr, stderr_truncated) = stderr_task
            .await
            .map_err(|err| ToolError::Failed(format!("读取 stderr 失败: {err}")))??;
        Ok(json!({
            "command": command,
            "cwd": self.workspace.display(&dir),
            "exit_code": status.code().unwrap_or(-1),
            "stdout": stdout,
            "stderr": stderr,
            "truncated": stdout_truncated || stderr_truncated,
        }))
    }
}

async fn read_limited<R: AsyncRead + Unpin>(
    mut reader: R,
    limit: usize,
) -> Result<(String, bool), ToolError> {
    let mut bytes = Vec::new();
    let mut buffer = [0u8; 8192];
    let mut truncated = false;
    loop {
        let read = reader
            .read(&mut buffer)
            .await
            .map_err(|err| ToolError::Failed(format!("读取输出失败: {err}")))?;
        if read == 0 {
            break;
        }
        if bytes.len() + read > limit {
            bytes.extend_from_slice(&buffer[..limit.saturating_sub(bytes.len())]);
            truncated = true;
            break;
        }
        bytes.extend_from_slice(&buffer[..read]);
    }
    Ok((String::from_utf8_lossy(&bytes).to_string(), truncated))
}

async fn read_limited_response(
    response: reqwest::Response,
    limit: usize,
) -> Result<Vec<u8>, ToolError> {
    let mut stream = response.bytes_stream();
    let mut output = Vec::new();
    while let Some(chunk) = stream.next().await {
        let chunk = chunk.map_err(|err| ToolError::Failed(format!("读取响应失败: {err}")))?;
        if output.len() + chunk.len() > limit {
            output.extend_from_slice(&chunk[..limit.saturating_sub(output.len())]);
            break;
        }
        output.extend_from_slice(&chunk);
    }
    Ok(output)
}

async fn ensure_public_url(url: &Url) -> Result<(), ToolError> {
    if url.scheme() != "http" && url.scheme() != "https" {
        return Err(ToolError::Denied("只允许 http/https 地址".into()));
    }
    if !url.username().is_empty() || url.password().is_some() {
        return Err(ToolError::Denied("URL 不能包含用户名或密码".into()));
    }
    let host = url
        .host_str()
        .ok_or_else(|| ToolError::InvalidArguments("URL 缺少主机名".into()))?;
    let host = host.trim_end_matches('.').to_ascii_lowercase();
    if host == "localhost"
        || host.ends_with(".localhost")
        || host.ends_with(".local")
        || host.ends_with(".internal")
    {
        return Err(ToolError::Denied("拒绝访问本机或内网主机".into()));
    }
    let port = url
        .port_or_known_default()
        .ok_or_else(|| ToolError::InvalidArguments("URL 端口无效".into()))?;
    let lookup = tokio::time::timeout(
        Duration::from_secs(5),
        tokio::net::lookup_host((host.as_str(), port)),
    )
    .await
    .map_err(|_| ToolError::Failed("DNS 解析超时".into()))?
    .map_err(|err| ToolError::Failed(format!("DNS 解析失败: {err}")))?;
    let mut resolved = false;
    for address in lookup {
        resolved = true;
        if !is_public_ip(address.ip()) {
            return Err(ToolError::Denied(format!(
                "拒绝访问本机或内网地址 {}",
                address.ip()
            )));
        }
    }
    if !resolved {
        return Err(ToolError::Failed("域名没有解析结果".into()));
    }
    Ok(())
}

fn is_public_ip(ip: IpAddr) -> bool {
    match ip {
        IpAddr::V4(value) => is_public_v4(value),
        IpAddr::V6(value) => is_public_v6(value),
    }
}

fn is_public_v4(ip: Ipv4Addr) -> bool {
    let [a, b, c, _] = ip.octets();
    if a == 0 || a == 10 || a == 127 || a >= 224 {
        return false;
    }
    if a == 100 && (64..=127).contains(&b) {
        return false;
    }
    if a == 169 && b == 254 {
        return false;
    }
    if a == 172 && (16..=31).contains(&b) {
        return false;
    }
    if a == 192 && b == 168 {
        return false;
    }
    if a == 192 && b == 0 && (c == 0 || c == 2) {
        return false;
    }
    if a == 198 && b == 51 && c == 100 {
        return false;
    }
    if a == 203 && b == 0 && c == 113 {
        return false;
    }
    true
}

fn is_public_v6(ip: Ipv6Addr) -> bool {
    if ip.is_loopback() || ip.is_unspecified() || ip.is_multicast() {
        return false;
    }
    let segments = ip.segments();
    if (segments[0] & 0xfe00) == 0xfc00 || (segments[0] & 0xffc0) == 0xfe80 {
        return false;
    }
    // IPv4-mapped 地址按 IPv4 规则再判一次，避免 ::ffff:127.0.0.1 绕过。
    if segments[0..5].iter().all(|value| *value == 0) && segments[5] == 0xffff {
        let value = Ipv4Addr::new(
            (segments[6] >> 8) as u8,
            segments[6] as u8,
            (segments[7] >> 8) as u8,
            segments[7] as u8,
        );
        return is_public_v4(value);
    }
    true
}

fn parse_rss_results(body: &str) -> Vec<Value> {
    let mut output = Vec::new();
    for item in rss_item_re().captures_iter(body) {
        let block = &item[1];
        let title = rss_field(block, rss_title_re());
        let link = rss_field(block, rss_link_re());
        let description = rss_field(block, rss_description_re());
        if title.is_empty() || link.is_empty() {
            continue;
        }
        output.push(json!({
            "title": title,
            "url": link,
            "snippet": description,
        }));
    }
    output
}

fn parse_sogou_results(body: &str) -> Vec<Value> {
    let mut output = Vec::new();
    for capture in sogou_result_re().captures_iter(body) {
        let href = decode_entities(&capture[1]);
        let title = clean_markup(&capture[2]);
        let Some(url) = resolve_sogou_link(&href) else {
            continue;
        };
        if title.is_empty() {
            continue;
        }
        if is_sogou_internal(&url)
            || output
                .iter()
                .any(|item: &Value| item["url"] == url || item["title"] == title)
        {
            continue;
        }
        let tail_start = capture.get(0).map(|value| value.end()).unwrap_or_default();
        let tail_end = body.len().min(tail_start.saturating_add(1800));
        let tail = body.get(tail_start..tail_end).unwrap_or_default();
        let snippet = sogou_snippet_re()
            .captures(tail)
            .map(|value| clean_markup(&value[1]))
            .unwrap_or_default();
        output.push(json!({
            "title": title,
            "url": url,
            "snippet": snippet,
        }));
    }
    output
}

fn is_sogou_internal(url: &str) -> bool {
    let Ok(parsed) = Url::parse(url) else {
        return false;
    };
    let host = parsed.host_str().unwrap_or_default();
    let path = parsed.path();
    (host == "m.sogou.com" && path.contains("searchList.jsp"))
        || (host == "www.sogou.com" && path.starts_with("/web"))
}

fn resolve_sogou_link(href: &str) -> Option<String> {
    let base = Url::parse("https://www.sogou.com/web/").ok()?;
    let parsed = base.join(href).ok()?;
    let target = parsed
        .query_pairs()
        .find(|(key, _)| key == "url")
        .map(|(_, value)| value.into_owned())
        .or_else(|| {
            let index = href.find("url=")?;
            let value = href[index + 4..].split('&').next().unwrap_or_default();
            url::form_urlencoded::parse(format!("url={value}").as_bytes())
                .find(|(key, _)| key == "url")
                .map(|(_, value)| value.into_owned())
        });
    let target = target.or_else(|| {
        (parsed.scheme() == "http" || parsed.scheme() == "https").then(|| parsed.to_string())
    })?;
    let target = Url::parse(&target).ok()?;
    if target.scheme() != "http" && target.scheme() != "https" {
        return None;
    }
    Some(target.to_string())
}

fn is_cjk_query(query: &str) -> bool {
    query.chars().any(|value| {
        matches!(
            value,
            '\u{3400}'..='\u{4dbf}'
                | '\u{4e00}'..='\u{9fff}'
                | '\u{f900}'..='\u{faff}'
                | '\u{3040}'..='\u{30ff}'
                | '\u{ac00}'..='\u{d7af}'
        )
    })
}

fn sogou_result_re() -> &'static Regex {
    static CELL: OnceLock<Regex> = OnceLock::new();
    CELL.get_or_init(|| {
        Regex::new(
            r#"(?is)<a[^>]+href="([^"]+)"[^>]*>[\s\S]{0,1200}?<span[^>]*class="[^"]*title__titleText[^"]*"[^>]*>(.*?)</span>"#,
        )
        .expect("Sogou result regex")
    })
}

fn sogou_snippet_re() -> &'static Regex {
    static CELL: OnceLock<Regex> = OnceLock::new();
    CELL.get_or_init(|| {
        Regex::new(r#"(?is)class="[^"]*text__saText[^"]*"[^>]*>(.*?)</div>"#)
            .expect("Sogou snippet regex")
    })
}

fn rss_field(block: &str, regex: &Regex) -> String {
    regex
        .captures(block)
        .map(|capture| clean_markup(&capture[1]))
        .unwrap_or_default()
}

fn clean_markup(raw: &str) -> String {
    let value = raw.trim();
    let value = value
        .strip_prefix("<![CDATA[")
        .and_then(|inner| inner.strip_suffix("]]>"))
        .unwrap_or(value);
    html_to_text(value)
}

fn rss_item_re() -> &'static Regex {
    static CELL: OnceLock<Regex> = OnceLock::new();
    CELL.get_or_init(|| Regex::new(r"(?is)<item>(.*?)</item>").expect("RSS item regex"))
}

fn rss_title_re() -> &'static Regex {
    static CELL: OnceLock<Regex> = OnceLock::new();
    CELL.get_or_init(|| Regex::new(r"(?is)<title>(.*?)</title>").expect("RSS title regex"))
}

fn rss_link_re() -> &'static Regex {
    static CELL: OnceLock<Regex> = OnceLock::new();
    CELL.get_or_init(|| Regex::new(r"(?is)<link>(.*?)</link>").expect("RSS link regex"))
}

fn rss_description_re() -> &'static Regex {
    static CELL: OnceLock<Regex> = OnceLock::new();
    CELL.get_or_init(|| {
        Regex::new(r"(?is)<description>(.*?)</description>").expect("RSS description regex")
    })
}

fn html_to_text(html: &str) -> String {
    let without_scripts = html_script_re().replace_all(html, " ");
    let with_breaks = html_break_re().replace_all(&without_scripts, "\n");
    let without_tags = html_tag_re().replace_all(&with_breaks, "");
    let decoded = decode_entities(&without_tags);
    let mut lines = Vec::new();
    for line in decoded.lines() {
        let line = line.split_whitespace().collect::<Vec<_>>().join(" ");
        if line.is_empty() {
            if !lines.last().is_some_and(|value: &String| value.is_empty()) {
                lines.push(String::new());
            }
        } else {
            lines.push(line);
        }
    }
    lines.join("\n").trim().to_string()
}

fn decode_entities(input: &str) -> String {
    html_entity_re()
        .replace_all(input, |capture: &regex::Captures| {
            let body = &capture[1];
            match body {
                "amp" => "&".into(),
                "lt" => "<".into(),
                "gt" => ">".into(),
                "quot" => "\"".into(),
                "apos" | "#39" => "'".into(),
                "nbsp" => " ".into(),
                _ => {
                    let code = if let Some(hex) =
                        body.strip_prefix("#x").or_else(|| body.strip_prefix("#X"))
                    {
                        u32::from_str_radix(hex, 16).ok()
                    } else if let Some(decimal) = body.strip_prefix('#') {
                        decimal.parse::<u32>().ok()
                    } else {
                        None
                    };
                    code.and_then(char::from_u32)
                        .map(|value| value.to_string())
                        .unwrap_or_else(|| capture[0].to_string())
                }
            }
        })
        .to_string()
}

fn html_script_re() -> &'static Regex {
    static CELL: OnceLock<Regex> = OnceLock::new();
    CELL.get_or_init(|| {
        Regex::new(r"(?is)<(script|style)[^>]*>.*?</(script|style)>").expect("HTML script regex")
    })
}

fn html_break_re() -> &'static Regex {
    static CELL: OnceLock<Regex> = OnceLock::new();
    CELL.get_or_init(|| {
        Regex::new(r"(?is)<(br|/p|/div|/li|/h[1-6]|/tr)[^>]*>").expect("HTML break regex")
    })
}

fn html_tag_re() -> &'static Regex {
    static CELL: OnceLock<Regex> = OnceLock::new();
    CELL.get_or_init(|| Regex::new(r"(?is)<[^>]+>").expect("HTML tag regex"))
}

fn html_entity_re() -> &'static Regex {
    static CELL: OnceLock<Regex> = OnceLock::new();
    CELL.get_or_init(|| Regex::new(r"&(#x?[0-9A-Fa-f]+|[a-zA-Z]+);").expect("HTML entity regex"))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp_workspace(name: &str) -> Workspace {
        let root = std::env::temp_dir().join(format!(
            "dimworld-agent-general-{name}-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map(|value| value.as_nanos())
                .unwrap_or_default()
        ));
        Workspace::new(root).expect("创建工作区")
    }

    #[tokio::test]
    #[ignore = "访问真实搜索站点，手动运行"]
    async fn live_web_search_returns_distinct_results() {
        let workspace = temp_workspace("live-search");
        let tools = general_tools(&workspace.root).expect("构造工具");
        let search = tools
            .iter()
            .find(|tool| tool.spec().name == "web.search")
            .expect("存在 web.search");
        let output = search
            .call(
                json!({"query": "宿州天气", "limit": 5}),
                &ToolContext::default(),
            )
            .await
            .expect("搜索成功");
        let results = output["results"].as_array().expect("结果数组");
        println!(
            "{}",
            serde_json::to_string_pretty(&output).unwrap_or_default()
        );
        assert!(results.len() >= 2);
        let mut titles = std::collections::HashSet::new();
        for result in results {
            assert!(titles.insert(result["title"].as_str().unwrap_or_default()));
            let url = result["url"].as_str().unwrap_or_default();
            assert!(!is_sogou_internal(url));
        }
        let _ = std::fs::remove_dir_all(&workspace.root);
    }

    #[tokio::test]
    #[ignore = "访问真实网页，手动运行"]
    async fn live_web_fetch_returns_readable_text() {
        let workspace = temp_workspace("live-fetch");
        let tools = general_tools(&workspace.root).expect("构造工具");
        let fetch = tools
            .iter()
            .find(|tool| tool.spec().name == "web.fetch")
            .expect("存在 web.fetch");
        let output = fetch
            .call(
                json!({"url": "https://example.com/", "max_chars": 2000}),
                &ToolContext::default(),
            )
            .await
            .expect("抓取成功");
        let text = output["text"].as_str().unwrap_or_default();
        assert!(text.contains("Example Domain"), "实际输出: {output}");
        let _ = std::fs::remove_dir_all(&workspace.root);
    }

    #[test]
    fn rejects_paths_outside_the_workspace() {
        let workspace = temp_workspace("paths");
        assert!(workspace.resolve("../escape.txt", true).is_err());
        assert!(workspace.resolve("..\\escape.txt", true).is_err());
        assert!(workspace.resolve("C:\\Windows\\win.ini", true).is_err());
        assert!(
            workspace
                .resolve("\\\\server\\share\\file.txt", true)
                .is_err()
        );
        assert!(workspace.resolve("nested/file.txt", true).is_ok());
        let _ = std::fs::remove_dir_all(&workspace.root);
    }

    #[test]
    fn parses_bing_rss_items() {
        let body = r#"<rss><channel>
            <item><title>宿州天气</title><link>https://example.com/weather</link>
            <description><![CDATA[<b>今天</b>晴，12℃]]></description></item>
            <item><title>第二条</title><link>https://example.com/two</link>
            <description>摘要二</description></item>
        </channel></rss>"#;
        let results = parse_rss_results(body);
        assert_eq!(results.len(), 2);
        assert_eq!(results[0]["title"], json!("宿州天气"));
        assert_eq!(results[0]["url"], json!("https://example.com/weather"));
        assert!(results[0]["snippet"].as_str().unwrap().contains("今天"));
    }

    #[test]
    fn parses_sogou_result_links() {
        let body = r#"<a href="./id=abc&amp;url=https%3A%2F%2Fexample.com%2Fweather"><h2><span class="title__titleText_287f"><em>宿州</em>天气</span></h2></a><a href="./id=def&amp;url=https%3A%2F%2Fm.sogou.com%2Fweb%2FsearchList.jsp%3Fkeyword%3Dx"><span class="title__titleText_287f">内部搜索</span></a>"#;
        let results = parse_sogou_results(body);
        assert_eq!(results.len(), 1);
        assert_eq!(results[0]["title"], json!("宿州天气"));
        assert_eq!(results[0]["url"], json!("https://example.com/weather"));
        assert!(is_cjk_query("宿州天气"));
        assert!(!is_cjk_query("Suzhou weather"));
    }

    #[test]
    fn strips_html_to_readable_text() {
        let text = html_to_text(
            "<html><style>bad</style><body><h1>标题</h1><p>第一段 &amp; 第二段</p></body></html>",
        );
        assert!(text.contains("标题"));
        assert!(text.contains("第一段 & 第二段"));
        assert!(!text.contains("bad"));
    }

    #[tokio::test]
    async fn blocks_private_and_local_urls() {
        for url in [
            "http://127.0.0.1/",
            "http://localhost/",
            "http://10.0.0.1/",
            "http://192.168.1.1/",
            "file:///etc/passwd",
        ] {
            let parsed = Url::parse(url).expect("URL");
            assert!(ensure_public_url(&parsed).await.is_err(), "{url} 应被拒绝");
        }
    }

    #[tokio::test]
    async fn file_write_then_read_roundtrip() {
        let workspace = temp_workspace("roundtrip");
        let writer = FileWriteTool {
            workspace: workspace.clone(),
        };
        let reader = FileReadTool {
            workspace: workspace.clone(),
        };
        let context = ToolContext::default();
        writer
            .call(
                json!({"path": "notes/hello.txt", "content": "你好，Agent"}),
                &context,
            )
            .await
            .expect("写入");
        let result = reader
            .call(json!({"path": "notes/hello.txt"}), &context)
            .await
            .expect("读取");
        assert_eq!(result["content"], json!("你好，Agent"));
        let _ = std::fs::remove_dir_all(&workspace.root);
    }

    #[tokio::test]
    async fn shell_runs_inside_workspace() {
        let workspace = temp_workspace("shell");
        let tool = ShellRunTool {
            workspace: workspace.clone(),
        };
        let result = tool
            .call(json!({"command": "echo dimworld"}), &ToolContext::default())
            .await
            .expect("执行");
        assert_eq!(result["exit_code"], json!(0));
        assert!(result["stdout"].as_str().unwrap().contains("dimworld"));
        let _ = std::fs::remove_dir_all(&workspace.root);
    }
}
