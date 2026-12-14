//! 基于 JSON 决策协议的模型规划器。
//!
//! 不依赖厂商原生 function calling：所有现有 `ModelPort` 都能用。模型每一步只
//! 输出一个 JSON 对象，运行层负责校验、执行和把 observation 喂回去。

use std::collections::BTreeMap;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use async_trait::async_trait;
use dimworld_llm::{ChatDelta, ChatRequest, ChatToolCall, ChatToolSpec, InMessage, ModelPort};
use serde_json::{Value, json};
use tokio::sync::mpsc::UnboundedSender;

use crate::{
    AgentAction, AgentDecision, AgentError, AgentEvent, AgentHistoryMessage, AgentPlanner,
    AgentStep, AgentUsage, PlannerOutput, PlannerRequest, ToolCall,
};

/// 原生规划提示词里 observation 的总预算。正常任务不截断；只有历史工具输出
/// 合计超过这个预算时才压缩，避免为了性能对所有任务一刀切降能力。
const PROMPT_OBSERVATION_BUDGET_CHARS: usize = 48_000;
/// 原生协议的步骤摘要。完整 observation 已按原生 tool_result 回喂，这里只是
/// 帮助模型快速回顾；JSON fallback 没有 tool_result，不能沿用这个摘要上限。
const PROMPT_STEP_SUMMARY_CHARS: usize = 900;

/// 图像工具不是“可选装饰”：用户要图时必须真的调用，不能只写文字。
/// 这段说明只在工具列表里存在图像工具时注入，避免影响纯文本任务。
const IMAGE_TOOL_GUIDE: &str = "\
图像工具约定：\n\
- 用户要画图、生成插画/海报/头像/场景图，或要改图、换风格、局部重绘时，必须调用 image.generate / image.edit；不要只写一段画面描述，也不要在最终答复里声称“已生成”却没有工具返回的图片 URL。\n\
- 用户只是问“怎么生图/能不能本地/云端”而没有明确要图时，不要调用工具，直接用一句人话说清当前可用后端和选择方式；用户明确要图时再调用。\n\
- prompt 要具体：主体、动作、风格、构图、光线、背景、画幅。用户没给细节时自行补全合理细节，不要反复追问。\n\
- 默认 provider=auto；只有用户明确要求本地/离线时才传 local，明确要求云端时才传 cloud。local 失败时如实说明本地后端不可用，不要伪造成功。\n\
- 生成或改图成功后，observation 里会有 backend；最终答复要用一句人话说清本次是本地还是云端出的图，不要把云端说成本地。\n\
- 用户问生图方式、本地还是云端时，按运行时提供的“图像后端事实”回答：先说当前实际可用方式，再说默认 auto 与强制 local/cloud；不要把未配置的后端说成可用，也不要只报工具名。\n\
- 用户问“云端用的是什么模型 / 是谁的模型”时，按“图像后端事实”的“云端图像模型”直接回答，不要猜；`workbuddy/` 前缀说明这是经 WorkBuddy 转发的混元图像模型。只回答图像模型，不要主动描述或猜测你自己的对话模型、参数规模或版本。\n\
- 用户问“免费生图/去哪里搞生图”时，按“图像后端事实”的免费云端条目回答；没有启用就优先推荐到 https://bigmodel.cn 注册后使用免费的 CogView-3-Flash，零 Key 也可以试 https://pollinations.ai（有水印、画质有限），并可以提魔搭 ModelScope：网页版 https://modelscope.cn/aigc 可直接免费生成，API-Inference 需 SDK Token 和阿里云实名、有动态限流。免费云端只支持文生图，image.edit 需要本地或付费云端。\n\
- 工具返回 url 后，最终答复原样保留工具返回的 URL（media/images/... 或 https 图片地址）；页面会自动渲染图片，不要用 Markdown 图片语法替换它。\n\
- image.edit 的 path 必须是 Agent 工作区内的相对路径；源图格式只支持 png/jpg/jpeg/webp。\n";

/// 用模型做决策。`max_tokens` 只给单步 JSON 留预算，不用于生成最终长文。
pub struct JsonModelPlanner {
    model: Arc<dyn ModelPort>,
    model_name: String,
    max_tokens: u32,
    temperature: f32,
    reasoning_effort: Option<String>,
    context_budget_chars: Option<usize>,
}

impl JsonModelPlanner {
    pub fn new(model: Arc<dyn ModelPort>, model_name: impl Into<String>) -> Self {
        Self {
            model,
            model_name: model_name.into(),
            max_tokens: 900,
            temperature: 0.2,
            reasoning_effort: None,
            context_budget_chars: None,
        }
    }

    pub fn with_limits(mut self, max_tokens: u32, temperature: f32) -> Self {
        self.max_tokens = max_tokens.clamp(128, 4096);
        self.temperature = temperature.clamp(0.0, 2.0);
        self
    }

    pub fn with_reasoning_effort(mut self, effort: Option<String>) -> Self {
        self.reasoning_effort = effort;
        self
    }

