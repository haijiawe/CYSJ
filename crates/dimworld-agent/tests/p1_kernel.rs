//! P1 内核能力：并行只读批次、动态工具发现、待办与计划先行。
//! 三条都走真实运行循环，不用单独 helper 绕过。

use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use async_trait::async_trait;
use dimworld_agent::{
    AgentDecision, AgentError, AgentPlanner, AgentPolicy, AgentRunRequest, AgentRuntime,
    AgentStatus, PlannerOutput, PlannerRequest, Tool, ToolCall, ToolContext, ToolError,
    ToolRegistry, ToolSpec,
};
use serde_json::{Value, json};

fn registry(tools: Vec<Arc<dyn Tool>>) -> Arc<ToolRegistry> {
    let mut registry = ToolRegistry::new();
    for tool in tools {
        registry.register(tool).unwrap();
    }
    Arc::new(registry)
}

struct SleepRead {
    active: Arc<AtomicUsize>,
    peak: Arc<AtomicUsize>,
}

#[async_trait]
impl Tool for SleepRead {
    fn spec(&self) -> ToolSpec {
        ToolSpec::read(
            "probe.read",
            "睡一小会儿再返回，用来观察并发",
            json!({"type": "object"}),
        )
    }

    async fn call(&self, arguments: Value, _context: &ToolContext) -> Result<Value, ToolError> {
        let now = self.active.fetch_add(1, Ordering::SeqCst) + 1;
        self.peak.fetch_max(now, Ordering::SeqCst);
        tokio::time::sleep(Duration::from_millis(250)).await;
        self.active.fetch_sub(1, Ordering::SeqCst);
        Ok(json!({"slept": true, "arg": arguments}))
    }
}

struct WriteProbe {
    calls: Arc<AtomicUsize>,
}

#[async_trait]
impl Tool for WriteProbe {
    fn spec(&self) -> ToolSpec {
        ToolSpec::write(
            "probe.write",
            "写工具，不该出现在并行批次里",
            json!({"type": "object"}),
        )
    }

    async fn call(&self, _arguments: Value, _context: &ToolContext) -> Result<Value, ToolError> {
        self.calls.fetch_add(1, Ordering::SeqCst);
        Ok(json!({"written": true}))
    }
}

struct BatchPlanner {
    calls: Arc<AtomicUsize>,
}

#[async_trait]
impl AgentPlanner for BatchPlanner {
    async fn decide(&self, request: &PlannerRequest) -> Result<PlannerOutput, AgentError> {
        let n = self.calls.fetch_add(1, Ordering::SeqCst);
        let decision = if n == 0 {
            AgentDecision::ToolBatch {
                calls: vec![
                    ToolCall {
                        name: "probe.read".into(),
                        arguments: json!({"i": 1}),
                    },
                    ToolCall {
                        name: "probe.read".into(),
                        arguments: json!({"i": 2}),
                    },
                    ToolCall {
                        name: "probe.write".into(),
                        arguments: json!({}),
                    },
                ],
                thought: Some("三件事互不依赖".into()),
            }
        } else {
            AgentDecision::Finish {
                answer: "读完".into(),
                thought: None,
            }
        };
        let _ = request;
        Ok(PlannerOutput {
            decision,
            usage: Default::default(),
        })
    }
}

