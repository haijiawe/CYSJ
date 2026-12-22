//! `goal` 段：从 `mod.rs` 切出来的独立模块。

use std::sync::Arc;

use axum::Json;
use axum::extract::{Path, Query, State};
use axum::http::StatusCode;
use dimworld_agent::{AgentStatus, FileAgentRunStore, Goal, GoalAction, GoalEvent, GoalStatus};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use crate::{ApiError, ApiState};

use super::*;

pub(super) async fn read_goal(
    store: FileAgentRunStore,
    id: String,
) -> Result<Option<Goal>, ApiError> {
    tokio::task::spawn_blocking(move || {
        let journal = store.journal_for(&id)?;
        journal.goal_state()
    })
    .await
    .map_err(|err| {
        ApiError::new(
            StatusCode::INTERNAL_SERVER_ERROR,
            format!("读取目标失败: {err}"),
        )
    })?
    .map_err(run_store_error)
}

pub async fn get_goal(
    State(state): State<Arc<ApiState>>,
    Path(id): Path<String>,
) -> Result<Json<GoalView>, ApiError> {
    let goal = read_goal(agent_run_store(&state), id).await?;
    Ok(Json(goal_view(goal)))
}

pub async fn create_goal(
    State(state): State<Arc<ApiState>>,
    Path(id): Path<String>,
    Json(body): Json<CreateGoalRequest>,
) -> Result<Json<GoalView>, ApiError> {
    let goal = Goal::new(uuid::Uuid::new_v4().to_string(), body.text, body.max_rounds)
        .map_err(|err| ApiError::new(StatusCode::BAD_REQUEST, err))?;
    let store = agent_run_store(&state);
    let event = GoalEvent::created(goal.clone());
    let run_id = id.clone();
    tokio::task::spawn_blocking(move || {
        let journal = store.journal_for(&run_id)?;
        journal.append_goal(&run_id, event)
    })
    .await
    .map_err(|err| {
        ApiError::new(
            StatusCode::INTERNAL_SERVER_ERROR,
            format!("写入目标失败: {err}"),
        )
    })?
    .map_err(run_store_error)?;
    Ok(Json(goal_view(Some(goal))))
}

pub async fn continue_goal(
    State(state): State<Arc<ApiState>>,
    Path(id): Path<String>,
    Query(query): Query<GoalRevisionQuery>,
) -> Result<Json<GoalView>, ApiError> {
    let store = agent_run_store(&state);
    let current = read_goal(store.clone(), id.clone())
        .await?
        .ok_or_else(|| ApiError::new(StatusCode::NOT_FOUND, "这条运行还没有目标"))?;
    current
        .check_revision(query.revision)
        .map_err(|err| ApiError::new(StatusCode::CONFLICT, err))?;
    let next = current
        .continued()
        .map_err(|err| ApiError::new(StatusCode::CONFLICT, err))?;
    let event = GoalEvent::continued(next.clone());
    let run_id = id.clone();
    tokio::task::spawn_blocking(move || {
        let journal = store.journal_for(&run_id)?;
        journal.append_goal(&run_id, event)
    })
    .await
    .map_err(|err| {
        ApiError::new(
            StatusCode::INTERNAL_SERVER_ERROR,
            format!("写入目标继续失败: {err}"),
        )
    })?
    .map_err(run_store_error)?;
    Ok(Json(goal_view(Some(next))))
}

pub async fn end_goal(
    State(state): State<Arc<ApiState>>,
    Path(id): Path<String>,
    Json(body): Json<EndGoalRequest>,
) -> Result<Json<GoalView>, ApiError> {
    let store = agent_run_store(&state);
    let current = read_goal(store.clone(), id.clone())
        .await?
        .ok_or_else(|| ApiError::new(StatusCode::NOT_FOUND, "这条运行还没有目标"))?;
    current
        .check_revision(body.expected_revision)
        .map_err(|err| ApiError::new(StatusCode::CONFLICT, err))?;
    let ended = current
        .ended(body.status, body.reason.clone())
        .map_err(|err| ApiError::new(StatusCode::BAD_REQUEST, err))?;
    let event = GoalEvent::ended(ended.clone(), body.reason);
    let run_id = id.clone();
    tokio::task::spawn_blocking(move || {
        let journal = store.journal_for(&run_id)?;
        journal.append_goal(&run_id, event)
    })
    .await
    .map_err(|err| {
        ApiError::new(
            StatusCode::INTERNAL_SERVER_ERROR,
            format!("写入目标结束失败: {err}"),
        )
    })?
    .map_err(run_store_error)?;
    Ok(Json(goal_view(Some(ended))))
}

