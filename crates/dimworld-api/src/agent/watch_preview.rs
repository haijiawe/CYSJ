//! 监看任务预览与审批摘要生成。

use super::*;

pub(super) fn preview_line_count(text: &str) -> usize {
    if text.is_empty() {
        0
    } else {
        text.lines().count().max(1)
    }
}

pub(super) fn cap_preview(text: String) -> (String, bool) {
    if text.chars().count() <= MAX_PREVIEW_CHARS {
        return (text, false);
    }
    let mut capped = text.chars().take(MAX_PREVIEW_CHARS).collect::<String>();
    capped.push_str("\n… 预览已截断");
    (capped, true)
}

pub(super) fn added_preview(text: &str) -> String {
    if text.is_empty() {
        return "(空内容)".into();
    }
    text.lines()
        .map(|line| format!("+{line}"))
        .collect::<Vec<_>>()
        .join("\n")
}

pub(super) fn line_diff(old: &str, new: &str) -> (String, bool) {
    let old_lines = old.lines().take(600).collect::<Vec<_>>();
    let new_lines = new.lines().take(600).collect::<Vec<_>>();
    let mut truncated =
        old.lines().count() > old_lines.len() || new.lines().count() > new_lines.len();
    let old_len = old_lines.len();
    let new_len = new_lines.len();
    let mut table = vec![vec![0usize; new_len + 1]; old_len + 1];
    for i in (0..old_len).rev() {
        for j in (0..new_len).rev() {
            table[i][j] = if old_lines[i] == new_lines[j] {
                table[i + 1][j + 1] + 1
            } else {
                table[i + 1][j].max(table[i][j + 1])
            };
        }
    }
    let mut lines = Vec::with_capacity(old_len + new_len);
    let (mut i, mut j) = (0usize, 0usize);
    while i < old_len && j < new_len {
        if old_lines[i] == new_lines[j] {
            lines.push(format!(" {}", old_lines[i]));
            i += 1;
            j += 1;
        } else if table[i + 1][j] >= table[i][j + 1] {
            lines.push(format!("-{}", old_lines[i]));
            i += 1;
        } else {
            lines.push(format!("+{}", new_lines[j]));
            j += 1;
        }
    }
    while i < old_len {
        lines.push(format!("-{}", old_lines[i]));
        i += 1;
    }
    while j < new_len {
        lines.push(format!("+{}", new_lines[j]));
        j += 1;
    }
    let (text, capped) = cap_preview(lines.join("\n"));
    truncated |= capped;
    (text, truncated)
}

pub(super) fn preview_file(
    workspace: Option<&crate::agent_general::Workspace>,
    raw: &str,
) -> (String, String) {
    let raw = raw.trim();
    if raw.is_empty() {
        return (String::new(), String::new());
    }
    let Some(workspace) = workspace else {
        return (raw.to_string(), String::new());
    };
    let display = workspace
        .resolve(raw, true)
        .map(|path| workspace.display(&path))
        .unwrap_or_else(|_| raw.to_string());
    let Ok(path) = workspace.resolve(raw, false) else {
        return (display, String::new());
    };
    let Ok(metadata) = std::fs::metadata(&path) else {
        return (display, String::new());
    };
    if !metadata.is_file() || metadata.len() > MAX_PREVIEW_FILE_BYTES {
        return (display, String::new());
    }
    let content = std::fs::read_to_string(&path).unwrap_or_default();
    (display, content)
}

