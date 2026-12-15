//! 子代理：一个自包含的 child run，用自己的新 run id 与自己的轨迹，
//! 只拿到调用方给的 prompt，不继承父对话历史。
//!
//! 这是参考内核 `subagent` 的最小内核：有界并发、有界深度、child 轨迹
//! 单独落盘、父侧只读回最后答复。它刻意不把父历史塞给 child，也不默认
//! 给 child 审批通道；写工具在 child 里仍按同一策略执行。

use std::collections::{HashMap, HashSet};
use std::process::Stdio;
use std::sync::Arc;
use std::sync::Mutex;
use std::time::Duration;

use async_trait::async_trait;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::sync::Semaphore;
use tokio::time::timeout;

use crate::{
    AgentPlanner, AgentPolicy, AgentRunRequest, AgentRuntime, FileAgentRunStore, SubagentCatalog,
    Tool, ToolContext, ToolError, ToolRegistry, ToolSpec,
};

pub const TOOL_NAME: &str = "subagent";
pub const STRUCTURED_OUTPUT_TOOL: &str = "structured_output";
pub const CODE_DEPTH_EXCEEDED: &str = "depth_exceeded";
pub const CODE_BAD_OUTPUT: &str = "bad_output";
pub const CODE_TERMINATED: &str = "already_terminated";
pub const DEFAULT_MAX_ACTIVE: usize = 1;
pub const DEFAULT_MAX_DEPTH: usize = 2;
pub const BACKEND_PROTOCOL_VERSION: u32 = 1;
pub const DEFAULT_BACKEND_TIMEOUT: Duration = Duration::from_secs(300);

/// 子代理拿到的东西：自己的工具注册表，加上结构化输出的回填槽位。
type ChildRegistry = (Arc<ToolRegistry>, Option<Arc<Mutex<Option<Value>>>>);

/// 跨进程后端的请求。一行 JSON 进、一行 JSON 出；child 的记忆和工具面
/// 由 worker 自己决定，父进程只负责并发、深度和结果校验。
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct BackendRequest {
    pub v: u32,
    /// `run` 或 `resume`。
    pub op: String,
    pub prompt: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub system: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub model: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub schema: Option<Value>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub label: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub child_id: Option<String>,
}

impl BackendRequest {
    pub fn run(prompt: impl Into<String>) -> Self {
        Self {
            v: BACKEND_PROTOCOL_VERSION,
            op: "run".into(),
            prompt: prompt.into(),
            system: None,
            model: None,
            schema: None,
            label: None,
            child_id: None,
        }
    }