    pub fn with_context_budget(mut self, max_context_tokens: Option<usize>) -> Self {
        self.context_budget_chars = max_context_tokens.map(context_chars_from_tokens);
        self
    }
}

#[async_trait]
impl AgentPlanner for JsonModelPlanner {
    async fn decide(&self, request: &PlannerRequest) -> Result<PlannerOutput, AgentError> {
        let messages = build_messages_with_budget(request, self.context_budget_chars);
        let prompt_estimate = estimate_prompt_tokens(&messages);
        let chat = ChatRequest {
            model: self.model_name.clone(),
            messages,
            max_tokens: Some(self.max_tokens),
            temperature: self.temperature,
            reasoning_effort: self.reasoning_effort.clone(),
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
        usage = with_estimated_usage(usage, prompt_estimate, &content, 0);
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

/// 原生 function calling 规划器。请求体携带 tools，模型直接返回 tool call；
/// 运行层仍然只执行一个工具，observation 在下一步以文本形式回喂。
pub struct NativeToolPlanner {
    model: Arc<dyn ModelPort>,
    model_name: String,
    max_tokens: u32,
    temperature: f32,
    reasoning_effort: Option<String>,
    context_budget_chars: Option<usize>,
}

impl NativeToolPlanner {
    pub fn new(model: Arc<dyn ModelPort>, model_name: impl Into<String>) -> Self {
        Self {
            model,
            model_name: model_name.into(),
            max_tokens: 900,
            temperature: 0.2,
            reasoning_effort: None,
            context_budget_chars: None,
        }
    }

    pub fn with_limits(mut self, max_tokens: u32, temperature: f32) -> Self {
        self.max_tokens = max_tokens.clamp(128, 4096);
        self.temperature = temperature.clamp(0.0, 2.0);
        self
    }

    pub fn with_reasoning_effort(mut self, effort: Option<String>) -> Self {
        self.reasoning_effort = effort;
        self
    }

    pub fn with_context_budget(mut self, max_context_tokens: Option<usize>) -> Self {
        self.context_budget_chars = max_context_tokens.map(context_chars_from_tokens);
        self
    }
}

impl NativeToolPlanner {
    async fn decide_inner(
        &self,
        request: &PlannerRequest,
        sink: Option<TokenSink<'_>>,
    ) -> Result<PlannerOutput, AgentError> {
        let messages = build_native_messages_with_budget(request, self.context_budget_chars);
        let prompt_estimate = estimate_prompt_tokens(&messages);
        let chat = ChatRequest {
            model: self.model_name.clone(),
            messages,
            max_tokens: Some(self.max_tokens),
            temperature: self.temperature,
            reasoning_effort: self.reasoning_effort.clone(),
            tools: request
                .tools
                .iter()
                .map(|tool| {
                    ChatToolSpec::new(
                        tool.name.clone(),
                        tool.description.clone(),
                        tool.input_schema.clone(),
                    )
                })
                .collect(),
            ..ChatRequest::default()
        };
        let mut stream = self.model.stream_chat(chat).await?;
        let mut content = String::new();
        let mut usage = AgentUsage::default();
        let mut calls: BTreeMap<u32, ToolCallBuilder> = BTreeMap::new();
        // 只在内容看起来是自然语言答复时预览；JSON 决策和工具调用不能当答复上屏。
        let mut stream_allowed = true;
        let mut stream_started = false;
        while let Some(chunk) = stream.next().await {
            match chunk? {
                ChatDelta::Content(text) => {
                    content.push_str(&text);
                    if let Some(sink) = sink
                        && stream_allowed
                    {
                        if stream_started {
                            emit_token(sink, text);
                        } else {
                            let head = content.trim_start();
                            if !head.is_empty() {
                                if starts_structured(head) {
                                    stream_allowed = false;
                                } else {
                                    stream_started = true;
                                    emit_token(sink, text);
                                }
                            }
                        }
                    }
                }
                ChatDelta::Reasoning(_) => {}
                ChatDelta::ToolCall(call) => {
                    if stream_started {
                        emit_token_reset(sink);
                        stream_started = false;
                    }
                    stream_allowed = false;
                    calls.entry(call.index).or_default().merge(call);
                }
                ChatDelta::Usage(value) => usage = value.into(),
            }
        }
        let tool_text_len: usize = calls
            .values()
            .map(|call| call.name.chars().count() + call.arguments.chars().count())
            .sum();
        usage = with_estimated_usage(usage, prompt_estimate, &content, tool_text_len);

        let mut calls: Vec<ToolCallBuilder> = calls
            .into_values()
            .filter(|call| !call.name.trim().is_empty())
            .collect();
        if calls.len() > 1 {
            // 多家提供商会一次返回多个 tool call。以前这是硬错误，
            // 现在当成并行只读批次交给运行层：只读并发，写会被写屏障挡回去。
            let calls = calls
                .into_iter()
                .filter(|call| !call.name.trim().is_empty())
                .map(|call| {
                    Ok(ToolCall {
                        name: call.name.trim().to_string(),
                        arguments: parse_tool_arguments(&call.arguments)?,
                    })
                })
                .collect::<Result<Vec<_>, AgentError>>()?;
            return Ok(PlannerOutput {
                decision: AgentDecision::ToolBatch {
                    calls,
                    thought: non_empty(&content),
                },
                usage,
            });
        }
        if let Some(call) = calls.pop() {
            let name = call.name.trim().to_string();
            let arguments = parse_tool_arguments(&call.arguments)?;
            return Ok(PlannerOutput {
                decision: AgentDecision::Tool {
                    tool: name,
                    arguments,
                    thought: non_empty(&content),
                },
                usage,
            });
        }

        let answer = content.trim();
        if answer.is_empty() {
            return Err(AgentError::InvalidDecision(
                "模型没有返回工具调用或最终答复".into(),
            ));
        }
        // 兼容“模型忽略原生 tools、仍然输出 JSON 决策”的提供商。
        if let Some(json) = extract_json(answer)
            && let Ok(decision) = serde_json::from_str::<AgentDecision>(&json)
        {
            decision.validate()?;
            return Ok(PlannerOutput { decision, usage });
        }
        Ok(PlannerOutput {
            decision: AgentDecision::Finish {
                answer: answer.to_string(),
                thought: None,
            },
            usage,
        })
    }
}

#[async_trait]
impl AgentPlanner for NativeToolPlanner {
    async fn decide(&self, request: &PlannerRequest) -> Result<PlannerOutput, AgentError> {
        self.decide_inner(request, None).await
    }

    async fn decide_with_events(
        &self,
        request: &PlannerRequest,
        run_id: &str,
        events: Option<&UnboundedSender<AgentEvent>>,
    ) -> Result<PlannerOutput, AgentError> {
        let sink = events.map(|events| TokenSink {
            run_id,
            step: request.step,
            events,
        });
        self.decide_inner(request, sink).await
    }
}

#[derive(Clone, Copy)]
struct TokenSink<'a> {
    run_id: &'a str,
    step: usize,
    events: &'a UnboundedSender<AgentEvent>,
}

fn emit_token(sink: TokenSink<'_>, text: String) {
    if !text.is_empty() {
        let _ = sink.events.send(AgentEvent::Token {
            run_id: sink.run_id.to_string(),
            step: sink.step,
            text,
        });
    }
}

fn emit_token_reset(sink: Option<TokenSink<'_>>) {
    if let Some(sink) = sink {
        let _ = sink.events.send(AgentEvent::TokenReset {
            run_id: sink.run_id.to_string(),
            step: sink.step,
        });
    }
}

fn starts_structured(text: &str) -> bool {
    matches!(text.chars().next(), Some('{' | '[' | '`' | '"'))
}

/// 先走原生工具协议；协议层不支持或请求被拒时，本运行内回退 JSON 协议。
/// 一旦回退，后续步骤不再重复尝试原生调用。
pub struct LayeredPlanner {
    native: NativeToolPlanner,
    json: JsonModelPlanner,
    native_enabled: AtomicBool,
}

impl LayeredPlanner {
    pub fn new(model: Arc<dyn ModelPort>, model_name: impl Into<String>) -> Self {
        let native_enabled = AtomicBool::new(model.supports_native_tools());
        let model_name = model_name.into();
        Self {
            native: NativeToolPlanner::new(Arc::clone(&model), model_name.clone()),
            json: JsonModelPlanner::new(model, model_name),
            native_enabled,
        }
    }

    pub fn with_limits(mut self, max_tokens: u32, temperature: f32) -> Self {
        self.native = self.native.with_limits(max_tokens, temperature);
        self.json = self.json.with_limits(max_tokens, temperature);
        self
    }

    pub fn with_reasoning_effort(mut self, effort: Option<String>) -> Self {
        self.native = self.native.with_reasoning_effort(effort.clone());
        self.json = self.json.with_reasoning_effort(effort);
        self
    }

    pub fn with_context_budget(mut self, max_context_tokens: Option<usize>) -> Self {
        self.native = self.native.with_context_budget(max_context_tokens);
        self.json = self.json.with_context_budget(max_context_tokens);
        self
    }
}

#[async_trait]
impl AgentPlanner for LayeredPlanner {
    async fn decide(&self, request: &PlannerRequest) -> Result<PlannerOutput, AgentError> {
        self.decide_with_events(request, "", None).await
    }

    async fn decide_with_events(
        &self,
        request: &PlannerRequest,
        run_id: &str,
        events: Option<&UnboundedSender<AgentEvent>>,
    ) -> Result<PlannerOutput, AgentError> {
        if self.native_enabled.load(Ordering::Relaxed) {
            match self
                .native
                .decide_with_events(request, run_id, events)
                .await
            {
                Ok(output) => return Ok(output),
                Err(err) => {
                    // 原生协议返回空决策或坏参数时，不要直接判死：本运行后续
                    // 步骤切到 JSON 决策协议再试一次。弱模型在工具结果回填后
                    // 偶尔会只返回空内容，JSON 提示词能把它拉回结构化输出。
                    self.native_enabled.store(false, Ordering::Relaxed);
                    if let Some(events) = events {
                        emit_token_reset(Some(TokenSink {
                            run_id,
                            step: request.step,
                            events,
                        }));
                    }
                    tracing::warn!(
                        error = %err,
                        "原生工具调用失败，本运行后续步骤回退 JSON 决策协议"
                    );
                }
            }
        }
        self.json.decide(request).await
    }
}

#[derive(Default)]
struct ToolCallBuilder {
    id: String,
    name: String,
    arguments: String,
}

impl ToolCallBuilder {
    fn merge(&mut self, call: ChatToolCall) {
        if self.id.is_empty() && !call.id.is_empty() {
            self.id = call.id;
        }
        if self.name.is_empty() && !call.name.is_empty() {
            self.name = call.name;
        }
        self.arguments.push_str(&call.arguments);
    }
}

fn parse_tool_arguments(arguments: &str) -> Result<Value, AgentError> {
    let arguments = arguments.trim();
    if arguments.is_empty() {
        return Ok(json!({}));
    }
    let value: Value = serde_json::from_str(arguments).map_err(|err| {
        AgentError::InvalidDecision(format!(
            "工具参数不是合法 JSON: {err}; 原文: {}",
            truncate_chars(arguments, 300)
        ))
    })?;
    if !value.is_object() {
        return Err(AgentError::InvalidDecision(
            "工具参数必须是 JSON 对象".into(),
        ));
    }
    Ok(value)
}

fn non_empty(text: &str) -> Option<String> {
    let text = text.trim();
    (!text.is_empty()).then(|| text.to_string())
}

/// 把 observation 序列化后按预算截断。只有总历史超过预算时才传入 `limit`；
/// 未超预算的任务看到的是完整输出。截断只发生在提示词副本，`AgentStep`
/// 本身仍保留完整 observation，前端、运行历史和 observation.read 都不受影响。
fn prompt_observation(value: &serde_json::Value, limit: Option<usize>, step: usize) -> String {
    let text = value.to_string();
    let clipped = clip_for_prompt(&text, limit.unwrap_or(usize::MAX));
    if limit.is_some_and(|limit| text.chars().count() > limit) {
        format!(
            "{clipped}\n[完整输出可调用 observation.read，参数 {{\"step\": {}}}]",
            step + 1
        )
    } else {
        clipped
    }
}

#[cfg(test)]
fn unclipped_observation_budget(request: &PlannerRequest) -> bool {
    observation_limits(request, None)
        .iter()
        .all(Option::is_none)
}

/// 按“最近优先”给每一步分配 observation 预算。
///
/// 旧做法是超预算后所有步骤统一截成 `budget / 步数`，步数一多，每步都被切得
/// 只剩开头，模型反而看不清刚刚发生了什么。这里从最后一步往前分：最近三步
/// 给大额度，更早的步骤保一个能认出“调用过什么、结果是成功还是失败”的下限，
/// 总预算不超。截断只影响提示词副本，`AgentStep` 里的完整 observation 不动。
fn observation_limits(
    request: &PlannerRequest,
    context_chars: Option<usize>,
) -> Vec<Option<usize>> {
    let budget = context_chars
        .map(|chars| (chars * 3 / 5).clamp(4_096, PROMPT_OBSERVATION_BUDGET_CHARS))
        .unwrap_or(PROMPT_OBSERVATION_BUDGET_CHARS);
    let lengths: Vec<usize> = request
        .steps
        .iter()
        .map(|step| {
            step.observation
                .as_ref()
                .map(|value| value.to_string().chars().count())
                .or_else(|| step.error.as_ref().map(|err| err.chars().count()))
                .unwrap_or(0)
        })
        .collect();
    let total: usize = lengths.iter().sum();
    if total <= budget {
        return vec![None; lengths.len()];
    }

    const RECENT_STEPS: usize = 3;
    const RECENT_CAP: usize = 12_000;
    const OLD_CAP: usize = 4_000;
    const FLOOR: usize = 240;

    let mut limits = vec![None; lengths.len()];
    let mut remaining = budget;
    for position in (0..lengths.len()).rev() {
        let older = position;
        let reserve = FLOOR.saturating_mul(older);
        let available = remaining.saturating_sub(reserve);
        let cap = if lengths.len() - position <= RECENT_STEPS {
            RECENT_CAP
        } else {
            OLD_CAP
        };
        let allot = available.min(cap).max(FLOOR);
        let length = lengths[position];
        if length > allot {
            limits[position] = Some(allot);
        }
        remaining = remaining.saturating_sub(length.min(allot));
    }
    limits
}

fn context_chars_from_tokens(tokens: usize) -> usize {
    // 与本地 token 估算保持一致：中英混排按约 2 字符/token 计。
    tokens.saturating_mul(2).max(4_096)
}

fn clip_for_prompt(text: &str, max_chars: usize) -> String {
    let total = text.chars().count();
    if total <= max_chars {
        return text.to_string();
    }
    format!(
        "{}…（输出已截断，原始 {} 字符）",
        text.chars().take(max_chars).collect::<String>(),
        total
    )
}

fn has_image_tools(request: &PlannerRequest) -> bool {
    request
        .tools
        .iter()
        .any(|tool| tool.name == "image.generate" || tool.name == "image.edit")
}

#[cfg(test)]
fn build_native_messages(request: &PlannerRequest) -> Vec<InMessage> {
    build_native_messages_with_budget(request, None)
}

fn build_native_messages_with_budget(
    request: &PlannerRequest,
    context_chars: Option<usize>,
) -> Vec<InMessage> {
    let mut system = String::from(
        "你是 Agent 运行层的决策器。可用工具已经通过原生工具接口提供。\n\
         规则：\n\
         1. 需要外部信息或副作用时调用工具；一次只调用一个工具。\n\
         2. 能直接回答时不要调用工具，直接给出最终答复。\n\
         3. 工具返回错误时，根据错误换参数或换路径，不要原样重试。\n\
         4. 已完成步骤里的 observation 就是工具真实返回；同一工具同一参数不要重复调用。\n\
         5. observation 已足够回答时，立即直接给出最终答复。\n\
         6. 不要伪造工具调用或 observation；不要在最终答复里暴露内部协议。\n\n可用工具：\n",
    );
    for tool in &request.tools {
        system.push_str(&format!(
            "- {}: {}\n",
            tool.name,
            truncate_chars(&tool.description, 160)
        ));
    }
    if has_image_tools(request) {
        system.push_str("\n\n");
        system.push_str(IMAGE_TOOL_GUIDE);
    }
    if let Some(extra) = request.system.as_deref().filter(|s| !s.trim().is_empty()) {
        system.push_str("\n\n额外系统约束：\n");
        system.push_str(extra);
    }
    let mut messages = vec![InMessage::new("system", system)];
    push_history_with_budget(
        &mut messages,
        &request.history,
        context_chars.map(|chars| chars / 4),
    );
    if let Some(note) = request
        .context_note
        .as_deref()
        .map(str::trim)
        .filter(|note| !note.is_empty())
    {
        messages.push(InMessage::new(
            "user",
            format!("更早的上下文笔记（已压缩；当作已经发生的事实，不要逐条复述）：\n{note}"),
        ));
    }
    messages.push(InMessage::new(
        "user",
        format!("目标：\n{}", request.goal.trim()),
    ));
    if let Some(todos) = request
        .todos
        .as_deref()
        .map(str::trim)
        .filter(|todos| !todos.is_empty())
    {
        messages.push(InMessage::new(
            "user",
            format!("当前待办（你自己写的，按顺序做；做完一项就更新）：\n{todos}"),
        ));
    }
    let observation_limits = observation_limits(request, context_chars);
    // 把上一轮 assistant tool_call 和工具返回按原生协议回喂，模型才能看到
    // “我调用过什么、工具真实返回了什么”，而不是只看到一段文字摘要。
    for (position, step) in request.steps.iter().enumerate() {
        let observation_limit = observation_limits.get(position).copied().flatten();
        if let AgentAction::Tool { name, arguments } = &step.action {
            let Some(payload) = step
                .observation
                .as_ref()
                .map(|value| prompt_observation(value, observation_limit, step.index))
                .or_else(|| {
                    step.error.as_ref().map(|err| {
                        let text = json!({"error": err}).to_string();
                        let clipped = clip_for_prompt(&text, observation_limit.unwrap_or(usize::MAX));
                        if observation_limit.is_some_and(|limit| text.chars().count() > limit) {
                            format!(
                                "{clipped}\n[完整错误可调用 observation.read，参数 {{\"step\": {}}}]",
                                step.index + 1
                            )
                        } else {
                            clipped
                        }
                    })
                })
            else {
                continue;
            };
            let call_id = format!("call_{}", step.index);
            messages.push(InMessage::tool_call(
                call_id.clone(),
                name.clone(),
                arguments.to_string(),
            ));
            messages.push(InMessage::tool_result(call_id, name.clone(), payload));
        }
        if let AgentAction::ToolBatch { calls } = &step.action {
            let results = step
                .observation
                .as_ref()
                .and_then(|value| value.get("results"))
                .and_then(Value::as_array);
            for (slot, call) in calls.iter().enumerate() {
                let payload = results
                    .and_then(|results| results.get(slot))
                    .map(|entry| {
                        entry
                            .get("observation")
                            .cloned()
                            .unwrap_or_else(|| entry.clone())
                    })
                    .unwrap_or_else(|| json!({"error": "未执行"}));
                let call_id = format!("call_{}_{}", step.index, slot);
                messages.push(InMessage::tool_call(
                    call_id.clone(),
                    call.name.clone(),
                    call.arguments.to_string(),
                ));
                messages.push(InMessage::tool_result(
                    call_id,
                    call.name.clone(),
                    payload.to_string(),
                ));
            }
        }
    }
    messages.push(InMessage::new(
        "user",
        format!(
            "已完成步骤摘要：\n{}\n\n现在是第 {} 步。不要重复已经成功执行过的工具调用；\
             如果 observation 已足够回答，直接给出最终答复。",
            render_steps(&request.steps, Some(PROMPT_STEP_SUMMARY_CHARS)),
            request.step + 1
        ),
    ));
    messages
}

#[cfg(test)]
fn build_messages(request: &PlannerRequest) -> Vec<InMessage> {
    build_messages_with_budget(request, None)
}

fn build_messages_with_budget(
    request: &PlannerRequest,
    context_chars: Option<usize>,
) -> Vec<InMessage> {
    let tools = serde_json::to_string_pretty(&request.tools).unwrap_or_else(|_| "[]".into());
    let mut system = String::from(
        "你是 Agent 运行层的决策器。你每一步只能输出一个 JSON 对象，不要 Markdown，不要解释 JSON 之外的文字。\n\
         你只能使用下面列出的工具；不要虚构工具，不要伪造 observation。\n\
         工具调用格式：{\"action\":\"tool\",\"tool\":\"工具名\",\"arguments\":{...},\"thought\":\"可选\"}\n\
         并行只读格式：{\"action\":\"tool_batch\",\"calls\":[{\"name\":\"工具名\",\"arguments\":{...}}],\"thought\":\"可选\"}（只放互不依赖的读取；写操作必须单独下一步）\n\
         完成格式：{\"action\":\"finish\",\"answer\":\"给用户的最终答复\",\"thought\":\"可选\"}\n\
         规则：\n\
         1. 需要外部信息或副作用时调用工具；能直接回答时 finish。\n\
         2. 读工具和写工具都要按 schema 传参；写工具可能被运行层拒绝。\n\
         3. 工具返回错误时，根据错误换参数或换路径，不要原样重试。\n\
         4. 不要在 answer 里暴露工具协议或内部思考。\n\n可用工具：\n",
    );
    system.push_str(&tools);
    if has_image_tools(request) {
        system.push_str("\n\n");
        system.push_str(IMAGE_TOOL_GUIDE);
    }
    if let Some(extra) = request.system.as_deref().filter(|s| !s.trim().is_empty()) {
        system.push_str("\n\n额外系统约束：\n");
        system.push_str(extra);
    }
    let note = request
        .context_note
        .as_deref()
        .map(str::trim)
        .filter(|note| !note.is_empty())
        .map(|note| format!("更早的上下文笔记（已压缩；当作已经发生的事实）：\n{note}\n\n"))
        .unwrap_or_default();
    let todos = request
        .todos
        .as_deref()
        .map(str::trim)
        .filter(|todos| !todos.is_empty())
        .map(|todos| format!("当前待办（你自己写的）：\n{todos}\n\n"))
        .unwrap_or_default();
    let user = format!(
        "{note}{todos}目标：\n{}\n\n已完成步骤：\n{}\n\n现在是第 {} 步。只输出下一步 JSON。",
        request.goal.trim(),
        render_steps_with_limits(&request.steps, &observation_limits(request, context_chars)),
        request.step + 1
    );
    let mut messages = vec![InMessage::new("system", system)];
    push_history_with_budget(
        &mut messages,
        &request.history,
        context_chars.map(|chars| chars / 4),
    );
    messages.push(InMessage::new("user", user));
    messages
}

fn push_history_with_budget(
    messages: &mut Vec<InMessage>,
    history: &[AgentHistoryMessage],
    budget_chars: Option<usize>,
) {
    let usable: Vec<&AgentHistoryMessage> = history
        .iter()
        .filter(|message| {
            let role = message.role.trim();
            (role == "user" || role == "assistant") && !message.content.trim().is_empty()
        })
        .collect();
    let mut start = 0usize;
    if let Some(budget) = budget_chars {
        let mut total: usize = usable
            .iter()
            .map(|message| message.content.trim().chars().count())
            .sum();
        while start + 1 < usable.len() && total > budget {
            total = total.saturating_sub(usable[start].content.trim().chars().count());
            start += 1;
        }
    }
    for message in &usable[start..] {
        messages.push(InMessage::new(
            message.role.trim(),
            truncate_chars(message.content.trim(), 6_000).to_string(),
        ));
    }
}

/// 模型没有返回 usage 时的本地估算。只用于避免 Agent 运行记 0 用量，
/// 精度不重要；有上游 usage 时永远以上游为准。
fn with_estimated_usage(
    usage: AgentUsage,
    prompt_estimate: u64,
    content: &str,
    extra_output_chars: usize,
) -> AgentUsage {
    if usage.prompt_tokens > 0 || usage.completion_tokens > 0 {
        return usage;
    }
    let completion_chars = content.chars().count() + extra_output_chars;
    AgentUsage {
        prompt_tokens: prompt_estimate,
        completion_tokens: estimate_text_tokens(completion_chars).max(1),
        cached_tokens: 0,
    }
}

fn estimate_prompt_tokens(messages: &[InMessage]) -> u64 {
    messages
        .iter()
        .map(|message| 4 + estimate_text_tokens(message.content.chars().count()))
        .sum::<u64>()
        .max(1)
}

fn estimate_text_tokens(chars: usize) -> u64 {
    if chars == 0 {
        return 0;
    }
    // 中英混排按约 2 字符/token 估算，宁可略高估也不漏记。
    (chars as u64).div_ceil(2)
}

/// 把已完成步骤渲染成文本。`observation_limit` 为 `None` 表示完整保留；
/// `Some(limit)` 时按单步上限压缩，并给出 observation.read 取回提示。
fn render_steps(steps: &[AgentStep], observation_limit: Option<usize>) -> String {
    let limits = vec![observation_limit; steps.len()];
    render_steps_with_limits(steps, &limits)
}

fn render_steps_with_limits(steps: &[AgentStep], limits: &[Option<usize>]) -> String {
    if steps.is_empty() {
        return "（尚未执行）".into();
    }
    let mut out = String::new();
    for (position, step) in steps.iter().enumerate() {
        let observation_limit = limits.get(position).copied().flatten();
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
            crate::AgentAction::ToolBatch { calls } => {
                let names = calls
                    .iter()
                    .map(|call| call.name.as_str())
                    .collect::<Vec<_>>()
                    .join("、");
                out.push_str(&format!("并行调用 {names}"));
            }
        }
        if let Some(observation) = &step.observation {
            let text = observation.to_string();
            let clipped = clip_for_prompt(&text, observation_limit.unwrap_or(usize::MAX));
            out.push_str(&format!("；observation={clipped}"));
            if observation_limit.is_some_and(|limit| text.chars().count() > limit) {
                out.push_str(&format!(
                    "\n  [完整输出可调用 observation.read，参数 {{\"step\": {}}}]",
                    step.index + 1
                ));
            }
        }
        if let Some(error) = &step.error {
            let text = error.clone();
            let clipped = clip_for_prompt(&text, observation_limit.unwrap_or(usize::MAX));
            out.push_str(&format!("；error={clipped}"));
            if observation_limit.is_some_and(|limit| text.chars().count() > limit) {
                out.push_str(&format!(
                    "\n  [完整错误可调用 observation.read，参数 {{\"step\": {}}}]",
                    step.index + 1
                ));
            }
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
    use super::{
        PROMPT_OBSERVATION_BUDGET_CHARS, PROMPT_STEP_SUMMARY_CHARS, build_messages,
        build_messages_with_budget, build_native_messages, clip_for_prompt, extract_json,
        observation_limits, prompt_observation, unclipped_observation_budget,
    };
    use crate::{AgentAction, AgentHistoryMessage, AgentStep, PlannerRequest, ToolSpec};
    use serde_json::json;

    #[test]
    fn keeps_completed_turns_before_the_current_goal() {
        let request = PlannerRequest {
            goal: "继续".into(),
            system: None,
            history: vec![
                AgentHistoryMessage {
                    role: "user".into(),
                    content: "我叫阿澈".into(),
                },
                AgentHistoryMessage {
                    role: "assistant".into(),
                    content: "记住了，阿澈。".into(),
                },
                AgentHistoryMessage {
                    role: "system".into(),
                    content: "不该进入提示词".into(),
                },
            ],
            tools: Vec::new(),
            steps: Vec::new(),
            step: 0,
            context_note: None,
            todos: None,
        };
        let messages = build_native_messages(&request);
        assert_eq!(messages[0].role, "system");
        assert_eq!(messages[1].role, "user");
        assert_eq!(messages[1].content, "我叫阿澈");
        assert_eq!(messages[2].role, "assistant");
        assert_eq!(messages[2].content, "记住了，阿澈。");
        assert_eq!(messages[3].role, "user");
        assert!(messages[3].content.contains("目标：\n继续"));
        assert!(
            !messages
                .iter()
                .any(|message| message.content.contains("不该进入"))
        );
    }

    #[test]
    fn injects_image_guide_only_when_image_tools_exist() {
        let with_image = PlannerRequest {
            goal: "画一只猫".into(),
            system: None,
            history: Vec::new(),
            tools: vec![ToolSpec::read(
                "image.generate",
                "生成图片",
                json!({"type": "object"}),
            )],
            steps: Vec::new(),
            step: 0,
            context_note: None,
            todos: None,
        };
        let without_image = PlannerRequest {
            goal: "总结".into(),
            system: None,
            history: Vec::new(),
            tools: vec![ToolSpec::read("echo", "回显", json!({"type": "object"}))],
            steps: Vec::new(),
            step: 0,
            context_note: None,
            todos: None,
        };
        for messages in [
            build_native_messages(&with_image),
            build_messages(&with_image),
        ] {
            assert!(messages[0].content.contains("图像工具约定"));
            assert!(messages[0].content.contains("image.generate"));
            assert!(messages[0].content.contains("media/images"));
        }
        for messages in [
            build_native_messages(&without_image),
            build_messages(&without_image),
        ] {
            assert!(!messages[0].content.contains("图像工具约定"));
        }
    }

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

    #[test]
    fn clips_large_observation_for_prompt() {
        let value = json!({ "text": "x".repeat(8_000) });
        let clipped = prompt_observation(&value, Some(4_000), 0);
        assert!(clipped.chars().count() < 4_100);
        assert!(clipped.contains("输出已截断"));
        assert!(clipped.contains("原始"));
        assert!(clipped.contains("observation.read"));
        assert!(clipped.contains("\"step\": 1"));
    }

    #[test]
    fn keeps_observation_full_when_total_is_within_budget() {
        let steps = vec![AgentStep {
            index: 0,
            thought: None,
            action: AgentAction::Tool {
                name: "echo".into(),
                arguments: json!({}),
            },
            observation: Some(json!({ "text": "x".repeat(PROMPT_OBSERVATION_BUDGET_CHARS / 2) })),
            error: None,
            duration_ms: 1,
        }];
        let request = PlannerRequest {
            goal: "正常预算".into(),
            system: None,
            history: Vec::new(),
            tools: vec![ToolSpec::read("echo", "回显", json!({"type": "object"}))],
            steps,
            step: 1,
            context_note: None,
            todos: None,
        };
        assert!(unclipped_observation_budget(&request));
        for prompt in [build_native_messages(&request), build_messages(&request)] {
            assert!(
                prompt
                    .iter()
                    .any(|message| message.content.contains("x".repeat(1_000).as_str())),
                "未超预算时原生与 JSON 提示词都应保留完整 observation"
            );
        }
    }

    #[test]
    fn old_observations_shrink_before_recent_ones() {
        let steps: Vec<AgentStep> = (0..8)
            .map(|index| AgentStep {
                index,
                thought: None,
                action: AgentAction::Tool {
                    name: "file.read".into(),
                    arguments: json!({"path": format!("doc-{index}.md")}),
                },
                observation: Some(json!({ "text": "x".repeat(5_000) })),
                error: None,
                duration_ms: 1,
            })
            .collect();
        let request = PlannerRequest {
            goal: "读八份材料再总结".into(),
            system: None,
            history: Vec::new(),
            tools: vec![ToolSpec::read(
                "file.read",
                "读文件",
                json!({"type": "object"}),
            )],
            steps,
            step: 8,
            context_note: None,
            todos: None,
        };
        // 预算 20k 字符 → observation 预算 12k，而八步原始总量 40k。
        let limits = observation_limits(&request, Some(20_000));
        assert_eq!(limits[0], Some(240), "最早的步骤只留识别用的下限");
        assert!(limits[7].is_none(), "最近一步应完整保留");
        assert!(
            limits[0].unwrap() < limits[6].unwrap_or(usize::MAX),
            "越早的步骤额度不应高于更新的步骤"
        );

        let prompt_messages = build_messages_with_budget(&request, Some(20_000));
        let prompt: usize = prompt_messages
            .iter()
            .map(|message| message.content.chars().count())
            .sum();
        assert!(
            prompt < 20_000,
            "裁剪后提示词应落在上下文预算内，实际 {prompt} 字符"
        );
        let text = prompt_messages
            .iter()
            .map(|message| message.content.clone())
            .collect::<Vec<_>>()
            .join("\n");
        assert!(text.contains("输出已截断"));
        assert!(text.contains("observation.read"));
    }

    #[test]
    fn keeps_small_observation_untouched() {
        let text = "短输出";
        assert_eq!(
            clip_for_prompt(text, PROMPT_STEP_SUMMARY_CHARS),
            text.to_string()
        );
    }

    #[test]
    fn large_observations_do_not_blow_up_planner_prompt() {
        let steps = (0..10)
            .map(|index| AgentStep {
                index,
                thought: None,
                action: AgentAction::Tool {
                    name: "echo".into(),
                    arguments: json!({}),
                },
                observation: Some(json!({ "text": "x".repeat(50_000) })),
                error: None,
                duration_ms: 1,
            })
            .collect();
        let request = PlannerRequest {
            goal: "大输出压测".into(),
            system: None,
            history: Vec::new(),
            tools: vec![ToolSpec::read("echo", "回显", json!({"type": "object"}))],
            steps,
            step: 10,
            context_note: None,
            todos: None,
        };

        let native_chars: usize = build_native_messages(&request)
            .iter()
            .map(|message| message.content.chars().count())
            .sum();
        let json_messages = build_messages(&request);
        let json_chars: usize = json_messages
            .iter()
            .map(|message| message.content.chars().count())
            .sum();
        println!("planner prompt chars: native={native_chars}, json={json_chars}");
        assert!(
            native_chars < 60_000,
            "native 提示词仍随原始输出膨胀: {native_chars} 字符"
        );
        assert!(
            json_chars < 60_000,
            "JSON 提示词仍随原始输出膨胀: {json_chars} 字符"
        );
        assert!(
            json_messages
                .iter()
                .any(|message| message.content.contains("observation.read")),
            "JSON fallback 压缩后也必须提示可取回完整输出"
        );
    }
}
