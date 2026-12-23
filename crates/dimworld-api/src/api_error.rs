//! API 统一错误类型与错误映射。

use super::*;

#[derive(Debug)]
pub struct ApiError {
    pub(crate) status: StatusCode,
    pub(crate) message: String,
}

impl ApiError {
    pub(crate) fn new(status: StatusCode, message: impl Into<String>) -> Self {
        Self {
            status,
            message: message.into(),
        }
    }

    pub(crate) fn message(&self) -> &str {
        &self.message
    }

    pub(crate) fn from_store(err: StoreError) -> Self {
        if matches!(err, StoreError::Io(_)) {
            tracing::error!(error = %err, "存储 IO 失败");
        }
        match err {
            StoreError::NotFound(_) => Self::new(StatusCode::NOT_FOUND, err.to_string()),
            StoreError::Conflict(_) => Self::new(StatusCode::CONFLICT, err.to_string()),
            StoreError::Card(_) | StoreError::Import(_) | StoreError::Json(_) => {
                Self::new(StatusCode::BAD_REQUEST, err.to_string())
            }
            StoreError::Io(_) => Self::new(StatusCode::INTERNAL_SERVER_ERROR, err.to_string()),
        }
    }

    pub(crate) fn from_engine(err: EngineError) -> Self {
        match err {
            EngineError::Store(inner) => Self::from_store(inner),
            EngineError::Model(inner) => Self::new(StatusCode::BAD_GATEWAY, inner.to_string()),
            EngineError::NotEnoughHistory
            | EngineError::EmptyTranslation
            | EngineError::GroupMemberNotFound(_) => {
                Self::new(StatusCode::BAD_REQUEST, err.to_string())
            }
            EngineError::EmptySummary | EngineError::BadMemoryOutput(_) => {
                Self::new(StatusCode::BAD_GATEWAY, err.to_string())
            }
        }
    }

    pub(crate) fn from_service(err: ServiceError) -> Self {
        match err {
            ServiceError::Upstream(_, _) | ServiceError::Http(_) => {
                Self::new(StatusCode::BAD_GATEWAY, err.to_string())
            }
            ServiceError::Io(_) | ServiceError::Json(_) => {
                Self::new(StatusCode::INTERNAL_SERVER_ERROR, err.to_string())
            }
            ServiceError::Protocol(_) => Self::new(StatusCode::BAD_GATEWAY, err.to_string()),
            ServiceError::Timeout(_) => Self::new(StatusCode::GATEWAY_TIMEOUT, err.to_string()),
            ServiceError::Unavailable(_) => {
                Self::new(StatusCode::SERVICE_UNAVAILABLE, err.to_string())
            }
        }
    }

    pub(crate) fn from_extension(err: ExtensionError) -> Self {
        match err {
            ExtensionError::NotFound(_) => Self::new(StatusCode::NOT_FOUND, err.to_string()),
            ExtensionError::Io(_) | ExtensionError::Json(_) => {
                Self::new(StatusCode::INTERNAL_SERVER_ERROR, err.to_string())
            }
        }
    }
}

impl IntoResponse for ApiError {
    fn into_response(self) -> Response {
        (self.status, Json(json!({ "error": self.message }))).into_response()
    }
}