    pub fn resume(child_id: impl Into<String>, prompt: impl Into<String>) -> Self {
        Self {
            op: "resume".into(),
            child_id: Some(child_id.into()),
            ..Self::run(prompt)
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct BackendOutcome {
    pub v: u32,
    pub ok: bool,
    #[serde(default)]
    pub child_id: String,
    #[serde(default)]
    pub answer: String,
    #[serde(default)]
    pub steps: usize,
    #[serde(default)]
    pub tool_calls: usize,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub structured: Option<Value>,
}

/// child 在哪跑。`None` 是进程内；`Some(ProcessBackend)` 把 child 交给
/// 另一个进程。并发池与深度上限仍在这一侧生效。
#[async_trait]
pub trait SubagentBackend: Send + Sync {
    async fn run(&self, request: BackendRequest) -> Result<BackendOutcome, String>;
}

/// 用一行请求 / 一行响应协议起一个独立进程。超时会 kill 子进程并返回
/// 失败，不会让父 agent 永久挂起。
pub struct ProcessBackend {
    program: String,
    args: Vec<String>,
    timeout: Duration,
}

impl ProcessBackend {
    pub fn new(program: impl Into<String>, args: Vec<String>) -> Self {
        Self {
            program: program.into(),
            args,
            timeout: DEFAULT_BACKEND_TIMEOUT,
        }
    }

    pub fn with_timeout(mut self, timeout: Duration) -> Self {
        self.timeout = timeout;
        self
    }
}

#[async_trait]
impl SubagentBackend for ProcessBackend {
    async fn run(&self, request: BackendRequest) -> Result<BackendOutcome, String> {
        let mut child = tokio::process::Command::new(&self.program)
            .args(&self.args)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .kill_on_drop(true)
            .spawn()
            .map_err(|error| format!("启动子代理后端失败: {error}"))?;
        let mut stdin = child
            .stdin
            .take()
            .ok_or_else(|| "子代理后端没有 stdin".to_string())?;
        let line = serde_json::to_string(&request)
            .map_err(|error| format!("序列化后端请求失败: {error}"))?;
        stdin
            .write_all(format!("{line}\n").as_bytes())
            .await
            .map_err(|error| format!("写后端请求失败: {error}"))?;
        let _ = stdin.shutdown().await;
        drop(stdin);

        let mut stdout = child.stdout.take();
        let mut stderr = child.stderr.take();
        let stdout_task = tokio::spawn(async move {
            let mut bytes = Vec::new();
            if let Some(stream) = stdout.as_mut() {
                let _ = stream.read_to_end(&mut bytes).await;
            }
            bytes
        });
        let stderr_task = tokio::spawn(async move {
            let mut bytes = Vec::new();
            if let Some(stream) = stderr.as_mut() {
                let _ = stream.read_to_end(&mut bytes).await;
            }
            bytes
        });

        let status = match timeout(self.timeout, child.wait()).await {
            Ok(Ok(status)) => status,
            Ok(Err(error)) => return Err(format!("等待后端进程失败: {error}")),
            Err(_) => {
                let _ = child.kill().await;
                let _ = child.wait().await;
                return Err(format!("子代理后端超时（{} 秒）", self.timeout.as_secs()));
            }
        };
        let stdout = stdout_task.await.unwrap_or_default();
        let stderr = stderr_task.await.unwrap_or_default();
        let stderr = String::from_utf8_lossy(&stderr);
        if !status.success() {
            return Err(format!(
                "子代理后端退出码 {:?}: {}",
                status.code(),
                stderr.trim()
            ));
        }
        let text = String::from_utf8_lossy(&stdout);
        let line = text
            .lines()
            .rev()
            .find(|line| !line.trim().is_empty())
            .ok_or_else(|| format!("子代理后端没有返回 JSON: {}", stderr.trim()))?;
        let outcome: BackendOutcome =
            serde_json::from_str(line).map_err(|error| format!("解析后端响应失败: {error}"))?;
        if outcome.v != BACKEND_PROTOCOL_VERSION {
            return Err(format!(
                "后端协议版本 {} 不受支持，期望 {BACKEND_PROTOCOL_VERSION}",
                outcome.v
            ));
        }
        Ok(outcome)
    }
}

/// child 并发池与深度上限。同一个池被同一棵代理树共享，所以并发上限
/// 统计的是整棵树，而不是每个父代理各自一份。
#[derive(Clone)]
pub struct SubagentPool {
    permits: Arc<Semaphore>,
    max_active: usize,
    max_depth: usize,
    names: Arc<Mutex<HashMap<String, usize>>>,
    /// 正在跑的 child run id。同一个 child 同一时间只允许一个执行者，
    /// 否则两个恢复请求会把同一份轨迹各写一遍。
    active: Arc<Mutex<HashSet<String>>>,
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
            names: Arc::new(Mutex::new(HashMap::new())),
            active: Arc::new(Mutex::new(HashSet::new())),
        }
    }

    /// 抢占一个 child 的执行权。已经有执行者时返回 false，不排队：
    /// 同一份轨迹的并发写入不是“慢”，而是错。
    fn claim(&self, child_id: &str) -> bool {
        let mut active = self
            .active
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        active.insert(child_id.to_string())
    }

    fn release(&self, child_id: &str) {
        let mut active = self
            .active
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        active.remove(child_id);
    }

    pub fn active_count(&self) -> usize {
        self.active
            .lock()
            .map(|active| active.len())
            .unwrap_or_default()
    }

    /// 给同一个父 run 分配稳定的 sibling 名 `agent-1`、`agent-2`……
    /// 名字只在这个进程内可见；跨重启的持久目录还没有做。
    pub fn next_name(&self, parent_id: &str) -> String {
        let mut names = self
            .names
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        let next = names.entry(parent_id.to_string()).or_insert(0);
        *next += 1;
        format!("agent-{next}")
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
    backend: Option<Arc<dyn SubagentBackend>>,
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
            backend: None,
        }
    }

    /// child 交给另一个进程跑。嵌套 child 不再继承这个后端，避免自我递归。
    pub fn with_backend(mut self, backend: Arc<dyn SubagentBackend>) -> Self {
        self.backend = Some(backend);
        self
    }

