//! 设定考证与 Agent 草稿箱。
//!
//! 考证只查公开网页，返回来源和摘录，不碰项目资产；用户点“存为笔记”才把
//! 一条带来源的 Markdown 写进 Agent 工作区。草稿箱只读该工作区，路径校验
//! 复用 `file.list` / `file.read` 的边界，不开放任意磁盘路径。

use super::*;
use dimworld_agent::ToolContext;
use serde::Deserialize;
use serde_json::{Value, json};
use std::sync::Arc;

const MAX_QUERY_CHARS: usize = 300;
const MAX_NOTE_TITLE_CHARS: usize = 120;
const MAX_NOTE_EXCERPT_CHARS: usize = 40_000;
const MAX_NOTE_SOURCE_CHARS: usize = 2_048;

#[derive(Debug, Deserialize)]
pub(crate) struct ResearchSearchRequest {
    pub(crate) query: String,
    #[serde(default)]
    pub(crate) limit: Option<usize>,
}

#[derive(Debug, Deserialize)]
pub(crate) struct ResearchFetchRequest {
    pub(crate) url: String,
    #[serde(default)]
    pub(crate) max_chars: Option<usize>,
}

#[derive(Debug, Deserialize)]
pub(crate) struct ResearchNoteRequest {
    #[serde(default)]
    pub(crate) title: String,
    #[serde(default)]
    pub(crate) query: String,
    #[serde(default)]
    pub(crate) source_url: String,
    #[serde(default)]
    pub(crate) source_title: String,
    #[serde(default)]
    pub(crate) excerpt: String,
}

#[derive(Debug, Deserialize)]
pub(crate) struct WorkspaceFilesQuery {
    #[serde(default)]
    pub(crate) path: Option<String>,
}

#[derive(Debug, Deserialize)]
pub(crate) struct WorkspaceFileQuery {
    pub(crate) path: String,
    #[serde(default)]
    pub(crate) max_chars: Option<usize>,
}

pub(crate) async fn search(
    State(state): State<Arc<ApiState>>,
    Json(body): Json<ResearchSearchRequest>,
) -> Result<Json<Value>, ApiError> {
    let query = body.query.trim();
    if query.is_empty() {
        return Err(ApiError::new(StatusCode::BAD_REQUEST, "搜索关键词不能为空"));
    }
    if query.chars().count() > MAX_QUERY_CHARS {
        return Err(ApiError::new(
            StatusCode::BAD_REQUEST,
            format!("搜索关键词最多 {MAX_QUERY_CHARS} 字"),
        ));
    }
    let limit = body.limit.unwrap_or(8).clamp(1, 10);
    let value = call_general_tool(
        &state,
        "web.search",
        json!({ "query": query, "limit": limit }),
    )
    .await?;
    Ok(Json(value))
}

pub(crate) async fn fetch(
    State(state): State<Arc<ApiState>>,
    Json(body): Json<ResearchFetchRequest>,
) -> Result<Json<Value>, ApiError> {
    let url = body.url.trim();
    if url.is_empty() {
        return Err(ApiError::new(StatusCode::BAD_REQUEST, "网址不能为空"));
    }
    let max_chars = body.max_chars.unwrap_or(20_000).clamp(1, 100_000);
    let value = call_general_tool(
        &state,
        "web.fetch",
        json!({ "url": url, "max_chars": max_chars }),
    )
    .await?;
    Ok(Json(value))
}

pub(crate) async fn save_note(
    State(state): State<Arc<ApiState>>,
    Json(body): Json<ResearchNoteRequest>,
) -> Result<Json<Value>, ApiError> {
    let title = clip_chars(clean_line(&body.title, "设定考证"), MAX_NOTE_TITLE_CHARS);
    let query = clip_chars(clean_line(&body.query, ""), MAX_QUERY_CHARS);
    let source_url = clip_chars(clean_line(&body.source_url, ""), MAX_NOTE_SOURCE_CHARS);
    let source_title = clip_chars(clean_line(&body.source_title, ""), MAX_NOTE_TITLE_CHARS);
    let excerpt = clip_chars(body.excerpt.trim().to_string(), MAX_NOTE_EXCERPT_CHARS);
    if excerpt.is_empty() {
        return Err(ApiError::new(
            StatusCode::BAD_REQUEST,
            "没有可保存的正文或摘要；先读正文，或换一条有摘要的结果",
        ));
    }
    let path = note_path(&title);
    let content = build_note(&title, &query, &source_title, &source_url, &excerpt);
    let value = call_general_tool(
        &state,
        "file.write",
        json!({ "path": path, "content": content, "append": false }),
    )
    .await?;
    Ok(Json(value))
}

pub(crate) async fn list_workspace(
    State(state): State<Arc<ApiState>>,
    Query(query): Query<WorkspaceFilesQuery>,
) -> Result<Json<Value>, ApiError> {
    let path = query
        .path
        .as_deref()
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .unwrap_or(".");
    let value =
        call_general_tool(&state, "file.list", json!({ "path": path, "limit": 200 })).await?;
    Ok(Json(value))
}

