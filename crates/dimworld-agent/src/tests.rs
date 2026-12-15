//! Agent 规划器与运行层的最小回归测试。
//!
//! 这里用脚本化 `ModelPort`，不访问真实模型：覆盖原生 tool call 分片归并、
//! 文本 finish、多个工具拒绝，以及原生请求失败后回退 JSON 协议。

use std::collections::VecDeque;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};

use async_trait::async_trait;
use dimworld_llm::{
    ChatDelta, ChatRequest, ChatStream, ChatToolCall, ChatUsage, LlmError, ModelPort,
};
use serde_json::json;
use tokio::sync::mpsc::unbounded_channel;

use crate::{
    AgentAction, AgentDecision, AgentError, AgentEvent, AgentPlanner, AgentPolicy, AgentRunRequest,
    AgentRuntime, AgentStep, NativeToolPlanner, PlannerOutput, PlannerRequest, Tool, ToolContext,
    ToolError, ToolRegistry, ToolSpec,
};

struct ScriptedModel {
    responses: Mutex<VecDeque<Result<Vec<ChatDelta>, LlmError>>>,
    requests: Mutex<Vec<ChatRequest>>,
    native: bool,
}

impl ScriptedModel {
    fn new(responses: Vec<Result<Vec<ChatDelta>, LlmError>>, native: bool) -> Arc<Self> {
        Arc::new(Self {
            responses: Mutex::new(responses.into()),
            requests: Mutex::new(Vec::new()),
            native,
        })
    }

    fn requests(&self) -> Vec<ChatRequest> {
        self.requests.lock().unwrap().clone()
    }
}

#[async_trait]
impl ModelPort for ScriptedModel {
    async fn stream_chat(&self, request: ChatRequest) -> Result<ChatStream, LlmError> {
        self.requests.lock().unwrap().push(request);
        let response = self
            .responses
            .lock()
            .unwrap()
            .pop_front()
            .expect("scripted response");
        match response {
            Ok(deltas) => {
                let items: Vec<Result<ChatDelta, LlmError>> = deltas.into_iter().map(Ok).collect();
                Ok(ChatStream::new(futures_util::stream::iter(items)))
            }
            Err(err) => Err(err),
        }
    }

    fn supports_native_tools(&self) -> bool {
        self.native
    }
}

fn tool_call(index: u32, id: &str, name: &str, arguments: &str) -> ChatDelta {
    ChatDelta::ToolCall(ChatToolCall {
        index,
        id: id.into(),
        name: name.into(),
        arguments: arguments.into(),
    })
}

fn planner_request() -> PlannerRequest {
    PlannerRequest {
        goal: "掷一个二十面骰".into(),
        system: None,
        history: Vec::new(),
        tools: vec![ToolSpec::read(
            "dice.roll",
            "掷骰子",
            json!({"type": "object", "properties": {"sides": {"type": "integer"}}}),
        )],
        steps: Vec::new(),
        step: 0,
        context_note: None,
        todos: None,
    }
}

#[tokio::test]
async fn native_planner_merges_tool_call_fragments() {
    let model = ScriptedModel::new(
        vec![Ok(vec![
            ChatDelta::Content("先掷骰".into()),
            tool_call(0, "call_1", "dice.roll", "{\"sides\":"),
            tool_call(0, "", "", "20}"),
            ChatDelta::Usage(ChatUsage {
                prompt_tokens: 10,
                completion_tokens: 5,
                cached_tokens: 1,
            }),
        ])],
        true,
    );
    let planner = NativeToolPlanner::new(Arc::clone(&model) as Arc<dyn ModelPort>, "test-model");
    let output = planner.decide(&planner_request()).await.unwrap();

    match output.decision {
        AgentDecision::Tool {
            tool,
            arguments,
            thought,
        } => {
            assert_eq!(tool, "dice.roll");
            assert_eq!(arguments["sides"], 20);
            assert_eq!(thought.as_deref(), Some("先掷骰"));
        }
        _ => panic!("expected tool decision"),
    }
    assert_eq!(output.usage.prompt_tokens, 10);
    assert_eq!(output.usage.completion_tokens, 5);

    let request = &model.requests()[0];
    assert_eq!(request.tools.len(), 1);
    assert_eq!(request.tools[0].name, "dice.roll");
}

