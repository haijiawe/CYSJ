//! 团队工作板的 HTTP 层。
//!
//! 工作板本身是文件协议（`board.json` + 文件锁 + CAS），这里只把它翻译成
//! 浏览器可用的读写接口。所有写操作都必须带 `expected_revision`，冲突返回
//! 409，不替调用方猜一个“最新版本”然后覆盖别人的认领。

use std::path::PathBuf;
use std::sync::Arc;

use axum::Json;
use axum::extract::{Path, State};
use axum::http::StatusCode;
use dimworld_agent::{Board, BoardError, NewTask, Problem, Task, TaskPatch, valid_name};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use crate::{ApiError, ApiState};

const BOARDS_DIR: &str = "agent_boards";

fn board_root(state: &ApiState) -> PathBuf {
    state.engine.store.root().join(BOARDS_DIR)
}

fn board_error(error: BoardError) -> ApiError {
    match error {
        BoardError::Conflict { expected, actual } => ApiError::new(
            StatusCode::CONFLICT,
            format!("工作板版本冲突：期望 {expected}，实际 {actual}；请刷新后再试"),
        ),
        BoardError::Invalid(message) => ApiError::new(StatusCode::BAD_REQUEST, message),
        BoardError::NotFound(id) => {
            ApiError::new(StatusCode::NOT_FOUND, format!("任务不存在: {id}"))
        }
        BoardError::Io(message) => ApiError::new(StatusCode::INTERNAL_SERVER_ERROR, message),
    }
}

fn check_board_name(name: &str) -> Result<(), ApiError> {
    valid_name(name).map_err(board_error)
}

async fn load_board(state: &Arc<ApiState>, name: &str) -> Result<Board, ApiError> {
    check_board_name(name)?;
    let root = board_root(state).join(name);
    if !root.join("board.json").is_file() {
        return Err(ApiError::new(
            StatusCode::NOT_FOUND,
            format!("工作板不存在: {name}"),
        ));
    }
    tokio::task::spawn_blocking(move || Board::open(root))
        .await
        .map_err(|err| {
            ApiError::new(
                StatusCode::INTERNAL_SERVER_ERROR,
                format!("打开工作板失败: {err}"),
            )
        })?
        .map_err(board_error)
}

async fn open_board(state: &Arc<ApiState>, name: &str) -> Result<Board, ApiError> {
    check_board_name(name)?;
    let root = board_root(state).join(name);
    tokio::task::spawn_blocking(move || Board::open(root))
        .await
        .map_err(|err| {
            ApiError::new(
                StatusCode::INTERNAL_SERVER_ERROR,
                format!("打开工作板失败: {err}"),
            )
        })?
        .map_err(board_error)
}

#[derive(Debug, Serialize)]
struct BoardSnapshot {
    name: String,
    revision: u64,
    tasks: Vec<Task>,
    ready: Vec<String>,
    in_progress: Vec<String>,
    problems: Vec<Problem>,
}

fn snapshot(board: &Board, name: &str) -> Result<BoardSnapshot, BoardError> {
    let tasks = board.tasks()?;
    Ok(BoardSnapshot {
        name: name.to_string(),
        revision: board.revision()?,
        ready: board.ready()?.into_iter().map(|task| task.id).collect(),
        in_progress: board
            .in_progress()?
            .into_iter()
            .map(|task| task.id)
            .collect(),
        problems: board.board_problems()?,
        tasks,
    })
}

async fn snapshot_board(board: Board, name: &str) -> Result<Json<Value>, ApiError> {
    let owned_name = name.to_string();
    let result = tokio::task::spawn_blocking(move || snapshot(&board, &owned_name))
        .await
        .map_err(|err| {
            ApiError::new(
                StatusCode::INTERNAL_SERVER_ERROR,
                format!("读取工作板失败: {err}"),
            )
        })?
        .map_err(board_error)?;
    Ok(Json(
        serde_json::to_value(result).unwrap_or_else(|_| json!({})),
    ))
}

pub async fn list_boards(State(state): State<Arc<ApiState>>) -> Result<Json<Value>, ApiError> {
    let root = board_root(&state);
    let names = tokio::task::spawn_blocking(move || {
        std::fs::create_dir_all(&root)?;
        let mut names = Vec::new();
        for entry in std::fs::read_dir(&root)? {
            let entry = entry?;
            if !entry.file_type()?.is_dir() {
                continue;
            }
            let name = entry.file_name().to_string_lossy().to_string();
            if valid_name(&name).is_ok() {
                names.push(name);
            }
        }
        names.sort();
        Ok::<_, std::io::Error>(names)
    })
    .await
    .map_err(|err| {
        ApiError::new(
            StatusCode::INTERNAL_SERVER_ERROR,
            format!("读取工作板列表失败: {err}"),
        )
    })?
    .map_err(|err| {
        ApiError::new(
            StatusCode::INTERNAL_SERVER_ERROR,
            format!("读取工作板列表失败: {err}"),
        )
    })?;
    Ok(Json(json!({"boards": names})))
}

pub async fn get_board(
    State(state): State<Arc<ApiState>>,
    Path(name): Path<String>,
) -> Result<Json<Value>, ApiError> {
    let board = load_board(&state, &name).await?;
    snapshot_board(board, &name).await
}