#[tokio::test]
async fn batch_runs_reads_in_parallel_and_barriers_writes() {
    let active = Arc::new(AtomicUsize::new(0));
    let peak = Arc::new(AtomicUsize::new(0));
    let writes = Arc::new(AtomicUsize::new(0));
    let runtime = AgentRuntime::new(
        Arc::new(BatchPlanner {
            calls: Arc::new(AtomicUsize::new(0)),
        }),
        registry(vec![
            Arc::new(SleepRead {
                active: Arc::clone(&active),
                peak: Arc::clone(&peak),
            }),
            Arc::new(WriteProbe {
                calls: Arc::clone(&writes),
            }),
        ]),
        AgentPolicy {
            max_steps: 4,
            max_tool_calls: 6,
            allow_write: true,
            ..AgentPolicy::default()
        },
    );
    let run = runtime.run(AgentRunRequest::new("并行读两个")).await;
    assert_eq!(run.status, AgentStatus::Completed);
    assert_eq!(run.steps.len(), 2);
    let observation = run.steps[0].observation.as_ref().unwrap();
    let results = observation.get("results").unwrap().as_array().unwrap();
    assert_eq!(results.len(), 3, "结果按调用顺序一一对应");
    assert_eq!(results[0]["ok"], true);
    assert_eq!(results[1]["ok"], true);
    assert_eq!(results[2]["ok"], false, "写操作要被写屏障挡下");
    assert!(
        results[2]["error"]
            .as_str()
            .unwrap_or_default()
            .contains("写屏障"),
        "拒绝原因要说清楚是写屏障：{}",
        results[2]
    );
    assert_eq!(writes.load(Ordering::SeqCst), 0, "写工具根本没被执行");
    assert!(
        peak.load(Ordering::SeqCst) >= 2,
        "两个读必须真的并发，峰值并发={}",
        peak.load(Ordering::SeqCst)
    );
    assert!(
        run.steps[0].duration_ms < 460,
        "并发应快于串行（两次 250ms）：实际 {}ms",
        run.steps[0].duration_ms
    );
}

struct LibraryTool;

#[async_trait]
impl Tool for LibraryTool {
    fn spec(&self) -> ToolSpec {
        ToolSpec::read(
            "library.lookup",
            "查馆藏目录，按书名或编号找藏书位置",
            json!({"type": "object"}),
        )
    }

    async fn call(&self, arguments: Value, _context: &ToolContext) -> Result<Value, ToolError> {
        Ok(json!({"shelf": "丙三", "query": arguments}))
    }
}

struct SearchPlanner {
    calls: Arc<AtomicUsize>,
    seen: Arc<Mutex<Vec<Vec<String>>>>,
}

#[async_trait]
impl AgentPlanner for SearchPlanner {
    async fn decide(&self, request: &PlannerRequest) -> Result<PlannerOutput, AgentError> {
        self.seen
            .lock()
            .unwrap()
            .push(request.tools.iter().map(|tool| tool.name.clone()).collect());
        let n = self.calls.fetch_add(1, Ordering::SeqCst);
        let decision = match n {
            0 => AgentDecision::Tool {
                tool: "tool.search".into(),
                arguments: json!({"query": "馆藏"}),
                thought: None,
            },
            1 => AgentDecision::Tool {
                tool: "library.lookup".into(),
                arguments: json!({"title": "北门志"}),
                thought: None,
            },
            _ => AgentDecision::Finish {
                answer: "找到了".into(),
                thought: None,
            },
        };
        Ok(PlannerOutput {
            decision,
            usage: Default::default(),
        })
    }
}

#[tokio::test]
async fn tool_search_unlocks_a_hidden_tool() {
    let seen = Arc::new(Mutex::new(Vec::new()));
    let runtime = AgentRuntime::new(
        Arc::new(SearchPlanner {
            calls: Arc::new(AtomicUsize::new(0)),
            seen: Arc::clone(&seen),
        }),
        registry(vec![Arc::new(LibraryTool)]),
        AgentPolicy {
            max_steps: 5,
            max_tool_calls: 5,
            dynamic_tools: true,
            ..AgentPolicy::default()
        },
    );
    let run = runtime.run(AgentRunRequest::new("找一本书")).await;
    assert_eq!(run.status, AgentStatus::Completed);
    let seen = seen.lock().unwrap();
    assert!(
        !seen[0].iter().any(|name| name == "library.lookup"),
        "动态模式下未发现的工具不该出现在提示词里：{:?}",
        seen[0]
    );
    assert!(
        seen[0].iter().any(|name| name == "tool.search"),
        "必须给模型 tool.search"
    );
    assert!(
        seen[1].iter().any(|name| name == "library.lookup"),
        "搜到之后要进可见清单：{:?}",
        seen[1]
    );
    let search_step = &run.steps[0];
    let matches = search_step.observation.as_ref().unwrap()["matches"]
        .as_array()
        .unwrap();
    assert_eq!(matches[0]["name"], "library.lookup");
    assert_eq!(run.steps[1].error, None, "搜到之后应当真的能调");
}

