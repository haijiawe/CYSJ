// 从 coding/mod.rs 拆出：编译器诊断解析。
// 代码原样搬移；顶层条目与跨模块用到的字段放宽到 crate 内可见。

use super::*;

pub(crate) struct ParsedDiagnostics {
    pub(crate) diagnostics: Vec<Value>,
    pub(crate) truncated: bool,
}

pub(crate) fn parse_compiler_diagnostics(
    stdout: &str,
    workspace: &Workspace,
    cwd: &Path,
) -> ParsedDiagnostics {
    let mut diagnostics = Vec::new();
    let mut truncated = false;
    for line in stdout.lines() {
        if diagnostics.len() >= MAX_DIAGNOSTICS {
            truncated = true;
            break;
        }
        let Ok(value) = serde_json::from_str::<Value>(line) else {
            continue;
        };
        if value.get("reason").and_then(Value::as_str) != Some("compiler-message") {
            continue;
        }
        let message = &value["message"];
        if !message.is_object() {
            continue;
        }
        let level = message
            .get("level")
            .and_then(Value::as_str)
            .unwrap_or("error");
        let code = message
            .get("code")
            .and_then(|code| code.get("code"))
            .and_then(Value::as_str)
            .or_else(|| message.get("code").and_then(Value::as_str))
            .unwrap_or("");
        let text = message
            .get("message")
            .and_then(Value::as_str)
            .unwrap_or("未知诊断");
        let span = message
            .get("spans")
            .and_then(Value::as_array)
            .and_then(|spans| {
                spans
                    .iter()
                    .find(|span| span.get("is_primary").and_then(Value::as_bool) == Some(true))
                    .or_else(|| spans.first())
            });
        let file = span
            .and_then(|span| span.get("file_name"))
            .and_then(Value::as_str)
            .map(|file| {
                let path = Path::new(file);
                let absolute = if path.is_absolute() {
                    path.to_path_buf()
                } else {
                    cwd.join(path)
                };
                workspace.display(&absolute)
            })
            .unwrap_or_default();
        let line_start = span
            .and_then(|span| span.get("line_start"))
            .and_then(Value::as_u64)
            .unwrap_or(0);
        let line_end = span
            .and_then(|span| span.get("line_end"))
            .and_then(Value::as_u64)
            .unwrap_or(line_start);
        let column_start = span
            .and_then(|span| span.get("column_start"))
            .and_then(Value::as_u64)
            .unwrap_or(0);
        let column_end = span
            .and_then(|span| span.get("column_end"))
            .and_then(Value::as_u64)
            .unwrap_or(column_start);
        let children: Vec<String> = message
            .get("children")
            .and_then(Value::as_array)
            .map(|children| {
                children
                    .iter()
                    .filter_map(|child| child.get("message").and_then(Value::as_str))
                    .take(3)
                    .map(|child| truncate_chars(child, 300))
                    .collect()
            })
            .unwrap_or_default();
        diagnostics.push(json!({
            "level": level,
            "code": code,
            "message": truncate_chars(text, 800),
            "file": file,
            "line": line_start,
            "column": column_start,
            "line_end": line_end,
            "column_end": column_end,
            "children": children,
            "rendered": message
                .get("rendered")
                .and_then(Value::as_str)
                .map(|rendered| tail_chars(rendered, 2_000))
                .unwrap_or_default(),
        }));
    }
    ParsedDiagnostics {
        diagnostics,
        truncated,
    }
}

pub(crate) fn truncate_chars(value: &str, limit: usize) -> String {
    let mut output = String::new();
    for (index, character) in value.chars().enumerate() {
        if index >= limit {
            output.push('…');
            break;
        }
        output.push(character);
    }
    output
}

pub(crate) fn tail_chars(value: &str, limit: usize) -> String {
    let total = value.chars().count();
    if total <= limit {
        return value.to_string();
    }
    value.chars().skip(total - limit).collect()
}

pub(crate) fn required_text(arguments: &Value, key: &str) -> Result<String, ToolError> {
    arguments
        .get(key)
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .map(str::to_string)
        .ok_or_else(|| ToolError::InvalidArguments(format!("缺少 {key}")))
}