pub(super) async fn append_goal_event(
    state: &Arc<ApiState>,
    id: &str,
    event: GoalEvent,
) -> Result<(), ApiError> {
    let store = agent_run_store(state);
    let run_id = id.to_string();
    tokio::task::spawn_blocking(move || {
        let journal = store.journal_for(&run_id)?;
        journal.append_goal(&run_id, event)
    })
    .await
    .map_err(|err| {
        ApiError::new(
            StatusCode::INTERNAL_SERVER_ERROR,
            format!("写入目标事件失败: {err}"),
        )
    })?
    .map_err(run_store_error)
    .map(|_| ())
}

pub(super) async fn end_goal_with(
    state: &Arc<ApiState>,
    id: &str,
    status: GoalStatus,
    reason: Option<String>,
) -> Result<Option<Goal>, ApiError> {
    let store = agent_run_store(state);
    let Some(current) = read_goal(store.clone(), id.to_string()).await? else {
        return Ok(None);
    };
    if !current.is_open() {
        return Ok(Some(current));
    }
    let ended = current
        .ended(status, reason.clone())
        .map_err(|err| ApiError::new(StatusCode::CONFLICT, err))?;
    append_goal_event(state, id, GoalEvent::ended(ended.clone(), reason)).await?;
    Ok(Some(ended))
}

#[derive(Debug, Deserialize, Default)]
pub struct DriveGoalRequest {
    /// 本次最多再跑几轮；默认跑到目标自己的 max_rounds。
    #[serde(default)]
    pub max_rounds: Option<usize>,
    /// 可选乐观锁：驱动开始前校验版本，避免两个循环各跑一遍同一轮。
    #[serde(default)]
    pub expected_revision: Option<u64>,
    #[serde(flatten)]
    pub run: ResumeAgentRequest,
}

/// `continue_goal` 的查询参数。不带 `revision` 时不校验，兼容旧前端。
#[derive(Debug, Default, Deserialize)]
pub struct GoalRevisionQuery {
    #[serde(default)]
    pub revision: Option<u64>,
}

#[derive(Debug, Serialize)]
pub(super) struct GoalDriveRound {
    round: usize,
    run_id: String,
    status: AgentStatus,
    #[serde(skip_serializing_if = "Option::is_none")]
    answer: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    error: Option<String>,
}

