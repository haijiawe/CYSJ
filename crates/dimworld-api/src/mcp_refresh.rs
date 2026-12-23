//! MCP OAuth 令牌刷新与后台续期。

use super::*;

pub async fn refresh_mcp_config_oauth_tokens(path: &FsPath) -> Result<usize, String> {
    mcp_admin::refresh_all_oauth_tokens(path)
        .await
        .map_err(|err| err.message().to_string())
}

/// 检查当前 MCP 配置里的 OAuth token；真的刷新了才重载工具。
///
/// 这样长时间运行的进程不需要人工点“重载”：后台任务在 access token 过期前
/// 刷新并写回，下一次 Agent 运行就会拿到新注册的工具。
pub async fn refresh_mcp_runtime_tokens(state: &Arc<ApiState>) -> Result<bool, String> {
    let path = state
        .mcp_config_path
        .read()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
        .clone();
    let Some(path) = path else {
        return Ok(false);
    };
    let refreshed = refresh_mcp_config_oauth_tokens(&path).await?;
    if refreshed == 0 {
        return Ok(false);
    }
    let report = agent::reload_mcp_runtime(state)
        .await
        .map_err(|err| err.message().to_string())?;
    if !report
        .get("applied")
        .and_then(Value::as_bool)
        .unwrap_or(false)
    {
        tracing::warn!(
            path = %path.display(),
            failures = ?report.get("failures"),
            "MCP OAuth 已续期，但重载未完全成功，保留旧工具"
        );
    }
    Ok(true)
}

/// 启动后台 OAuth 续期任务。每 15 秒检查一次；没有配置路径或 token 仍新鲜时
/// 只做一次轻量的配置读取，不会重连 server。
pub fn spawn_mcp_token_refresh(state: Arc<ApiState>) {
    tokio::spawn(async move {
        let mut ticker = tokio::time::interval(std::time::Duration::from_secs(15));
        ticker.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
        // interval 的第一拍会立即返回；启动阶段已经刷新过，跳过它。
        ticker.tick().await;
        loop {
            ticker.tick().await;
            match refresh_mcp_runtime_tokens(&state).await {
                Ok(true) => tracing::info!("MCP OAuth token 已自动续期并重载工具"),
                Ok(false) => {}
                Err(err) => tracing::warn!(error = %err, "MCP OAuth 后台续期失败，保留旧工具"),
            }
        }
    });
}