    /// 给 child 用的可覆盖 system；不设时 child 只看到自己的 prompt。
    pub fn with_system(mut self, system: impl Into<String>) -> Self {
        self.system = Some(system.into());
        self
    }

    pub fn depth(&self) -> usize {
        self.depth
    }

    /// 先从父日志的 sibling 目录取名字；没有存储或日志读不出来时退回
    /// 进程内计数器。resume 复用那个 child 已有的名字，不重复发号。
    fn next_name(&self, parent_id: &str, resume: Option<&str>) -> String {
        if let Some(store) = &self.store
            && let Ok(journal) = store.journal_for(parent_id)
            && let Ok(catalog) = journal.subagent_catalog()
        {
            if let Some(child_id) = resume
                && let Some(entry) = catalog.iter().find(|entry| entry.child_run_id == child_id)
            {
                return entry.name.clone();
            }
            for index in 1..=10_000 {
                let name = format!("agent-{index}");
                if !catalog.iter().any(|entry| entry.name == name) {
                    return name;
                }
            }
        }
        self.pool.next_name(parent_id)
    }

    fn record_catalog(
        &self,
        parent_id: &str,
        name: &str,
        child_id: &str,
        session_id: &str,
        label: Option<&str>,
    ) -> Option<String> {
        let store = self.store.as_ref()?;
        let journal = store.journal_for(parent_id).ok()?;
        if journal
            .subagent_catalog()
            .ok()
            .is_some_and(|catalog| catalog.iter().any(|entry| entry.child_run_id == child_id))
        {
            return None;
        }
        journal
            .append_subagent(
                parent_id,
                SubagentCatalog {
                    name: name.to_string(),
                    child_run_id: child_id.to_string(),
                    session_id: session_id.to_string(),
                    label: label.map(str::to_string),
                },
            )
            .err()
            .map(|error| error.to_string())
    }

