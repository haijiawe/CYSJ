//! 同步 `Store` 到 tokio 阻塞线程池的适配层。
//!
//! `dimworld-store` 刻意不依赖 tokio，保持纯同步文件/SQLite 实现；API 层需要
//! 在 async handler 里触发磁盘读写时，用这里的扩展 trait 把工作搬到
//! `spawn_blocking`，避免大目录扫描或 SQLite 查询占住 async worker。

use axum::http::StatusCode;
use dimworld_store::Store;

use crate::ApiError;

/// 给 `Store` 增加 `async` 调用入口：闭包在阻塞线程池执行，`Store` 本身是
/// 共享内部状态的轻量句柄，克隆进任务即可。
pub(crate) trait StoreBlocking {
    async fn run_blocking<T, F>(&self, f: F) -> Result<T, ApiError>
    where
        T: Send + 'static,
        F: FnOnce(&Store) -> T + Send + 'static;
}

impl StoreBlocking for Store {
    async fn run_blocking<T, F>(&self, f: F) -> Result<T, ApiError>
    where
        T: Send + 'static,
        F: FnOnce(&Store) -> T + Send + 'static,
    {
        let store = self.clone();
        tokio::task::spawn_blocking(move || f(&store))
            .await
            .map_err(|err| {
                ApiError::new(
                    StatusCode::INTERNAL_SERVER_ERROR,
                    format!("后台存储任务失败: {err}"),
                )
            })
    }
}