#[derive(Debug, Deserialize)]
pub struct AddTaskRequest {
    pub id: String,
    pub title: String,
    #[serde(default)]
    pub detail: String,
    #[serde(default)]
    pub depends_on: Vec<String>,
    #[serde(default)]
    pub scopes: Vec<String>,
}

pub async fn add_task(
    State(state): State<Arc<ApiState>>,
    Path(name): Path<String>,
    Json(body): Json<AddTaskRequest>,
) -> Result<Json<Value>, ApiError> {
    let board = open_board(&state, &name).await?;
    let task = NewTask {
        id: body.id,
        title: body.title,
        detail: body.detail,
        depends_on: body.depends_on,
        scopes: body.scopes,
    };
    tokio::task::spawn_blocking(move || board.add_task(task))
        .await
        .map_err(|err| {
            ApiError::new(
                StatusCode::INTERNAL_SERVER_ERROR,
                format!("新增工作板任务失败: {err}"),
            )
        })?
        .map_err(board_error)?;
    let board = open_board(&state, &name).await?;
    snapshot_board(board, &name).await
}

#[derive(Debug, Deserialize)]
pub struct ClaimRequest {
    pub worker: String,
    pub expected_revision: u64,
}

pub async fn claim_task(
    State(state): State<Arc<ApiState>>,
    Path((name, task_id)): Path<(String, String)>,
    Json(body): Json<ClaimRequest>,
) -> Result<Json<Value>, ApiError> {
    let board = open_board(&state, &name).await?;
    tokio::task::spawn_blocking(move || {
        board.claim(&task_id, &body.worker, body.expected_revision)
    })
    .await
    .map_err(|err| {
        ApiError::new(
            StatusCode::INTERNAL_SERVER_ERROR,
            format!("认领任务失败: {err}"),
        )
    })?
    .map_err(board_error)?;
    let board = open_board(&state, &name).await?;
    snapshot_board(board, &name).await
}

#[derive(Debug, Deserialize)]
pub struct CompleteRequest {
    pub worker: String,
    pub result: String,
    pub expected_revision: u64,
}

pub async fn complete_task(
    State(state): State<Arc<ApiState>>,
    Path((name, task_id)): Path<(String, String)>,
    Json(body): Json<CompleteRequest>,
) -> Result<Json<Value>, ApiError> {
    let board = open_board(&state, &name).await?;
    tokio::task::spawn_blocking(move || {
        board.complete(&task_id, &body.worker, body.result, body.expected_revision)
    })
    .await
    .map_err(|err| {
        ApiError::new(
            StatusCode::INTERNAL_SERVER_ERROR,
            format!("完成任务失败: {err}"),
        )
    })?
    .map_err(board_error)?;
    let board = open_board(&state, &name).await?;
    snapshot_board(board, &name).await
}

#[derive(Debug, Deserialize)]
pub struct RevisionRequest {
    pub expected_revision: u64,
}

pub async fn reopen_task(
    State(state): State<Arc<ApiState>>,
    Path((name, task_id)): Path<(String, String)>,
    Json(body): Json<RevisionRequest>,
) -> Result<Json<Value>, ApiError> {
    let board = open_board(&state, &name).await?;
    tokio::task::spawn_blocking(move || board.reopen(&task_id, body.expected_revision))
        .await
        .map_err(|err| {
            ApiError::new(
                StatusCode::INTERNAL_SERVER_ERROR,
                format!("重开任务失败: {err}"),
            )
        })?
        .map_err(board_error)?;
    let board = open_board(&state, &name).await?;
    snapshot_board(board, &name).await
}

#[derive(Debug, Deserialize)]
pub struct ReassignRequest {
    pub worker: String,
    pub expected_revision: u64,
}

pub async fn reassign_task(
    State(state): State<Arc<ApiState>>,
    Path((name, task_id)): Path<(String, String)>,
    Json(body): Json<ReassignRequest>,
) -> Result<Json<Value>, ApiError> {
    let board = open_board(&state, &name).await?;
    tokio::task::spawn_blocking(move || {
        board.reassign(&task_id, &body.worker, body.expected_revision)
    })
    .await
    .map_err(|err| {
        ApiError::new(
            StatusCode::INTERNAL_SERVER_ERROR,
            format!("改派任务失败: {err}"),
        )
    })?
    .map_err(board_error)?;
    let board = open_board(&state, &name).await?;
    snapshot_board(board, &name).await
}

#[derive(Debug, Deserialize)]
pub struct EditTaskRequest {
    pub patch: TaskPatch,
    pub expected_revision: u64,
}

pub async fn edit_task(
    State(state): State<Arc<ApiState>>,
    Path((name, task_id)): Path<(String, String)>,
    Json(body): Json<EditTaskRequest>,
) -> Result<Json<Value>, ApiError> {
    let board = open_board(&state, &name).await?;
    tokio::task::spawn_blocking(move || board.edit(&task_id, body.patch, body.expected_revision))
        .await
        .map_err(|err| {
            ApiError::new(
                StatusCode::INTERNAL_SERVER_ERROR,
                format!("编辑任务失败: {err}"),
            )
        })?
        .map_err(board_error)?;
    let board = open_board(&state, &name).await?;
    snapshot_board(board, &name).await
}