#[tokio::test]
async fn native_planner_finishes_on_plain_text() {
    let model = ScriptedModel::new(
        vec![Ok(vec![ChatDelta::Content("答案就是 42。".into())])],
        true,
    );
    let planner = NativeToolPlanner::new(Arc::clone(&model) as Arc<dyn ModelPort>, "test-model");
    let output = planner.decide(&planner_request()).await.unwrap();

    match output.decision {
        AgentDecision::Finish { answer, .. } => assert_eq!(answer, "答案就是 42。"),
        _ => panic!("expected finish"),
    }
}

#[tokio::test]
async fn native_planner_streams_plain_answer_tokens() {
    let model = ScriptedModel::new(
        vec![Ok(vec![
            ChatDelta::Content("答案".into()),
            ChatDelta::Content("就是 42。".into()),
        ])],
        true,
    );
    let planner = NativeToolPlanner::new(Arc::clone(&model) as Arc<dyn ModelPort>, "test-model");
    let (tx, mut rx) = unbounded_channel();
    let output = planner
        .decide_with_events(&planner_request(), "run-1", Some(&tx))
        .await
        .unwrap();
    assert!(matches!(output.decision, AgentDecision::Finish { .. }));

    let mut tokens = Vec::new();
    let mut resets = 0;
    while let Ok(event) = rx.try_recv() {
        match event {
            AgentEvent::Token { run_id, step, text } => {
                assert_eq!(run_id, "run-1");
                assert_eq!(step, 0);
                tokens.push(text);
            }
            AgentEvent::TokenReset { .. } => resets += 1,
            _ => {}
        }
    }
    assert_eq!(tokens.concat(), "答案就是 42。");
    assert_eq!(resets, 0);
}

#[tokio::test]
async fn native_planner_resets_preview_when_a_tool_arrives() {
    let model = ScriptedModel::new(
        vec![Ok(vec![
            ChatDelta::Content("先掷骰".into()),
            tool_call(0, "call_1", "dice.roll", "{\"sides\":20}"),
        ])],
        true,
    );
    let planner = NativeToolPlanner::new(Arc::clone(&model) as Arc<dyn ModelPort>, "test-model");
    let (tx, mut rx) = unbounded_channel();
    let output = planner
        .decide_with_events(&planner_request(), "run-2", Some(&tx))
        .await
        .unwrap();
    assert!(matches!(output.decision, AgentDecision::Tool { .. }));

    let mut saw_token = false;
    let mut saw_reset = false;
    while let Ok(event) = rx.try_recv() {
        match event {
            AgentEvent::Token { text, .. } => {
                assert_eq!(text, "先掷骰");
                saw_token = true;
            }
            AgentEvent::TokenReset { run_id, .. } => {
                assert_eq!(run_id, "run-2");
                saw_reset = true;
            }
            _ => {}
        }
    }
    assert!(saw_token && saw_reset, "工具调用必须撤回已发出的预览");
}

#[tokio::test]
async fn native_planner_does_not_stream_structured_decision() {
    let model = ScriptedModel::new(
        vec![Ok(vec![ChatDelta::Content(
            "{\"action\":\"finish\",\"answer\":\"好\"}".into(),
        )])],
        true,
    );
    let planner = NativeToolPlanner::new(Arc::clone(&model) as Arc<dyn ModelPort>, "test-model");
    let (tx, mut rx) = unbounded_channel();
    planner
        .decide_with_events(&planner_request(), "run-3", Some(&tx))
        .await
        .unwrap();

    assert!(
        rx.try_recv().is_err(),
        "结构化 JSON 决策不能作为答复预览上屏"
    );
}

#[tokio::test]
async fn native_planner_estimates_usage_when_upstream_omits_it() {
    let model = ScriptedModel::new(
        vec![Ok(vec![ChatDelta::Content("没有 usage 也要记账。".into())])],
        true,
    );
    let planner = NativeToolPlanner::new(Arc::clone(&model) as Arc<dyn ModelPort>, "test-model");
    let output = planner.decide(&planner_request()).await.unwrap();

    assert!(
        output.usage.prompt_tokens > 0,
        "上游没有 usage 时至少要估算 prompt token"
    );
    assert!(
        output.usage.completion_tokens > 0,
        "上游没有 usage 时至少要估算 completion token"
    );
}

