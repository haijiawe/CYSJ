//! Agent 运行取消与中途接管接口。

use super::*;

pub async fn cancel_run(
    State(state): State<Arc<ApiState>>,
    Path(id): Path<String>,
) -> Result<Json<Value>, ApiError> {
    let cancellation = state
        .agent_cancellations
        .lock()
        .map_err(|_| ApiError::new(StatusCode::INTERNAL_SERVER_ERROR, "取消注册表不可用"))?
        .get(&id)
        .cloned();
    let Some(cancellation) = cancellation else {
        return Err(ApiError::new(
            StatusCode::CONFLICT,
            "该运行不在当前进程中，无法取消；请等进程重启后恢复或忽略",
        ));
    };
    cancellation.cancel();
    let store = agent_run_store(&state);
    let run_id = id.clone();
    let _ = tokio::task::spawn_blocking(move || store.get(&run_id)).await;
    Ok(Json(json!({"id": id, "cancelled": true})))
}

#[derive(Debug, Deserialize)]
pub struct SteerRunRequest {
    pub text: String,
}

/// 运行中插话：把一条新消息塞进正在跑的那一轮，运行层下一步就会看见。
/// 和排队不同，这是改当前这一轮的方向，不是等它结束再开一轮。
pub async fn steer_run(
    State(state): State<Arc<ApiState>>,
    Path(id): Path<String>,
    Json(body): Json<SteerRunRequest>,
) -> Result<Json<Value>, ApiError> {
    let text = body.text.trim();
    if text.is_empty() {
        return Err(ApiError::new(StatusCode::BAD_REQUEST, "插话内容不能为空"));
    }
    if text.chars().count() > 4000 {
        return Err(ApiError::new(
            StatusCode::BAD_REQUEST,
            "插话最多 4000 字，长内容请等这一轮结束后再发",
        ));
    }
    let steer = state
        .agent_steers
        .lock()
        .map_err(|_| ApiError::new(StatusCode::INTERNAL_SERVER_ERROR, "插话注册表不可用"))?
        .get(&id)
        .cloned();
    let Some(steer) = steer else {
        return Err(ApiError::new(
            StatusCode::CONFLICT,
            "这一轮已经结束了，插话没送进去；想继续就发一条新的",
        ));
    };
    // 先落日志再进内存队列：进程在下一步之前崩溃，恢复时还能把这条插话补投。
    let store = agent_run_store(&state);
    let run_id = id.clone();
    let text = text.to_string();
    let persisted = text.clone();
    tokio::task::spawn_blocking(move || {
        let journal = store.journal_for(&run_id)?;
        journal.append_steer(&run_id, &persisted)
    })
    .await
    .map_err(|err| {
        ApiError::new(
            StatusCode::INTERNAL_SERVER_ERROR,
            format!("插话落盘失败: {err}"),
        )
    })?
    .map_err(run_store_error)?;
    let pending = steer.push(text);
    Ok(Json(json!({"id": id, "steered": true, "pending": pending})))
}