/// 目标自动驱动器：每轮先写 `continued`，再在同一 run id 上冷续跑一整轮。
/// 跑满目标上界标 exhausted；任一轮失败或没跑完就标 blocked，不把失败藏成“还在进行”。
pub async fn drive_goal(
    State(state): State<Arc<ApiState>>,
    Path(id): Path<String>,
    Json(body): Json<DriveGoalRequest>,
) -> Result<Json<Value>, ApiError> {
    let store = agent_run_store(&state);
    let goal = read_goal(store.clone(), id.clone())
        .await?
        .ok_or_else(|| ApiError::new(StatusCode::NOT_FOUND, "这条运行还没有目标"))?;
    goal.check_revision(body.expected_revision)
        .map_err(|err| ApiError::new(StatusCode::CONFLICT, err))?;
    if !goal.is_open() {
        return Ok(Json(json!({
            "goal": goal,
            "next_action": goal.next_action(),
            "rounds": [],
            "stopped": "already_closed",
            "error": null
        })));
    }
    let cap = body.max_rounds.unwrap_or(goal.max_rounds).clamp(1, 32);
    // 同一 run 的恢复、续跑、目标驱动只能有一个执行者。
    let _lease = acquire_resume_lease(&state, &id).await?;
    let mut rounds: Vec<GoalDriveRound> = Vec::new();
    let mut stopped = "rounds_exhausted".to_string();
    let mut failure: Option<String> = None;

    for _ in 0..cap {
        let Some(current) = read_goal(store.clone(), id.clone()).await? else {
            stopped = "goal_missing".into();
            break;
        };
        match current.next_action() {
            GoalAction::Stop { reason } => {
                stopped = format!("{reason:?}").to_ascii_lowercase();
                break;
            }
            GoalAction::Continue { .. } => {}
        }
        let Some(next) = current.continued().ok() else {
            stopped = "goal_closed".into();
            break;
        };
        append_goal_event(&state, &id, GoalEvent::continued(next.clone())).await?;

        let prepared = match prepare_continue(&state, &id, body.run.clone()).await {
            Ok(prepared) => prepared,
            Err(err) => {
                failure = Some(err.message.clone());
                end_goal_with(&state, &id, GoalStatus::Blocked, failure.clone()).await?;
                stopped = "blocked".into();
                break;
            }
        };
        let PreparedResume {
            runtime,
            request,
            prior,
            prior_usage,
            cancellation,
            quota,
            _slot,
        } = prepared;
        let _guard = register_agent_cancellation(&state, &id, cancellation);
        let _steer_guard = request
            .steer
            .clone()
            .map(|steer| register_agent_steer(&state, &id, steer));
        let run = match drive_continue(runtime, request, prior, store.clone()).await {
            Ok(run) => run,
            Err(err) => {
                failure = Some(err.message.clone());
                quota.settle_agent().await;
                end_goal_with(&state, &id, GoalStatus::Blocked, failure.clone()).await?;
                stopped = "blocked".into();
                break;
            }
        };
        save_agent_run(&store, &run).await;
        quota.record_actual(run.usage.total().saturating_sub(prior_usage));
        quota.settle_agent().await;
        if !run.status.is_success() {
            failure = Some(
                run.error
                    .clone()
                    .unwrap_or_else(|| format!("本轮状态是 {:?}", run.status)),
            );
            rounds.push(GoalDriveRound {
                round: next.rounds,
                run_id: run.id.clone(),
                status: run.status,
                answer: None,
                error: failure.clone(),
            });
            end_goal_with(&state, &id, GoalStatus::Blocked, failure.clone()).await?;
            stopped = "blocked".into();
            break;
        }
        rounds.push(GoalDriveRound {
            round: next.rounds,
            run_id: run.id.clone(),
            status: run.status,
            answer: run.answer.clone(),
            error: None,
        });
    }

    let mut final_goal = read_goal(store, id.clone()).await?;
    if let Some(goal) = final_goal.as_ref()
        && goal.is_open()
        && goal.rounds >= goal.max_rounds
    {
        final_goal = end_goal_with(
            &state,
            &id,
            GoalStatus::Exhausted,
            Some("跑满 max_rounds".into()),
        )
        .await?;
        stopped = "exhausted".into();
    }
    let view = goal_view(final_goal);
    Ok(Json(json!({
        "goal": view.goal,
        "next_action": view.next_action,
        "rounds": rounds,
        "stopped": stopped,
        "error": failure
    })))
}

#[derive(Debug, Deserialize)]
pub struct CreateGoalRequest {
    pub text: String,
    #[serde(default = "default_goal_rounds")]
    pub max_rounds: usize,
}

pub(super) fn default_goal_rounds() -> usize {
    4
}

#[derive(Debug, Deserialize)]
pub struct EndGoalRequest {
    pub status: GoalStatus,
    #[serde(default)]
    pub reason: Option<String>,
    /// 可选乐观锁：调用方带上读到的版本，别人先改过就返回 409。
    #[serde(default)]
    pub expected_revision: Option<u64>,
}

#[derive(Debug, Serialize)]
pub struct GoalView {
    pub goal: Option<Goal>,
    pub next_action: Option<GoalAction>,
}

pub(super) fn goal_view(goal: Option<Goal>) -> GoalView {
    GoalView {
        next_action: goal.as_ref().map(Goal::next_action),
        goal,
    }
}