#[tokio::test]
async fn native_planner_replays_tool_call_and_result_messages() {
    let model = ScriptedModel::new(
        vec![Ok(vec![ChatDelta::Content("结果已经拿到。".into())])],
        true,
    );
    let planner = NativeToolPlanner::new(Arc::clone(&model) as Arc<dyn ModelPort>, "test-model");
    let mut request = planner_request();
    request.steps.push(AgentStep {
        index: 0,
        thought: None,
        action: AgentAction::Tool {
            name: "dice.roll".into(),
            arguments: json!({"sides": 20}),
        },
        observation: Some(json!({"total": 16})),
        error: None,
        duration_ms: 0,
    });

    planner.decide(&request).await.unwrap();
    let messages = &model.requests()[0].messages;
    let call = messages
        .iter()
        .find(|message| !message.tool_calls.is_empty())
        .expect("assistant tool_call 必须回喂");
    assert_eq!(call.role, "assistant");
    assert_eq!(call.tool_calls[0].name, "dice.roll");
    let result = messages
        .iter()
        .find(|message| message.tool_call_id.is_some())
        .expect("tool result 必须回喂");
    assert_eq!(result.role, "tool");
    assert_eq!(result.tool_call_id.as_deref(), Some("call_0"));
    assert!(result.content.contains("16"));
}

#[tokio::test]
async fn native_planner_turns_multiple_tool_calls_into_a_batch() {
    let model = ScriptedModel::new(
        vec![Ok(vec![
            tool_call(0, "call_1", "dice.roll", "{\"sides\":20}"),
            tool_call(1, "call_2", "dice.roll", "{\"sides\":6}"),
        ])],
        true,
    );
    let planner = NativeToolPlanner::new(Arc::clone(&model) as Arc<dyn ModelPort>, "test-model");
    let output = planner.decide(&planner_request()).await.unwrap();
    match output.decision {
        AgentDecision::ToolBatch { calls, .. } => {
            assert_eq!(calls.len(), 2);
            assert_eq!(calls[0].name, "dice.roll");
            assert_eq!(calls[1].arguments["sides"], 6);
        }
        other => panic!("应转成并行只读批次，实际 {other:?}"),
    }
}

#[tokio::test]
async fn native_planner_accepts_json_fallback_content() {
    let model = ScriptedModel::new(
        vec![Ok(vec![ChatDelta::Content(
            "{\"action\":\"tool\",\"tool\":\"dice.roll\",\"arguments\":{\"sides\":20}}".into(),
        )])],
        true,
    );
    let planner = NativeToolPlanner::new(Arc::clone(&model) as Arc<dyn ModelPort>, "test-model");
    let output = planner.decide(&planner_request()).await.unwrap();
    match output.decision {
        AgentDecision::Tool {
            tool, arguments, ..
        } => {
            assert_eq!(tool, "dice.roll");
            assert_eq!(arguments["sides"], 20);
        }
        _ => panic!("expected tool decision"),
    }
}

#[tokio::test]
async fn layered_planner_falls_back_to_json_after_native_rejection() {
    let model = ScriptedModel::new(
        vec![
            Err(LlmError::Upstream(400, "tools unsupported".into())),
            Ok(vec![ChatDelta::Content(
                "{\"action\":\"finish\",\"answer\":\"回退成功\"}".into(),
            )]),
        ],
        true,
    );
    let planner =
        crate::LayeredPlanner::new(Arc::clone(&model) as Arc<dyn ModelPort>, "test-model");
    let output = planner.decide(&planner_request()).await.unwrap();

    match output.decision {
        AgentDecision::Finish { answer, .. } => assert_eq!(answer, "回退成功"),
        _ => panic!("expected finish"),
    }
    let requests = model.requests();
    assert_eq!(requests.len(), 2);
    assert!(!requests[0].tools.is_empty(), "首次应尝试原生工具");
    assert!(requests[1].tools.is_empty(), "回退后应走 JSON 协议");
}

#[tokio::test]
async fn layered_planner_falls_back_to_json_after_empty_native_decision() {
    let model = ScriptedModel::new(
        vec![
            Ok(vec![]),
            Ok(vec![ChatDelta::Content(
                "{\"action\":\"finish\",\"answer\":\"空决策后回退\"}".into(),
            )]),
        ],
        true,
    );
    let planner =
        crate::LayeredPlanner::new(Arc::clone(&model) as Arc<dyn ModelPort>, "test-model");
    let output = planner.decide(&planner_request()).await.unwrap();

    match output.decision {
        AgentDecision::Finish { answer, .. } => assert_eq!(answer, "空决策后回退"),
        _ => panic!("expected finish"),
    }
    let requests = model.requests();
    assert_eq!(requests.len(), 2);
    assert!(!requests[0].tools.is_empty());
    assert!(requests[1].tools.is_empty());
}

