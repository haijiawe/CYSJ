    use super::*;
    use std::sync::atomic::{AtomicUsize, Ordering};
    use std::time::Duration;

    use async_trait::async_trait;
    use serde_json::Value;

    use crate::{
        AgentDecision, AgentError, AgentUsage, PlannerOutput, PlannerRequest, Tool, ToolContext,
        ToolRegistry, ToolSpec,
    };

    struct DelayedPlanner {
        active: Arc<AtomicUsize>,
        peak: Arc<AtomicUsize>,
        delay_ms: u64,
    }

    #[async_trait]
    impl AgentPlanner for DelayedPlanner {
        async fn decide(&self, _request: &PlannerRequest) -> Result<PlannerOutput, AgentError> {
            let now = self.active.fetch_add(1, Ordering::SeqCst) + 1;
            self.peak.fetch_max(now, Ordering::SeqCst);
            tokio::time::sleep(Duration::from_millis(self.delay_ms)).await;
            self.active.fetch_sub(1, Ordering::SeqCst);
            Ok(PlannerOutput {
                decision: AgentDecision::Finish {
                    answer: "子代理完成".into(),
                    thought: None,
                },
                usage: AgentUsage::default(),
            })
        }
    }

    struct StructuredPlanner {
        calls: AtomicUsize,
    }

    #[async_trait]
    impl AgentPlanner for StructuredPlanner {
        async fn decide(&self, _request: &PlannerRequest) -> Result<PlannerOutput, AgentError> {
            let call = self.calls.fetch_add(1, Ordering::SeqCst);
            let decision = if call == 0 {
                AgentDecision::Tool {
                    tool: STRUCTURED_OUTPUT_TOOL.into(),
                    arguments: json!({"city": "宿州", "ok": true}),
                    thought: None,
                }
            } else {
                AgentDecision::Finish {
                    answer: "已交回结构化结果".into(),
                    thought: None,
                }
            };
            Ok(PlannerOutput {
                decision,
                usage: AgentUsage::default(),
            })
        }
    }

    struct EchoTool;

    #[async_trait]
    impl Tool for EchoTool {
        fn spec(&self) -> ToolSpec {
            ToolSpec::read(
                "echo",
                "原样返回 text。",
                json!({"type": "object", "properties": {"text": {"type": "string"}}}),
            )
        }

        async fn call(&self, arguments: Value, _context: &ToolContext) -> Result<Value, ToolError> {
            Ok(json!({"text": arguments.get("text").cloned().unwrap_or(Value::Null)}))
        }
    }

    fn policy() -> AgentPolicy {
        AgentPolicy {
            max_steps: 3,
            max_tool_calls: 2,
            max_parse_errors: 1,
            allow_write: false,
            allowed_tools: Vec::new(),
            denied_tools: Vec::new(),
            sandbox: crate::SandboxPolicy::default(),
            timeout_ms: 5_000,
            auto_repair: false,
            max_repair_attempts: 1,
            tool_profile: crate::AgentToolProfile::All,
            tool_timeout_ms: 5_000,
            repeat_warn_at: 3,
            repeat_refuse_at: 12,
            spill_threshold_bytes: 32 * 1024,
            dynamic_tools: false,
            plan_first: false,
        }
    }

    #[tokio::test]
    async fn child_gets_its_own_run_id_and_answer() {
        let mut registry = ToolRegistry::new();
        registry.register(Arc::new(EchoTool)).unwrap();
        let planner = Arc::new(DelayedPlanner {
            active: Arc::new(AtomicUsize::new(0)),
            peak: Arc::new(AtomicUsize::new(0)),
            delay_ms: 10,
        });
        let tool = SubagentTool::new(
            Arc::new(registry),
            planner,
            policy(),
            SubagentPool::new(1, 2),
            0,
            None,
        );
        let context = ToolContext {
            run_id: "parent".into(),
            step: 0,
            actor_id: None,
            chat_id: None,
        };
        let output = tool
            .call(json!({"prompt": "做一件小事"}), &context)
            .await
            .unwrap();
        assert!(output["child_run_id"].as_str().unwrap() != "parent");
        assert_eq!(output["status"], "completed");
        assert_eq!(output["answer"], "子代理完成");
        assert_eq!(output["parent_run_id"], "parent");
    }

    #[tokio::test]
    async fn depth_limit_is_reported_before_creating_a_child() {
        let mut registry = ToolRegistry::new();
        registry.register(Arc::new(EchoTool)).unwrap();
        let planner = Arc::new(DelayedPlanner {
            active: Arc::new(AtomicUsize::new(0)),
            peak: Arc::new(AtomicUsize::new(0)),
            delay_ms: 0,
        });
        let tool = SubagentTool::new(
            Arc::new(registry),
            planner,
            policy(),
            SubagentPool::new(1, 2),
            2,
            None,
        );
        let context = ToolContext {
            run_id: "parent".into(),
            step: 0,
            actor_id: None,
            chat_id: None,
        };
        let error = tool
            .call(json!({"prompt": "再开一层"}), &context)
            .await
            .unwrap_err();
        assert!(error.to_string().contains(CODE_DEPTH_EXCEEDED));
    }

    #[tokio::test]
    async fn pool_bounds_real_concurrency() {
        let mut registry = ToolRegistry::new();
        registry.register(Arc::new(EchoTool)).unwrap();
        let active = Arc::new(AtomicUsize::new(0));
        let peak = Arc::new(AtomicUsize::new(0));
        let planner = Arc::new(DelayedPlanner {
            active: Arc::clone(&active),
            peak: Arc::clone(&peak),
            delay_ms: 40,
        });
        let pool = SubagentPool::new(1, 2);
        let tool = Arc::new(SubagentTool::new(
            Arc::new(registry),
            planner,
            policy(),
            pool,
            0,
            None,
        ));
        let context = Arc::new(ToolContext {
            run_id: "parent".into(),
            step: 0,
            actor_id: None,
            chat_id: None,
        });
        let mut handles = Vec::new();
        for _ in 0..2 {
            let tool = Arc::clone(&tool);
            let context = Arc::clone(&context);
            handles.push(tokio::spawn(async move {
                tool.call(json!({"prompt": "并发子任务"}), &context)
                    .await
                    .unwrap()
            }));
        }
        for handle in handles {
            handle.await.unwrap();
        }
        assert_eq!(peak.load(Ordering::SeqCst), 1);
    }

    #[tokio::test]
    async fn resume_continues_the_same_child_run() {
        let root = std::env::temp_dir().join(format!("dimworld-subagent-{}", uuid::Uuid::new_v4()));
        let store = FileAgentRunStore::new(&root);
        let mut registry = ToolRegistry::new();
        registry.register(Arc::new(EchoTool)).unwrap();
        let planner = Arc::new(DelayedPlanner {
            active: Arc::new(AtomicUsize::new(0)),
            peak: Arc::new(AtomicUsize::new(0)),
            delay_ms: 0,
        });
        let tool = SubagentTool::new(
            Arc::new(registry),
            planner,
            policy(),
            SubagentPool::new(1, 2),
            0,
            Some(store.clone()),
        );
        let context = ToolContext {
            run_id: "parent".into(),
            step: 0,
            actor_id: None,
            chat_id: None,
        };
        let first = tool
            .call(json!({"prompt": "第一轮"}), &context)
            .await
            .unwrap();
        let child_id = first["child_run_id"].as_str().unwrap().to_string();
        let second = tool
            .call(json!({"prompt": "第二轮", "resume": child_id}), &context)
            .await
            .unwrap();
        assert_eq!(second["child_run_id"], child_id);
        assert_eq!(second["resumed"], true);
        assert_eq!(second["steps"], 2);
        assert_eq!(second["name"], "agent-1");
        let catalog = store
            .journal_for("parent")
            .unwrap()
            .subagent_catalog()
            .unwrap();
        assert_eq!(catalog.len(), 1);
        assert_eq!(catalog[0].name, "agent-1");
        assert_eq!(catalog[0].child_run_id, child_id);
        let stored = store.get(&child_id).unwrap().unwrap();
        assert_eq!(stored.steps.len(), 2);

        // 换一个进程内句柄，仍然从父日志里已有的 agent-1 之后发号。
        let fresh = SubagentTool::new(
            Arc::new(ToolRegistry::new()),
            Arc::new(DelayedPlanner {
                active: Arc::new(AtomicUsize::new(0)),
                peak: Arc::new(AtomicUsize::new(0)),
                delay_ms: 0,
            }),
            policy(),
            SubagentPool::new(1, 2),
            0,
            Some(store.clone()),
        );
        let third = fresh
            .call(json!({"prompt": "另一个 sibling"}), &context)
            .await
            .unwrap();
        assert_eq!(third["name"], "agent-2");
        let catalog = store
            .journal_for("parent")
            .unwrap()
            .subagent_catalog()
            .unwrap();
        assert_eq!(catalog.len(), 2);
        let _ = std::fs::remove_dir_all(&root);
    }

    #[tokio::test]
    async fn structured_output_requires_a_valid_object() {
        let mut registry = ToolRegistry::new();
        registry.register(Arc::new(EchoTool)).unwrap();
        let planner = Arc::new(StructuredPlanner {
            calls: AtomicUsize::new(0),
        });
        let tool = SubagentTool::new(
            Arc::new(registry),
            planner,
            policy(),
            SubagentPool::new(1, 2),
            0,
            None,
        );
        let context = ToolContext {
            run_id: "parent".into(),
            step: 0,
            actor_id: None,
            chat_id: None,
        };
        let output = tool
            .call(
                json!({
                    "prompt": "交回城市和状态",
                    "schema": {
                        "type": "object",
                        "properties": {
                            "city": {"type": "string"},
                            "ok": {"type": "boolean"}
                        },
                        "required": ["city", "ok"]
                    }
                }),
                &context,
            )
            .await
            .unwrap();
        assert_eq!(output["structured"]["city"], "宿州");
        assert_eq!(output["structured"]["ok"], true);
    }
