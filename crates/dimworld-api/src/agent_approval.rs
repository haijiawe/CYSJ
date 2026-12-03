//! 进程内 Agent 审批信箱。
//!
//! 运行层只认识 `ApprovalGate` trait；这一层把审批请求变成浏览器可见的
//! `approval_required` 事件，并等待同一个进程里的 HTTP 决定。审批不落盘：
//! 进程重启后遗留的 `running` 轨迹应走恢复，而不是复活一个无人应答的等待。

use std::collections::HashMap;
use std::sync::Mutex;

use serde::{Deserialize, Serialize};
use serde_json::Value;
use tokio::sync::{broadcast, oneshot};

/// 一条等待浏览器决定的写工具审批。
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PendingAgentApproval {
    pub approval_id: String,
    pub run_id: String,
    pub tool: String,
    pub arguments: Value,
    pub step: usize,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub actor_id: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub chat_id: Option<String>,
    pub requested_at_ms: u64,
}

#[derive(Debug)]
struct PendingEntry {
    request: PendingAgentApproval,
    responder: Option<oneshot::Sender<bool>>,
}

/// 进程内审批中心。`request` 挂起等待，HTTP 层用 `decide` 唤醒。
#[derive(Debug)]
pub struct AgentApprovalHub {
    pending: Mutex<HashMap<String, PendingEntry>>,
    events: broadcast::Sender<PendingAgentApproval>,
}

impl Default for AgentApprovalHub {
    fn default() -> Self {
        Self::new()
    }
}

impl AgentApprovalHub {
    pub fn new() -> Self {
        let (events, _) = broadcast::channel(128);
        Self {
            pending: Mutex::new(HashMap::new()),
            events,
        }
    }

    /// 运行流在启动 runner 前订阅，避免错过第一批审批请求。
    pub(crate) fn subscribe(&self) -> broadcast::Receiver<PendingAgentApproval> {
        self.events.subscribe()
    }

    /// 挂起一条审批，直到 `decide` 或 future 被取消。
    ///
    /// 取消/超时会让 runtime 丢弃这个 future；`PendingApprovalGuard` 在 drop
    /// 时清掉映射，避免 responder 和请求参数永久留在进程里。
    pub(crate) async fn request(&self, request: PendingAgentApproval) -> Result<bool, String> {
        let approval_id = request.approval_id.clone();
        let (responder, receiver) = oneshot::channel();
        {
            let mut pending = self
                .pending
                .lock()
                .map_err(|_| "审批信箱锁不可用".to_string())?;
            if pending.contains_key(&approval_id) {
                return Err("审批 id 重复".into());
            }
            pending.insert(
                approval_id.clone(),
                PendingEntry {
                    request: request.clone(),
                    responder: Some(responder),
                },
            );
        }
        // 没有订阅者时 send 会失败；运行流通常在启动 runner 前订阅，
        // 但非流式路径或异常断连仍可能发生。这里不立即失败，让运行层按
        // deadline/取消结束，避免把“没人接收事件”误判成拒绝。
        let _ = self.events.send(request);
        let _guard = PendingApprovalGuard {
            hub: self,
            approval_id,
        };
        receiver.await.map_err(|_| "审批通道已关闭".to_string())
    }

    /// 提交决定。成功返回被唤醒的审批；重复提交、run 不匹配都失败。
    pub(crate) fn decide(
        &self,
        run_id: &str,
        approval_id: &str,
        approve: bool,
    ) -> Result<PendingAgentApproval, DecideApprovalError> {
        let mut pending = self
            .pending
            .lock()
            .map_err(|_| DecideApprovalError::Unavailable)?;
        let Some(mut entry) = pending.remove(approval_id) else {
            return Err(DecideApprovalError::NotFound);
        };
        if entry.request.run_id != run_id {
            // 放回去，避免有人拿错 run id 把别的运行的审批吃掉。
            pending.insert(approval_id.to_string(), entry);
            return Err(DecideApprovalError::RunMismatch);
        }
        let Some(responder) = entry.responder.take() else {
            return Err(DecideApprovalError::AlreadyDecided);
        };
        drop(pending);
        responder
            .send(approve)
            .map_err(|_| DecideApprovalError::RunGone)?;
        Ok(entry.request)
    }

    pub(crate) fn list(&self, run_id: &str) -> Vec<PendingAgentApproval> {
        let Ok(pending) = self.pending.lock() else {
            return Vec::new();
        };
        let mut approvals: Vec<_> = pending
            .values()
            .filter(|entry| entry.request.run_id == run_id)
            .map(|entry| entry.request.clone())
            .collect();
        approvals.sort_by_key(|approval| approval.requested_at_ms);
        approvals
    }
}

struct PendingApprovalGuard<'a> {
    hub: &'a AgentApprovalHub,
    approval_id: String,
}

impl Drop for PendingApprovalGuard<'_> {
    fn drop(&mut self) {
        if let Ok(mut pending) = self.hub.pending.lock() {
            pending.remove(&self.approval_id);
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum DecideApprovalError {
    NotFound,
    RunMismatch,
    AlreadyDecided,
    RunGone,
    Unavailable,
}