#[tokio::test]
async fn layered_planner_clears_preview_before_json_fallback() {
    let model = ScriptedModel::new(
        vec![
            Err(LlmError::Upstream(400, "tools unsupported".into())),
            Ok(vec![ChatDelta::Content(
                "{\"action\":\"finish\",\"answer\":\"回退成功\"}".into(),
            )]),
        ],
        true,
    );
    let planner =
        crate::LayeredPlanner::new(Arc::clone(&model) as Arc<dyn ModelPort>, "test-model");
    let (tx, mut rx) = unbounded_channel();
    let output = planner
        .decide_with_events(&planner_request(), "run-fallback", Some(&tx))
        .await
        .unwrap();

    match output.decision {
        AgentDecision::Finish { answer, .. } => assert_eq!(answer, "回退成功"),
        _ => panic!("expected finish"),
    }
    assert!(matches!(rx.try_recv(), Ok(AgentEvent::TokenReset { .. })));
}

#[tokio::test]
async fn layered_planner_uses_native_when_available() {
    let model = ScriptedModel::new(
        vec![Ok(vec![tool_call(
            0,
            "call_1",
            "dice.roll",
            "{\"sides\":20}",
        )])],
        true,
    );
    let planner =
        crate::LayeredPlanner::new(Arc::clone(&model) as Arc<dyn ModelPort>, "test-model");
    let output = planner.decide(&planner_request()).await.unwrap();

    assert!(matches!(output.decision, AgentDecision::Tool { .. }));
    assert_eq!(model.requests().len(), 1);
}

#[tokio::test]
async fn planner_sends_explicit_reasoning_effort() {
    let model = ScriptedModel::new(vec![Ok(vec![ChatDelta::Content("完成".into())])], true);
    let planner = NativeToolPlanner::new(Arc::clone(&model) as Arc<dyn ModelPort>, "test-model")
        .with_reasoning_effort(Some("high".into()));
    planner.decide(&planner_request()).await.unwrap();

    let requests = model.requests();
    assert_eq!(requests.len(), 1);
    assert_eq!(requests[0].reasoning_effort.as_deref(), Some("high"));
}

#[tokio::test]
async fn planner_context_budget_drops_old_history() {
    let model = ScriptedModel::new(vec![Ok(vec![ChatDelta::Content("完成".into())])], true);
    let planner = NativeToolPlanner::new(Arc::clone(&model) as Arc<dyn ModelPort>, "test-model")
        .with_context_budget(Some(2_048));
    let mut request = planner_request();
    request.history = vec![
        crate::AgentHistoryMessage {
            role: "user".into(),
            content: "旧消息".repeat(2_000),
        },
        crate::AgentHistoryMessage {
            role: "assistant".into(),
            content: "新消息".into(),
        },
    ];
    planner.decide(&request).await.unwrap();

    let requests = model.requests();
    let prompt = requests[0]
        .messages
        .iter()
        .map(|message| message.content.as_str())
        .collect::<Vec<_>>()
        .join("\n");
    assert!(!prompt.contains("旧消息"), "旧历史应被上下文预算裁掉");
    assert!(prompt.contains("新消息"), "最新历史应保留");
}

struct QueuePlanner {
    decisions: Mutex<VecDeque<AgentDecision>>,
}

#[async_trait]
impl AgentPlanner for QueuePlanner {
    async fn decide(&self, _request: &PlannerRequest) -> Result<PlannerOutput, AgentError> {
        Ok(PlannerOutput {
            decision: self
                .decisions
                .lock()
                .unwrap()
                .pop_front()
                .expect("scripted decision"),
            usage: Default::default(),
        })
    }
}

struct FlakyTestTool {
    calls: AtomicUsize,
}

#[async_trait]
impl Tool for FlakyTestTool {
    fn spec(&self) -> ToolSpec {
        ToolSpec::read(
            "test.run",
            "scripted test runner",
            json!({"type": "object"}),
        )
    }

    async fn call(
        &self,
        _arguments: serde_json::Value,
        _context: &ToolContext,
    ) -> Result<serde_json::Value, ToolError> {
        let call = self.calls.fetch_add(1, Ordering::SeqCst);
        if call == 0 {
            Ok(json!({
                "success": false,
                "failed": 1,
                "failed_tests": [{"name": "tests::needs_fix"}]
            }))
        } else {
            Ok(json!({
                "success": true,
                "failed": 0,
                "failed_tests": []
            }))
        }
    }
}

