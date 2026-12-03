//! 基于 JSON 决策协议的模型规划器。
//!
//! 不依赖厂商原生 function calling：所有现有 `ModelPort` 都能用。模型每一步只
//! 输出一个 JSON 对象，运行层负责校验、执行和把 observation 喂回去。

use std::sync::Arc;

use async_trait::async_trait;
use dimworld_llm::{ChatDelta, ChatRequest, InMessage, ModelPort};
use serde_json::Value;

use crate::{
    AgentDecision, AgentError, AgentPlanner, AgentStep, AgentUsage, PlannerOutput, PlannerRequest,
};

/// 用模型做决策。`max_tokens` 只给单步 JSON 留预算，不用于生成最终长文。
pub struct JsonModelPlanner {
    model: Arc<dyn ModelPort>,
    model_name: String,
    max_tokens: u32,
    temperature: f32,
}

impl JsonModelPlanner {
    pub fn new(model: Arc<dyn ModelPort>, model_name: impl Into<String>) -> Self {
        Self {
            model,
            model_name: model_name.into(),
            max_tokens: 900,
            temperature: 0.2,
        }
    }

    pub fn with_limits(mut self, max_tokens: u32, temperature: f32) -> Self {
        self.max_tokens = max_tokens.clamp(128, 4096);
        self.temperature = temperature.clamp(0.0, 2.0);
        self
    }
}

#[async_trait]
impl AgentPlanner for JsonModelPlanner {
    async fn decide(&self, request: &PlannerRequest) -> Result<PlannerOutput, AgentError> {
        let messages = build_messages(request);
        let chat = ChatRequest {
            model: self.model_name.clone(),
            messages,
            max_tokens: Some(self.max_tokens),
            temperature: self.temperature,
            ..ChatRequest::default()
        };
        let mut stream = self.model.stream_chat(chat).await?;
        let mut content = String::new();
        let mut usage = AgentUsage::default();
        while let Some(chunk) = stream.next().await {
            match chunk? {
                ChatDelta::Content(text) => content.push_str(&text),
                ChatDelta::Reasoning(_) => {}
                ChatDelta::ToolCall(_) => {}
                ChatDelta::Usage(value) => usage = value.into(),
            }
        }
        let json = extract_json(&content).ok_or_else(|| {
            AgentError::InvalidDecision(format!(
                "没有找到 JSON 对象：{}",
                truncate_chars(content.trim(), 300)
            ))
        })?;
        let decision: AgentDecision = serde_json::from_str(&json).map_err(|err| {
            AgentError::InvalidDecision(format!(
                "JSON 结构不匹配: {err}; 原文: {}",
                truncate_chars(&json, 300)
            ))
        })?;
        decision.validate()?;
        Ok(PlannerOutput { decision, usage })
    }
}

fn build_messages(request: &PlannerRequest) -> Vec<InMessage> {
    let tools = serde_json::to_string_pretty(&request.tools).unwrap_or_else(|_| "[]".into());
    let mut system = String::from(
        "你是 Agent 运行层的决策器。你每一步只能输出一个 JSON 对象，不要 Markdown，不要解释 JSON 之外的文字。\n\
         你只能使用下面列出的工具；不要虚构工具，不要伪造 observation。\n\
         工具调用格式：{\"action\":\"tool\",\"tool\":\"工具名\",\"arguments\":{...},\"thought\":\"可选\"}\n\
         完成格式：{\"action\":\"finish\",\"answer\":\"给用户的最终答复\",\"thought\":\"可选\"}\n\
         规则：\n\
         1. 需要外部信息或副作用时调用工具；能直接回答时 finish。\n\
         2. 读工具和写工具都要按 schema 传参；写工具可能被运行层拒绝。\n\
         3. 工具返回错误时，根据错误换参数或换路径，不要原样重试。\n\
         4. 不要在 answer 里暴露工具协议或内部思考。\n\n可用工具：\n",
    );
    system.push_str(&tools);
    if let Some(extra) = request.system.as_deref().filter(|s| !s.trim().is_empty()) {
        system.push_str("\n\n额外系统约束：\n");
        system.push_str(extra);
    }
    let user = format!(
        "目标：\n{}\n\n已完成步骤：\n{}\n\n现在是第 {} 步。只输出下一步 JSON。",
        request.goal.trim(),
        render_steps(&request.steps),
        request.step + 1
    );
    vec![
        InMessage::new("system", system),
        InMessage::new("user", user),
    ]
}

fn render_steps(steps: &[AgentStep]) -> String {
    if steps.is_empty() {
        return "（尚未执行）".into();
    }
    let mut out = String::new();
    for step in steps {
        out.push_str(&format!("- 第 {} 步: ", step.index + 1));
        match &step.action {
            crate::AgentAction::Tool { name, arguments } => {
                out.push_str(&format!(
                    "调用 {} {}",
                    name,
                    truncate_chars(&arguments.to_string(), 500)
                ));
            }
            crate::AgentAction::Finish { answer } => {
                out.push_str(&format!("完成：{}", truncate_chars(answer, 300)));
            }
            crate::AgentAction::Invalid { message } => {
                out.push_str(&format!("决策无效：{}", truncate_chars(message, 300)));
            }
            crate::AgentAction::Denied { name, reason } => {
                out.push_str(&format!("{} 被拒绝：{}", name, truncate_chars(reason, 300)));
            }
        }
        if let Some(observation) = &step.observation {
            out.push_str(&format!(
                "；observation={}",
                truncate_chars(&observation.to_string(), 900)
            ));
        }
        if let Some(error) = &step.error {
            out.push_str(&format!("；error={}", truncate_chars(error, 300)));
        }
        out.push('\n');
    }
    out
}

/// 从模型输出里取第一个 JSON 对象；兼容 ```json fenced block。
fn extract_json(text: &str) -> Option<String> {
    let text = text.trim();
    let text = if let Some(rest) = text.strip_prefix("```json") {
        rest.trim_start()
    } else if let Some(rest) = text.strip_prefix("```") {
        rest.trim_start()
    } else {
        text
    };
    let text = text.strip_suffix("```").unwrap_or(text).trim();
    let start = text.find('{')?;
    let end = text.rfind('}')?;
    if end <= start {
        return None;
    }
    let candidate = &text[start..=end];
    // 只接受对象；数组/裸字符串都不算合法决策。
    candidate
        .parse::<Value>()
        .ok()
        .filter(Value::is_object)
        .map(|_| candidate.to_string())
}

fn truncate_chars(text: &str, max: usize) -> String {
    if text.chars().count() <= max {
        return text.to_string();
    }
    text.chars().take(max).collect::<String>() + "…"
}

#[cfg(test)]
mod tests {
    use super::extract_json;

    #[test]
    fn extracts_fenced_json() {
        let text = "```json\n{\"action\":\"finish\",\"answer\":\"好\"}\n```";
        let value = extract_json(text).unwrap();
        assert!(value.starts_with('{'));
        assert!(value.contains("\"finish\""));
    }

    #[test]
    fn rejects_non_object() {
        assert!(extract_json("[1,2,3]").is_none());
        assert!(extract_json("plain text").is_none());
    }
}

