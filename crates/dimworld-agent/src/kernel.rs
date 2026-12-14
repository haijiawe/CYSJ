//! 内核级的三个“模型自己能用的”小工具：工具发现、待办、批次执行约定。
//!
//! 这些工具不碰文件、不碰网络，逻辑放在运行层内部，避免 API 层每个画像
//! 都要重复注册一遍。它们仍然走正常的步骤记录、重复守卫和超时预算。

use serde_json::{Value, json};

use crate::{AgentStep, ToolSpec};

/// 动态发现工具的名字。真遇到同名工具时以运行层内置实现为准。
pub const TOOL_SEARCH: &str = "tool.search";
/// 模型自己维护的待办。
pub const TODO_WRITE: &str = "todo.write";

/// 动态发现模式下始终可见的核心工具：覆盖“看、读、找、跑、答”的最小集合。
pub const CORE_TOOLS: &[&str] = &[
    "file.read",
    "file.list",
    "file.glob",
    "file.grep",
    "code.search",
    "code.diagnostics",
    "shell.run",
    "test.run",
    "web.fetch",
    "web.search",
    "scene.read",
    "worldbook.read",
    "character.read",
    "chat.search",
    "memory.search",
    "tool.search",
    "todo.write",
];

pub fn tool_search_spec() -> ToolSpec {
    ToolSpec::read(
        TOOL_SEARCH,
        "按关键词搜索本机可用工具。只返回匹配的工具名、说明和参数结构；搜到之后就可以直接调用。工具很多时先用它找，不要猜工具名。",
        json!({
            "type": "object",
            "properties": {
                "query": {"type": "string", "description": "关键词，比如 图片、git、转写、世界书"},
                "limit": {"type": "integer", "description": "最多返回几个，默认 6，上限 12"}
            },
            "required": ["query"]
        }),
    )
}

pub fn todo_write_spec() -> ToolSpec {
    ToolSpec::read(
        TODO_WRITE,
        "写下或更新本次任务的待办清单。整份清单覆盖旧内容；每项一句话。长任务建议先写清单再动手，做完一项就更新一次。",
        json!({
            "type": "object",
            "properties": {
                "items": {
                    "type": "array",
                    "items": {"type": "string"},
                    "description": "按执行顺序排列的待办，最多 20 条"
                }
            },
            "required": ["items"]
        }),
    )
}

/// 关键词打分：名字命中权重高于说明；多个词分别计分。
pub fn score_spec(spec: &ToolSpec, terms: &[String]) -> u32 {
    let name = spec.name.to_lowercase();
    let description = spec.description.to_lowercase();
    let mut score = 0;
    for term in terms {
        let term = term.as_str();
        if name == term {
            score += 100;
        } else if name.contains(term) {
            score += 40;
        } else if description.contains(term) {
            score += 12;
        }
    }
    score
}

fn terms_of(query: &str) -> Vec<String> {
    query
        .split(|ch: char| ch.is_whitespace() || ch == ',' || ch == '，' || ch == '/')
        .map(|term| term.trim().to_lowercase())
        .filter(|term| !term.is_empty())
        .collect()
}

/// 搜索工具清单。永远不返回 `tool.search` 自己，避免模型把预算花在搜“搜索”上。
pub fn search_specs(specs: &[ToolSpec], query: &str, limit: usize) -> Vec<ToolSpec> {
    let terms = terms_of(query);
    if terms.is_empty() {
        return Vec::new();
    }
    let mut hits: Vec<(u32, &ToolSpec)> = specs
        .iter()
        .filter(|spec| spec.name != TOOL_SEARCH)
        .map(|spec| (score_spec(spec, &terms), spec))
        .filter(|(score, _)| *score > 0)
        .collect();
    hits.sort_by(|a, b| b.0.cmp(&a.0).then_with(|| a.1.name.cmp(&b.1.name)));
    hits.into_iter()
        .take(limit.clamp(1, 12))
        .map(|(_, spec)| spec.clone())
        .collect()
}

/// `todo.write` 的参数解析：只接受字符串数组，最多 20 条。
pub fn parse_todos(arguments: &Value) -> Result<Vec<String>, String> {
    let items = arguments
        .get("items")
        .and_then(Value::as_array)
        .ok_or_else(|| "todo.write 需要 items 数组".to_string())?;
    if items.len() > 20 {
        return Err("待办最多 20 条".into());
    }
    let mut out = Vec::with_capacity(items.len());
    for item in items {
        let text = item
            .as_str()
            .ok_or_else(|| "待办每一项都必须是字符串".to_string())?
            .trim();
        if !text.is_empty() {
            out.push(text.to_string());
        }
    }
    if out.is_empty() {
        return Err("待办不能为空".into());
    }
    Ok(out)
}

/// 把待办渲染成提示词里的一段。空清单返回 `None`。
pub fn render_todos(todos: &[String]) -> Option<String> {
    if todos.is_empty() {
        return None;
    }
    let mut out = String::new();
    for (index, item) in todos.iter().enumerate() {
        out.push_str(&format!("{}. {}\n", index + 1, item));
    }
    Some(out)
}

/// 从已有步骤里恢复最后一份待办。恢复/续跑时不必额外存字段。
pub fn todos_from_steps(steps: &[AgentStep]) -> Vec<String> {
    steps
        .iter()
        .rev()
        .find_map(|step| {
            let value = step.observation.as_ref()?;
            let items = value.get("items")?.as_array()?;
            Some(
                items
                    .iter()
                    .filter_map(|item| item.as_str().map(str::to_string))
                    .collect(),
            )
        })
        .unwrap_or_default()
}

/// 动态模式下当前应该让模型看到的工具。
pub fn visible_specs(all: &[ToolSpec], discovered: &[String]) -> Vec<ToolSpec> {
    let mut out: Vec<ToolSpec> = all
        .iter()
        .filter(|spec| {
            CORE_TOOLS.contains(&spec.name.as_str())
                || discovered.iter().any(|name| name == &spec.name)
        })
        .cloned()
        .collect();
    if !out.iter().any(|spec| spec.name == TOOL_SEARCH) {
        out.push(tool_search_spec());
    }
    if !out.iter().any(|spec| spec.name == TODO_WRITE) {
        out.push(todo_write_spec());
    }
    out
}
