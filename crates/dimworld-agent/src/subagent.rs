//! 子代理：一个自包含的 child run，用自己的新 run id 与自己的轨迹，
//! 只拿到调用方给的 prompt，不继承父对话历史。
//!
//! 这是参考内核 `subagent` 的最小内核：有界并发、有界深度、child 轨迹
//! 单独落盘、父侧只读回最后答复。它刻意不把父历史塞给 child，也不默认
//! 给 child 审批通道；写工具在 child 里仍按同一策略执行。

use std::sync::Arc;

use async_trait::async_trait;
use serde_json::{Value, json};
use tokio::sync::Semaphore;

use crate::{
    AgentPlanner, AgentPolicy, AgentRunRequest, AgentRuntime, FileAgentRunStore, Tool, ToolContext,
    ToolError, ToolRegistry, ToolSpec,
};

pub const TOOL_NAME: &str = "subagent";
pub const CODE_DEPTH_EXCEEDED: &str = "depth_exceeded";
pub const DEFAULT_MAX_ACTIVE: usize = 1;
pub const DEFAULT_MAX_DEPTH: usize = 2;

/// child 并发池与深度上限。同一个池被同一棵代理树共享，所以并发上限
/// 统计的是整棵树，而不是每个父代理各自一份。
#[derive(Clone)]
pub struct SubagentPool {
    permits: Arc<Semaphore>,
    max_active: usize,
    max_depth: usize,
}

impl SubagentPool {
    pub fn new(max_active: usize, max_depth: usize) -> Self {
        let max_active = if max_active == 0 {
            DEFAULT_MAX_ACTIVE
        } else {
            max_active
        };
        let max_depth = if max_depth == 0 { 1 } else { max_depth };
        Self {
            permits: Arc::new(Semaphore::new(max_active)),
            max_active,
            max_depth,
        }
    }

    pub fn max_active(&self) -> usize {
        self.max_active
    }

    pub fn max_depth(&self) -> usize {
        self.max_depth
    }

    pub fn available(&self) -> usize {
        self.permits.available_permits()
    }
}

impl Default for SubagentPool {
    fn default() -> Self {
        Self::new(DEFAULT_MAX_ACTIVE, DEFAULT_MAX_DEPTH)
    }
}

/// `subagent` 工具。`base` 是不含 `subagent` 的工具表，用来在每一层
/// 重新装一份深度加一的工具，而不是把父层那份直接递归下去。
pub struct SubagentTool {
    base: Arc<ToolRegistry>,
    planner: Arc<dyn AgentPlanner>,
    policy: AgentPolicy,
    pool: SubagentPool,
    depth: usize,
    store: Option<FileAgentRunStore>,
    system: Option<String>,
}

impl SubagentTool {
    pub fn new(
        base: Arc<ToolRegistry>,
        planner: Arc<dyn AgentPlanner>,
        policy: AgentPolicy,
        pool: SubagentPool,
        depth: usize,
        store: Option<FileAgentRunStore>,
    ) -> Self {
        Self {
            base,
            planner,
            policy,
            pool,
            depth,
            store,
            system: None,
        }
    }

    /// 给 child 用的可覆盖 system；不设时 child 只看到自己的 prompt。
    pub fn with_system(mut self, system: impl Into<String>) -> Self {
        self.system = Some(system.into());
        self
    }

    pub fn depth(&self) -> usize {
        self.depth
    }

    fn child_registry(&self) -> Arc<ToolRegistry> {
        let mut registry = (*self.base).clone();
        if self.depth + 1 <= self.pool.max_depth {
            let child = SubagentTool::new(
                Arc::clone(&self.base),
                Arc::clone(&self.planner),
                self.policy.clone(),
                self.pool.clone(),
                self.depth + 1,
                self.store.clone(),
            );
            // `base` 里没有 subagent，所以这里不会撞重复注册。
            registry.register(Arc::new(child)).ok();
        }
        Arc::new(registry)
    }
}

/// 把 `subagent` 装进一个工具表。父层表和 child 表用的是同一份 `base`
/// 快照；之后新增的工具不会自动出现在已经装好的子代理树里。
pub fn install_subagent(
    registry: &mut ToolRegistry,
    planner: Arc<dyn AgentPlanner>,
    policy: AgentPolicy,
    pool: SubagentPool,
    store: Option<FileAgentRunStore>,
) -> Result<(), crate::AgentError> {
    let base = Arc::new(registry.without(&[TOOL_NAME]));
    registry.register(Arc::new(SubagentTool::new(
        base, planner, policy, pool, 0, store,
    )))
}

#[async_trait]
impl Tool for SubagentTool {
    fn spec(&self) -> ToolSpec {
        ToolSpec::read(
            TOOL_NAME,
            "把一个自包含的子任务交给独立子代理执行；子代理看不到父对话，只返回最后答复和子运行 id。",
            json!({
                "type": "object",
                "properties": {
                    "prompt": {"type": "string", "description": "自包含的子任务描述"},
                    "label": {"type": "string", "description": "可选短标签，只用于结果标识"}
                },
                "required": ["prompt"]
            }),
        )
    }

    async fn call(&self, arguments: Value, context: &ToolContext) -> Result<Value, ToolError> {
        let prompt = arguments
            .get("prompt")
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|prompt| !prompt.is_empty())
            .ok_or_else(|| ToolError::InvalidArguments("subagent 需要非空 prompt".into()))?
            .to_string();
        if self.depth >= self.pool.max_depth {
            return Err(ToolError::InvalidArguments(format!(
                "{CODE_DEPTH_EXCEEDED}: 当前深度 {} 已达到上限 {}",
                self.depth, self.pool.max_depth
            )));
        }
        let label = arguments
            .get("label")
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|label| !label.is_empty())
            .map(str::to_string);

        let permit = self
            .pool
            .permits
            .clone()
            .acquire_owned()
            .await
            .map_err(|_| ToolError::Failed("子代理并发池已关闭".into()))?;
        let run_id = uuid::Uuid::new_v4().to_string();
        let registry = self.child_registry();
        let runtime = AgentRuntime::new(Arc::clone(&self.planner), registry, self.policy.clone());
        let mut request = AgentRunRequest::new(prompt);
        request.run_id = Some(run_id.clone());
        request.system = self.system.clone();
        request.actor_id = context.actor_id.clone();
        request.chat_id = context.chat_id.clone();

        let run = runtime.run(request).await;
        let saved = if let Some(store) = &self.store {
            store.save(&run).map_err(|err| err.to_string()).err()
        } else {
            None
        };
        drop(permit);

        Ok(json!({
            "child_run_id": run.id,
            "parent_run_id": context.run_id,
            "label": label,
            "status": run.status,
            "answer": run.answer,
            "error": run.error,
            "steps": run.steps.len(),
            "tool_calls": run.tool_calls,
            "save_error": saved,
        }))
    }
}

#[cfg(test)]
mod tests {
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
}
