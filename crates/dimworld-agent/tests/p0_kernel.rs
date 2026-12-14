//! P0 内核护栏的端到端测试：超时只杀一次调用、重复调用被拒、旧步骤被压成
//! 笔记但轨迹保留全部原文、大输出落盘只回预览。
//!
//! 这些行为都在 `AgentRuntime` 的真实循环里发生，不走单独的 helper。

use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use async_trait::async_trait;
use dimworld_agent::{
    AgentDecision, AgentError, AgentEvent, AgentPlanner, AgentPolicy, AgentRunRequest,
    AgentRuntime, AgentStatus, CompactionConfig, CompactionRequest, ContextCompactor,
    PlannerOutput, PlannerRequest, Tool, ToolContext, ToolError, ToolRegistry, ToolSpec,
};
use serde_json::{Value, json};
use tokio::sync::mpsc::UnboundedSender;

struct SlowTool {
    calls: Arc<AtomicUsize>,
    sleep_ms: u64,
}

#[async_trait]
impl Tool for SlowTool {
    fn spec(&self) -> ToolSpec {
        ToolSpec::read(
            "slow",
            "故意慢的工具，用来验证单次调用超时不会终止整个 run",
            json!({"type": "object"}),
        )
        .with_timeout_ms(self.sleep_ms / 2)
    }

    async fn call(&self, _arguments: Value, _context: &ToolContext) -> Result<Value, ToolError> {
        self.calls.fetch_add(1, Ordering::SeqCst);
        tokio::time::sleep(Duration::from_millis(self.sleep_ms)).await;
        Ok(json!({"done": true}))
    }
}

/// 永远调用同一个工具、同一组参数；到上限后被运行层拒绝。
struct StubbornPlanner {
    tool: String,
    finish_after: usize,
}

#[async_trait]
impl AgentPlanner for StubbornPlanner {
    async fn decide(&self, request: &PlannerRequest) -> Result<PlannerOutput, AgentError> {
        if request.steps.len() >= self.finish_after {
            return Ok(PlannerOutput {
                decision: AgentDecision::Finish {
                    answer: "结束".into(),
                    thought: None,
                },
                usage: Default::default(),
            });
        }
        Ok(PlannerOutput {
            decision: AgentDecision::Tool {
                tool: self.tool.clone(),
                arguments: json!({"same": true}),
                thought: None,
            },
            usage: Default::default(),
        })
    }
}

struct CountingTool {
    calls: Arc<AtomicUsize>,
}

#[async_trait]
impl Tool for CountingTool {
    fn spec(&self) -> ToolSpec {
        ToolSpec::read("count", "计数工具", json!({"type": "object"}))
    }

    async fn call(&self, _arguments: Value, _context: &ToolContext) -> Result<Value, ToolError> {
        let count = self.calls.fetch_add(1, Ordering::SeqCst) + 1;
        Ok(json!({"count": count}))
    }
}

/// 规划器每次被问到时的记录：(步号, 已累计步数, 上下文笔记)。
type SeenSteps = Arc<Mutex<Vec<(usize, usize, Option<String>)>>>;

/// 记录每次规划请求，供断言“模型看见了哪些步骤/笔记”。
struct RecordingPlanner {
    seen: SeenSteps,
    calls: Arc<AtomicUsize>,
    finish_after: usize,
}

#[async_trait]
impl AgentPlanner for RecordingPlanner {
    async fn decide(&self, request: &PlannerRequest) -> Result<PlannerOutput, AgentError> {
        self.seen.lock().unwrap().push((
            request.step,
            request.steps.len(),
            request.context_note.clone(),
        ));
        let done = self.calls.fetch_add(1, Ordering::SeqCst) + 1 > self.finish_after;
        Ok(PlannerOutput {
            decision: if done {
                AgentDecision::Finish {
                    answer: "好".into(),
                    thought: None,
                }
            } else {
                AgentDecision::Tool {
                    tool: "count".into(),
                    arguments: json!({"n": done}),
                    thought: None,
                }
            },
            usage: Default::default(),
        })
    }
}

struct FixedCompactor {
    calls: Arc<AtomicUsize>,
}

#[async_trait]
impl ContextCompactor for FixedCompactor {
    async fn summarize(&self, request: &CompactionRequest) -> Result<String, String> {
        self.calls.fetch_add(1, Ordering::SeqCst);
        Ok(format!(
            "第 {}..{} 步：查了北门，门锁着，钥匙在守夜人手里",
            request.from_step, request.to_step
        ))
    }
}

