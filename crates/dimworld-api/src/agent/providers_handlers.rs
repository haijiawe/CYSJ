//! 模型供应商管理与探测 HTTP 接口。

use super::*;

pub(crate) async fn list_providers(
    State(state): State<Arc<ApiState>>,
) -> Result<Json<ProviderListResponse>, ApiError> {
    Ok(Json(registry(&state)?.list()))
}

pub(crate) fn env_fallbacks() -> Vec<String> {
    std::env::var("DIMWORLD_LLM_FALLBACKS")
        .unwrap_or_default()
        .split(',')
        .map(str::trim)
        .filter(|model| !model.is_empty())
        .map(str::to_string)
        .collect()
}

pub(crate) async fn get_fallbacks(
    State(state): State<Arc<ApiState>>,
) -> Result<Json<Value>, ApiError> {
    let registry = registry(&state)?;
    Ok(Json(json!({
        "models": registry.fallbacks(),
        "env": env_fallbacks(),
    })))
}

pub(crate) async fn set_fallbacks_route(
    State(state): State<Arc<ApiState>>,
    Json(body): Json<FallbackInput>,
) -> Result<Json<Value>, ApiError> {
    let models = registry(&state)?.set_fallbacks(body.models)?;
    Ok(Json(json!({"ok": true, "models": models})))
}

pub(crate) async fn create_provider_route(
    State(state): State<Arc<ApiState>>,
    Json(body): Json<ProviderInput>,
) -> Result<Json<ProviderView>, ApiError> {
    Ok(Json(registry(&state)?.create(body)?))
}

pub(crate) async fn update_provider_route(
    State(state): State<Arc<ApiState>>,
    AxumPath(id): AxumPath<String>,
    Json(body): Json<ProviderInput>,
) -> Result<Json<ProviderView>, ApiError> {
    Ok(Json(registry(&state)?.update(&id, body)?))
}

pub(crate) async fn delete_provider_route(
    State(state): State<Arc<ApiState>>,
    AxumPath(id): AxumPath<String>,
) -> Result<Json<serde_json::Value>, ApiError> {
    registry(&state)?.remove(&id)?;
    Ok(Json(serde_json::json!({"ok": true})))
}

pub(crate) async fn probe_provider_route(
    State(state): State<Arc<ApiState>>,
    Json(body): Json<ProbeInput>,
) -> Result<Json<ProbeResponse>, ApiError> {
    Ok(Json(ProbeResponse {
        models: registry(&state)?.probe(&body).await?,
    }))
}

fn registry(state: &ApiState) -> Result<&Arc<ProviderRegistry>, ApiError> {
    state
        .providers
        .as_ref()
        .ok_or_else(|| ApiError::new(StatusCode::SERVICE_UNAVAILABLE, "当前进程没有服务商注册表"))
}
