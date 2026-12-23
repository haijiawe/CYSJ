//! 健康检查、运行指标与客户端性能上报入口。

use super::*;

pub(crate) async fn health() -> Json<Health> {
    Json(Health {
        ok: true,
        service: "dimworld-rust".into(),
    })
}

/// 本地运行指标：工具耗时、检索耗时、压缩次数、检索索引规模。
/// 只输出数字，不含聊天内容；重启清零。
pub(crate) async fn metrics(
    State(state): State<Arc<ApiState>>,
) -> Result<Json<serde_json::Value>, ApiError> {
    let snapshot = dimworld_agent::metrics::snapshot();
    let (indexed_chats, indexed_chars) = state
        .engine
        .store
        .run_blocking(|store| store.chat_index_stats())
        .await?;
    Ok(Json(serde_json::json!({
        "uptime_secs": snapshot.uptime_secs,
        "counters": snapshot.counters,
        "timings": snapshot.timings,
        "chat_index": {
            "chats": indexed_chats,
            "chars": indexed_chars,
        },
    })))
}

#[derive(serde::Deserialize)]
pub(crate) struct ClientMetricBody {
    kind: String,
    #[serde(default)]
    duration_ms: Option<u64>,
}

/// 前端只上报少量归一化事件，具体名字由后端白名单决定，避免任意计数键膨胀。
pub(crate) async fn client_metric(
    Json(body): Json<ClientMetricBody>,
) -> Result<Json<serde_json::Value>, ApiError> {
    match body.kind.as_str() {
        "error" => dimworld_agent::metrics::bump("client.error"),
        "rejection" => dimworld_agent::metrics::bump("client.rejection"),
        "long_task" | "slow_request" => {
            let ms = body.duration_ms.unwrap_or(0).min(60_000);
            let name = if body.kind == "long_task" {
                "client.long_task"
            } else {
                "client.request.slow"
            };
            dimworld_agent::metrics::observe(name, std::time::Duration::from_millis(ms), true);
        }
        _ => {
            return Err(ApiError::new(
                StatusCode::BAD_REQUEST,
                "未知的客户端指标类型",
            ));
        }
    }
    Ok(Json(serde_json::json!({ "ok": true })))
}