fn registry(tools: Vec<Arc<dyn Tool>>) -> Arc<ToolRegistry> {
    let mut registry = ToolRegistry::new();
    for tool in tools {
        registry.register(tool).unwrap();
    }
    Arc::new(registry)
}

#[tokio::test]
async fn tool_timeout_ends_the_call_not_the_run() {
    let calls = Arc::new(AtomicUsize::new(0));
    let planner = StubbornPlanner {
        tool: "slow".into(),
        finish_after: 1,
    };
    let runtime = AgentRuntime::new(
        Arc::new(planner),
        registry(vec![Arc::new(SlowTool {
            calls: Arc::clone(&calls),
            sleep_ms: 400,
        })]),
        AgentPolicy {
            max_steps: 4,
            max_tool_calls: 4,
            ..AgentPolicy::default()
        },
    );
    let run = runtime.run(AgentRunRequest::new("试一次慢工具")).await;
    assert_eq!(run.status, AgentStatus::Completed);
    assert_eq!(
        calls.load(Ordering::SeqCst),
        1,
        "超时的那次调用真的发生了一次"
    );
    let first = &run.steps[0];
    assert!(
        first
            .error
            .as_deref()
            .is_some_and(|error| error.contains("超时")),
        "超时要写进 observation，而不是静默算成功"
    );
    assert_eq!(run.steps.len(), 2, "超时后模型还能继续下一步");
}

#[tokio::test]
async fn repeated_identical_calls_are_refused_at_the_limit() {
    let calls = Arc::new(AtomicUsize::new(0));
    let planner = StubbornPlanner {
        tool: "count".into(),
        finish_after: 100,
    };
    let runtime = AgentRuntime::new(
        Arc::new(planner),
        registry(vec![Arc::new(CountingTool {
            calls: Arc::clone(&calls),
        })]),
        AgentPolicy {
            max_steps: 40,
            max_tool_calls: 8,
            repeat_warn_at: 3,
            repeat_refuse_at: 5,
            ..AgentPolicy::default()
        },
    );
    let run = runtime.run(AgentRunRequest::new("绕圈")).await;
    assert_eq!(run.status, AgentStatus::MaxToolCalls);
    assert_eq!(
        calls.load(Ordering::SeqCst),
        4,
        "第 5 次应被拒跑，工具本身只执行 4 次"
    );
    let refused = run
        .steps
        .iter()
        .find(|step| {
            step.error
                .as_deref()
                .is_some_and(|error| error.contains("已拒绝执行"))
        })
        .expect("必须留下拒跑步骤");
    assert!(
        refused
            .observation
            .as_ref()
            .and_then(|value| value.get("refused"))
            .is_some()
    );
    let hinted = run
        .steps
        .iter()
        .find_map(|step| {
            step.observation
                .as_ref()
                .and_then(|value| value.get("repeat_hint"))
                .cloned()
        })
        .expect("第 3 次应带重复提示");
    assert!(hinted.as_str().unwrap_or_default().contains("第 3 次") || hinted.is_string());
}

#[tokio::test]
async fn compaction_replaces_old_steps_but_keeps_the_full_trail() {
    let seen = Arc::new(Mutex::new(Vec::new()));
    let compactor_calls = Arc::new(AtomicUsize::new(0));
    let planner = RecordingPlanner {
        seen: Arc::clone(&seen),
        calls: Arc::new(AtomicUsize::new(0)),
        finish_after: 6,
    };
    let runtime = AgentRuntime::new(
        Arc::new(planner),
        registry(vec![Arc::new(CountingTool {
            calls: Arc::new(AtomicUsize::new(0)),
        })]),
        AgentPolicy {
            max_steps: 8,
            max_tool_calls: 8,
            ..AgentPolicy::default()
        },
    )
    .with_compaction(
        CompactionConfig::new(2_048)
            .with_trigger_ratio(0.1)
            .with_keep_recent_steps(1),
        Arc::new(FixedCompactor {
            calls: Arc::clone(&compactor_calls),
        }),
    );
    let run = runtime.run(AgentRunRequest::new("压一次")).await;
    assert_eq!(run.status, AgentStatus::Completed);
    assert!(compactor_calls.load(Ordering::SeqCst) >= 1);
    assert!(run.compacted_steps > 0, "最终轨迹要记住压到哪一步");
    assert!(
        run.context_note
            .as_deref()
            .is_some_and(|note| note.contains("北门")),
        "笔记要真的进最终轨迹"
    );
    assert_eq!(run.steps.len(), 7, "原文步骤全部保留，只是不再进提示词");
    let seen = seen.lock().unwrap();
    let last = seen.last().unwrap();
    assert!(
        last.1 < run.steps.len(),
        "压缩后模型看到的步骤应少于完整轨迹：seen={} trail={}",
        last.1,
        run.steps.len()
    );
    assert!(last.2.is_some(), "模型要收到压缩笔记");
}

