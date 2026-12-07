//! 服务层统一错误。

#[derive(Debug, thiserror::Error)]
pub enum ServiceError {
    #[error("HTTP 错误: {0}")]
    Http(#[from] reqwest::Error),
    #[error("IO 错误: {0}")]
    Io(#[from] std::io::Error),
    #[error("JSON 错误: {0}")]
    Json(#[from] serde_json::Error),
    #[error("上游返回 {0}: {1}")]
    Upstream(u16, String),
    #[error("协议错误: {0}")]
    Protocol(String),
    /// 后端没有配置或暂时不可用；与“上游协议错误”区分，API 层应返回 503。
    #[error("服务不可用: {0}")]
    Unavailable(String),
}