pub(crate) async fn read_workspace_file(
    State(state): State<Arc<ApiState>>,
    Query(query): Query<WorkspaceFileQuery>,
) -> Result<Json<Value>, ApiError> {
    let path = query.path.trim();
    if path.is_empty() {
        return Err(ApiError::new(StatusCode::BAD_REQUEST, "文件路径不能为空"));
    }
    let max_chars = query.max_chars.unwrap_or(40_000).clamp(1, 100_000);
    let value = call_general_tool(
        &state,
        "file.read",
        json!({ "path": path, "max_chars": max_chars }),
    )
    .await?;
    Ok(Json(value))
}

async fn call_general_tool(
    state: &Arc<ApiState>,
    name: &str,
    arguments: Value,
) -> Result<Value, ApiError> {
    let workspace = state.engine.store.root().join("agent-workspace");
    let tools = crate::agent_general::general_tools(&workspace).map_err(|err| {
        ApiError::new(
            StatusCode::INTERNAL_SERVER_ERROR,
            format!("初始化 Agent 工具失败: {err}"),
        )
    })?;
    let tool = tools
        .into_iter()
        .find(|tool| tool.spec().name == name)
        .ok_or_else(|| {
            ApiError::new(
                StatusCode::INTERNAL_SERVER_ERROR,
                format!("内置工具 {name} 未注册"),
            )
        })?;
    tool.call(arguments, &ToolContext::default())
        .await
        .map_err(map_tool_error)
}

fn map_tool_error(err: dimworld_agent::ToolError) -> ApiError {
    use dimworld_agent::ToolError;
    match err {
        ToolError::InvalidArguments(message) => ApiError::new(StatusCode::BAD_REQUEST, message),
        ToolError::Denied(message) => ApiError::new(StatusCode::FORBIDDEN, message),
        ToolError::NotFound(message) => ApiError::new(StatusCode::NOT_FOUND, message),
        ToolError::Failed(message) => ApiError::new(StatusCode::BAD_GATEWAY, message),
    }
}

fn clean_line(raw: &str, fallback: &str) -> String {
    let value = raw
        .trim()
        .replace(['\r', '\n', '\t'], " ")
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ");
    if value.is_empty() {
        fallback.to_string()
    } else {
        value
    }
}

fn clip_chars(raw: String, max: usize) -> String {
    if raw.chars().count() <= max {
        return raw;
    }
    raw.chars().take(max).collect()
}

fn note_path(title: &str) -> String {
    let slug = note_slug(title);
    let id = uuid::Uuid::new_v4().simple().to_string();
    format!("research/{slug}-{}.md", &id[..8])
}

fn note_slug(title: &str) -> String {
    let mut output = String::new();
    for ch in title.chars().take(24) {
        if ch.is_alphanumeric() || ch == '-' || ch == '_' {
            output.push(ch);
        } else if ch.is_whitespace()
            || matches!(ch, '/' | '\\' | ':' | '*' | '?' | '"' | '<' | '>' | '|')
        {
            output.push('-');
        }
    }
    let trimmed = output.trim_matches('-');
    if trimmed.is_empty() {
        "research".to_string()
    } else {
        trimmed.to_string()
    }
}

fn build_note(
    title: &str,
    query: &str,
    source_title: &str,
    source_url: &str,
    excerpt: &str,
) -> String {
    let mut output = String::new();
    output.push_str("# ");
    output.push_str(title);
    output.push_str("\n\n");
    output.push_str("> 由设定考证保存。网页内容只作参考，写入世界书或角色卡前请核对。\n\n");
    if !query.is_empty() {
        output.push_str("- 查询：");
        output.push_str(query);
        output.push('\n');
    }
    if !source_title.is_empty() || !source_url.is_empty() {
        output.push_str("- 来源：");
        if source_title.is_empty() {
            output.push_str(source_url);
        } else if source_url.is_empty() {
            output.push_str(source_title);
        } else {
            output.push('[');
            output.push_str(source_title);
            output.push_str("](");
            output.push_str(source_url);
            output.push(')');
        }
        output.push('\n');
    }
    output.push_str("\n## 摘录\n\n");
    output.push_str(excerpt.trim());
    output.push('\n');
    output
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn note_path_stays_in_research_directory() {
        let path = note_path("宿州 天气 / 资料");
        assert!(path.starts_with("research/"));
        assert!(path.ends_with(".md"));
        assert!(!path.contains(".."));
        assert!(!path.contains('\\'));
        assert!(!path.contains('/') || path.matches('/').count() == 1);
    }

    #[test]
    fn note_keeps_source_and_excerpt() {
        let note = build_note(
            "唐代坊市",
            "长安 东市",
            "示例资料",
            "https://example.com/a",
            "东市是唐代长安的商业中心。",
        );
        assert!(note.contains("# 唐代坊市"));
        assert!(note.contains("[示例资料](https://example.com/a)"));
        assert!(note.contains("东市是唐代长安的商业中心。"));
    }

    #[test]
    fn note_slug_removes_path_separators() {
        assert!(!note_slug("a/b\\c:d").contains('/'));
        assert!(!note_slug("a/b\\c:d").contains('\\'));
        assert_eq!(note_slug("  /  "), "research");
    }
}
