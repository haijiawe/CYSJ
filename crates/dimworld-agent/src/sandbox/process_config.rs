//! 进程沙箱的资源配置类型。

use std::path::PathBuf;

/// AppContainer 的文件系统和网络边界。
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct AppContainerConfig {
    /// 允许子进程读写/遍历的根目录；未设置时使用 MCP 的 `work_dir`，
    /// 再退化到宿主当前目录。`work_dir` 必须位于该目录下。
    pub filesystem_root: Option<PathBuf>,
    /// 是否授予网络能力。默认关闭；打开后同时授予 `internetClient` 和
    /// `privateNetworkClientServer`（公网 + 私有网络）。
    pub allow_network: bool,
}

impl AppContainerConfig {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn filesystem_root(mut self, path: impl Into<PathBuf>) -> Self {
        self.filesystem_root = Some(path.into());
        self
    }

    pub fn allow_network(mut self) -> Self {
        self.allow_network = true;
        self
    }
}

/// 进程沙箱的可选资源上限。未设置的上限保持系统默认。
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct ProcessSandboxConfig {
    pub memory_bytes: Option<usize>,
    pub max_processes: Option<u32>,
    /// 启用 Windows AppContainer。`None` 表示只用 Job Object；非 Windows
    /// 平台忽略该字段。
    pub app_container: Option<AppContainerConfig>,
}

impl ProcessSandboxConfig {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn memory_bytes(mut self, bytes: usize) -> Self {
        self.memory_bytes = Some(bytes);
        self
    }

    pub fn memory_mb(mut self, megabytes: usize) -> Self {
        self.memory_bytes = Some(megabytes.saturating_mul(1024 * 1024));
        self
    }

    pub fn max_processes(mut self, count: u32) -> Self {
        self.max_processes = Some(count);
        self
    }

    /// 启用 AppContainer，并使用默认的文件系统根（MCP 的 `work_dir`）和
    /// 无网络能力。可继续用 [`Self::app_container_root`] / [`Self::allow_network`]
    /// 调整。
    pub fn app_container(mut self) -> Self {
        self.app_container
            .get_or_insert_with(AppContainerConfig::default);
        self
    }

    pub fn app_container_root(mut self, path: impl Into<PathBuf>) -> Self {
        self.app_container
            .get_or_insert_with(AppContainerConfig::default)
            .filesystem_root = Some(path.into());
        self
    }

    pub fn allow_network(mut self) -> Self {
        self.app_container
            .get_or_insert_with(AppContainerConfig::default)
            .allow_network = true;
        self
    }
}