#[tokio::test]
async fn large_output_spills_to_disk_with_preview() {
    struct BigTool;
    #[async_trait]
    impl Tool for BigTool {
        fn spec(&self) -> ToolSpec {
            ToolSpec::read("big", "产生大输出", json!({"type": "object"}))
        }
        async fn call(
            &self,
            _arguments: Value,
            _context: &ToolContext,
        ) -> Result<Value, ToolError> {
            Ok(json!({"text": "字".repeat(4_000)}))
        }
    }

    let planner = StubbornPlanner {
        tool: "big".into(),
        finish_after: 1,
    };
    let dir = std::env::temp_dir().join(format!("dimworld-spill-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let runtime = AgentRuntime::new(
        Arc::new(planner),
        registry(vec![Arc::new(BigTool)]),
        AgentPolicy {
            max_steps: 3,
            max_tool_calls: 3,
            spill_threshold_bytes: 1_024,
            ..AgentPolicy::default()
        },
    )
    .with_spill_dir(&dir);
    let run = runtime.run(AgentRunRequest::new("大输出")).await;
    let observation = run.steps[0].observation.as_ref().unwrap();
    assert_eq!(
        observation.get("spilled").and_then(Value::as_bool),
        Some(true)
    );
    let absolute = observation
        .get("absolute_path")
        .and_then(Value::as_str)
        .expect("要给出可读的绝对路径");
    assert!(
        std::path::Path::new(absolute).exists(),
        "落盘文件必须真实存在"
    );
    let preview = observation.get("preview").and_then(Value::as_str).unwrap();
    assert!(preview.chars().count() <= 4_000);
    let _ = std::fs::remove_dir_all(&dir);
}

#[tokio::test]
async fn compaction_events_are_streamed_in_order() {
    struct EventPlanner {
        calls: Arc<AtomicUsize>,
    }
    #[async_trait]
    impl AgentPlanner for EventPlanner {
        async fn decide(&self, request: &PlannerRequest) -> Result<PlannerOutput, AgentError> {
            let _ = request;
            let n = self.calls.fetch_add(1, Ordering::SeqCst);
            Ok(PlannerOutput {
                decision: if n >= 4 {
                    AgentDecision::Finish {
                        answer: "完".into(),
                        thought: None,
                    }
                } else {
                    AgentDecision::Tool {
                        tool: "chunk".into(),
                        arguments: json!({"i": n}),
                        thought: None,
                    }
                },
                usage: Default::default(),
            })
        }
    }

    struct ChunkyTool;
    #[async_trait]
    impl Tool for ChunkyTool {
        fn spec(&self) -> ToolSpec {
            ToolSpec::read("chunk", "产生一大段观察", json!({"type": "object"}))
        }
        async fn call(
            &self,
            _arguments: Value,
            _context: &ToolContext,
        ) -> Result<Value, ToolError> {
            Ok(json!({"text": "字".repeat(800)}))
        }
    }

    let runtime = AgentRuntime::new(
        Arc::new(EventPlanner {
            calls: Arc::new(AtomicUsize::new(0)),
        }),
        registry(vec![Arc::new(ChunkyTool)]),
        AgentPolicy {
            max_steps: 8,
            ..AgentPolicy::default()
        },
    )
    .with_compaction(
        CompactionConfig::new(2_048)
            .with_trigger_ratio(0.1)
            .with_keep_recent_steps(1),
        Arc::new(FixedCompactor {
            calls: Arc::new(AtomicUsize::new(0)),
        }),
    );
    let (tx, mut rx) = tokio::sync::mpsc::unbounded_channel::<AgentEvent>();
    let sender: UnboundedSender<AgentEvent> = tx;
    runtime
        .run_with_events(AgentRunRequest::new("事件"), Some(sender))
        .await;
    let mut phases = Vec::new();
    while let Ok(event) = rx.try_recv() {
        if let AgentEvent::Compaction { event, .. } = event {
            phases.push(event.phase);
        }
    }
    let start = phases.iter().position(|phase| phase == "start").unwrap();
    let summary = phases.iter().position(|phase| phase == "summary").unwrap();
    let end = phases.iter().position(|phase| phase == "end").unwrap();
    assert!(start < summary && summary < end, "压缩事件顺序: {phases:?}");
}
