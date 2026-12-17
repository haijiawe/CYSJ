//! 工具结果装饰与超长输出落盘。

use super::verify::sanitize_file_stem;
use super::*;

impl AgentRuntime {
    /// 给一条工具结果补上重复提示和 spill。两者都只改 observation，
    /// 不改工具的真实副作用，也不隐藏错误。
    pub(super) async fn decorate_tool_result(
        &self,
        run_id: &str,
        step: usize,
        tool: &str,
        attempt: usize,
        result: &mut crate::ToolResult,
    ) {
        if attempt >= self.policy.repeat_warn_at.max(2) && attempt % 2 == 1 {
            let hint = format!(
                "同一工具与参数在本次运行中已出现 {attempt} 次。先读已有 observation，换参数或换路径；再过几次将被直接拒绝。"
            );
            result.output = match result.output.take() {
                Value::Object(mut map) => {
                    map.insert("repeat_hint".into(), Value::String(hint));
                    Value::Object(map)
                }
                other => serde_json::json!({"output": other, "repeat_hint": hint}),
            };
        }
        self.spill_output(run_id, step, tool, result).await;
    }

    /// 单条输出超过阈值就落盘，只把路径、字节数、预览喂回模型。完整内容仍
    /// 在磁盘上，模型可以按路径再读，而不是把整个日志反复塞进上下文。
    pub(super) async fn spill_output(
        &self,
        run_id: &str,
        step: usize,
        tool: &str,
        result: &mut crate::ToolResult,
    ) {
        let Some(root) = self.spill_dir.as_ref() else {
            return;
        };
        if result
            .output
            .get("spilled")
            .and_then(Value::as_bool)
            .unwrap_or(false)
        {
            return;
        }
        let text = result.output.to_string();
        if text.len() <= self.policy.spill_threshold_bytes.max(1024) {
            return;
        }
        let dir = root.join(run_id);
        if tokio::fs::create_dir_all(&dir).await.is_err() {
            return;
        }
        let name = format!("{step:04}-{}.json", sanitize_file_stem(tool));
        let path = dir.join(&name);
        if tokio::fs::write(&path, text.as_bytes()).await.is_err() {
            return;
        }
        let preview: String = text.chars().take(4_000).collect();
        result.output = serde_json::json!({
            "spilled": true,
            "path": format!("{run_id}/{name}"),
            "absolute_path": path.to_string_lossy(),
            "bytes": text.len(),
            "preview": preview,
            "note": "完整输出已落盘；需要细节时按 path 读取，或改用范围更小的参数重新调用。",
        });
    }
}