fn auto_repair_runtime(
    decisions: Vec<AgentDecision>,
    max_steps: usize,
    max_repair_attempts: usize,
) -> AgentRuntime {
    let mut registry = ToolRegistry::new();
    registry
        .register(Arc::new(FlakyTestTool {
            calls: AtomicUsize::new(0),
        }))
        .expect("注册测试工具");
    let planner = Arc::new(QueuePlanner {
        decisions: Mutex::new(decisions.into()),
    });
    AgentRuntime::new(
        planner,
        Arc::new(registry),
        AgentPolicy {
            max_steps,
            max_tool_calls: max_steps,
            auto_repair: true,
            max_repair_attempts,
            ..AgentPolicy::default()
        },
    )
}

#[tokio::test]
async fn auto_repair_guard_blocks_finish_until_tests_pass() {
    let runtime = auto_repair_runtime(
        vec![
            AgentDecision::Tool {
                tool: "test.run".into(),
                arguments: json!({}),
                thought: None,
            },
            AgentDecision::Finish {
                answer: "修好了".into(),
                thought: None,
            },
            AgentDecision::Tool {
                tool: "test.run".into(),
                arguments: json!({}),
                thought: None,
            },
            AgentDecision::Finish {
                answer: "修好了".into(),
                thought: None,
            },
        ],
        5,
        2,
    );
    let run = runtime.run(AgentRunRequest::new("修复测试")).await;

    assert!(run.status.is_success(), "{run:?}");
    assert_eq!(run.steps.len(), 4);
    assert!(matches!(run.steps[1].action, AgentAction::Invalid { .. }));
    assert_eq!(run.tool_calls, 2);
    assert_eq!(run.answer.as_deref(), Some("修好了"));
}

#[tokio::test]
async fn resumed_runs_stay_in_the_same_session() {
    // 新 run 自成一段会话。
    let runtime = auto_repair_runtime(
        vec![AgentDecision::Finish {
            answer: "第一轮".into(),
            thought: None,
        }],
        3,
        0,
    );
    let first = runtime.run(AgentRunRequest::new("第一轮")).await;
    assert_eq!(first.session(), first.id, "新 run 的会话就是它自己");

    // 冷续跑沿用会话，不另起一段。
    let runtime = auto_repair_runtime(
        vec![AgentDecision::Finish {
            answer: "第二轮".into(),
            thought: None,
        }],
        3,
        0,
    );
    let mut request = AgentRunRequest::new("第二轮");
    request.session_id = Some(first.session().to_string());
    let second = runtime.continue_run(request, first.clone()).await.unwrap();
    assert_eq!(second.id, first.id, "冷续跑复用同一条 run");
    assert_eq!(second.session(), first.session(), "会话 id 应保持不变");

    // 调用方显式指定会话：新 run 也落进那段对话（分叉用）。
    let runtime = auto_repair_runtime(
        vec![AgentDecision::Finish {
            answer: "分叉".into(),
            thought: None,
        }],
        3,
        0,
    );
    let mut request = AgentRunRequest::new("分叉");
    request.session_id = Some(first.session().to_string());
    let forked = runtime.run(request).await;
    assert_ne!(forked.id, first.id);
    assert_eq!(forked.session(), first.session());
}

#[tokio::test]
async fn auto_repair_guard_fails_after_attempts_are_exhausted() {
    let runtime = auto_repair_runtime(
        vec![
            AgentDecision::Tool {
                tool: "test.run".into(),
                arguments: json!({}),
                thought: None,
            },
            AgentDecision::Finish {
                answer: "先这样".into(),
                thought: None,
            },
            AgentDecision::Finish {
                answer: "还是这样".into(),
                thought: None,
            },
            AgentDecision::Finish {
                answer: "仍然这样".into(),
                thought: None,
            },
        ],
        5,
        2,
    );
    let run = runtime.run(AgentRunRequest::new("修复测试")).await;

    assert_eq!(run.status, crate::AgentStatus::Failed);
    assert!(
        run.error
            .as_deref()
            .unwrap_or_default()
            .contains("自动修复守卫"),
        "{run:?}"
    );
    assert_eq!(run.tool_calls, 1);
}