/// 审批卡的变更预览：在用户批准前把目标、范围和 diff 算出来。
/// 只读、限长，不写入任何文件；读不到原文时退化为“将写入/将执行”的摘要。
pub(super) fn approval_preview(
    workspace: Option<&crate::agent_general::Workspace>,
    tool: &str,
    arguments: &Value,
) -> Value {
    let text = |key: &str| arguments.get(key).and_then(Value::as_str).unwrap_or("");
    match tool {
        "file.write" => {
            let content = text("content");
            let append = arguments
                .get("append")
                .and_then(Value::as_bool)
                .unwrap_or(false);
            let (path, old) = preview_file(workspace, text("path"));
            let (diff, truncated) = if append || old.is_empty() {
                (added_preview(content), false)
            } else {
                line_diff(&old, content)
            };
            let headline = if append {
                "追加写入"
            } else if old.is_empty() {
                "新建文件"
            } else {
                "覆盖写入"
            };
            json!({
                "kind": "file_write",
                "path": path,
                "headline": headline,
                "diff": diff,
                "detail": format!("{} 行 · {} 字节{}", preview_line_count(content), content.len(), if append { " · 追加" } else { "" }),
                "truncated": truncated,
            })
        }
        "file.edit" => {
            let old_string = text("old_string");
            let new_string = text("new_string");
            let replace_all = arguments
                .get("replace_all")
                .and_then(Value::as_bool)
                .unwrap_or(false);
            let (path, old) = preview_file(workspace, text("path"));
            let count = if old_string.is_empty() {
                0
            } else {
                old.matches(old_string).count()
            };
            let updated = if old.is_empty() {
                new_string.to_string()
            } else if count == 0 {
                old.clone()
            } else if replace_all {
                old.replace(old_string, new_string)
            } else {
                old.replacen(old_string, new_string, 1)
            };
            let (diff, truncated) = if old.is_empty() {
                (added_preview(new_string), false)
            } else {
                line_diff(&old, &updated)
            };
            let headline = if count == 0 {
                "未找到原文".to_string()
            } else if replace_all {
                format!("替换全部 {count} 处")
            } else {
                "替换 1 处".to_string()
            };
            json!({
                "kind": "file_edit",
                "path": path,
                "headline": headline,
                "diff": diff,
                "detail": format!("{} 处匹配 · {} 行新文本", count, preview_line_count(new_string)),
                "truncated": truncated,
            })
        }
        "file.patch" => {
            let patch = text("patch");
            let files = patch
                .lines()
                .filter(|line| line.starts_with("+++ ") || line.starts_with("--- "))
                .count();
            let (diff, truncated) = cap_preview(patch.to_string());
            json!({
                "kind": "file_patch",
                "path": Value::Null,
                "headline": "应用补丁",
                "diff": diff,
                "detail": format!("{files} 个补丁文件头"),
                "truncated": truncated,
            })
        }
        "file.delete" => json!({
            "kind": "file_delete",
            "path": text("path"),
            "headline": "删除文件",
            "diff": Value::Null,
            "detail": "删除后不可恢复；需要时先用 file.patch 建 checkpoint。",
            "truncated": false,
        }),
        "file.move" => json!({
            "kind": "file_move",
            "path": text("from"),
            "headline": "移动 / 重命名",
            "diff": Value::Null,
            "detail": format!("{} → {}", text("from"), text("to")),
            "truncated": false,
        }),
        "file.rollback" => json!({
            "kind": "file_rollback",
            "path": Value::Null,
            "headline": "恢复 checkpoint",
            "diff": Value::Null,
            "detail": format!("checkpoint {}", text("checkpoint")),
            "truncated": false,
        }),
        "shell.run" => json!({
            "kind": "command",
            "path": text("cwd"),
            "headline": text("command"),
            "diff": Value::Null,
            "detail": format!("cwd {} · timeout {} ms", if text("cwd").is_empty() { "." } else { text("cwd") }, arguments.get("timeout_ms").and_then(Value::as_u64).unwrap_or(20_000)),
            "truncated": false,
        }),
        "test.run" => json!({
            "kind": "test",
            "path": text("cwd"),
            "headline": if text("command").is_empty() { "cargo test --quiet" } else { text("command") },
            "diff": Value::Null,
            "detail": format!("cwd {} · timeout {} ms", if text("cwd").is_empty() { "." } else { text("cwd") }, arguments.get("timeout_ms").and_then(Value::as_u64).unwrap_or(180_000)),
            "truncated": false,
        }),
        _ => {
            let detail = serde_json::to_string_pretty(arguments).unwrap_or_default();
            let (detail, truncated) = cap_preview(detail);
            json!({
                "kind": "other",
                "path": Value::Null,
                "headline": tool,
                "diff": Value::Null,
                "detail": detail,
                "truncated": truncated,
            })
        }
    }
}

#[derive(Debug, Deserialize)]
pub struct CreateWatchTaskRequest {
    pub goal: String,
    #[serde(default)]
    pub mode: WatchMode,
    /// 用户在“我卡住了”入口带来的界面现场，随任务走，不落角色记忆。
    #[serde(default)]
    pub context: Option<String>,
}

#[derive(Debug, Deserialize)]
pub struct ListWatchTasksQuery {
    #[serde(default)]
    pub limit: Option<usize>,
}