    fn child_registry(&self, structured_schema: Option<Value>) -> ChildRegistry {
        let mut registry = (*self.base).clone();
        let structured = structured_schema.map(|schema| {
            let slot = Arc::new(Mutex::new(None));
            registry
                .register(Arc::new(StructuredOutputTool {
                    schema,
                    slot: Arc::clone(&slot),
                }))
                .ok();
            slot
        });
        if self.depth < self.pool.max_depth {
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
        (Arc::new(registry), structured)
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

/// 和 `install_subagent` 相同，但把新 child 交给外部进程。父进程仍负责
/// 并发池、深度上限和 sibling 命名；嵌套 child 不继承这个后端。
pub fn install_subagent_with_backend(
    registry: &mut ToolRegistry,
    planner: Arc<dyn AgentPlanner>,
    policy: AgentPolicy,
    pool: SubagentPool,
    store: Option<FileAgentRunStore>,
    backend: Arc<dyn SubagentBackend>,
) -> Result<(), crate::AgentError> {
    let base = Arc::new(registry.without(&[TOOL_NAME]));
    registry.register(Arc::new(
        SubagentTool::new(base, planner, policy, pool, 0, store).with_backend(backend),
    ))
}

#[async_trait]
impl Tool for SubagentTool {
    fn spec(&self) -> ToolSpec {
        ToolSpec::read(
            TOOL_NAME,
            "把一个自包含的子任务交给独立子代理执行；子代理看不到父对话，只返回最后答复、子运行 id、会话 id 和可选结构化结果。要读它的过程和中间观察，用 subagent.read 传 child_run_id 或 session_id。传 resume 可冷续跑同一个 child（同一段会话）。",
            json!({
                "type": "object",
                "properties": {
                    "prompt": {"type": "string", "description": "自包含的子任务描述；resume 时是追加的新一轮"},
                    "label": {"type": "string", "description": "可选短标签，只用于结果标识"},
                    "resume": {"type": "string", "description": "可选：已有 child run id，冷续跑同一份轨迹"},
                    "schema": {"type": "object", "description": "可选：child 必须调用 structured_output 交回符合此 schema 的对象"},
                    "allow_tools": {"type": "array", "items": {"type": "string"}, "description": "可选：只给这个 child 的工具白名单；空表示继承父策略"},
                    "deny_tools": {"type": "array", "items": {"type": "string"}, "description": "可选：额外对这个世界隐藏的工具，优先级高于白名单"}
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
        let resume = arguments
            .get("resume")
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|id| !id.is_empty())
            .map(str::to_string);
        let name = self.next_name(&context.run_id, resume.as_deref());
        let allow_tools = string_list(&arguments, "allow_tools");
        let deny_tools = string_list(&arguments, "deny_tools");
        let schema = arguments
            .get("schema")
            .filter(|value| value.is_object())
            .cloned();
        if resume.is_some() && schema.is_some() {
            return Err(ToolError::InvalidArguments(
                "resume 不能重新设置 schema；schema 在创建 child 时已经固定".into(),
            ));
        }

        let permit = self
            .pool
            .permits
            .clone()
            .acquire_owned()
            .await
            .map_err(|_| ToolError::Failed("子代理并发池已关闭".into()))?;
        let run_id = uuid::Uuid::new_v4().to_string();
        let child_id = resume.clone().unwrap_or_else(|| run_id.clone());
        // 同一份 child 轨迹同一时间只允许一个执行者；并发恢复会各写一遍日志。
        if !self.pool.claim(&child_id) {
            return Err(ToolError::Failed(format!(
                "child_busy: {child_id} 正在被执行，等它结束后再 resume"
            )));
        }
        let _active = ActiveChild {
            pool: self.pool.clone(),
            child_id: child_id.clone(),
        };

        if let Some(backend) = self.backend.clone() {
            let mut request = if resume.is_some() {
                BackendRequest::resume(child_id.clone(), prompt)
            } else {
                BackendRequest::run(prompt)
            };
            request.system = self.system.clone();
            request.schema = schema.clone();
            request.label = label.clone();
            request.child_id = Some(child_id.clone());
            let outcome = backend
                .run(request)
                .await
                .map_err(|error| ToolError::Failed(format!("跨进程子代理失败: {error}")))?;
            drop(permit);
            if schema.is_some() && outcome.ok && outcome.structured.is_none() {
                return Err(ToolError::Failed(format!(
                    "{CODE_BAD_OUTPUT}: 跨进程 child {child_id} 没有交回 structured_output"
                )));
            }
            let actual_child = if outcome.child_id.is_empty() {
                child_id
            } else {
                outcome.child_id.clone()
            };
            // 跨进程 child 不落父进程轨迹，会话就用 child 自己的 id：
            // 同一个 child 反复 resume 就是同一段对话。
            let session_id = actual_child.clone();
            let catalog_error = self.record_catalog(
                &context.run_id,
                &name,
                &actual_child,
                &session_id,
                label.as_deref(),
            );
            return Ok(json!({
                "child_run_id": actual_child,
                "session_id": session_id,
                "parent_run_id": context.run_id,
                "name": name,
                "label": label,
                "resumed": resume.is_some(),
                "status": if outcome.ok { "completed" } else { "failed" },
                "answer": outcome.answer,
                "structured": outcome.structured,
                "error": outcome.error,
                "steps": outcome.steps,
                "tool_calls": outcome.tool_calls,
                "backend": "process",
                "catalog_error": catalog_error,
            }));
        }

        let (registry, structured_slot) = self.child_registry(schema.clone());
        // 每个 child 一份策略：可以只给这个世界里该知道的工具，隐藏别处的工具。
        // 这是“角色不全知”在工具面上的落点，不是可选的装饰。
        let mut child_policy = self.policy.clone();
        if !allow_tools.is_empty() {
            child_policy.allowed_tools = allow_tools.clone();
        }
        child_policy.denied_tools.extend(deny_tools.iter().cloned());
        let runtime = AgentRuntime::new(Arc::clone(&self.planner), registry, child_policy);
        let mut request = AgentRunRequest::new(prompt);
        request.run_id = Some(run_id.clone());
        request.system = self.system.clone();
        request.actor_id = context.actor_id.clone();
        request.chat_id = context.chat_id.clone();

        let run = if let Some(child_id) = resume.as_deref() {
            let store = self
                .store
                .as_ref()
                .ok_or_else(|| ToolError::Failed("没有运行存储，不能冷续跑子代理".into()))?;
            let prior = store
                .get(child_id)
                .map_err(|err| ToolError::Failed(format!("读取子代理轨迹失败: {err}")))?
                .ok_or_else(|| ToolError::NotFound(child_id.to_string()))?;
            runtime
                .continue_run(request, prior)
                .await
                .map_err(|err| ToolError::Failed(format!("冷续跑子代理失败: {err}")))?
        } else {
            runtime.run(request).await
        };
        let saved = if let Some(store) = &self.store {
            store.save(&run).map_err(|err| err.to_string()).err()
        } else {
            None
        };
        drop(permit);
        let session_id = run.session().to_string();
        let catalog_error = self.record_catalog(
            &context.run_id,
            &name,
            &run.id,
            &session_id,
            label.as_deref(),
        );

        let structured = structured_slot.and_then(|slot| {
            slot.lock()
                .unwrap_or_else(|poisoned| poisoned.into_inner())
                .clone()
        });
        if schema.is_some() && structured.is_none() {
            return Err(ToolError::Failed(format!(
                "{CODE_BAD_OUTPUT}: child {} 结束时没有调用 structured_output",
                run.id
            )));
        }

        Ok(json!({
            "child_run_id": run.id,
            "session_id": session_id,
            "parent_run_id": context.run_id,
            "name": name,
            "label": label,
            "resumed": resume.is_some(),
            "status": run.status,
            "answer": run.answer,
            "structured": structured,
            "error": run.error,
            "steps": run.steps.len(),
            "tool_calls": run.tool_calls,
            "usage": run.usage,
            "child_usage": run.child_usage,
            "allow_tools": allow_tools,
            "deny_tools": deny_tools,
            "save_error": saved,
            "catalog_error": catalog_error,
        }))
    }
}

/// child 执行权的释放守卫。`call` 里任何提前返回都会走到 Drop，
/// 不会把 child 永久锁死。
struct ActiveChild {
    pool: SubagentPool,
    child_id: String,
}

impl Drop for ActiveChild {
    fn drop(&mut self) {
        self.pool.release(&self.child_id);
    }
}

/// 从工具参数里取一组非空字符串。非数组或全是空白时返回空列表。
fn string_list(arguments: &Value, key: &str) -> Vec<String> {
    arguments
        .get(key)
        .and_then(Value::as_array)
        .map(|items| {
            items
                .iter()
                .filter_map(Value::as_str)
                .map(str::trim)
                .filter(|item| !item.is_empty())
                .map(str::to_string)
                .collect()
        })
        .unwrap_or_default()
}

/// child 的结构化终结工具。模型必须主动调用它交回对象；调用后再调
/// 同一个工具会得到 `already_terminated`，不会悄悄覆盖第一次结果。
struct StructuredOutputTool {
    schema: Value,
    slot: Arc<Mutex<Option<Value>>>,
}

#[async_trait]
impl Tool for StructuredOutputTool {
    fn spec(&self) -> ToolSpec {
        ToolSpec::read(
            STRUCTURED_OUTPUT_TOOL,
            "交回本次子任务的最终结构化结果；调用即视为完成，之后不能再改。",
            self.schema.clone(),
        )
    }

    async fn call(&self, arguments: Value, _context: &ToolContext) -> Result<Value, ToolError> {
        let mut slot = self
            .slot
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        if slot.is_some() {
            return Err(ToolError::Failed(format!(
                "{CODE_TERMINATED}: structured_output 已经交回过结果"
            )));
        }
        validate_schema(&self.schema, &arguments)?;
        *slot = Some(arguments.clone());
        Ok(json!({"ok": true, "value": arguments}))
    }
}

fn validate_schema(schema: &Value, value: &Value) -> Result<(), ToolError> {
    if let Some(kind) = schema.get("type").and_then(Value::as_str) {
        let matches = match kind {
            "object" => value.is_object(),
            "array" => value.is_array(),
            "string" => value.is_string(),
            "number" => value.is_number(),
            "integer" => value.as_i64().is_some() || value.as_u64().is_some(),
            "boolean" => value.is_boolean(),
            "null" => value.is_null(),
            _ => true,
        };
        if !matches {
            return Err(ToolError::InvalidArguments(format!(
                "structured_output 类型应为 {kind}"
            )));
        }
    }
    if let Some(object) = value.as_object() {
        if let Some(required) = schema.get("required").and_then(Value::as_array) {
            for name in required.iter().filter_map(Value::as_str) {
                if !object.contains_key(name) {
                    return Err(ToolError::InvalidArguments(format!(
                        "structured_output 缺少必填字段 {name}"
                    )));
                }
            }
        }
        if let Some(properties) = schema.get("properties").and_then(Value::as_object) {
            for (name, child_schema) in properties {
                if let Some(child) = object.get(name) {
                    validate_schema(child_schema, child)?;
                }
            }
        }
    }
    if let Some(items) = schema.get("items")
        && let Some(array) = value.as_array()
    {
        for item in array {
            validate_schema(items, item)?;
        }
    }
    Ok(())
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
}