struct PlanFirstPlanner {
    calls: Arc<AtomicUsize>,
    todos_seen: Arc<Mutex<Vec<Option<String>>>>,
}

#[async_trait]
impl AgentPlanner for PlanFirstPlanner {
    async fn decide(&self, request: &PlannerRequest) -> Result<PlannerOutput, AgentError> {
        self.todos_seen.lock().unwrap().push(request.todos.clone());
        let n = self.calls.fetch_add(1, Ordering::SeqCst);
        let decision = match n {
            0 => AgentDecision::Tool {
                tool: "notes.write".into(),
                arguments: json!({"text": "改一版"}),
                thought: None,
            },
            1 => AgentDecision::Tool {
                tool: "todo.write".into(),
                arguments: json!({"items": ["先看旧稿", "再改结尾", "最后跑测试"]}),
                thought: None,
            },
            2 => AgentDecision::Tool {
                tool: "notes.write".into(),
                arguments: json!({"text": "改一版"}),
                thought: None,
            },
            _ => AgentDecision::Finish {
                answer: "计划写完了".into(),
                thought: None,
            },
        };
        Ok(PlannerOutput {
            decision,
            usage: Default::default(),
        })
    }
}

struct NotesTool;

#[async_trait]
impl Tool for NotesTool {
    fn spec(&self) -> ToolSpec {
        ToolSpec::write("notes.write", "写一段笔记", json!({"type": "object"}))
    }

    async fn call(&self, _arguments: Value, _context: &ToolContext) -> Result<Value, ToolError> {
        Ok(json!({"ok": true}))
    }
}

#[tokio::test]
async fn plan_first_forces_a_todo_before_the_first_write() {
    let todos_seen = Arc::new(Mutex::new(Vec::new()));
    let runtime = AgentRuntime::new(
        Arc::new(PlanFirstPlanner {
            calls: Arc::new(AtomicUsize::new(0)),
            todos_seen: Arc::clone(&todos_seen),
        }),
        registry(vec![Arc::new(NotesTool)]),
        AgentPolicy {
            max_steps: 6,
            max_tool_calls: 6,
            allow_write: true,
            plan_first: true,
            ..AgentPolicy::default()
        },
    );
    let run = runtime.run(AgentRunRequest::new("改笔记")).await;
    let first_error = run.steps[0].error.clone().unwrap_or_default();
    assert!(
        first_error.contains("计划先行"),
        "第一次写应先被计划挡住：{first_error}"
    );
    let todo_step = run
        .steps
        .iter()
        .find(|step| step.action_matches("todo.write"))
        .expect("必须留下 todo.write 步骤");
    assert_eq!(
        todo_step.observation.as_ref().unwrap()["count"],
        3,
        "待办条数要如实回显"
    );
    let todos_seen = todos_seen.lock().unwrap();
    assert!(todos_seen[0].is_none(), "一开始没有待办");
    assert!(
        todos_seen[2]
            .as_deref()
            .is_some_and(|todos| todos.contains("再改结尾")),
        "写完待办后，下一步提示词里要带上它：{:?}",
        todos_seen[2]
    );
}

trait ActionMatches {
    fn action_matches(&self, tool: &str) -> bool;
}

impl ActionMatches for dimworld_agent::AgentStep {
    fn action_matches(&self, tool: &str) -> bool {
        matches!(&self.action, dimworld_agent::AgentAction::Tool { name, .. } if name == tool)
    }
}
